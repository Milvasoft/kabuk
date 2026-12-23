//! Recordings after they are made (PLAN M24): played with their sound, read picture by
//! picture for a GIF, and cut to a part of themselves, all by Windows' own codecs.

use std::path::Path;
use std::time::Duration;

use kabuk_snip::frames::{plan, Quality};
use kabuk_snip::picture::{Picture, BPP};
use kabuk_snip::recording::{CHANNELS, RATE, SECOND};
use windows::core::{implement, Interface, BSTR, HSTRING};
use windows::Win32::Foundation::{RECT, S_OK};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGR, IWICBitmap, IWICImagingFactory, WICBitmapCacheOnLoad,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, CLSCTX_INPROC_SERVER};

use crate::capture::Device;
use crate::picture_file::GifWriter;
use crate::record::{media_foundation, pair, Writer, FRAME};
use crate::sync::io_error;

/// Media Foundation counts time in 100 ns.
const TICKS_PER_MS: i64 = 10_000;

/// What a film being played tells, from a thread of Windows' own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// Its length and size are known.
    Ready,
    Ended,
    Failed,
}

#[implement(IMFMediaEngineNotify)]
struct Tell(Box<dyn Fn(Moment) + Send + Sync>);

impl IMFMediaEngineNotify_Impl for Tell_Impl {
    fn EventNotify(&self, event: u32, _: usize, _: u32) -> windows::core::Result<()> {
        let moment = match MF_MEDIA_ENGINE_EVENT(event as i32) {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA => Moment::Ready,
            MF_MEDIA_ENGINE_EVENT_ENDED => Moment::Ended,
            MF_MEDIA_ENGINE_EVENT_ERROR => Moment::Failed,
            _ => return Ok(()),
        };
        (self.0)(moment);
        Ok(())
    }
}

/// A film being played.
pub struct Film {
    engine: IMFMediaEngine,
    wic: IWICImagingFactory,
    onto: Option<(IWICBitmap, (u32, u32))>,
}

