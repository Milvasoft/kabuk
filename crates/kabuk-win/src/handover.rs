//! Handing a capture to Windows and other programs: the share sheet, the printer, and
//! the programs Snipping Tool offers (PLAN M24). Each is asked for only by a click, and
//! offered only where Windows has it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Storage::{IStorageItem, StorageFile};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::Shell::{
    AssocQueryStringW, BHID_DataObject, IAssocHandler, IDataTransferManagerInterop, IObjectWithAppUserModelID,
    IShellItem, SHAssocEnumHandlers, SHCreateItemFromParsingName, ShellExecuteW, ASSOCF_IS_PROTOCOL, ASSOCSTR_APPID,
    ASSOCSTR_COMMAND, ASSOC_FILTER_NONE,
};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, SMTO_ABORTIFHUNG, SW_SHOWNORMAL, WM_COPYDATA};

use crate::sync::io_error;
use crate::window::Hwnd;

/// The kind of `WM_COPYDATA` that carries a file's path to an open window.
const FILE: usize = 0x4B43;
/// How long an open window is waited for to take a file.
const WAIT: Duration = Duration::from_secs(2);

/// Shows Windows' share sheet for `file`, over `window`. The window has to stay until
/// the sheet has asked for the file.
pub fn share(window: Hwnd, file: &Path, title: &str) -> std::io::Result<()> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(file.as_os_str()))
        .and_then(|f| f.join())
        .map_err(io_error)?;
    let file = windows::core::AgileReference::new(&file).map_err(io_error)?;
    let title = HSTRING::from(title);
    let interop: IDataTransferManagerInterop =
        windows::core::factory::<DataTransferManager, IDataTransferManagerInterop>().map_err(io_error)?;
    // SAFETY: our own window; the manager is the one Windows keeps for it.
    let manager: DataTransferManager = unsafe { interop.GetForWindow(window.raw()) }.map_err(io_error)?;
    let give = TypedEventHandler::new(move |_, args: windows::core::Ref<'_, DataRequestedEventArgs>| {
        let data = args.ok()?.Request()?.Data()?;
        data.Properties()?.SetTitle(&title)?;
        let item: IStorageItem = file.resolve()?.cast()?;
        data.SetStorageItemsReadOnly(&windows_collections::IIterable::from(vec![Some(item)]))
    });
    manager.DataRequested(&give).map_err(io_error)?;
    // SAFETY: as above.
    unsafe { interop.ShowShareUIForWindow(window.raw()) }.map_err(io_error)
}

/// Opens Windows' print dialog for a picture.
pub fn print(file: &Path) -> std::io::Result<()> {
    // SAFETY: plain strings; the result is above 32 on success.
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("print"),
            &HSTRING::from(file.as_os_str()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("ShellExecute failed ({})", r.0 as isize)))
    }
}

/// Opens `file` in the packaged app with this id, as "Open with" does. The app's first
/// start can take many seconds, and this waits for it: not for the thread of a window. The
/// thread needs an apartment of its own ([`crate::system::com_init`]); in the shared one
/// the shell refuses.
pub fn open_in_app(id: &str, file: &Path) -> std::io::Result<()> {
    let kind = HSTRING::from(format!(".{}", file.extension().unwrap_or_default().to_string_lossy()));
    let open = || -> windows::core::Result<bool> {
        // SAFETY: (whole block) the shell's own objects; the strings outlive the calls.
        unsafe {
            let apps = SHAssocEnumHandlers(&kind, ASSOC_FILTER_NONE)?;
            loop {
                let mut app = [None];
                let mut got = 0;
                apps.Next(&mut app, Some(&mut got))?;
                let [Some(app)] = app else { return Ok(false) };
                if app_id(&app).as_deref() != Some(id) {
                    continue;
                }
                let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file.as_os_str()), None)?;
                let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
                app.Invoke(&data)?;
                return Ok(true);
            }
        }
    };
    match open().map_err(io_error)? {
        true => Ok(()),
        false => Err(std::io::ErrorKind::NotFound.into()),
    }
}

/// A packaged app's id; an ordinary program has none.
fn app_id(app: &IAssocHandler) -> Option<String> {
    let app: IObjectWithAppUserModelID = app.cast().ok()?;
    // SAFETY: the string is copied, then freed as its maker asks.
    unsafe {
        let id = app.GetAppID().ok()?;
        let text = id.to_string().ok();
        CoTaskMemFree(Some(id.0.cast()));
        text
    }
}

