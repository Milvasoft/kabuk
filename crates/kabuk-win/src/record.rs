//! Screen recording (PLAN M24): an area of a monitor or a window becomes an MP4 file,
//! H.264 with AAC sound, by Windows' own encoders. Everything runs on a thread of its own
//! that is told what to do and says what happens; whatever ends it, what was recorded up
//! to then is a file that plays.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

use kabuk_snip::recording::{bitrate, nv12, video_size, Mixer, Timeline, CHANNELS, RATE, SECOND};
use kabuk_snip::select::Area;
use windows::core::{Interface, HSTRING};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use crate::capture::{item, Device, Source};
use crate::light::Toner;
use crate::sync::io_error;

const FPS: u32 = 30;
pub(crate) const FRAME: i64 = SECOND / FPS as i64;
/// A screen on which nothing moves still gets a picture this often, so the film can be
/// moved through.
const STILL: i64 = SECOND;
/// Frames the capture keeps in flight.
const BUFFERS: i32 = 3;
/// Sound is mixed this long after its moment, when every source has brought its part.
const SOUND_BEHIND: i64 = SECOND / 5;
/// WASAPI's own buffer.
const SOUND_BUFFER: i64 = SECOND / 2;
const AAC_BYTES_PER_SECOND: u32 = 24_000;
/// Recording ends while this much of the disk is still free: the file has to be closed.
const LEAST_FREE: u64 = 200 << 20;
/// The longest recording.
const LONGEST: i64 = 4 * 60 * 60 * SECOND;
const BLACK: D3D11_VIDEO_COLOR = D3D11_VIDEO_COLOR {
    Anonymous: D3D11_VIDEO_COLOR_0 {
        RGBA: D3D11_VIDEO_COLOR_RGBA {
            R: 0.0,
            G: 0.0,
            B: 0.0,
            A: 1.0,
        },
    },
};

/// What to record, and with what.
#[derive(Clone, Debug)]
pub struct Plan {
    pub source: Source,
    /// The part of it, in its own pixels; `None` is all of it.
    pub area: Option<Area>,
    pub pointer: bool,
    /// Corrects an HDR monitor's colours.
    pub hdr: bool,
    pub microphone: bool,
    /// The microphone's id; `None` is Windows' default one.
    pub microphone_id: Option<String>,
    pub system_sound: bool,
    pub file: PathBuf,
}

/// Why a recording ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// It was asked to.
    Stopped,
    /// It was thrown away; there is no file.
    Discarded,
    DiskFull,
    /// The monitor was unplugged or the window closed.
    SourceGone,
    TooLong,
    /// The encoder or the capture failed; the file holds what came before, if anything.
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    Microphone,
    System,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The first picture is in the film.
    Started,
    /// A sound source could not be opened or went away; the recording goes on without it.
    SoundLost(Sound),
    /// It is over; `file` is there when something was recorded and kept.
    Ended {
        end: End,
        file: Option<PathBuf>,
        length: Duration,
    },
}

#[derive(Clone, Copy, Debug)]
enum Order {
    Pause(bool),
    Sound(Sound, bool),
    Stop { keep: bool },
}

/// A recording under way. Dropped, it stops and keeps the file.
pub struct Recording {
    orders: Sender<Order>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Recording {
    /// Starts recording; `tell` is called on the recording's thread.
    pub fn start(plan: Plan, tell: impl Fn(Event) + Send + 'static) -> std::io::Result<Recording> {
        let (orders, taken) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new().name("record".into()).spawn(move || {
            crate::system::com_init_mta();
            let file = plan.file.clone();
            let (end, length) = match Film::open(plan) {
                Ok(mut film) => {
                    let end = film.run(&taken, &tell);
                    let length = film.length();
                    match film.close(end != End::Discarded) {
                        Ok(()) => (end, length),
                        Err(e) if end == End::Stopped => (End::Failed(e.to_string()), length),
                        Err(_) => (end, length),
                    }
                }
                Err(e) => (End::Failed(e.to_string()), 0),
            };
            let keep = end != End::Discarded && length > 0;
            if !keep {
                remove(&file);
            }
            tracing::info!(?end, seconds = length / SECOND, "recording ended");
            tell(Event::Ended {
                end,
                file: (keep && file.exists()).then_some(file),
                length: Duration::from_nanos(u64::try_from(length).unwrap_or(0) * 100),
            });
        })?;
        Ok(Recording {
            orders,
            thread: Some(thread),
        })
    }

    // A recording that has ended by itself takes no more orders; it has said so.
    pub fn pause(&self, on: bool) {
        let _ = self.orders.send(Order::Pause(on));
    }

    pub fn sound(&self, which: Sound, on: bool) {
        let _ = self.orders.send(Order::Sound(which, on));
    }

    pub fn stop(&self) {
        let _ = self.orders.send(Order::Stop { keep: true });
    }

    pub fn discard(&self) {
        let _ = self.orders.send(Order::Stop { keep: false });
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Now, on the clock captures and sound are stamped with.
fn now() -> i64 {
    let (mut count, mut per_second) = (0i64, 0i64);
    // SAFETY: plain queries into our variables; both always work since Windows XP.
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut per_second);
    }
    (i128::from(count) * i128::from(SECOND) / i128::from(per_second.max(1))) as i64
}

/// Whether the disk `file` goes to has room for a recording.
pub fn has_room(file: &Path) -> bool {
    let folder = file.parent().unwrap_or(file);
    let mut free = 0u64;
    // SAFETY: a plain query into our variable.
    let asked = unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder.as_os_str()), Some(&mut free), None, None) };
    // A folder that cannot be asked about (a network share) is tried.
    asked.is_err() || free > LEAST_FREE
}