impl Film {
    /// Opens `file`, stopped at its start. COM must be initialised.
    pub fn open(file: &Path, tell: impl Fn(Moment) + Send + Sync + 'static) -> std::io::Result<Film> {
        media_foundation()?;
        let notify: IMFMediaEngineNotify = Tell(Box::new(tell)).into();
        // SAFETY: (whole block) Media Foundation objects made and set up here.
        unsafe {
            let mut about = None;
            MFCreateAttributes(&mut about, 2)?;
            let about = about.ok_or_else(windows::core::Error::empty)?;
            about.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
            about.SetUINT32(
                &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
                DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
            )?;
            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_ALL)?;
            let engine = factory.CreateInstance(0, &about)?;
            engine.SetSource(&BSTR::from(file.to_string_lossy().as_ref()))?;
            let wic = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            Ok(Film {
                engine,
                wic,
                onto: None,
            })
        }
    }

    /// Its picture's size; nothing before [`Moment::Ready`].
    pub fn size(&self) -> Option<(u32, u32)> {
        let (mut w, mut h) = (0, 0);
        // SAFETY: a plain query into our variables.
        unsafe { self.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h)) }.ok()?;
        (w > 0 && h > 0).then_some((w, h))
    }

    pub fn length_ms(&self) -> u64 {
        // SAFETY: a plain query.
        let s = unsafe { self.engine.GetDuration() };
        if s.is_finite() {
            (s * 1000.0).max(0.0) as u64
        } else {
            0
        }
    }

    pub fn at_ms(&self) -> u64 {
        // SAFETY: a plain query.
        (unsafe { self.engine.GetCurrentTime() } * 1000.0).max(0.0).round() as u64
    }

    pub fn move_to(&self, ms: u64) {
        // SAFETY: a plain call.
        if let Err(e) = unsafe { self.engine.SetCurrentTime(ms as f64 / 1000.0) } {
            tracing::warn!(error = %e, "film not moved");
        }
    }

    pub fn play(&self, on: bool) {
        // SAFETY: a plain call.
        let done = unsafe {
            if on {
                self.engine.Play()
            } else {
                self.engine.Pause()
            }
        };
        if let Err(e) = done {
            tracing::warn!(error = %e, on, "film not played or paused");
        }
    }

    pub fn is_playing(&self) -> bool {
        // SAFETY: plain queries.
        unsafe { !self.engine.IsPaused().as_bool() && !self.engine.IsEnded().as_bool() }
    }

    pub fn has_sound(&self) -> bool {
        // SAFETY: a plain query.
        unsafe { self.engine.HasAudio() }.as_bool()
    }

    /// How loud, 0 to 1, and whether it is heard at all.
    pub fn volume(&self, loud: f32, muted: bool) {
        // SAFETY: plain calls; a film without sound refuses them.
        unsafe {
            let _ = self.engine.SetVolume(f64::from(loud.clamp(0.0, 1.0)));
            let _ = self.engine.SetMuted(muted);
        }
    }

    /// The picture of this moment at `size`, when it is another than the last one given.
    /// To be asked for while it plays, and after a move until there is one: the engine
    /// makes no picture that is not asked for.
    pub fn picture(&mut self, size: (u32, u32)) -> Option<Picture> {
        let mut at = 0;
        // SAFETY: a plain query into our variable. The wrapper would hide whether there is a
        // new picture (`S_OK`) or not (`S_FALSE`).
        let is_new = unsafe { (self.engine.vtable().OnVideoStreamTick)(self.engine.as_raw(), &mut at) } == S_OK;
        let (w, h) = (size.0.max(1), size.1.max(1));
        let resized = self.onto.as_ref().map(|o| o.1) != Some((w, h));
        if !is_new && !(resized && self.onto.is_some()) {
            return None;
        }
        let made = (|| {
            if resized {
                // SAFETY: a bitmap of our own.
                let b = unsafe {
                    self.wic
                        .CreateBitmap(w, h, &GUID_WICPixelFormat32bppBGR, WICBitmapCacheOnLoad)
                }?;
                self.onto = Some((b, (w, h)));
            }
            let (onto, _) = self.onto.as_ref().ok_or_else(windows::core::Error::empty)?;
            let whole = RECT {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h as i32,
            };
            let mut px = vec![0u8; w as usize * h as usize * BPP];
            // SAFETY: the bitmap is `whole` large; the copy fits `px` exactly.
            unsafe {
                self.engine.TransferVideoFrame(onto, None, &whole, None)?;
                onto.CopyPixels(std::ptr::null(), w * BPP as u32, &mut px)?;
            }
            Ok::<_, windows::core::Error>(px)
        })();
        match made {
            Ok(mut px) => {
                px.chunks_exact_mut(BPP).for_each(|c| c[3] = u8::MAX);
                Picture::new(w, h, px)
            }
            Err(e) => {
                tracing::debug!(error = %e, "no picture of the film");
                None
            }
        }
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        // SAFETY: our own engine, not used again.
        let _ = unsafe { self.engine.Shutdown() };
    }
}

/// Reads a film's pictures, or its sound, one piece after the other.
struct Reader {
    reader: IMFSourceReader,
    size: (u32, u32),
    stride: i32,
}

/// Whichever stream was chosen.
const CHOSEN: u32 = MF_SOURCE_READER_ANY_STREAM.0 as u32;

