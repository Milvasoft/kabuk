//! What a monitor or a window shows now, as a picture of its full size (PLAN M24), taken
//! with Windows Graphics Capture: no capture border, the mouse pointer only when asked
//! for. An HDR monitor's light is turned into ordinary colours.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kabuk_snip::picture::{Picture, BPP};
use windows::core::Interface;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGIOutput6};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowDisplayAffinity, WDA_NONE};

use crate::shell::Monitor;
use crate::sync::io_error;
use crate::window::Hwnd;

/// Frames kept in flight (only the first is read).
const BUFFERS: i32 = 1;
/// How often the first frame is looked for while it has not come.
const POLL: Duration = Duration::from_millis(1);
/// How long a frame is waited for: a window that draws nothing new gives its first late.
const WAIT: Duration = Duration::from_secs(2);
/// `DISPLAYCONFIG_SDR_WHITE_LEVEL` counts in thousandths of 80 nits.
const WHITE_UNIT: f32 = 1000.0;

/// What is captured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// An `HMONITOR` ([`crate::shell::Monitor::handle`]).
    Monitor(isize),
    Window(Hwnd),
}

/// The Direct3D device captures are taken and encoded with.
pub struct Device {
    pub(crate) d3d: ID3D11Device,
    pub(crate) context: ID3D11DeviceContext,
    pub(crate) winrt: IDirect3DDevice,
}

impl Device {
    pub fn new() -> std::io::Result<Device> {
        Device::of(D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_VIDEO_SUPPORT)
            .or_else(|_| Device::of(D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_FLAG(0)))
            .or_else(|_| Device::without_card())
    }

    /// Windows' own drawing in place of a graphics card's: slower, and without its video
    /// parts, which it refuses to be asked for.
    pub(crate) fn without_card() -> std::io::Result<Device> {
        Device::of(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_FLAG(0))
    }