/// The film as it is made.
struct Film {
    plan: Plan,
    device: Device,
    item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    gone: Arc<AtomicBool>,
    pool_size: SizeInt32,
    format: DirectXPixelFormat,
    toner: Option<Toner>,
    scaler: Scaler,
    writer: Writer,
    time: Option<Timeline>,
    mixer: Mixer,
    ears: [Option<Ear>; 2],
    /// The last picture and when it went into the film.
    last: Option<(Shot, i64)>,
    /// The last picture is newer than what the film shows of it.
    waiting: bool,
    /// The sound is written up to here.
    sound_to: i64,
}

impl Film {
    fn open(plan: Plan) -> std::io::Result<Film> {
        let device = Device::new()?;
        // The encoder uses the device from its own threads.
        let guard: ID3D11Multithread = device.d3d.cast().map_err(io_error)?;
        // SAFETY: a plain switch on our device.
        let _ = unsafe { guard.SetMultithreadProtected(true) };
        let item = item(plan.source)?;
        let size = item.Size().map_err(io_error)?;
        let whole = Area::new(0, 0, size.Width, size.Height);
        let area = plan
            .area
            .map_or(Some(whole), |a| a.within(whole))
            .ok_or_else(|| std::io::Error::other("nothing to record"))?;
        let (w, h) = video_size(area.w as u32, area.h as u32);
        if let Some(folder) = plan.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let white = device.white(plan.source).filter(|_| plan.hdr);
        let format = match white {
            Some(_) => DirectXPixelFormat::R16G16B16A16Float,
            None => DirectXPixelFormat::B8G8R8A8UIntNormalized,
        };
        let open = || -> windows::core::Result<_> {
            let toner = white.map(|w| Toner::new(&device, w)).transpose()?;
            let writer = Writer::create(&device, &plan.file, w, h)?;
            let scaler = Scaler::new(&device, area, (w, h));
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device.winrt, format, BUFFERS, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsBorderRequired(false);
            let _ = session.SetIsCursorCaptureEnabled(plan.pointer);
            let gone = Arc::new(AtomicBool::new(false));
            let seen = gone.clone();
            item.Closed(&TypedEventHandler::new(move |_, _| {
                seen.store(true, Ordering::Relaxed);
                Ok(())
            }))?;
            Ok((writer, toner, scaler, pool, session, gone))
        };
        let (writer, toner, scaler, pool, session, gone) = open().map_err(io_error)?;
        Ok(Film {
            plan,
            device,
            item,
            pool,
            session,
            gone,
            pool_size: size,
            format,
            toner,
            scaler,
            writer,
            time: None,
            mixer: Mixer::new(2),
            ears: [None, None],
            last: None,
            waiting: false,
            sound_to: 0,
        })
    }

    fn length(&self) -> i64 {
        self.last.as_ref().map_or(0, |(_, at)| at + FRAME)
    }

