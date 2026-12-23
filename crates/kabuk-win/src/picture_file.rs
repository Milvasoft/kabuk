//! Pictures read from and written to files (PLAN M24) through Windows Imaging: any kind
//! Windows has a codec for is read, PNG, JPEG and GIF are written, moving GIFs too. COM
//! must be initialised.

use std::path::Path;

use kabuk_snip::picture::{Picture, BPP};
use kabuk_snip::select::Area;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{InitPropVariantFromBuffer, PROPVARIANT};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

use crate::sync::io_error;

/// The longest side of a picture opened, in pixels; Direct2D draws no larger one.
const LONGEST_SIDE: u32 = 16_384;
/// Colours of a GIF's picture, one of them kept for see-through.
const GIF_COLORS: u32 = 256;
/// How see-through a pixel may be and still be drawn, in percent (GIF has only yes or no).
const GIF_ALPHA: f64 = 50.0;
/// A GIF's "start over for ever" block: its length, its kind, no number of times.
const GIF_FOR_EVER: [u8; 5] = [3, 1, 0, 0, 0];
const GIF_LOOP: &[u8; 11] = b"NETSCAPE2.0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
}

impl Format {
    /// By a file name's extension; `None` for one that is not written.
    pub fn of(file: &Path) -> Option<Format> {
        match file.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => Some(Format::Png),
            "jpg" | "jpeg" => Some(Format::Jpeg),
            "gif" => Some(Format::Gif),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Gif => "gif",
        }
    }
}