impl Reader {
    /// The `stream` of the film, decoded to what `wanted` makes of its own size.
    fn open(
        file: &Path,
        stream: u32,
        wanted: impl Fn((u32, u32)) -> windows::core::Result<IMFMediaType>,
    ) -> windows::core::Result<Reader> {
        media_foundation()?;
        // SAFETY: (whole block) Media Foundation objects made and set up here.
        unsafe {
            let mut about = None;
            MFCreateAttributes(&mut about, 1)?;
            let about = about.ok_or_else(windows::core::Error::empty)?;
            about.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file.as_os_str()), &about)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(stream, true)?;
            let native = reader
                .GetNativeMediaType(stream, 0)?
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .unwrap_or(0);
            let wanted = wanted(((native >> 32) as u32, native as u32))?;
            reader.SetCurrentMediaType(stream, None, &wanted)?;
            let given = reader.GetCurrentMediaType(stream)?;
            let size = given.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
            let (w, h) = ((size >> 32) as u32, size as u32);
            let stride = given
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map_or((w * BPP as u32) as i32, |s| s as i32);
            Ok(Reader {
                reader,
                size: (w, h),
                stride,
            })
        }
    }

    fn pictures(
        file: &Path,
        kind: &windows::core::GUID,
        size: impl Fn((u32, u32)) -> (u32, u32),
    ) -> windows::core::Result<Reader> {
        Reader::open(file, MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, |s| {
            let (w, h) = size(s);
            // SAFETY: a description of our own.
            unsafe {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, kind)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
                Ok(t)
            }
        })
    }

    /// The sound as a recording's own: 16 bits, its rate and its channels.
    fn sound(file: &Path) -> windows::core::Result<Reader> {
        Reader::open(file, MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, |_| {
            // SAFETY: a description of our own.
            unsafe {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
                t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, i16::BITS)?;
                t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
                t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS as u32)?;
                Ok(t)
            }
        })
    }

    fn move_to(&self, ms: u64) -> windows::core::Result<()> {
        let at = PROPVARIANT::from(ms as i64 * TICKS_PER_MS);
        // SAFETY: a time in the reader's default format.
        unsafe { self.reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &at) }
    }

    /// The next piece in one run of memory, and its moment; `None` at the end.
    fn piece(&self) -> windows::core::Result<Option<(i64, IMFMediaBuffer)>> {
        loop {
            let (mut flags, mut at, mut sample) = (0, 0, None);
            // SAFETY: a plain blocking read into our variables.
            unsafe {
                self.reader
                    .ReadSample(CHOSEN, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))?;
                if let Some(s) = sample {
                    return Ok(Some((at, s.ConvertToContiguousBuffer()?)));
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
        }
    }

    /// The next picture and its moment in ms; `None` at the end.
    fn next(&self) -> windows::core::Result<Option<(u64, Picture)>> {
        let Some((at, buffer)) = self.piece()? else {
            return Ok(None);
        };
        let (w, h) = self.size;
        let row = w as usize * BPP;
        let step = self.stride.unsigned_abs() as usize;
        let mut px = Vec::with_capacity(row * h as usize);
        read(&buffer, |all| {
            for y in 0..h as usize {
                // Upside down when the stride is negative.
                let y = if self.stride < 0 { h as usize - 1 - y } else { y };
                px.extend_from_slice(all.get(y * step..y * step + row).unwrap_or(&[]));
            }
        })?;
        px.chunks_exact_mut(BPP).for_each(|c| c[3] = u8::MAX);
        let p = Picture::new(w, h, px).ok_or_else(windows::core::Error::empty)?;
        Ok(Some(((at / TICKS_PER_MS).max(0) as u64, p)))
    }
}

/// Lets `look` read what is in `buffer`.
fn read(buffer: &IMFMediaBuffer, look: impl FnOnce(&[u8])) -> windows::core::Result<()> {
    let (mut data, mut len) = (std::ptr::null_mut(), 0);
    // SAFETY: (whole block) the memory is read within the length it says it has, and
    // unlocked after.
    unsafe {
        buffer.Lock(&mut data, None, Some(&mut len))?;
        look(std::slice::from_raw_parts(data, len as usize));
        buffer.Unlock()
    }
}

/// The part of a decoded NV12 picture that is seen: a decoder works in blocks of 16 and
/// may leave rows below the picture that an encoder would not take.
fn seen(buffer: IMFMediaBuffer, (w, h): (u32, u32), stride: i32) -> windows::core::Result<IMFMediaBuffer> {
    let (w, h, step) = (w as usize, h as usize, stride.unsigned_abs() as usize);
    let mut px = Vec::new();
    read(&buffer, |all| {
        if let Some(from) = nv12_rows(all.len(), (w, h), step) {
            for y in from {
                px.extend_from_slice(all.get(y..y + w).unwrap_or(&[]));
            }
        }
    })?;
    if px.len() != w * h * 3 / 2 {
        return Ok(buffer);
    }
    // SAFETY: (whole block) the buffer is as long as the bytes copied into it.
    unsafe {
        let out = MFCreateMemoryBuffer(px.len() as u32)?;
        let mut to = std::ptr::null_mut();
        out.Lock(&mut to, None, None)?;
        std::ptr::copy_nonoverlapping(px.as_ptr(), to, px.len());
        out.Unlock()?;
        out.SetCurrentLength(px.len() as u32)?;
        Ok(out)
    }
}