    fn run(&mut self, orders: &Receiver<Order>, tell: &impl Fn(Event)) -> End {
        self.listen(Sound::Microphone, self.plan.microphone, tell);
        self.listen(Sound::System, self.plan.system_sound, tell);
        if let Err(e) = self.session.StartCapture() {
            return End::Failed(e.to_string());
        }
        let mut disk_seen = 0;
        loop {
            match orders.recv_timeout(Duration::from_nanos(FRAME as u64 * 100 / 2)) {
                Ok(Order::Pause(on)) => {
                    if let Some(t) = &mut self.time {
                        if on {
                            t.pause(now())
                        } else {
                            t.resume(now())
                        }
                    }
                }
                Ok(Order::Sound(which, on)) => self.listen(which, on, tell),
                Ok(Order::Stop { keep }) => return if keep { End::Stopped } else { End::Discarded },
                Err(RecvTimeoutError::Disconnected) => return End::Stopped,
                Err(RecvTimeoutError::Timeout) => {}
            }
            let started = self.time.is_some();
            if let Err(e) = self.look().and_then(|()| self.hear(tell)) {
                return End::Failed(e.to_string());
            }
            if !started && self.time.is_some() {
                tell(Event::Started);
            }
            if self.gone.load(Ordering::Relaxed) {
                return End::SourceGone;
            }
            if self.length() >= LONGEST {
                return End::TooLong;
            }
            if self.length() / SECOND != disk_seen {
                disk_seen = self.length() / SECOND;
                if !has_room(&self.plan.file) {
                    return End::DiskFull;
                }
            }
        }
    }

    /// Takes the newest picture into the film, or the last one again when it is time.
    fn look(&mut self) -> windows::core::Result<()> {
        let mut newest = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            newest = Some(frame);
        }
        let at = now();
        if newest.is_some() && self.time.is_none() {
            self.time = Some(Timeline::from(at));
        }
        let film = self.time.as_ref().and_then(|t| t.film(at));
        let due = film.filter(|t| self.last.as_ref().is_none_or(|(_, last)| t - last >= FRAME));
        match (newest, due) {
            (Some(frame), due) => {
                let size = frame.ContentSize()?;
                // Kept even when it is not due yet: it may be the last for a while.
                let seen = Device::texture(&frame)?;
                let seen = match &self.toner {
                    Some(t) => t.ordinary(&self.device, &seen)?,
                    None => seen,
                };
                let picture = self.scaler.scaled(&self.device, &seen, size)?;
                drop(frame);
                if size != self.pool_size && size.Width > 0 && size.Height > 0 {
                    self.pool_size = size;
                    self.pool.Recreate(&self.device.winrt, self.format, BUFFERS, size)?;
                }
                if let Some(t) = due {
                    self.writer.picture(&picture, t)?;
                    self.last = Some((picture, t));
                    self.waiting = false;
                } else if let Some(last) = &mut self.last {
                    last.0 = picture;
                    self.waiting = true;
                }
            }
            (None, Some(t)) => {
                if let Some((picture, last)) = &mut self.last {
                    if self.waiting || t - *last >= STILL {
                        self.writer.picture(picture, t)?;
                        *last = t;
                        self.waiting = false;
                    }
                }
            }
            (None, None) => {}
        }
        Ok(())
    }

    /// Opens or closes a sound source.
    fn listen(&mut self, which: Sound, on: bool, tell: &impl Fn(Event)) {
        let ear = &mut self.ears[which as usize];
        if !on {
            *ear = None;
        } else if ear.is_none() {
            match Ear::open(which, self.plan.microphone_id.as_deref()) {
                Ok(e) => *ear = Some(e),
                Err(e) => {
                    tracing::warn!(?which, error = %e, "sound source not opened");
                    tell(Event::SoundLost(which));
                }
            }
        }
    }

    /// Mixes what the sources brought and writes what is complete.
    fn hear(&mut self, tell: &impl Fn(Event)) -> windows::core::Result<()> {
        for which in [Sound::Microphone, Sound::System] {
            let Some(ear) = &self.ears[which as usize] else {
                continue;
            };
            let (time, mixer) = (&self.time, &mut self.mixer);
            let heard = ear.packets(|at, samples| {
                if let Some(t) = time.as_ref().and_then(|t| t.film(at)) {
                    mixer.add(which as usize, t, samples);
                }
            });
            if let Err(e) = heard {
                tracing::warn!(?which, error = %e, "sound source gone");
                self.ears[which as usize] = None;
                tell(Event::SoundLost(which));
            }
        }
        let Some(t) = &self.time else { return Ok(()) };
        self.sound_until(t.length(now()) - SOUND_BEHIND)
    }

    fn sound_until(&mut self, until: i64) -> windows::core::Result<()> {
        // In pieces, so no one sample is long however late this comes.
        const PIECE: i64 = SECOND / 10;
        while let Some((at, samples)) = self.mixer.take(until.min(self.sound_to + PIECE)) {
            self.writer.sound(&samples, at)?;
            self.sound_to = at + (samples.len() / CHANNELS) as i64 * SECOND / RATE;
        }
        Ok(())
    }

    /// Ends the film: the last picture stands to the end, the sound is as long as it.
    /// One that is not kept is left as it is.
    fn close(mut self, keep: bool) -> windows::core::Result<()> {
        let _ = self.session.Close();
        let _ = self.pool.Close();
        self.ears = [None, None];
        let _ = &self.item;
        if self.last.is_none() || !keep {
            return Ok(());
        }
        self.sound_until(self.length())?;
        self.writer.finish()
    }
}