    fn of(kind: D3D_DRIVER_TYPE, more: D3D11_CREATE_DEVICE_FLAG) -> std::io::Result<Device> {
        crate::system::keep_mta();
        let make = || {
            let (mut device, mut context) = (None, None);
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | more;
            // SAFETY: a plain creation call with valid out pointers.
            unsafe {
                D3D11CreateDevice(
                    None,
                    kind,
                    HMODULE::default(),
                    flags,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            }?;
            device.zip(context).ok_or_else(windows::core::Error::empty)
        };
        let (d3d, context) = make().map_err(io_error)?;
        let dxgi: IDXGIDevice = d3d.cast().map_err(io_error)?;
        // SAFETY: wraps our own device.
        let winrt = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .and_then(|i| i.cast())
            .map_err(io_error)?;
        Ok(Device { d3d, context, winrt })
    }

    /// Whether it prepares and encodes films.
    pub(crate) fn has_video(&self) -> bool {
        self.d3d.cast::<ID3D11VideoDevice>().is_ok()
    }

    /// What `source` shows now. `hdr` corrects an HDR monitor's colours (off: they come
    /// as Windows cuts them off).
    pub fn still(&self, source: Source, pointer: bool, hdr: bool) -> std::io::Result<Picture> {
        let started = Instant::now();
        let white = self.white(source).filter(|_| hdr);
        let item = item(source)?;
        let picture = (|| {
            let pool =
                Direct3D11CaptureFramePool::CreateFreeThreaded(&self.winrt, format_of(white), BUFFERS, item.Size()?)?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsBorderRequired(false);
            let _ = session.SetIsCursorCaptureEnabled(pointer);
            session.StartCapture()?;
            let frame = loop {
                match pool.TryGetNextFrame() {
                    Ok(f) => break Ok(f),
                    Err(e) if started.elapsed() >= WAIT => break Err(e),
                    Err(_) => std::thread::sleep(POLL),
                }
            };
            let picture = frame.and_then(|f| self.read(&f, white));
            let _ = session.Close();
            let _ = pool.Close();
            picture
        })()
        .map_err(io_error)?;
        tracing::debug!(
            ms = started.elapsed().as_millis() as u64,
            w = picture.w,
            h = picture.h,
            hdr = white.is_some(),
            "captured"
        );
        Ok(picture)
    }

    /// What a monitor shows now. A busy computer can keep the first frame waiting too
    /// long; the screen is then copied the plain way, as it is shown.
    pub fn monitor(&self, m: &Monitor, hdr: bool) -> std::io::Result<Picture> {
        self.still(Source::Monitor(m.handle), false, hdr).or_else(|e| {
            tracing::warn!(error = %e, monitor = %m.device, "monitor copied the plain way");
            copied(m).ok_or(e)
        })
    }

    /// The frame's texture.
    pub(crate) fn texture(frame: &Direct3D11CaptureFrame) -> windows::core::Result<ID3D11Texture2D> {
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        // SAFETY: asks the frame's own surface for its texture.
        unsafe { access.GetInterface() }
    }

    /// The frame's pixels; its texture may be larger than what was captured.
    fn read(&self, frame: &Direct3D11CaptureFrame, white: Option<f32>) -> windows::core::Result<Picture> {
        let texture = Device::texture(frame)?;
        let size = frame.ContentSize()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: fills our struct.
        unsafe { texture.GetDesc(&mut desc) };
        let w = desc.Width.min(u32::try_from(size.Width).unwrap_or(0));
        let h = desc.Height.min(u32::try_from(size.Height).unwrap_or(0));
        let picture = self.mapped(&texture, |rows, pitch| match white {
            Some(white) => {
                let light: Vec<[u16; 4]> = (0..h as usize)
                    .flat_map(|y| rows[y * pitch..][..w as usize * 8].chunks_exact(8))
                    .map(|p| [0, 2, 4, 6].map(|i| u16::from_le_bytes([p[i], p[i + 1]])))
                    .collect();
                kabuk_snip::tone::to_picture(w, h, &light, white)
            }
            None => {
                let mut px: Vec<u8> = (0..h as usize)
                    .flat_map(|y| &rows[y * pitch..][..w as usize * BPP])
                    .copied()
                    .collect();
                // A window's rounded corners come see-through; a picture is whole.
                px.chunks_exact_mut(BPP).for_each(|p| p[3] = u8::MAX);
                Picture::new(w, h, px)
            }
        })?;
        picture.ok_or_else(windows::core::Error::empty)
    }

    /// `read` gets the texture's rows and the bytes from one row to the next.
    pub(crate) fn mapped<T>(
        &self,
        texture: &ID3D11Texture2D,
        read: impl FnOnce(&[u8], usize) -> T,
    ) -> windows::core::Result<T> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: (whole block) a staging copy is made, mapped, read within its rows and
        // unmapped here, on our own device.
        unsafe {
            texture.GetDesc(&mut desc);
            let desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
                ..desc
            };
            let mut staging = None;
            self.d3d.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let staging = staging.ok_or_else(windows::core::Error::empty)?;
            self.context.CopyResource(&staging, texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let pitch = map.RowPitch as usize;
            let rows = std::slice::from_raw_parts(map.pData as *const u8, pitch * desc.Height as usize);
            let out = read(rows, pitch);
            self.context.Unmap(&staging, 0);
            Ok(out)
        }
    }

    /// How bright ordinary white is where `source` is, in 80 nits, when that is an HDR
    /// monitor.
    pub(crate) fn white(&self, source: Source) -> Option<f32> {
        self.hdr_white(match source {
            Source::Monitor(m) => m,
            // SAFETY: a plain query; a window that is gone gives the nearest monitor.
            Source::Window(w) => unsafe { MonitorFromWindow(w.raw(), MONITOR_DEFAULTTONEAREST) }.0 as isize,
        })
    }

    /// How bright ordinary white is on an HDR monitor, in 80 nits; `None` on others.
    fn hdr_white(&self, monitor: isize) -> Option<f32> {
        // SAFETY: (whole block) plain queries of the adapters' outputs into our structs.
        let device = unsafe {
            let dxgi: IDXGIDevice = self.d3d.cast().ok()?;
            let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory1 = dxgi.GetAdapter().ok()?.GetParent().ok()?;
            let outputs = (0..)
                .map_while(|a| factory.EnumAdapters1(a).ok())
                .flat_map(|a| (0..).map_while(move |o| a.EnumOutputs(o).ok()));
            let desc = outputs
                .filter_map(|o| o.cast::<IDXGIOutput6>().ok()?.GetDesc1().ok())
                .find(|d| d.Monitor == HMONITOR(monitor as *mut _))?;
            (desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020).then_some(desc.DeviceName)?
        };
        Some(white_level(&device).unwrap_or(1.0))
    }
}

