//! Files in a drag (DECISIONS D112): the ones a drag over Kabuk brings, and Kabuk's own
//! drag of files out of the drawer. A drag names files on disk (`CF_HDROP`: Explorer, most
//! programs) or carries their contents (`FileContents`: a browser's picture, a mail's
//! attachment, a zip opened in Explorer). The clipboard holds files in the same way, and
//! pictures.

use std::io::Write;
use std::path::{Path, PathBuf};

use kabuk_core::drawer;
use windows::core::{implement, w, BOOL, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HGLOBAL, S_OK};
use windows::Win32::System::Com::{
    CoTaskMemFree, IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL, TYMED_ISTREAM,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, OleGetClipboard, OleInitialize, ReleaseStgMedium, CF_DIB, CF_HDROP,
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, DragQueryFileW, SHCreateShellItemArrayFromIDLists, SHParseDisplayName, CFSTR_FILECONTENTS,
    CFSTR_FILEDESCRIPTORW, CFSTR_LOGICALPERFORMEDDROPEFFECT, CFSTR_PERFORMEDDROPEFFECT, FD_ATTRIBUTES, FD_FILESIZE,
    FILEDESCRIPTORW, HDROP,
};

use crate::sync::io_error;

/// The most a drag's carried contents may hold: they are read while the bar waits, so a
/// large zip is left to Explorer (the watchdog would take the bar for hung).
const MAX_CARRIED: u64 = 64 * 1024 * 1024;
const READ_STEP: usize = 64 * 1024;
const DIRECTORY: u32 = windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY.0;

fn format(id: u16, index: i32, tymed: i32) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: index,
        tymed: tymed as u32,
    }
}

fn registered(name: PCWSTR) -> u16 {
    // SAFETY: a static, NUL-terminated name.
    u16::try_from(unsafe { RegisterClipboardFormatW(name) }).unwrap_or_default()
}

/// What a data object gave, released when dropped.
struct Medium(STGMEDIUM);

impl Medium {
    fn get(data: &IDataObject, format: &FORMATETC) -> Option<Medium> {
        // SAFETY: a valid format; the medium is ours to release.
        unsafe { data.GetData(format) }.ok().map(Medium)
    }

    fn is(&self, tymed: i32) -> bool {
        self.0.tymed == tymed as u32
    }

    /// The block's bytes, when it is one.
    fn bytes(&self) -> Option<Vec<u8>> {
        if !self.is(TYMED_HGLOBAL.0) {
            return None;
        }
        // SAFETY: (whole block) the tymed says the union holds a global block; it is only
        // read while locked and never past its size.
        unsafe {
            let block: HGLOBAL = self.0.u.hGlobal;
            let size = GlobalSize(block);
            let p = GlobalLock(block) as *const u8;
            if p.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(p, size).to_vec();
            let _ = GlobalUnlock(block);
            Some(bytes)
        }
    }
}