/// Takes away a film that is not kept. The encoder lets go of the file a moment after the
/// writer is gone.
fn remove(file: &Path) {
    const PATIENCE: Duration = Duration::from_secs(5);
    const AGAIN: Duration = Duration::from_millis(50);
    let started = std::time::Instant::now();
    loop {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                if started.elapsed() >= PATIENCE {
                    tracing::warn!(error = %e, file = %file.display(), "film not removed");
                    return;
                }
                std::thread::sleep(AGAIN);
            }
            _ => return,
        }
    }
}

/// A picture in the video's size and colours (NV12).
enum Shot {
    Card(ID3D11Texture2D),
    Memory(Vec<u8>),
}

/// Cuts the recorded area out of each picture and turns it into the video's size and
/// colours: on the graphics card, or by itself where there is none with video parts.
enum Scaler {
    Card(CardScaler),
    Plain { area: Area, size: (u32, u32) },
}

impl Scaler {
    fn new(device: &Device, area: Area, size: (u32, u32)) -> Scaler {
        match CardScaler::new(device, area, size) {
            Ok(s) => Scaler::Card(s),
            Err(e) => {
                tracing::warn!(error = %e, "the graphics card does not prepare the pictures; Kabuk does");
                Scaler::Plain { area, size }
            }
        }
    }

    /// `texture` holds a picture of `content` size; what of the area lies outside it (a
    /// window made smaller) is black.
    fn scaled(&self, device: &Device, texture: &ID3D11Texture2D, content: SizeInt32) -> windows::core::Result<Shot> {
        match self {
            Scaler::Card(s) => s.scaled(device, texture, content).map(Shot::Card),
            Scaler::Plain { area, size } => device
                .mapped(texture, |rows, pitch| {
                    nv12(rows, pitch, (content.Width, content.Height), *area, *size)
                })
                .map(Shot::Memory),
        }
    }
}

struct CardScaler {
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext1,
    ways: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    area: Area,
    size: (u32, u32),
}

impl CardScaler {
    fn new(device: &Device, area: Area, size: (u32, u32)) -> windows::core::Result<CardScaler> {
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
        };
        let video: ID3D11VideoDevice = device.d3d.cast()?;
        let context: ID3D11VideoContext1 = device.context.cast()?;
        let rate = DXGI_RATIONAL {
            Numerator: FPS,
            Denominator: 1,
        };
        let about = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: area.w as u32,
            InputHeight: area.h as u32,
            OutputFrameRate: rate,
            OutputWidth: size.0,
            OutputHeight: size.1,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        // SAFETY: (whole block) the processor is made and set up on our own device.
        unsafe {
            let ways = video.CreateVideoProcessorEnumerator(&about)?;
            let processor = video.CreateVideoProcessor(&ways, 0)?;
            context.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            // No "improvements" of the picture by the driver.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            context.VideoProcessorSetStreamColorSpace1(&processor, 0, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
            context.VideoProcessorSetOutputColorSpace1(&processor, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709);
            context.VideoProcessorSetOutputBackgroundColor(&processor, false, &BLACK);
            Ok(CardScaler {
                video,
                context,
                ways,
                processor,
                area,
                size,
            })
        }
    }

    /// As [`Scaler::scaled`].
    fn scaled(
        &self,
        device: &Device,
        texture: &ID3D11Texture2D,
        content: SizeInt32,
    ) -> windows::core::Result<ID3D11Texture2D> {
        let about = D3D11_TEXTURE2D_DESC {
            Width: self.size.0,
            Height: self.size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let seen = self.area.within(Area::new(0, 0, content.Width, content.Height));
        let along = |v: i32, from: i32, to: u32| (i64::from(v) * i64::from(to) / i64::from(from.max(1))) as i32;
        // SAFETY: (whole block) views of our own textures, used for one conversion; the
        // stream's borrowed view is let go afterwards.
        unsafe {
            let mut out = None;
            device.d3d.CreateTexture2D(&about, None, Some(&mut out))?;
            let out = out.ok_or_else(windows::core::Error::empty)?;
            let mut view = None;
            let view_about = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            self.video
                .CreateVideoProcessorOutputView(&out, &self.ways, &view_about, Some(&mut view))?;
            let view = view.ok_or_else(windows::core::Error::empty)?;
            let mut input = None;
            let input_about = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            self.video
                .CreateVideoProcessorInputView(texture, &self.ways, &input_about, Some(&mut input))?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: seen.is_some().into(),
                pInputSurface: std::mem::ManuallyDrop::new(input),
                ..Default::default()
            };
            if let Some(s) = seen {
                let from = RECT {
                    left: s.x,
                    top: s.y,
                    right: s.right(),
                    bottom: s.bottom(),
                };
                let to = RECT {
                    left: along(s.x - self.area.x, self.area.w, self.size.0),
                    top: along(s.y - self.area.y, self.area.h, self.size.1),
                    right: along(s.right() - self.area.x, self.area.w, self.size.0),
                    bottom: along(s.bottom() - self.area.y, self.area.h, self.size.1),
                };
                self.context
                    .VideoProcessorSetStreamSourceRect(&self.processor, 0, true, Some(&from));
                self.context
                    .VideoProcessorSetStreamDestRect(&self.processor, 0, true, Some(&to));
            }
            let done = self
                .context
                .VideoProcessorBlt(&self.processor, &view, 0, std::slice::from_ref(&stream));
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            done?;
            Ok(out)
        }
    }
}