/// Whether a program opens `scheme:` addresses.
pub fn opens(scheme: &str) -> bool {
    let scheme = HSTRING::from(scheme);
    // A packaged app has an id, an ordinary program a command.
    [ASSOCSTR_APPID, ASSOCSTR_COMMAND].into_iter().any(|what| {
        let mut len = 0u32;
        // SAFETY: with no buffer it only gives the length needed.
        let _ = unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, what, &scheme, PCWSTR::null(), None, &mut len) };
        len > 1
    })
}

/// The program called `name` that Windows would start (its folders and the store apps'
/// short names).
pub fn program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        // A store app's short name is a link no ordinary read follows.
        .find(|p| p.symlink_metadata().is_ok())
}

/// Gives a file's path to an open window of this program; whether it took it.
pub fn send_file(to: Hwnd, file: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = file.as_os_str().encode_wide().collect();
    let data = COPYDATASTRUCT {
        dwData: FILE,
        cbData: (path.len() * 2) as u32,
        lpData: path.as_ptr() as *mut _,
    };
    let mut answer = 0usize;
    // SAFETY: the message is handled before this returns, so `data` and `path` outlive
    // it; Windows copies them into the other process.
    unsafe {
        SendMessageTimeoutW(
            to.raw(),
            WM_COPYDATA,
            windows::Win32::Foundation::WPARAM(0),
            windows::Win32::Foundation::LPARAM(&raw const data as isize),
            SMTO_ABORTIFHUNG,
            WAIT.as_millis() as u32,
            Some(&mut answer),
        );
    }
    answer != 0
}

/// The path a `WM_COPYDATA` message carries. Only for the handler of that message.
pub fn sent_file(m: crate::msgloop::Msg) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    if m.id != WM_COPYDATA || m.lparam == 0 {
        return None;
    }
    // SAFETY: while WM_COPYDATA is handled its lparam points at the structure Windows
    // copied into this process, and its data is `cbData` bytes.
    let units = unsafe {
        let data = &*(m.lparam as *const COPYDATASTRUCT);
        if data.dwData != FILE || data.lpData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize);
        bytes
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect::<Vec<u16>>()
    };
    let path = PathBuf::from(std::ffi::OsString::from_wide(&units));
    path.is_absolute().then_some(path)
}

/// Lets files be dropped on `window`; they come with `WM_DROPFILES`.
pub fn take_drops(window: Hwnd) {
    // SAFETY: our own window.
    unsafe { windows::Win32::UI::Shell::DragAcceptFiles(window.raw(), true) };
}

/// The first file of a `WM_DROPFILES` message. Only for the handler of that message, once.
pub fn dropped(m: crate::msgloop::Msg) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
    if m.id != crate::msgloop::msg::DROPFILES {
        return None;
    }
    let drop = HDROP(m.wparam as *mut _);
    // SAFETY: the message's own handle, freed once here; the name's buffer is as long as
    // Windows said plus its NUL.
    unsafe {
        let mut name = vec![0u16; DragQueryFileW(drop, 0, None) as usize + 1];
        let len = DragQueryFileW(drop, 0, Some(&mut name)) as usize;
        DragFinish(drop);
        (len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&name[..len])))
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: a scheme no program opens, an app that is not there, a message of another kind, a path that
    //! arrives whole with letters outside ASCII.
    use super::*;
    use crate::msgloop::{Msg, Window};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn schemes_and_programs_are_found() {
        assert!(opens("https"));
        assert!(!opens("kabuk-no-such-scheme"));
        assert!(program("notepad.exe").is_some());
        assert!(program("kabuk-no-such-program.exe").is_none());
    }

    #[test]
    fn an_app_that_is_not_there_is_an_error() {
        crate::system::com_init();
        let e = open_in_app("Kabuk.NoSuchApp_0!App", Path::new("film.mp4")).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn a_file_reaches_an_open_window() {
        let got = Rc::new(RefCell::new(None));
        let to = got.clone();
        let w = Window::new("Kabuk.Test.Handover", "", move |m| {
            *to.borrow_mut() = Some(sent_file(m)?);
            Some(1)
        })
        .unwrap();
        let file = Path::new(r"C:\resimler\ışık 😀.png");
        assert!(send_file(w.hwnd(), file));
        assert_eq!(got.borrow().as_deref(), Some(file));
        assert!(!send_file(w.hwnd(), Path::new("relative.png")));
        let other = Msg {
            id: crate::msgloop::msg::APP,
            wparam: 0,
            lparam: 0,
        };
        assert!(sent_file(other).is_none() && dropped(other).is_none());
    }
}
