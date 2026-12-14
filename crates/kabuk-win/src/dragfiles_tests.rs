//! Edge cases: files of two folders in one drag, a missing file beside one that is there
//! and alone, a file from the temp folder that is deleted after the drag, two of the same
//! name, a folder, a drag that only carries contents (as a block longer than the file, as
//! a stream), contents too large, names leaving the folder, a broken descriptor.

use super::*;
use windows::core::{implement, Ref, BOOL, HRESULT};
use windows::Win32::Foundation::{DV_E_FORMATETC, E_NOTIMPL, S_OK};
use windows::Win32::System::Com::{IAdviseSink, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM_0};
use windows::Win32::System::Memory::{GlobalAlloc, GMEM_MOVEABLE};
use windows::Win32::UI::Shell::SHCreateMemStream;

fn ole() {
    // SAFETY: OLE on the test's own thread.
    let _ = unsafe { windows::Win32::System::Ole::OleInitialize(None) };
}

/// A folder's name Windows may write shortened (`RUNNER~1`) as it is in full.
fn full(p: &Path) -> PathBuf {
    outside(vec![p.to_path_buf()]).remove(0)
}

/// A temp folder no test's files are in.
const NO_TEMP: &str = r"Z:\no temp";

#[test]
fn files_go_out_and_come_back_as_they_were() {
    ole();
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let files = [full(a.path()).join("bir.txt"), full(b.path()).join("iki ş.txt")];
    for f in &files {
        std::fs::write(f, "x").unwrap();
    }
    let data = data_of(&files).unwrap();
    assert!(brings_files(&data));
    let own = tempfile::tempdir().unwrap();
    assert_eq!(take(&data, own.path(), Path::new(NO_TEMP)).unwrap(), files);
    assert_eq!(std::fs::read_dir(own.path()).unwrap().count(), 0, "not copied");
}

#[test]
fn a_missing_file_is_left_out() {
    ole();
    let dir = tempfile::tempdir().unwrap();
    let there = full(dir.path()).join("a.txt");
    std::fs::write(&there, "x").unwrap();
    let missing = dir.path().join("missing.txt");
    let data = data_of(&[missing.clone(), there.clone()]).unwrap();
    assert_eq!(named(&data), [there]);
    assert!(data_of(&[missing]).is_err());
}

#[test]
fn a_file_made_for_the_drag_outlives_it() {
    ole();
    let (temp, own) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let root = full(temp.path());
    let file = root.join("a.txt");
    let folder = root.join("klasör");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(&file, "içerik").unwrap();
    std::fs::write(folder.join("b.txt"), "b").unwrap();
    std::fs::write(own.path().join("a.txt"), "another").unwrap();
    let data = data_of(&[file.clone(), folder.clone()]).unwrap();
    let taken = take(&data, own.path(), &root).unwrap();
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(taken[0].file_name().unwrap(), "a (2).txt");
    assert_eq!(std::fs::read_to_string(&taken[0]).unwrap(), "içerik");
    assert_eq!(std::fs::read_to_string(taken[1].join("b.txt")).unwrap(), "b");
    assert_eq!(std::fs::read_to_string(own.path().join("a.txt")).unwrap(), "another");
}

/// A `FileGroupDescriptorW` block of these names (folder, size).
fn block(files: &[(&str, bool, Option<u64>)]) -> Vec<u8> {
    let mut out = u32::try_from(files.len()).unwrap().to_ne_bytes().to_vec();
    for (name, folder, size) in files {
        let mut d = FILEDESCRIPTORW::default();
        if *folder {
            d.dwFlags |= FD_ATTRIBUTES.0.cast_unsigned();
            d.dwFileAttributes = DIRECTORY;
        }
        if let Some(s) = size {
            d.dwFlags |= FD_FILESIZE.0.cast_unsigned();
            d.nFileSizeLow = *s as u32;
            d.nFileSizeHigh = (*s >> 32) as u32;
        }
        let mut wide = [0u16; 260];
        for (to, c) in wide.iter_mut().zip(name.encode_utf16()) {
            *to = c;
        }
        d.cFileName = wide;
        // SAFETY: the descriptor's own bytes.
        out.extend_from_slice(unsafe {
            std::slice::from_raw_parts((&raw const d).cast::<u8>(), std::mem::size_of::<FILEDESCRIPTORW>())
        });
    }
    out
}