/// The shortest side a graphics card is asked to encode: they accept smaller films and
/// then fail at the first picture (0xC00D36BB; NVIDIA's below 146 × 50).
const CARD_SHORTEST: u32 = 256;

/// The MP4 file as it is written.
pub(crate) struct Writer {
    sink: IMFSinkWriter,
    picture: u32,
    sound: u32,
    /// Keeps the encoder's hold on the device.
    _manager: Option<IMFDXGIDeviceManager>,
}

impl Writer {
    /// The graphics card encodes; when it does not take the film (it has no encoder, or no
    /// room for one more) or the film is a small one, Windows' own encoder does.
    pub(crate) fn create(device: &Device, file: &Path, w: u32, h: u32) -> windows::core::Result<Writer> {
        media_foundation()?;
        if w.min(h) < CARD_SHORTEST || !device.has_video() {
            return Writer::with(device, file, (w, h), false);
        }
        Writer::with(device, file, (w, h), true).or_else(|e| {
            tracing::warn!(error = %e, "the graphics card does not encode; Windows does");
            Writer::with(device, file, (w, h), false)
        })
    }

    fn with(device: &Device, file: &Path, (w, h): (u32, u32), card: bool) -> windows::core::Result<Writer> {
        // SAFETY: (whole block) Media Foundation objects made and set up here.
        unsafe {
            let mut manager = None;
            if device.has_video() {
                let mut token = 0;
                MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
                let m = manager.as_ref().ok_or_else(windows::core::Error::empty)?;
                m.ResetDevice(&device.d3d, token)?;
            }
            let mut options = None;
            MFCreateAttributes(&mut options, 4)?;
            let options = options.ok_or_else(windows::core::Error::empty)?;
            options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, card.into())?;
            options.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            options.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            if let Some(m) = &manager {
                options.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, m)?;
            }
            let sink = MFCreateSinkWriterFromURL(&HSTRING::from(file.as_os_str()), None, &options)?;