impl Drop for Medium {
    fn drop(&mut self) {
        // SAFETY: the medium `GetData` gave us, released once.
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

/// A file a drag carries: its name (with folders, for a folder's contents), whether it is
/// a folder, its place among the contents and its size when told.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Carried {
    name: PathBuf,
    folder: bool,
    index: i32,
    size: Option<u64>,
}

/// The files a `FileGroupDescriptorW` block lists; a name leaving the folder it is put in
/// is left out.
fn carried_in(block: &[u8]) -> Vec<Carried> {
    let one = std::mem::size_of::<FILEDESCRIPTORW>();
    let Some((head, rest)) = block.split_first_chunk::<4>() else {
        return Vec::new();
    };
    let count = usize::try_from(u32::from_ne_bytes(*head)).unwrap_or_default();
    rest.chunks_exact(one)
        .take(count)
        .enumerate()
        .filter_map(|(i, raw)| {
            // SAFETY: `raw` is exactly one descriptor long, and every bit pattern is one.
            let d = unsafe { std::ptr::read_unaligned(raw.as_ptr().cast::<FILEDESCRIPTORW>()) };
            let (flags, attributes) = (d.dwFlags, d.dwFileAttributes);
            let (high, low) = (d.nFileSizeHigh, d.nFileSizeLow);
            let name = d.cFileName;
            let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            let has = |flag: i32| flags & flag as u32 != 0;
            Some(Carried {
                name: kabuk_core::plugins::safe_relative(&String::from_utf16_lossy(&name[..len]))?,
                folder: has(FD_ATTRIBUTES.0) && attributes & DIRECTORY != 0,
                index: i32::try_from(i).ok()?,
                size: has(FD_FILESIZE.0).then_some((u64::from(high) << 32) | u64::from(low)),
            })
        })
        .collect()
}

fn carried(data: &IDataObject) -> Vec<Carried> {
    Medium::get(data, &format(registered(CFSTR_FILEDESCRIPTORW), -1, TYMED_HGLOBAL.0))
        .and_then(|m| m.bytes())
        .map(|b| carried_in(&b))
        .unwrap_or_default()
}

/// Whether the drag brings files [`take`] can take.
pub fn brings_files(data: &IDataObject) -> bool {
    // SAFETY: a valid format, only asked about.
    if unsafe { data.QueryGetData(&format(CF_HDROP.0, -1, TYMED_HGLOBAL.0)) }.is_ok() {
        return true;
    }
    let files = carried(data);
    let size = files.iter().filter_map(|f| f.size).fold(0, u64::saturating_add);
    !files.is_empty() && size <= MAX_CARRIED
}

/// The files on disk the drag names.
fn named(data: &IDataObject) -> Vec<PathBuf> {
    let Some(m) = Medium::get(data, &format(CF_HDROP.0, -1, TYMED_HGLOBAL.0)).filter(|m| m.is(TYMED_HGLOBAL.0)) else {
        return Vec::new();
    };
    // SAFETY: (whole block) CF_HDROP's block is an HDROP; each name is read into a buffer
    // of the length Windows gave for it and its NUL.
    unsafe {
        let drop = HDROP(m.0.u.hGlobal.0);
        (0..DragQueryFileW(drop, u32::MAX, None))
            .filter_map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let len = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                (len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&name[..len])))
            })
            .collect()
    }
}

fn too_large() -> std::io::Error {
    std::io::Error::other("the drag's contents are too large")
}

/// Writes the contents of `file` to `to`, at most `room` bytes; how many there were.
fn write_carried(data: &IDataObject, file: &Carried, to: &Path, room: u64) -> std::io::Result<u64> {
    let tymed = TYMED_ISTREAM.0 | TYMED_HGLOBAL.0;
    let m = Medium::get(data, &format(registered(CFSTR_FILECONTENTS), file.index, tymed))
        .ok_or_else(|| std::io::Error::other("the drag gave no contents"))?;
    let mut out = std::fs::File::create(to)?;
    if let Some(mut bytes) = m.bytes() {
        // A block is often larger than what is in it.
        if let Some(size) = file.size.and_then(|s| usize::try_from(s).ok()) {
            bytes.truncate(size);
        }
        if bytes.len() as u64 > room {
            return Err(too_large());
        }
        out.write_all(&bytes)?;
        return Ok(bytes.len() as u64);
    }
    if !m.is(TYMED_ISTREAM.0) {
        return Err(std::io::Error::other("contents of an unknown kind"));
    }
    // SAFETY: the tymed says the union holds a stream, which `m` keeps until it is dropped.
    let stream = unsafe { (*m.0.u.pstm).clone() }.ok_or_else(|| std::io::Error::other("no stream"))?;
    let mut step = vec![0u8; READ_STEP];
    let mut total = 0u64;
    loop {
        let mut read = 0u32;
        // SAFETY: the buffer is as long as said.
        unsafe { stream.Read(step.as_mut_ptr().cast(), READ_STEP as u32, Some(&mut read)) }
            .ok()
            .map_err(io_error)?;
        if read == 0 {
            return Ok(total);
        }
        total += u64::from(read);
        if total > room {
            return Err(too_large());
        }
        out.write_all(&step[..read as usize])?;
    }
}

/// Puts the contents the drag carries into `own`; the files and folders put there.
fn take_carried(data: &IDataObject, own: &Path) -> std::io::Result<Vec<PathBuf>> {
    // Read apart first: a file that fails half way leaves nothing behind.
    let part = drawer::free_name(own, ".part", Path::exists);
    std::fs::create_dir_all(&part)?;
    let read = read_into(data, &part, own);
    let _ = std::fs::remove_dir_all(&part);
    read
}

fn read_into(data: &IDataObject, part: &Path, own: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut room = MAX_CARRIED;
    for f in carried(data) {
        let to = part.join(&f.name);
        if f.folder {
            std::fs::create_dir_all(&to)?;
            continue;
        }
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)?;
        }
        room -= write_carried(data, &f, &to, room)?;
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(part)? {
        let entry = entry?;
        let to = drawer::free_name(own, &entry.file_name().to_string_lossy(), Path::exists);
        std::fs::rename(entry.path(), &to)?;
        out.push(to);
    }
    Ok(out)
}