/// Where the rows that are seen begin in `len` bytes of an NV12 picture; `None` when it
/// holds nothing else.
fn nv12_rows(len: usize, (w, h): (usize, usize), step: usize) -> Option<impl Iterator<Item = usize>> {
    let rows = (len * 2 / 3).checked_div(step)?;
    let more = (rows > h || step > w) && rows >= h;
    more.then(|| (0..h).chain(rows..rows + h / 2).map(move |y| y * step))
}

/// Makes a moving GIF of `[from, to)` ms of `film`. `go_on` hears how far it is, 0 to 1,
/// and stops it with `false`; nothing is left of it then.
pub fn gif(
    film: &Path,
    to: &Path,
    (from_ms, to_ms): (u64, u64),
    quality: Quality,
    mut go_on: impl FnMut(f32) -> bool,
) -> std::io::Result<bool> {
    let frames = plan(from_ms, to_ms, quality);
    let made = (|| {
        let reader = Reader::pictures(film, &MFVideoFormat_RGB32, |s| quality.size(s))?;
        reader.move_to(from_ms)?;
        let mut gif = GifWriter::create(to)?;
        let mut now = reader.next()?;
        let mut then = reader.next()?;
        for (n, f) in frames.iter().enumerate() {
            while then.as_ref().is_some_and(|t| t.0 <= f.at_ms) {
                now = then;
                then = reader.next()?;
            }
            let Some((_, p)) = &now else { break };
            gif.add(p, f.hundredths)?;
            if !go_on((n + 1) as f32 / frames.len() as f32) {
                return Ok(false);
            }
        }
        gif.finish()?;
        Ok::<_, std::io::Error>(true)
    })();
    if !matches!(made, Ok(true)) {
        let _ = std::fs::remove_file(to);
    }
    made
}

/// Writes `[from, to)` ms of `film` to a file of its own: it starts and ends exactly
/// there, whatever pictures the film has whole.
pub fn cut(film: &Path, to: &Path, (from_ms, to_ms): (u64, u64)) -> std::io::Result<()> {
    let made = write_part(film, to, from_ms, to_ms.max(from_ms + 1));
    if made.is_err() {
        let _ = std::fs::remove_file(to);
    }
    made
}

fn write_part(film: &Path, to: &Path, from_ms: u64, to_ms: u64) -> std::io::Result<()> {
    let start = from_ms as i64 * TICKS_PER_MS;
    let length = (to_ms - from_ms) as i64 * TICKS_PER_MS;
    let device = Device::new()?;
    let even = |(w, h): (u32, u32)| (w & !1, h & !1);
    let pictures = Reader::pictures(film, &MFVideoFormat_NV12, even)?;
    pictures.move_to(from_ms)?;
    let mut sound = Sound::open(film, from_ms, length);
    let (w, h) = pictures.size;
    let writer = Writer::create(&device, to, w, h)?;
    // The picture that is on when the part begins started before it.
    let mut shown: Option<IMFMediaBuffer> = None;
    let mut last = None;
    while let Some((at, buffer)) = pictures.piece()? {
        let buffer = seen(buffer, pictures.size, pictures.stride)?;
        let at = at - start;
        if at >= length {
            break;
        }
        if at > 0 {
            if let Some(first) = shown.take().filter(|_| last.is_none()) {
                writer.ready(&first, 0)?;
            }
            sound.write(&writer, at)?;
            writer.ready(&buffer, at)?;
            last = Some(at);
        }
        shown = Some(buffer);
    }
    let Some(shown) = shown else {
        return Err(std::io::Error::other("no picture in this part"));
    };
    if last.is_none() {
        writer.ready(&shown, 0)?;
    }
    // The last picture stands to the end.
    let end = length - FRAME;
    if end > last.unwrap_or(0) {
        writer.ready(&shown, end)?;
    }
    sound.write(&writer, length)?;
    writer.finish().map_err(io_error)
}