#[test]
fn the_list_of_carried_files_is_read() {
    let b = block(&[
        ("resim.png", false, Some(5 << 32)),
        ("d", true, None),
        (r"d\iç.txt", false, None),
        (r"..\out.txt", false, None),
        (r"C:\out.txt", false, None),
    ]);
    let read = carried_in(&b);
    assert_eq!(read.len(), 3, "names leaving the folder are left out: {read:?}");
    assert_eq!((read[0].size, read[0].index), (Some(5 << 32), 0));
    assert!(read[1].folder && !read[2].folder);
    assert_eq!(read[2].index, 2);
    assert!(carried_in(&[]).is_empty());
    assert!(carried_in(&b[..20]).is_empty(), "cut short");
}

/// A drag that carries contents, as a browser's picture: the first file as a block, the
/// others as streams.
#[implement(IDataObject)]
struct Source {
    list: Vec<u8>,
    contents: Vec<Vec<u8>>,
}

fn global(bytes: &[u8]) -> STGMEDIUM {
    // SAFETY: a fresh block of the right size, filled while locked.
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), GlobalLock(h).cast(), bytes.len());
        let _ = GlobalUnlock(h);
        STGMEDIUM {
            tymed: TYMED_HGLOBAL.0.cast_unsigned(),
            u: STGMEDIUM_0 { hGlobal: h },
            ..Default::default()
        }
    }
}

impl IDataObject_Impl for Source_Impl {
    fn GetData(&self, f: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        // SAFETY: the caller's format.
        let f = unsafe { *f };
        if f.cfFormat == registered(CFSTR_FILEDESCRIPTORW) {
            return Ok(global(&self.list));
        }
        if f.cfFormat != registered(CFSTR_FILECONTENTS) {
            return Err(DV_E_FORMATETC.into());
        }
        let bytes = &self.contents[usize::try_from(f.lindex).unwrap()];
        if f.lindex == 0 {
            return Ok(global(bytes));
        }
        // SAFETY: the stream copies the bytes.
        let stream = unsafe { SHCreateMemStream(Some(bytes)) };
        Ok(STGMEDIUM {
            tymed: TYMED_ISTREAM.0.cast_unsigned(),
            u: STGMEDIUM_0 {
                pstm: std::mem::ManuallyDrop::new(stream),
            },
            ..Default::default()
        })
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn QueryGetData(&self, f: *const FORMATETC) -> HRESULT {
        // SAFETY: the caller's format.
        if unsafe { (*f).cfFormat } == registered(CFSTR_FILEDESCRIPTORW) {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumFormatEtc(&self, _: u32) -> windows::core::Result<IEnumFORMATETC> {
        Err(E_NOTIMPL.into())
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }
    fn DUnadvise(&self, _: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}

fn source(files: &[(&str, bool, Option<u64>)], contents: &[&[u8]]) -> IDataObject {
    Source {
        list: block(files),
        contents: contents.iter().map(|c| c.to_vec()).collect(),
    }
    .into()
}

#[test]
fn carried_contents_are_kept_in_the_drawers_folder() {
    ole();
    let own = tempfile::tempdir().unwrap();
    let long = vec![7u8; READ_STEP + 100];
    let data = source(
        &[("a.png", false, Some(3)), ("b.bin", false, None)],
        &[b"abc\0\0", &long],
    );
    assert!(brings_files(&data));
    let mut taken = take(&data, own.path(), Path::new(NO_TEMP)).unwrap();
    taken.sort();
    assert_eq!(std::fs::read(&taken[0]).unwrap(), b"abc");
    assert_eq!(std::fs::read(&taken[1]).unwrap(), long);
    assert_eq!(
        std::fs::read_dir(own.path()).unwrap().count(),
        2,
        "nothing else is left"
    );
}

#[test]
fn contents_too_large_are_not_taken() {
    ole();
    let data = source(&[("a.iso", false, Some(MAX_CARRIED + 1))], &[b""]);
    assert!(!brings_files(&data));
}
