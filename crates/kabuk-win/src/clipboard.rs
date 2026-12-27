//! Putting text on the clipboard (the launcher's calculator result), and pictures and
//! files (screen capture, PLAN M24); borrowing it for a moment to paste (D115).

use std::path::Path;

use kabuk_snip::picture::Picture;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::Graphics::Gdi::{BITMAPV5HEADER, BI_BITFIELDS, LCS_GM_IMAGES};
use windows::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_DIBV5, CF_HDROP, CF_UNICODETEXT};

use crate::sync::io_error;

/// `LCS_sRGB` ("sRGB" as a number): the picture's colours are sRGB's.
const LCS_SRGB: u32 = 0x7352_4742;

/// Closes the clipboard when dropped.
struct Open;

impl Open {
    /// As [`Open::new`], tried again for a moment: another program (a clipboard history, a
    /// remote desktop) often holds the clipboard for a few milliseconds.
    fn patiently() -> std::io::Result<Open> {
        const TRIES: u32 = 20;
        const PAUSE: std::time::Duration = std::time::Duration::from_millis(10);
        for _ in 1..TRIES {
            if let Ok(open) = Open::new() {
                return Ok(open);
            }
            std::thread::sleep(PAUSE);
        }
        Open::new()
    }

    fn new() -> std::io::Result<Open> {
        // SAFETY: opens the clipboard for this thread without an owner window.
        unsafe { OpenClipboard(None) }.map_err(io_error)?;
        Ok(Open)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: closes the clipboard this thread opened.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Replaces the clipboard's contents with `text`.
pub fn set_text(text: &str) -> std::io::Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();
    let _open = Open::new()?;
    // SAFETY: (whole block) a movable global block of the right size is filled while
    // locked; once SetClipboardData succeeds the clipboard owns it, otherwise it is freed.
    unsafe {
        EmptyClipboard().map_err(io_error)?;
        let block = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(io_error)?;
        let dst = GlobalLock(block) as *mut u16;
        if dst.is_null() {
            let _ = GlobalFree(Some(block));
            return Err(std::io::Error::other("GlobalLock failed"));
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
        let _ = GlobalUnlock(block);
        if let Err(e) = SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(block.0))) {
            let _ = GlobalFree(Some(block));
            return Err(io_error(e));
        }
    }
    Ok(())
}

/// Replaces the clipboard's contents with a picture, and its `file` where there is one
/// (pasted into a folder or a mail, it is the file). `png` is the picture as a PNG file:
/// programs that know it keep the see-through parts.
pub fn set_picture(picture: &Picture, png: &[u8], file: Option<&Path>) -> std::io::Result<()> {
    let png_format = png_format()?;
    let mut blocks = vec![(png_format, png.to_vec()), (u32::from(CF_DIBV5.0), dib(picture))];
    blocks.extend(file.map(|f| (u32::from(CF_HDROP.0), dropped(&[f]))));
    set_blocks(&blocks)
}

/// Replaces the clipboard's contents with files, as Explorer's "Copy" does.
pub fn set_files(files: &[&Path]) -> std::io::Result<()> {
    set_blocks(&[(u32::from(CF_HDROP.0), dropped(files))])
}

/// Puts `text` on the clipboard only to be pasted at once: Windows' clipboard history, the
/// user's other devices and clipboard managers are asked to leave it out.
pub fn lend_text(text: &str) -> std::io::Result<()> {
    set_blocks(&lent(text)?)
}

fn lent(text: &str) -> std::io::Result<Vec<(u32, Vec<u8>)>> {
    use windows::core::w;
    /// "No", as these formats hold it.
    const NO: [u8; 4] = 0u32.to_le_bytes();
    let wide = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    Ok(vec![
        (u32::from(CF_UNICODETEXT.0), wide),
        // This one asks by being there, whatever it holds.
        (format(w!("ExcludeClipboardContentFromMonitorProcessing"))?, NO.to_vec()),
        (format(w!("CanIncludeInClipboardHistory"))?, NO.to_vec()),
        (format(w!("CanUploadToCloudClipboard"))?, NO.to_vec()),
    ])
}

/// Empties the clipboard.
pub fn clear() -> std::io::Result<()> {
    set_blocks(&[])
}

/// A number that changes with everything put on the clipboard, by any program.
pub fn sequence() -> u32 {
    // SAFETY: plain query.
    unsafe { GetClipboardSequenceNumber() }
}

/// The format programs exchange PNG pictures in.
fn png_format() -> std::io::Result<u32> {
    format(windows::core::w!("PNG"))
}

fn format(name: windows::core::PCWSTR) -> std::io::Result<u32> {
    // SAFETY: registers (or finds) a format by its name, a terminated string.
    match unsafe { RegisterClipboardFormatW(name) } {
        0 => Err(std::io::Error::last_os_error()),
        format => Ok(format),
    }
}