/// `file` (or a folder with what is in it) under `to` as well: a second name for the same
/// file where it can be (at once, whatever its size), else a copy.
fn keep(file: &Path, to: &Path) -> std::io::Result<()> {
    if file.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(file)? {
            let entry = entry?;
            keep(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    std::fs::hard_link(file, to).or_else(|_| std::fs::copy(file, to).map(|_| ()))
}

/// Where each file of the drag is: its own place, or under `own` for what has none that
/// lasts (contents the drag carries, a copy in the `temp` folder made for the drag).
pub fn take(data: &IDataObject, own: &Path, temp: &Path) -> std::io::Result<Vec<PathBuf>> {
    let named = named(data);
    if named.is_empty() {
        return take_carried(data, own).map(outside);
    }
    let mut out = Vec::with_capacity(named.len());
    for file in named {
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned());
        match name.filter(|_| drawer::is_passing(&file, temp)) {
            Some(name) => {
                std::fs::create_dir_all(own)?;
                let to = drawer::free_name(own, &name, Path::exists);
                keep(&file, &to)?;
                out.extend(outside(vec![to]));
            }
            None => out.push(file),
        }
    }
    Ok(out)
}

/// The names other programs know Kabuk's own files by: the Microsoft Store's copy writes
/// its `AppData` elsewhere, and only Windows' own name for the file leads there.
fn outside(files: Vec<PathBuf>) -> Vec<PathBuf> {
    files
        .into_iter()
        .map(|f| {
            let real = std::fs::canonicalize(&f).map(|r| r.to_string_lossy().into_owned());
            match real.as_deref().ok().and_then(|r| r.strip_prefix(r"\\?\")) {
                Some(plain) if !plain.starts_with("UNC") => PathBuf::from(plain),
                _ => f,
            }
        })
        .collect()
}

/// Shell names of files, freed when dropped.
struct Names(Vec<*mut ITEMIDLIST>);

impl Drop for Names {
    fn drop(&mut self) {
        for p in &self.0 {
            // SAFETY: each came from SHParseDisplayName and is freed once.
            unsafe { CoTaskMemFree(Some(p.cast_const().cast())) };
        }
    }
}

/// The shell's own data object for `files`, as Explorer's drag of them has; a file that is
/// not there is left out.
pub fn data_of(files: &[PathBuf]) -> std::io::Result<IDataObject> {
    let mut names = Names(Vec::with_capacity(files.len()));
    for f in files {
        let mut name = std::ptr::null_mut();
        // SAFETY: a valid path and out pointer; the name is freed with `names`.
        let parsed = unsafe { SHParseDisplayName(&HSTRING::from(f.as_path()), None, &mut name, 0, None) };
        match parsed {
            Ok(()) => names.0.push(name),
            Err(e) => tracing::warn!(error = %e, "a file of the drawer cannot be dragged"),
        }
    }
    if names.0.is_empty() {
        return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
    }
    let list: Vec<*const ITEMIDLIST> = names.0.iter().map(|p| p.cast_const()).collect();
    // SAFETY: absolute names that live until the end of this function; the array copies them.
    unsafe {
        SHCreateShellItemArrayFromIDLists(&list)
            .and_then(|all| all.BindToHandler(None, &BHID_DataObject))
            .map_err(io_error)
    }
}

/// The effect a target noted on the data object under `name` (Explorer, having moved the
/// files itself, says so there and answers the drag with "none").
fn noted_effect(data: &IDataObject, name: PCWSTR) -> u32 {
    Medium::get(data, &format(registered(name), -1, TYMED_HGLOBAL.0))
        .and_then(|m| m.bytes())
        .and_then(|b| b.first_chunk::<4>().copied())
        .map_or(DROPEFFECT_NONE.0, u32::from_ne_bytes)
}

/// A drag with the left button, given up by Esc, that tells where the mouse is.
#[implement(IDropSource)]
struct Source {
    moved: Box<dyn Fn(i32, i32)>,
}

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if let Some((x, y)) = crate::input::cursor_pos() {
            (self.moved)(x, y);
        }
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.0 & MK_LBUTTON.0 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Drags `files` from under the mouse, whose left button is down, until they are dropped
/// or the drag is given up; whether something took them. `moved` is told the mouse's place
/// as it goes: the drag itself shows only a cursor, as Windows draws a drag's picture over
/// the programs that ask for it and nowhere else. Runs its own message loop meanwhile:
/// nothing of Kabuk's state may be held. OLE must be initialised on the thread.
pub fn drag_out(files: &[PathBuf], moved: impl Fn(i32, i32) + 'static) -> std::io::Result<bool> {
    let data = data_of(files)?;
    let source: IDropSource = Source { moved: Box::new(moved) }.into();
    let allowed = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);
    let mut effect = DROPEFFECT_NONE;
    // SAFETY: a data object and a drop source that outlive the call, a valid out pointer.
    unsafe { DoDragDrop(&data, &source, allowed, &mut effect) }
        .ok()
        .map_err(io_error)?;
    Ok(effect != DROPEFFECT_NONE
        || [CFSTR_PERFORMEDDROPEFFECT, CFSTR_LOGICALPERFORMEDDROPEFFECT]
            .into_iter()
            .any(|name| noted_effect(&data, name) != DROPEFFECT_NONE.0))
}

/// What was pasted: files, each where [`take`] says, or a picture with no file yet.
pub enum Pasted {
    Files(Vec<PathBuf>),
    Picture(Picture),
}

/// A picture of the clipboard: a PNG as its program gave it, or a bitmap (BMP).
pub struct Picture {
    bytes: Vec<u8>,
}

const PNG_HEAD: &[u8] = b"\x89PNG\r\n\x1a\n";

impl Picture {
    /// Writes it as a PNG named `name` into `dir`; its file. COM must be initialised.
    pub fn save(&self, dir: &Path, name: &str) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let file = drawer::free_name(dir, name, Path::exists);
        if self.bytes.starts_with(PNG_HEAD) {
            std::fs::write(&file, &self.bytes)?;
        } else if let Err(e) = crate::picture::save_as_png(&self.bytes, &file) {
            let _ = std::fs::remove_file(&file);
            return Err(e);
        }
        Ok(outside(vec![file]).remove(0))
    }
}