/// The sound of a part of a film, given on in time with its pictures.
struct Sound {
    reader: Option<Reader>,
    /// The part's start and its length.
    start: i64,
    length: i64,
    done: i64,
}

impl Sound {
    fn open(film: &Path, from_ms: u64, length: i64) -> Sound {
        let reader = Reader::sound(film).and_then(|r| r.move_to(from_ms).map(|()| r));
        Sound {
            reader: reader
                .map_err(|e| tracing::info!(error = %e, "a film without sound"))
                .ok(),
            start: from_ms as i64 * TICKS_PER_MS,
            length,
            done: 0,
        }
    }

    /// Writes what is heard up to the part's moment `until`.
    fn write(&mut self, writer: &Writer, until: i64) -> std::io::Result<()> {
        while self.done < until {
            let Some((at, buffer)) = self.reader.as_ref().map(Reader::piece).transpose()?.flatten() else {
                self.reader = None;
                return Ok(());
            };
            let at = at - self.start;
            let mut samples = Vec::new();
            read(&buffer, |b| {
                samples = b.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
            })?;
            let (from, to) = heard(at, samples.len() / CHANNELS, self.length);
            self.done = at + (samples.len() / CHANNELS) as i64 * SECOND / RATE;
            if from < to {
                let at = at + from as i64 * SECOND / RATE;
                writer.sound(&samples[from * CHANNELS..to * CHANNELS], at.max(0))?;
            }
        }
        Ok(())
    }
}

/// Which of `count` samples that begin at `at` lie within `[0, length)`.
fn heard(at: i64, count: usize, length: i64) -> (usize, usize) {
    let sample = |t: i64| ((t.max(0) * RATE + SECOND / 2) / SECOND) as usize;
    (sample(-at).min(count), sample(length - at).min(count))
}

/// How long a film is, without playing it.
pub fn length(film: &Path) -> std::io::Result<Duration> {
    media_foundation()?;
    // SAFETY: (whole block) a reader made here and asked for one number.
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(film.as_os_str()), None)?;
        let v = reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?;
        let ticks = u64::try_from(&v)?;
        Ok(Duration::from_nanos(ticks * 100))
    }
}