/// A picture as `CF_DIBV5` holds it: its header, then the rows, bottom first.
fn dib(p: &Picture) -> Vec<u8> {
    let size = std::mem::size_of::<BITMAPV5HEADER>();
    let header = BITMAPV5HEADER {
        bV5Size: size as u32,
        bV5Width: p.w as i32,
        bV5Height: p.h as i32,
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5SizeImage: p.px.len() as u32,
        bV5RedMask: 0x00ff_0000,
        bV5GreenMask: 0x0000_ff00,
        bV5BlueMask: 0x0000_00ff,
        bV5AlphaMask: 0xff00_0000,
        bV5CSType: LCS_SRGB,
        bV5Intent: LCS_GM_IMAGES as u32,
        ..Default::default()
    };
    // SAFETY: the header is plain data without padding, read as its bytes.
    let head = unsafe { std::slice::from_raw_parts((&raw const header).cast::<u8>(), size) };
    let mut out = Vec::with_capacity(size + p.px.len());
    out.extend_from_slice(head);
    (0..p.h).rev().for_each(|y| out.extend_from_slice(p.row(y)));
    out
}

/// Files as `CF_HDROP` holds them: a header, then each name and its NUL, then one more.
fn dropped(files: &[&Path]) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    /// `DROPFILES`: where the names begin, a point, a flag, and whether they are wide.
    const HEADER: u32 = 20;
    let mut out: Vec<u8> = [HEADER, 0, 0, 0, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
    for f in files {
        out.extend(f.as_os_str().encode_wide().chain([0]).flat_map(u16::to_le_bytes));
    }
    out.extend([0, 0]);
    out
}

/// Replaces the clipboard's contents with these formats, best first.
fn set_blocks(blocks: &[(u32, Vec<u8>)]) -> std::io::Result<()> {
    let _open = Open::patiently()?;
    // SAFETY: (whole block) as in `set_text`, for each block.
    unsafe {
        EmptyClipboard().map_err(io_error)?;
        for (format, bytes) in blocks {
            let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(io_error)?;
            let dst = GlobalLock(block) as *mut u8;
            if dst.is_null() {
                let _ = GlobalFree(Some(block));
                return Err(std::io::Error::other("GlobalLock failed"));
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
            let _ = GlobalUnlock(block);
            if let Err(e) = SetClipboardData(*format, Some(HANDLE(block.0))) {
                let _ = GlobalFree(Some(block));
                return Err(io_error(e));
            }
        }
    }
    Ok(())
}

/// The clipboard's text, if it holds any.
pub fn text() -> Option<String> {
    read_text(&Open::new().ok()?)
}

/// As [`text`], for a caller that puts it back later: `Ok(None)` only when the clipboard is
/// empty. One that another program keeps busy, or that holds something but no text, is an
/// error, for it could not be put back.
pub fn text_to_keep() -> std::io::Result<Option<String>> {
    let open = Open::patiently()?;
    // SAFETY: plain query.
    let holds = unsafe { CountClipboardFormats() } > 0;
    match read_text(&open) {
        None if holds => Err(std::io::Error::other("the clipboard's contents cannot be kept")),
        text => Ok(text),
    }
}

fn read_text(_: &Open) -> Option<String> {
    // SAFETY: (whole block) the handle belongs to the clipboard and is only read while
    // locked, and never past the block's size: another program may put text there
    // without the NUL Windows does not insist on (security review KBK-CRT-03).
    unsafe {
        let h = GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok()?;
        let block = HGLOBAL(h.0);
        let units = GlobalSize(block) / std::mem::size_of::<u16>();
        let p = GlobalLock(block) as *const u16;
        if p.is_null() {
            return None;
        }
        let all = std::slice::from_raw_parts(p, units);
        let len = all.iter().position(|&c| c == 0).unwrap_or(units);
        let s = String::from_utf16_lossy(&all[..len]);
        let _ = GlobalUnlock(block);
        Some(s)
    }
}

/// Puts `units` on the clipboard as text exactly as given, with no NUL added; only for
/// the test of a block another program filled without one.
#[cfg(test)]
fn set_raw(units: &[u16]) -> std::io::Result<()> {
    let bytes = std::mem::size_of_val(units);
    let _open = Open::new()?;
    // SAFETY: as in `set_text`, without the terminating NUL.
    unsafe {
        EmptyClipboard().map_err(io_error)?;
        let block = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(io_error)?;
        let dst = GlobalLock(block) as *mut u16;
        if dst.is_null() {
            let _ = GlobalFree(Some(block));
            return Err(std::io::Error::other("GlobalLock failed"));
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
        let _ = GlobalUnlock(block);
        if let Err(e) = SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(block.0))) {
            let _ = GlobalFree(Some(block));
            return Err(io_error(e));
        }
    }
    Ok(())
}