            let picture = |kind: &windows::core::GUID| -> windows::core::Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, kind)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
                t.SetUINT64(&MF_MT_FRAME_RATE, pair(FPS, 1))?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
                t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
                // Without it the file does not say what its colours are, and players guess.
                t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
                t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
                Ok(t)
            };
            let h264 = picture(&MFVideoFormat_H264)?;
            h264.SetUINT32(&MF_MT_AVG_BITRATE, bitrate((w, h), FPS))?;
            h264.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            let picture_stream = sink.AddStream(&h264)?;
            sink.SetInputMediaType(picture_stream, &picture(&MFVideoFormat_NV12)?, None)?;

            let sound = |kind: &windows::core::GUID| -> windows::core::Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                t.SetGUID(&MF_MT_SUBTYPE, kind)?;
                t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
                t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS as u32)?;
                t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, i16::BITS)?;
                Ok(t)
            };
            let aac = sound(&MFAudioFormat_AAC)?;
            aac.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AAC_BYTES_PER_SECOND)?;
            let sound_stream = sink.AddStream(&aac)?;
            let pcm = sound(&MFAudioFormat_PCM)?;
            let block = CHANNELS as u32 * i16::BITS / 8;
            pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block)?;
            pcm.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, block * RATE as u32)?;
            sink.SetInputMediaType(sound_stream, &pcm, None)?;
            sink.BeginWriting()?;
            Ok(Writer {
                sink,
                picture: picture_stream,
                sound: sound_stream,
                _manager: manager,
            })
        }
    }

    fn picture(&self, shot: &Shot, at: i64) -> windows::core::Result<()> {
        let texture = match shot {
            Shot::Card(t) => t,
            Shot::Memory(px) => return self.ready(&in_memory(px)?, at),
        };
        // SAFETY: (whole block) the sample holds the texture, which is not drawn on again.
        unsafe {
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, texture, 0, false)?;
            buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            self.sample(self.picture, &buffer, at, FRAME)
        }
    }

    pub(crate) fn sound(&self, samples: &[i16], at: i64) -> windows::core::Result<()> {
        let length = (samples.len() / CHANNELS) as i64 * SECOND / RATE;
        let buffer = in_memory(samples)?;
        // SAFETY: a sample of our own buffer.
        unsafe { self.sample(self.sound, &buffer, at, length) }
    }

    /// A picture already in the video's colours (NV12).
    pub(crate) fn ready(&self, buffer: &IMFMediaBuffer, at: i64) -> windows::core::Result<()> {
        // SAFETY: the buffer is only read.
        unsafe { self.sample(self.picture, buffer, at, FRAME) }
    }

    unsafe fn sample(&self, stream: u32, buffer: &IMFMediaBuffer, at: i64, length: i64) -> windows::core::Result<()> {
        // SAFETY: a sample of our own, given to our own writer.
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(buffer)?;
            sample.SetSampleTime(at)?;
            sample.SetSampleDuration(length)?;
            self.sink.WriteSample(stream, &sample)
        }
    }

    pub(crate) fn finish(self) -> windows::core::Result<()> {
        // SAFETY: closes our own file; nothing is written afterwards.
        unsafe { self.sink.Finalize() }
    }
}

/// A copy of `data` (plain numbers) as Media Foundation takes it.
fn in_memory<T: Copy>(data: &[T]) -> windows::core::Result<IMFMediaBuffer> {
    let bytes = std::mem::size_of_val(data) as u32;
    // SAFETY: (whole block) the buffer is as long as what is copied into it.
    unsafe {
        let buffer = MFCreateMemoryBuffer(bytes)?;
        let mut to = std::ptr::null_mut();
        buffer.Lock(&mut to, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), to, bytes as usize);
        buffer.Unlock()?;
        buffer.SetCurrentLength(bytes)?;
        Ok(buffer)
    }
}

/// Two numbers as Media Foundation packs them.
pub(crate) fn pair(a: u32, b: u32) -> u64 {
    u64::from(a) << 32 | u64::from(b)
}

/// Starts Media Foundation, once for the process.
pub(crate) fn media_foundation() -> windows::core::Result<()> {
    static STARTED: std::sync::OnceLock<windows::core::HRESULT> = std::sync::OnceLock::new();
    // SAFETY: a plain start; it runs until the process ends.
    let started = STARTED.get_or_init(|| match unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) } {
        Ok(()) => windows::core::HRESULT(0),
        Err(e) => e.code(),
    });
    started.ok()
}

/// A sound source being listened to.
struct Ear {
    client: IAudioClient,
    packets: IAudioCaptureClient,
}