fn factory() -> windows::core::Result<IWICImagingFactory> {
    // SAFETY: creates WIC's factory, an in-process COM object.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// The picture in `file`, turned the way the camera was held.
pub fn open(file: &Path) -> std::io::Result<Picture> {
    // SAFETY: (whole block) WIC objects created and used here; the buffer holds exactly
    // the rows copied into it.
    unsafe {
        let wic = factory()?;
        let decoder = wic.CreateDecoderFromFilename(
            &HSTRING::from(file.as_os_str()),
            None,
            windows::Win32::Foundation::GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || w.max(h) > LONGEST_SIDE {
            return Err(std::io::Error::other(format!("a picture of {w} × {h} is not opened")));
        }
        let bgra = wic.CreateFormatConverter()?;
        bgra.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut px = vec![0u8; w as usize * h as usize * BPP];
        bgra.CopyPixels(std::ptr::null(), w * BPP as u32, &mut px)?;
        let picture = Picture::new(w, h, px).ok_or_else(|| std::io::Error::other("no pixels"))?;
        Ok(picture.turned(quarters_held(&frame)))
    }
}

/// How many quarter turns clockwise set a photo upright, from its Exif orientation.
fn quarters_held(frame: &IWICBitmapFrameDecode) -> u32 {
    // The same field, where JPEG and TIFF keep it.
    const PLACES: [PCWSTR; 2] = [w!("/app1/ifd/{ushort=274}"), w!("/ifd/{ushort=274}")];
    let read = |place: PCWSTR| {
        let mut value = PROPVARIANT::default();
        // SAFETY: reads one value into our own variant.
        unsafe {
            frame
                .GetMetadataQueryReader()
                .ok()?
                .GetMetadataByName(place, &mut value)
        }
        .ok()?;
        u16::try_from(&value).ok()
    };
    match PLACES.into_iter().find_map(read) {
        Some(3) => 2,
        Some(6) => 1,
        Some(8) => 3,
        _ => 0,
    }
}

/// The picture as a file's bytes.
pub fn encoded(picture: &Picture, format: Format) -> std::io::Result<Vec<u8>> {
    use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
    use windows::Win32::System::Com::{STATFLAG_NONAME, STATSTG};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    // SAFETY: (whole block) the stream owns its memory, which is read while locked and
    // only as far as the stream was written.
    unsafe {
        let stream = CreateStreamOnHGlobal(Default::default(), true)?;
        write(&factory()?, &stream, picture, format)?;
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME)?;
        let block = GetHGlobalFromStream(&stream)?;
        let from = GlobalLock(block) as *const u8;
        if from.is_null() {
            return Err(std::io::Error::other("the picture's memory is not readable"));
        }
        let bytes = std::slice::from_raw_parts(from, stat.cbSize as usize).to_vec();
        let _ = GlobalUnlock(block);
        Ok(bytes)
    }
}

/// Writes the picture to `file`; a file half written never stands there.
pub fn save(picture: &Picture, file: &Path, format: Format) -> std::io::Result<()> {
    kabuk_core::fsutil::write_atomic(file, &encoded(picture, format)?)
}

unsafe fn write(
    wic: &IWICImagingFactory,
    stream: &windows::Win32::System::Com::IStream,
    picture: &Picture,
    format: Format,
) -> windows::core::Result<()> {
    let kind = match format {
        Format::Png => GUID_ContainerFormatPng,
        Format::Jpeg => GUID_ContainerFormatJpeg,
        Format::Gif => GUID_ContainerFormatGif,
    };
    // SAFETY: (whole block) WIC objects made and used here; the pixels outlive them.
    unsafe {
        let encoder = wic.CreateEncoder(&kind, std::ptr::null())?;
        encoder.Initialize(stream, WICBitmapEncoderNoCache)?;
        let frame = new_frame(&encoder)?;
        match format {
            Format::Gif => write_indexed(wic, &frame, picture)?,
            Format::Png => {
                frame.SetSize(picture.w, picture.h)?;
                let mut pixels = GUID_WICPixelFormat32bppBGRA;
                frame.SetPixelFormat(&mut pixels)?;
                frame.WritePixels(picture.h, picture.w * BPP as u32, &picture.px)?;
            }
            Format::Jpeg => {
                frame.SetSize(picture.w, picture.h)?;
                let mut pixels = GUID_WICPixelFormat24bppBGR;
                frame.SetPixelFormat(&mut pixels)?;
                frame.WritePixels(picture.h, picture.w * 3, &on_white(picture))?;
            }
        }
        frame.Commit()?;
        encoder.Commit()
    }
}

/// Without see-through parts, which JPEG does not have: white behind them.
fn on_white(p: &Picture) -> Vec<u8> {
    let over = |c: u8, a: u8| {
        let a = u32::from(a);
        ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8
    };
    p.px.chunks_exact(BPP)
        .flat_map(|c| [over(c[0], c[3]), over(c[1], c[3]), over(c[2], c[3])])
        .collect()
}

unsafe fn new_frame(encoder: &IWICBitmapEncoder) -> windows::core::Result<IWICBitmapFrameEncode> {
    let mut frame = None;
    // SAFETY: the encoder makes the frame; no options are asked for.
    unsafe {
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        frame.Initialize(None)?;
        Ok(frame)
    }
}

/// The picture in the 256 colours that suit it best.
unsafe fn write_indexed(
    wic: &IWICImagingFactory,
    frame: &IWICBitmapFrameEncode,
    picture: &Picture,
) -> windows::core::Result<()> {
    // SAFETY: (whole block) WIC objects made and used here; the bitmap copies the pixels.
    unsafe {
        let source = wic.CreateBitmapFromMemory(
            picture.w,
            picture.h,
            &GUID_WICPixelFormat32bppBGRA,
            picture.w * BPP as u32,
            &picture.px,
        )?;
        let clear = picture.px.chunks_exact(BPP).any(|c| c[3] < u8::MAX);
        let palette = wic.CreatePalette()?;
        palette.InitializeFromBitmap(&source, GIF_COLORS, clear)?;
        let indexed = wic.CreateFormatConverter()?;
        indexed.Initialize(
            &source,
            &GUID_WICPixelFormat8bppIndexed,
            WICBitmapDitherTypeErrorDiffusion,
            &palette,
            GIF_ALPHA,
            WICBitmapPaletteTypeCustom,
        )?;
        frame.SetSize(picture.w, picture.h)?;
        let mut pixels = GUID_WICPixelFormat8bppIndexed;
        frame.SetPixelFormat(&mut pixels)?;
        frame.SetPalette(&palette)?;
        frame.WriteSource(&indexed, std::ptr::null())
    }
}

/// How far a pixel may be from the one shown before it still counts as the same: a film's
/// still parts differ a little from picture to picture.
const GIF_NEAR: u8 = 6;

/// A moving GIF as it is written, picture by picture; it plays for ever. Only what changed
/// is written, and a picture that changes nothing lengthens the one before it.
pub struct GifWriter {
    wic: IWICImagingFactory,
    encoder: IWICBitmapEncoder,
    /// What is seen once `next` is written.
    shown: Option<Picture>,
    next: Option<GifPart>,
}

struct GifPart {
    picture: Picture,
    left: u16,
    top: u16,
    hundredths: u16,
}

impl GifWriter {
    pub fn create(file: &Path) -> std::io::Result<GifWriter> {
        // SAFETY: (whole block) WIC objects made here; the file is opened for writing.
        unsafe {
            let wic = factory()?;
            let stream = wic.CreateStream()?;
            stream.InitializeFromFilename(
                &HSTRING::from(file.as_os_str()),
                windows::Win32::Foundation::GENERIC_WRITE.0,
            )?;
            let encoder = wic.CreateEncoder(&GUID_ContainerFormatGif, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let about = encoder.GetMetadataQueryWriter()?;
            about.SetMetadataByName(w!("/appext/Application"), &bytes(GIF_LOOP)?)?;
            about.SetMetadataByName(w!("/appext/Data"), &bytes(&GIF_FOR_EVER)?)?;
            Ok(GifWriter {
                wic,
                encoder,
                shown: None,
                next: None,
            })
        }
    }

    /// Adds a picture shown for `hundredths` of a second.
    pub fn add(&mut self, picture: &Picture, hundredths: u16) -> std::io::Result<()> {
        let (area, part) = match self.shown.as_ref().filter(|s| (s.w, s.h) == (picture.w, picture.h)) {
            None => (picture.area(), picture.clone()),
            Some(shown) => match shown.changed(picture, GIF_NEAR) {
                None => {
                    let longer = self
                        .next
                        .as_mut()
                        .and_then(|n| n.hundredths.checked_add(hundredths).map(|sum| (n, sum)));
                    if let Some((next, sum)) = longer {
                        next.hundredths = sum;
                        return Ok(());
                    }
                    // Too long for one: the corner again.
                    let corner = Area::new(0, 0, 1, 1);
                    (corner, picture.cut(corner).unwrap_or_else(|| picture.clone()))
                }
                Some(area) => (area, picture.cut(area).unwrap_or_else(|| picture.clone())),
            },
        };
        self.write_next()?;
        match &mut self.shown {
            Some(shown) if area != shown.area() => shown.put(&part, (area.x, area.y)),
            shown => *shown = Some(picture.clone()),
        }
        self.next = Some(GifPart {
            picture: part,
            left: area.x as u16,
            top: area.y as u16,
            hundredths,
        });
        Ok(())
    }

    fn write_next(&mut self) -> std::io::Result<()> {
        let Some(part) = self.next.take() else {
            return Ok(());
        };
        // SAFETY: (whole block) the encoder's own new frame.
        unsafe {
            let frame = new_frame(&self.encoder)?;
            // Before the pixels, which go to the file as they are given.
            let about = frame.GetMetadataQueryWriter()?;
            about.SetMetadataByName(w!("/grctlext/Delay"), &PROPVARIANT::from(part.hundredths))?;
            about.SetMetadataByName(w!("/imgdesc/Left"), &PROPVARIANT::from(part.left))?;
            about.SetMetadataByName(w!("/imgdesc/Top"), &PROPVARIANT::from(part.top))?;
            write_indexed(&self.wic, &frame, &part.picture)?;
            frame.Commit()?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> std::io::Result<()> {
        self.write_next()?;
        // SAFETY: every frame was committed.
        unsafe { self.encoder.Commit() }.map_err(io_error)
    }
}

fn bytes(b: &[u8]) -> windows::core::Result<PROPVARIANT> {
    // SAFETY: copies `b` into a variant of its own.
    unsafe { InitPropVariantFromBuffer(b.as_ptr().cast(), b.len() as u32) }
}

#[cfg(test)]
mod tests {
    //! Edge cases: see-through parts in each kind, one pixel, an extension that is not
    //! written, a file that is no picture, a moving GIF's times and its loop.
    use super::*;

    fn halves() -> Picture {
        let px = (0..8 * 4)
            .flat_map(|i| if i % 8 < 4 { [0, 0, 255, 255] } else { [0, 0, 0, 0] })
            .collect();
        Picture::new(8, 4, px).unwrap()
    }

    #[test]
    fn a_picture_comes_back_from_each_kind() {
        crate::system::com_init();
        let dir = tempfile::tempdir().unwrap();
        for format in [Format::Png, Format::Jpeg, Format::Gif] {
            let file = dir.path().join("p").with_extension(format.extension());
            save(&halves(), &file, format).unwrap();
            assert_eq!(Format::of(&file), Some(format));
            let back = open(&file).unwrap();
            assert_eq!((back.w, back.h), (8, 4));
            let (red, clear) = (back.at(0, 0), back.at(7, 0));
            assert!(red[2] > 230 && red[0] < 30 && red[3] == 255, "{format:?} {red:?}");
            match format {
                Format::Jpeg => assert!(clear.iter().all(|&c| c > 230), "{clear:?}"),
                _ => assert_eq!(clear[3], 0, "{format:?}"),
            }
        }
        let one = Picture::new(1, 1, vec![1, 2, 3, 255]).unwrap();
        save(&one, &dir.path().join("one.png"), Format::Png).unwrap();
        assert_eq!(open(&dir.path().join("one.png")).unwrap(), one);
    }

    #[test]
    fn what_is_no_picture_is_refused() {
        crate::system::com_init();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.png");
        std::fs::write(&file, b"no picture").unwrap();
        assert!(open(&file).is_err());
        assert_eq!(Format::of(Path::new("a.webp")), None);
        assert_eq!(Format::of(Path::new("a.JPEG")), Some(Format::Jpeg));
    }

    /// The blocks of a GIF's pictures: each one's time, and where it stands and how large.
    fn gif_parts(b: &[u8]) -> Vec<(u16, [u16; 4])> {
        let two = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
        (0..b.len().saturating_sub(18))
            .filter(|&i| b[i..i + 3] == [0x21, 0xf9, 4] && b[i + 7] == 0 && b[i + 8] == 0x2c)
            .map(|i| (two(i + 4), [two(i + 9), two(i + 11), two(i + 13), two(i + 15)]))
            .collect()
    }

    #[test]
    fn a_moving_gif_holds_what_changed_its_times_and_loop() {
        crate::system::com_init();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("m.gif");
        let first = Picture::new(8, 4, [10, 20, 200, 255].repeat(8 * 4)).unwrap();
        let mut second = first.clone();
        for at in [second.w as usize * BPP + 2 * BPP, second.w as usize * 2 * BPP + 3 * BPP] {
            second.px[at] = 250;
        }
        let mut gif = GifWriter::create(&file).unwrap();
        for (p, n) in [(&first, 8), (&first, 9), (&second, 8), (&first, 7)] {
            gif.add(p, n).unwrap();
        }
        gif.finish().unwrap();
        let b = std::fs::read(&file).unwrap();
        assert_eq!(b.windows(GIF_LOOP.len()).filter(|w| *w == GIF_LOOP).count(), 1);
        let part = [2, 1, 2, 2];
        assert_eq!(gif_parts(&b), [(17, [0, 0, 8, 4]), (8, part), (7, part)]);
    }

    #[test]
    fn a_still_part_longer_than_a_time_can_be_is_shown_again() {
        crate::system::com_init();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("m.gif");
        let p = Picture::new(4, 4, [10, 20, 200, 255].repeat(16)).unwrap();
        let mut gif = GifWriter::create(&file).unwrap();
        gif.add(&p, u16::MAX).unwrap();
        gif.add(&p, 5).unwrap();
        gif.finish().unwrap();
        let parts = gif_parts(&std::fs::read(&file).unwrap());
        assert_eq!(parts, [(u16::MAX, [0, 0, 4, 4]), (5, [0, 0, 1, 1])]);
    }
}