/// Whether the clipboard holds something other than text (a picture, files), which could
/// not be put back.
pub fn holds_more_than_text() -> bool {
    use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
    // SAFETY: plain queries.
    unsafe {
        let n = CountClipboardFormats();
        // Text comes with its synthesised variants (ANSI, OEM, locale).
        n > 0 && (IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT.0)).is_err() || n > TEXT_FORMATS)
    }
}

/// Formats Windows lists for plain text on the clipboard (Unicode, ANSI, OEM, locale).
const TEXT_FORMATS: i32 = 4;

#[cfg(test)]
mod tests {
    //! Edge cases: Turkish letters and an empty string go through unchanged; the tests
    //! take turns at the clipboard. The user's
    //! clipboard text is put back afterwards; when it holds a picture or files, which
    //! could not be put back, the test leaves it alone and says so.
    use super::*;

    /// The clipboard is one for the whole desktop: its tests take turns, or one would put
    /// its text there while the other reads.
    static CLIPBOARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn turn() -> std::sync::MutexGuard<'static, ()> {
        CLIPBOARD.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[test]
    fn text_goes_in_and_comes_back() {
        let _turn = turn();
        if holds_more_than_text() {
            eprintln!("clipboard holds more than text; left alone");
            return;
        }
        let before = text();
        set_text("12*8 = 96 · ışık İ").unwrap();
        assert_eq!(text().as_deref(), Some("12*8 = 96 · ışık İ"));
        set_text("").unwrap();
        assert_eq!(text().as_deref(), Some(""));
        if let Some(b) = before {
            set_text(&b).unwrap();
        }
    }

    #[test]
    fn a_picture_is_laid_out_as_windows_reads_it() {
        let p = Picture::new(1, 2, vec![1, 2, 3, 255, 4, 5, 6, 0]).unwrap();
        let d = dib(&p);
        assert_eq!(d.len(), 124 + 8);
        assert_eq!(d[..4], 124u32.to_le_bytes());
        assert_eq!(d[124..], [4, 5, 6, 0, 1, 2, 3, 255], "the bottom row first");
        let f = dropped(&[Path::new("a"), Path::new("ş")]);
        assert_eq!(f[..4], 20u32.to_le_bytes());
        assert_eq!(f[20..], [b'a', 0, 0, 0, 0x5f, 1, 0, 0, 0, 0]);
    }

    /// D115: what is pasted for the user is no copy of theirs. Laid out only: the real
    /// clipboard is not touched.
    #[test]
    fn lent_text_asks_to_be_left_out_of_the_history() {
        let blocks = lent("ı").unwrap();
        assert_eq!(blocks[0], (u32::from(CF_UNICODETEXT.0), vec![0x31, 1, 0, 0]));
        assert_eq!(blocks.len(), 4);
        // Registered formats start there.
        assert!(blocks[1..].iter().all(|(f, b)| *f >= 0xC000 && b == &[0; 4]));
    }

    #[test]
    fn a_picture_goes_in_with_its_file() {
        use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
        use windows::Win32::System::Ole::{CF_BITMAP, CF_DIB};
        let _turn = turn();
        if holds_more_than_text() {
            eprintln!("clipboard holds more than text; left alone");
            return;
        }
        let before = text();
        let p = Picture::new(1, 1, vec![1, 2, 3, 255]).unwrap();
        set_picture(&p, b"png", Some(Path::new("C:/a.png"))).unwrap();
        for format in [
            png_format().unwrap(),
            CF_DIBV5.0.into(),
            CF_DIB.0.into(),
            CF_BITMAP.0.into(),
            CF_HDROP.0.into(),
        ] {
            // SAFETY: a plain query.
            assert!(unsafe { IsClipboardFormatAvailable(format) }.is_ok(), "{format}");
        }
        set_text(before.as_deref().unwrap_or_default()).unwrap();
    }

    /// Security review KBK-CRT-03: text without a terminating NUL is read up to the end
    /// of its block, not past it.
    #[test]
    fn text_without_a_nul_stops_at_its_block() {
        let _turn = turn();
        if holds_more_than_text() {
            eprintln!("clipboard holds more than text; left alone");
            return;
        }
        let before = text();
        const UNITS: usize = 2048;
        set_raw(&[u16::from(b'A'); UNITS]).unwrap();
        let read = text().unwrap();
        // GlobalAlloc may round the block up; whatever lies past the text is not 'A'. Some
        // Windows (Windows Server on CI) end the text themselves in its last unit.
        assert!(read.starts_with(&"A".repeat(UNITS - 1)), "{}", read.len());
        assert!(read.chars().count() < UNITS + 16, "{}", read.chars().count());
        if let Some(b) = before {
            set_text(&b).unwrap();
        }
    }
}