impl Ear {
    fn open(which: Sound, id: Option<&str>) -> windows::core::Result<Ear> {
        const FLOAT: u16 = 3;
        let block = CHANNELS as u16 * size_of::<f32>() as u16;
        let format = WAVEFORMATEX {
            wFormatTag: FLOAT,
            nChannels: CHANNELS as u16,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: RATE as u32 * u32::from(block),
            nBlockAlign: block,
            wBitsPerSample: size_of::<f32>() as u16 * 8,
            cbSize: 0,
        };
        // Windows turns the device's own format into ours.
        let convert = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // SAFETY: (whole block) WASAPI objects made and started here on this thread.
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let (device, flags) = match (which, id) {
                (Sound::System, _) => (
                    devices.GetDefaultAudioEndpoint(eRender, eConsole)?,
                    AUDCLNT_STREAMFLAGS_LOOPBACK,
                ),
                (Sound::Microphone, Some(id)) => match devices.GetDevice(&HSTRING::from(id)) {
                    Ok(d) => (d, 0),
                    // The chosen one is unplugged: Windows' own choice instead.
                    Err(_) => (devices.GetDefaultAudioEndpoint(eCapture, eConsole)?, 0),
                },
                (Sound::Microphone, None) => (devices.GetDefaultAudioEndpoint(eCapture, eConsole)?, 0),
            };
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags | convert,
                SOUND_BUFFER,
                0,
                &format,
                None,
            )?;
            let packets: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Ear { client, packets })
        }
    }

    /// Gives each packet that came to `take`: when it was heard, and its samples.
    fn packets(&self, mut take: impl FnMut(i64, &[f32])) -> windows::core::Result<()> {
        // SAFETY: (whole block) each packet is read within its length, before it is
        // released.
        unsafe {
            while self.packets.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags, mut at) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                self.packets
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut at))?;
                if !data.is_null() && flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 {
                    let samples = std::slice::from_raw_parts(data as *const f32, frames as usize * CHANNELS);
                    take(at as i64, samples);
                }
                self.packets.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        // SAFETY: stops our own stream.
        let _ = unsafe { self.client.Stop() };
    }
}