/// What stands in the middle of a film's first picture as the file has it: brightness, blue,
/// red.
#[cfg(test)]
pub(crate) fn middle(film: &Path) -> windows::core::Result<[u8; 3]> {
    let pictures = Reader::pictures(film, &MFVideoFormat_NV12, |s| s)?;
    let (_, buffer) = pictures.piece()?.ok_or_else(windows::core::Error::empty)?;
    let (w, h) = (pictures.size.0 as usize, pictures.size.1 as usize);
    let mut found = [0; 3];
    read(&seen(buffer, pictures.size, pictures.stride)?, |px| {
        let tint = w * h + h / 4 * w + w / 4 * 2;
        found = [px[h / 2 * w + w / 2], px[tint], px[tint + 1]];
    })?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    //! Edge cases: a file that is no film, a name with spaces and Turkish letters, a cut
    //! in the middle, a GIF given up half way, the picture asked for twice.
    use super::*;
    use crate::capture::Source;
    use crate::record::{Event, Plan, Recording};
    use kabuk_snip::select::Area;
    use std::path::PathBuf;
    use std::sync::mpsc::channel;

    const PATIENCE: Duration = Duration::from_secs(20);

    /// Two seconds of a small part of the screen, silent.
    fn film(folder: &Path) -> PathBuf {
        let m = crate::shell::monitors().into_iter().find(|m| m.primary).unwrap();
        let file = folder.join("kayıt ğüş 1.mp4");
        let plan = Plan {
            source: Source::Monitor(m.handle),
            area: Some(Area::new(10, 10, 320, 250)),
            pointer: false,
            hdr: true,
            microphone: false,
            microphone_id: None,
            system_sound: false,
            file: file.clone(),
        };
        let (tell, told) = channel();
        let r = Recording::start(plan, move |e| {
            let _ = tell.send(e);
        })
        .unwrap();
        assert_eq!(told.recv_timeout(PATIENCE), Ok(Event::Started));
        std::thread::sleep(Duration::from_secs(2));
        drop(r);
        file
    }

    /// Asks for a picture until there is one, as the player's timer does.
    fn asked(f: &mut Film) -> Picture {
        let started = std::time::Instant::now();
        while started.elapsed() < PATIENCE {
            if let Some(p) = f.picture((160, 120)) {
                return p;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no picture");
    }

    #[test]
    fn a_recording_plays_and_becomes_a_shorter_one_and_a_gif() {
        crate::system::com_init_mta();
        let dir = tempfile::tempdir().unwrap();
        let file = film(dir.path());
        let whole = length(&file).unwrap().as_millis() as u64;
        assert!((1500..3500).contains(&whole), "{whole}");

        let (tell, told) = channel();
        let tell = std::sync::Mutex::new(tell);
        let mut f = Film::open(&file, move |m| {
            let _ = tell.lock().unwrap().send(m);
        })
        .unwrap();
        assert_eq!(told.recv_timeout(PATIENCE), Ok(Moment::Ready));
        // The sound track is always there: a source may be turned on half way.
        assert_eq!((f.size(), f.has_sound()), (Some((320, 250)), true));
        assert!(f.length_ms().abs_diff(whole) < 100);
        let p = asked(&mut f);
        assert_eq!((p.w, p.h), (160, 120));
        assert!(f.picture((160, 120)).is_none(), "nothing new");
        f.move_to(1000);
        asked(&mut f);
        assert_eq!(f.at_ms(), 1000);
        assert!(!f.is_playing());
        drop(f);

        let short = dir.path().join("short.mp4");
        cut(&file, &short, (500, 1250)).unwrap();
        let ms = length(&short).unwrap().as_millis() as u64;
        assert!(ms.abs_diff(750) <= 40, "{ms}");

        let moving = dir.path().join("a.gif");
        let mut last = 0.0;
        assert!(gif(&file, &moving, (0, 1000), Quality::Low, |f| {
            last = f;
            true
        })
        .unwrap());
        assert_eq!(last, 1.0);
        assert!(std::fs::metadata(&moving).unwrap().len() > 1000);
        assert!(!gif(&file, &moving, (0, 1000), Quality::Low, |f| f < 0.5).unwrap());
        assert!(!moving.exists());
    }

    #[test]
    fn rows_below_the_picture_are_left_out() {
        let rows = |len, size, step| nv12_rows(len, size, step).map(|r| r.collect::<Vec<_>>());
        assert_eq!(rows(4 * 2 * 3 / 2, (4, 2), 4), None, "nothing else in it");
        assert_eq!(rows(4 * 4 * 3 / 2, (4, 2), 4), Some(vec![0, 4, 16]));
        assert_eq!(rows(6 * 2 * 3 / 2, (4, 2), 6), Some(vec![0, 6, 12]));
        assert_eq!(rows(4, (4, 2), 4), None, "too short");
        assert_eq!(rows(10, (4, 2), 0), None);
    }

    #[test]
    fn only_the_samples_of_the_part_are_heard() {
        let ms = |ms: i64| ms * TICKS_PER_MS;
        assert_eq!(heard(ms(-10), 960, ms(1000)), (480, 960));
        assert_eq!(heard(ms(990), 960, ms(1000)), (0, 480));
        assert_eq!(heard(ms(100), 960, ms(1000)), (0, 960));
        assert_eq!(heard(ms(-100), 960, ms(1000)), (960, 960));
        assert_eq!(heard(ms(1100), 960, ms(1000)), (0, 0));
    }

    #[test]
    fn what_is_no_film_is_refused() {
        crate::system::com_init_mta();
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.mp4");
        std::fs::write(&bad, b"nothing").unwrap();
        assert!(length(&bad).is_err());
        let out = dir.path().join("out.mp4");
        assert!(cut(&bad, &out, (0, 100)).is_err() && !out.exists());
        let gif_out = dir.path().join("out.gif");
        assert!(gif(&bad, &gif_out, (0, 100), Quality::Low, |_| true).is_err() && !gif_out.exists());
    }
}