/// The SDR white level set for the display `device` (`\\.\DISPLAYn`), in 80 nits.
fn white_level(device: &[u16; 32]) -> Option<f32> {
    let (mut paths, mut modes) = (0u32, 0u32);
    // SAFETY: (whole block) the arrays have the lengths Windows asked for; each packet
    // carries its own size and kind.
    unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes)
            .ok()
            .ok()?;
        let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut paths,
            path.as_mut_ptr(),
            &mut modes,
            mode.as_mut_ptr(),
            None,
        )
        .ok()
        .ok()?;
        path.iter().take(paths as usize).find_map(|p| {
            let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            name.header.size = std::mem::size_of_val(&name) as u32;
            name.header.adapterId = p.sourceInfo.adapterId;
            name.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut name.header) != 0 || name.viewGdiDeviceName != *device {
                return None;
            }
            let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
            white.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
            white.header.size = std::mem::size_of_val(&white) as u32;
            white.header.adapterId = p.targetInfo.adapterId;
            white.header.id = p.targetInfo.id;
            (DisplayConfigGetDeviceInfo(&mut white.header) == 0).then_some(white.SDRWhiteLevel as f32 / WHITE_UNIT)
        })
    }
}

/// A monitor looked at again and again: its newest picture is ready at once, where
/// [`Device::still`] starts a capture each time.
pub struct Watch {
    device: Device,
    white: Option<f32>,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    newest: Arc<Mutex<Option<Direct3D11CaptureFrame>>>,
}

impl Watch {
    /// Frames in flight: the one kept as the newest, and room for those after it.
    const BUFFERS: i32 = 3;

    pub fn start(m: &Monitor, hdr: bool) -> std::io::Result<Watch> {
        let device = Device::new()?;
        let source = Source::Monitor(m.handle);
        let white = device.white(source).filter(|_| hdr);
        let item = item(source)?;
        let newest = Arc::new(Mutex::new(None));
        let open = || -> windows::core::Result<_> {
            let size = item.Size()?;
            let pool =
                Direct3D11CaptureFramePool::CreateFreeThreaded(&device.winrt, format_of(white), Watch::BUFFERS, size)?;
            let to = newest.clone();
            pool.FrameArrived(&TypedEventHandler::new(
                move |pool: windows::core::Ref<Direct3D11CaptureFramePool>, _| {
                    if let Some(frame) = pool.as_ref().and_then(|p| p.TryGetNextFrame().ok()) {
                        *to.lock().unwrap_or_else(PoisonError::into_inner) = Some(frame);
                    }
                    Ok(())
                },
            ))?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsBorderRequired(false);
            let _ = session.SetIsCursorCaptureEnabled(false);
            session.StartCapture()?;
            Ok((pool, session))
        };
        let (pool, session) = open().map_err(io_error)?;
        Ok(Watch {
            device,
            white,
            pool,
            session,
            newest,
        })
    }