/// A microphone Windows has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Microphone {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// The microphones plugged in. COM must be initialised.
pub fn microphones() -> Vec<Microphone> {
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::System::Com::STGM_READ;
    let take = |p: windows::core::PWSTR| {
        // SAFETY: a string Core Audio allocated, copied and then freed once.
        unsafe {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        }
    };
    // SAFETY: (whole block) plain queries on COM objects made here.
    unsafe {
        let Ok(devices) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return Vec::new();
        };
        let default = devices
            .GetDefaultAudioEndpoint(eCapture, eConsole)
            .and_then(|d| d.GetId())
            .map(take)
            .ok();
        let Ok(all) = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else {
            return Vec::new();
        };
        (0..all.GetCount().unwrap_or(0))
            .filter_map(|i| {
                let d = all.Item(i).ok()?;
                let id = take(d.GetId().ok()?);
                let name = d
                    .OpenPropertyStore(STGM_READ)
                    .and_then(|s| s.GetValue(&crate::audio::FRIENDLY_NAME))
                    .and_then(|v| PropVariantToStringAlloc(&v))
                    .map(take)
                    .unwrap_or_else(|_| id.clone());
                Some(Microphone {
                    is_default: default.as_ref() == Some(&id),
                    id,
                    name,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: a recording thrown away leaves no file, a window that is gone is a
    //! failure and not a hang, a file on a disk that is not there, a pause.
    use super::*;
    use std::sync::mpsc::channel;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

    const PATIENCE: Duration = Duration::from_secs(20);

    fn plan(file: PathBuf) -> Plan {
        let m = crate::shell::monitors().into_iter().find(|m| m.primary).unwrap();
        Plan {
            source: Source::Monitor(m.handle),
            area: Some(Area::new(10, 10, 321, 241)),
            pointer: false,
            hdr: true,
            microphone: false,
            microphone_id: None,
            system_sound: true,
            file,
        }
    }

    /// Runs a recording: `during` once it has started; gives how it ended.
    fn record(plan: Plan, during: impl FnOnce(&Recording)) -> (End, Option<PathBuf>, Duration) {
        let (tell, told) = channel();
        let r = Recording::start(plan, move |e| drop(tell.send(e))).unwrap();
        let mut during = Some(during);
        loop {
            match told.recv_timeout(PATIENCE).expect("the recording says how it goes") {
                Event::Started => during.take().unwrap()(&r),
                Event::SoundLost(_) => {}
                Event::Ended { end, file, length } => return (end, file, length),
            }
        }
    }

    /// Reads a small part of the screen; no microphone is opened.
    #[test]
    fn a_recording_is_a_film_without_its_pause() {
        let dir = tempfile::tempdir().unwrap();
        let (end, file, length) = record(plan(dir.path().join("sub/r.mp4")), |r| {
            std::thread::sleep(Duration::from_millis(1200));
            r.pause(true);
            std::thread::sleep(Duration::from_millis(1500));
            r.pause(false);
            std::thread::sleep(Duration::from_millis(300));
            r.stop();
        });
        assert_eq!(end, End::Stopped);
        assert!(length < Duration::from_millis(2300), "{length:?}");
        let bytes = std::fs::read(file.unwrap()).unwrap();
        assert_eq!(&bytes[4..8], b"ftyp");
        assert!(bytes.windows(4).any(|w| w == b"moov"), "closed, so it plays");
    }

    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

    /// Ten red pictures of `size` as a film.
    fn film(device: Device, file: &Path, (w, h): (u32, u32), card: bool) -> windows::core::Result<()> {
        crate::system::com_init_mta();
        media_foundation()?;
        let writer = Writer::with(&device, file, (w, h), card)?;
        let area = Area::new(0, 0, w as i32, h as i32);
        let scaler = Scaler::new(&device, area, (w, h));
        let about = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let mut shown = None;
        // SAFETY: (whole block) our own texture, filled with one colour.
        unsafe {
            device.d3d.CreateTexture2D(&about, None, Some(&mut shown))?;
            let mut view = None;
            device
                .d3d
                .CreateRenderTargetView(shown.as_ref().unwrap(), None, Some(&mut view))?;
            device.context.ClearRenderTargetView(view.as_ref().unwrap(), &RED);
        }
        let size = SizeInt32 {
            Width: w as i32,
            Height: h as i32,
        };
        for i in 0..10 {
            let p = scaler.scaled(&device, shown.as_ref().unwrap(), size)?;
            writer.picture(&p, i * FRAME)?;
        }
        writer.finish()
    }

    /// The way out when the graphics card refuses: the same pictures, encoded by Windows.
    #[test]
    fn windows_encodes_when_the_card_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("w.mp4");
        film(Device::new().unwrap(), &path, (320, 240), false).unwrap();
        let bytes = std::fs::read(path).unwrap();
        assert!(bytes.windows(4).any(|w| w == b"moov"), "closed, so it plays");
    }

    /// A computer without a graphics card, or a virtual one.
    #[test]
    fn a_computer_without_a_graphics_card_makes_a_film_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("w.mp4");
        let d = Device::without_card().unwrap();
        assert!(!d.has_video());
        film(d, &path, (320, 240), true).unwrap();
        // Read from the file: how it is turned into the screen's colours is the player's.
        const RED_IN_FILM: [u8; 3] = [63, 102, 240];
        let middle = crate::film::middle(&path).unwrap();
        assert!(
            middle.iter().zip(RED_IN_FILM).all(|(a, b)| a.abs_diff(b) <= 3),
            "red: {middle:?}"
        );
    }

    /// Small films said nothing, and players took their colours for the older standard's.
    #[test]
    fn a_film_says_what_its_colours_are() {
        /// Primaries, transfer and matrix, each BT.709's number.
        const BT709: [u8; 6] = [0, 1, 0, 1, 0, 1];
        let dir = tempfile::tempdir().unwrap();
        for (name, device) in [("card", Device::new()), ("none", Device::without_card())] {
            let path = dir.path().join(name).with_extension("mp4");
            film(device.unwrap(), &path, (320, 240), false).unwrap();
            let bytes = std::fs::read(path).unwrap();
            let at = bytes.windows(4).position(|w| w == b"colr").expect(name);
            assert_eq!(bytes[at + 8..][..6], BT709, "{name}");
        }
    }

    #[test]
    fn the_smallest_area_is_recorded_too() {
        let dir = tempfile::tempdir().unwrap();
        let small = Plan {
            area: Some(Area::new(10, 10, 3, 60)),
            ..plan(dir.path().join("s.mp4"))
        };
        let (end, file, _) = record(small, |r| {
            std::thread::sleep(Duration::from_millis(300));
            r.stop();
        });
        assert_eq!(end, End::Stopped);
        assert!(file.is_some());
    }

    #[test]
    fn a_recording_thrown_away_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r.mp4");
        let (end, file, _) = record(plan(path.clone()), Recording::discard);
        assert_eq!((end, file), (End::Discarded, None));
        assert!(!path.exists());
    }

    /// As the encoder does when it fails at the start: an empty film was left behind.
    #[test]
    fn a_film_still_held_is_removed_once_it_is_let_go() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r.mp4");
        let held = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        remove(&path);
        letting_go.join().unwrap();
        assert!(!path.exists());
        remove(&path);
    }

    #[test]
    fn what_cannot_be_recorded_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let gone = Plan {
            source: Source::Window(crate::window::Hwnd(0)),
            ..plan(dir.path().join("r.mp4"))
        };
        assert!(matches!(record(gone, |_| ()).0, End::Failed(_)));
        assert!(has_room(&dir.path().join("r.mp4")));
        crate::system::com_init();
        assert!(microphones().iter().filter(|m| m.is_default).count() <= 1);
    }
}