/// A BMP file's bytes for a clipboard's device-independent bitmap, which is one without
/// its file header; `None` when it is cut short.
fn bmp_of(dib: &[u8]) -> Option<Vec<u8>> {
    const FILE_HEAD: usize = 14;
    const OLD_HEAD: u32 = 40;
    const BITFIELDS: u32 = 3;
    let four = |at: usize| Some(u32::from_le_bytes(*dib.get(at..)?.first_chunk::<4>()?));
    let (head, bits) = (four(0)?, four(12)? >> 16);
    if head < OLD_HEAD {
        return None;
    }
    // The old header is followed by the masks its pixels are read with; later ones hold them.
    let masks = if head == OLD_HEAD && four(16)? == BITFIELDS {
        12
    } else {
        0
    };
    let colours = match four(32)? {
        0 if bits <= 8 => 1 << bits,
        n => n,
    };
    let pixels = colours.checked_mul(4)?.checked_add(head)?.checked_add(masks)?;
    if usize::try_from(pixels).ok()? >= dib.len() {
        return None;
    }
    let mut out = Vec::with_capacity(FILE_HEAD + dib.len());
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&u32::try_from(FILE_HEAD + dib.len()).ok()?.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(pixels + FILE_HEAD as u32).to_le_bytes());
    out.extend_from_slice(dib);
    Some(out)
}

fn picture_in(data: &IDataObject) -> Option<Picture> {
    let block = |id: u16| Medium::get(data, &format(id, -1, TYMED_HGLOBAL.0)).and_then(|m| m.bytes());
    block(registered(w!("PNG")))
        .filter(|b| b.starts_with(PNG_HEAD))
        .or_else(|| bmp_of(&block(CF_DIB.0)?))
        .map(|bytes| Picture { bytes })
}

fn pasted_from(data: &IDataObject, own: &Path, temp: &Path) -> std::io::Result<Option<Pasted>> {
    if brings_files(data) {
        return take(data, own, temp).map(|f| Some(Pasted::Files(f)));
    }
    Ok(picture_in(data).map(Pasted::Picture))
}

/// The files or the picture on the clipboard, `own` and `temp` as for [`take`]; `None`
/// when it holds neither.
pub fn pasted(own: &Path, temp: &Path) -> std::io::Result<Option<Pasted>> {
    // SAFETY: OLE on this thread (again it only counts up); the object is released when
    // dropped.
    let data = unsafe { OleInitialize(None).and_then(|()| OleGetClipboard()) }.map_err(io_error)?;
    pasted_from(&data, own, temp)
}

#[cfg(test)]
#[path = "dragfiles_tests.rs"]
mod tests;