    /// What the monitor shows now; `None` while it is what was given last.
    pub fn newest(&self) -> Option<Picture> {
        let frame = self.newest.lock().unwrap_or_else(PoisonError::into_inner).take()?;
        self.device
            .read(&frame, self.white)
            .map_err(|e| tracing::warn!(error = %e, "frame not read"))
            .ok()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Every monitor's picture being taken, each on a thread and a device of its own: the
/// screens stand still together, and it takes as long as the slowest one.
pub struct Freeze(Vec<(Monitor, JoinHandle<std::io::Result<Picture>>)>);

impl Freeze {
    pub fn start(hdr: bool) -> Freeze {
        let begin = |m: Monitor| {
            let of = m.clone();
            let taking = std::thread::Builder::new().name("freeze".into()).spawn(move || {
                crate::system::com_init_mta();
                Device::new().and_then(|d| d.monitor(&of, hdr))
            });
            match taking {
                Ok(t) => Some((m, t)),
                Err(e) => {
                    tracing::warn!(error = %e, monitor = %m.device, "monitor not captured");
                    None
                }
            }
        };
        Freeze(crate::shell::monitors().into_iter().filter_map(begin).collect())
    }

    /// The monitors that could be captured, with their pictures.
    pub fn pictures(self) -> Vec<(Monitor, Picture)> {
        let end = |(m, taking): (Monitor, JoinHandle<_>)| {
            let taken = taking
                .join()
                .unwrap_or_else(|_| Err(std::io::Error::other("the capture broke off")));
            match taken {
                Ok(p) => Some((m, p)),
                Err(e) => {
                    tracing::warn!(error = %e, monitor = %m.device, "monitor not captured");
                    None
                }
            }
        };
        self.0.into_iter().filter_map(end).collect()
    }
}

/// The monitor's part of the desktop as it is composed.
fn copied(m: &Monitor) -> Option<Picture> {
    let (w, h) = (m.rect.right - m.rect.left, m.rect.bottom - m.rect.top);
    let mut px = crate::screen::capture(crate::msgloop::PxRect {
        x: m.rect.left,
        y: m.rect.top,
        w,
        h,
    })?;
    px.chunks_exact_mut(BPP).for_each(|p| p[3] = u8::MAX);
    Picture::new(u32::try_from(w).ok()?, u32::try_from(h).ok()?, px)
}

/// Frames of an HDR monitor whose light is to be corrected come as light.
fn format_of(white: Option<f32>) -> DirectXPixelFormat {
    match white {
        Some(_) => DirectXPixelFormat::R16G16B16A16Float,
        None => DirectXPixelFormat::B8G8R8A8UIntNormalized,
    }
}

pub(crate) fn item(source: Source) -> std::io::Result<GraphicsCaptureItem> {
    // SAFETY: a handle that is no longer valid gives an error.
    unsafe {
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        match source {
            Source::Monitor(m) => interop.CreateForMonitor(HMONITOR(m as *mut _)),
            Source::Window(w) => interop.CreateForWindow(w.raw()),
        }
    }
    .map_err(io_error)
}

/// Whether the window keeps itself out of captures (a film's player, a password safe):
/// it would come out black or not at all.
pub fn is_protected(window: Hwnd) -> bool {
    let mut affinity = 0u32;
    // SAFETY: a plain query into our variable.
    unsafe { GetWindowDisplayAffinity(window.raw(), &mut affinity) }.is_ok() && affinity != WDA_NONE.0
}

#[cfg(test)]
mod tests {
    //! Edge cases: every monitor gives its full size (each its own scale), a window that
    //! is gone is an error, not a wait.
    use super::*;

    /// Reads the screen (nothing on it changes).
    #[test]
    fn every_monitor_gives_a_picture_of_its_size() {
        let device = Device::new().unwrap();
        for m in crate::shell::monitors() {
            let p = device.still(Source::Monitor(m.handle), false, true).unwrap();
            let (w, h) = crate::dpi::physical(|| (m.rect.right - m.rect.left, m.rect.bottom - m.rect.top));
            assert_eq!(
                (i64::from(p.w), i64::from(p.h)),
                (i64::from(w), i64::from(h)),
                "{}",
                m.device
            );
            assert!(p.px.chunks_exact(BPP).all(|c| c[3] == u8::MAX));
        }
    }

    #[test]
    fn all_monitors_freeze_at_once() {
        let taken = Freeze::start(true).pictures();
        let all = crate::shell::monitors();
        assert_eq!(taken.iter().map(|(m, _)| m.clone()).collect::<Vec<_>>(), all);
        for (m, p) in taken {
            assert_eq!(i64::from(p.w), i64::from(m.rect.right - m.rect.left), "{}", m.device);
        }
    }

    #[test]
    fn a_watched_monitor_gives_its_picture_once() {
        let m = crate::shell::monitors().remove(0);
        let watch = Watch::start(&m, true).unwrap();
        let started = Instant::now();
        let p = loop {
            match watch.newest() {
                Some(p) => break p,
                None => assert!(started.elapsed() < WAIT, "a first picture comes"),
            }
            std::thread::sleep(POLL);
        };
        assert_eq!(i64::from(p.w), i64::from(m.rect.right - m.rect.left));
        assert!(p.px.chunks_exact(BPP).all(|c| c[3] == u8::MAX));
    }

    #[test]
    fn a_monitor_can_be_copied_the_plain_way() {
        for m in crate::shell::monitors() {
            let p = copied(&m).unwrap();
            assert_eq!(i64::from(p.w), i64::from(m.rect.right - m.rect.left), "{}", m.device);
            assert!(p.px.chunks_exact(BPP).all(|c| c[3] == u8::MAX));
        }
    }

    #[test]
    fn a_window_that_is_gone_is_an_error() {
        let device = Device::new().unwrap();
        let started = Instant::now();
        assert!(device.still(Source::Window(Hwnd(0)), false, false).is_err());
        assert!(started.elapsed() < WAIT);
        assert!(!is_protected(Hwnd(0)));
    }
}
