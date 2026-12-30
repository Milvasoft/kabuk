//! Where captures go: the clipboard, the folder they are saved in, and their names.

use std::path::{Path, PathBuf};

use kabuk_core::config::{parse_hex_color, Capture};
use kabuk_snip::name::{file, Stamp};
use kabuk_snip::picture::Picture;
use kabuk_win::picture_file::{encoded, save, Format};
use kabuk_win::shellitems::{known_folder, Folder};

use crate::env::Env;
use crate::screen::Then;

/// The folder a kind is saved in when the user chose none, inside Pictures and Videos;
/// the names Windows' own tool uses, so both tools' captures are found together.
const SCREENSHOTS: &str = "Screenshots";
const RECORDINGS: &str = "Screen Recordings";

/// The kinds a picture can be saved as.
const SAVED_AS: &str = "*.png;*.jpg;*.jpeg;*.gif";
/// The pictures that are opened; a raw file needs Windows' codec for it.
pub const OPENED: &str = "*.png;*.jpg;*.jpeg;*.jpe;*.jfif;*.gif;*.bmp;*.dib;*.ico;*.tif;*.tiff;*.jxr;*.wdp;*.webp;*.heic;*.avif;*.dng;*.cr2;*.cr3;*.nef;*.arw;*.orf;*.rw2;*.raf;*.pef;*.srw";
/// The program and the schemes a picture is handed over with.
pub const PAINT: &str = "mspaint.exe";
pub const COPILOT: &str = "ms-copilot";
pub const CLICK_TO_DO: &str = "ms-clicktodo";
/// The kinds a recording is kept as, and the films that are opened.
pub const VIDEO: &str = "mp4";
pub const GIF: &str = "gif";
pub const FILMS: &[&str] = &["mp4", "m4v", "mov", "wmv"];
/// Clipchamp's scheme, and its id in the store.
pub const CLIPCHAMP: &str = "ms-clipchamp";
pub const CLIPCHAMP_APP: &str = "Clipchamp.Clipchamp_yxz26nhyzhsrt!App";
/// Copies made for other programs, and how long they are kept.
const TEMPORARY: &str = "Kabuk";
const KEPT: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
/// Bing's address for a picture sent to it, and the page's field that carries it.
const BING: &str = "https://www.bing.com/images/search?view=detailv2&iss=sbiupload";
const BING_FIELD: &str = "imageBin";

fn now() -> Stamp {
    let t = kabuk_win::system::local_time();
    Stamp {
        year: t.year,
        month: t.month.into(),
        day: t.day.into(),
        hour: t.hour.into(),
        minute: t.minute.into(),
        second: t.second.into(),
    }
}

/// The user's folder; `%NAME%` in it is an environment variable.
fn chosen(folder: &str) -> Option<PathBuf> {
    let folder = folder.trim();
    (!folder.is_empty()).then(|| PathBuf::from(kabuk_core::paths::expand_env(folder, |k| std::env::var(k).ok())))
}

pub fn pictures_folder(c: &Capture) -> Option<PathBuf> {
    chosen(&c.pictures_folder)
        .or_else(|| known_folder(Folder::Screenshots))
        .or_else(|| Some(known_folder(Folder::Pictures)?.join(SCREENSHOTS)))
}

pub fn videos_folder(c: &Capture) -> Option<PathBuf> {
    chosen(&c.videos_folder).or_else(|| Some(known_folder(Folder::Videos)?.join(RECORDINGS)))
}

/// A new file's name in `folder`: `Screenshot 2026-12-23 101500.png`.
pub fn new_file(env: &Env, folder: &Path, prefix: &str, extension: &str) -> PathBuf {
    folder.join(file(&env.tr(prefix), now(), extension, |n| folder.join(n).exists()))
}

/// The name a file without one is offered.
pub fn suggested(env: &Env, prefix: &str, extension: &str) -> String {
    file(&env.tr(prefix), now(), extension, |_| false)
}

/// The outline the settings put around every screenshot.
pub fn with_border(c: &Capture, p: Picture) -> Picture {
    match parse_hex_color(&c.border_color).filter(|_| c.border) {
        Some([r, g, b]) => p.bordered(c.border_width, [b, g, r]),
        None => p,
    }
}

/// Saves a new screenshot by itself, when the settings say so.
pub fn save_new(env: &Env, p: &Picture) -> Option<PathBuf> {
    let c = &env.config.capture;
    if !c.save_pictures {
        return None;
    }
    let folder = pictures_folder(c)?;
    let path = new_file(env, &folder, "cap-file-picture", Format::Png.extension());
    let saved = std::fs::create_dir_all(&folder).and_then(|()| save(p, &path, Format::Png));
    match saved {
        Ok(()) => {
            tracing::info!(file = %path.display(), "screenshot saved");
            Some(path)
        }
        Err(e) => {
            tracing::warn!(error = %e, file = %path.display(), "screenshot not saved");
            None
        }
    }
}

/// Asks where to save `p` and saves it; `None` when the user changed their mind.
pub fn save_as(env: &Env, p: &Picture) -> Option<std::io::Result<PathBuf>> {
    let png = Format::Png.extension();
    let path = kabuk_win::shellitems::pick_save(
        &env.tr("cap-files-pictures"),
        SAVED_AS,
        png,
        &suggested(env, "cap-file-picture", png),
        &env.tr("cap-save-as"),
    )?;
    let format = Format::of(&path).unwrap_or(Format::Png);
    Some(save(p, &path, format).map(|()| path))
}

/// A copy for another program, in the temporary folder.
pub fn temporary(env: &Env, p: &Picture) -> Option<PathBuf> {
    let path = temporary_file(env, "cap-file-picture", Format::Png.extension())?;
    let made = save(p, &path, Format::Png);
    made.map_err(|e| tracing::warn!(error = %e, "copy not made")).ok()?;
    Some(path)
}

/// `p` as a file of the bar's drawer, which clears it a day after it left.
pub fn for_drawer(env: &Env, state_dir: &Path, p: &Picture) -> Option<PathBuf> {
    let folder = kabuk_core::drawer::own_dir(state_dir);
    let path = new_file(env, &folder, "cap-file-picture", Format::Png.extension());
    let made = std::fs::create_dir_all(&folder).and_then(|()| save(p, &path, Format::Png));
    made.map_err(|e| tracing::warn!(error = %e, "not kept for the drawer"))
        .ok()?;
    Some(path)
}

/// A new name in the temporary folder.
pub fn temporary_file(env: &Env, prefix: &str, extension: &str) -> Option<PathBuf> {
    let folder = std::env::temp_dir().join(TEMPORARY);
    if let Err(e) = std::fs::create_dir_all(&folder) {
        tracing::warn!(error = %e, "no temporary folder");
        return None;
    }
    Some(new_file(env, &folder, prefix, extension))
}

/// Whether `file` stays, and is not one of the temporary ones.
pub fn is_kept(file: &Path) -> bool {
    !file.starts_with(std::env::temp_dir().join(TEMPORARY))
}

pub fn is_film(file: &Path) -> bool {
    let kind = file.extension().unwrap_or_default().to_string_lossy();
    FILMS.iter().any(|f| kind.eq_ignore_ascii_case(f))
}

/// The file of a new recording: in its folder, or a temporary one when the settings do
/// not keep recordings.
pub fn new_recording(env: &Env) -> Option<PathBuf> {
    let c = &env.config.capture;
    if !c.save_videos {
        return temporary_file(env, "cap-file-video", VIDEO);
    }
    let folder = videos_folder(c)?;
    if let Err(e) = std::fs::create_dir_all(&folder) {
        tracing::warn!(error = %e, folder = %folder.display(), "recordings' folder not made");
        return None;
    }
    Some(new_file(env, &folder, "cap-file-video", VIDEO))
}

/// Asks where to save a copy of `from`; `None` when the user changed their mind.
pub fn save_file_as(env: &Env, from: &Path, kind: &str, extension: &str) -> Option<std::io::Result<PathBuf>> {
    let to = kabuk_win::shellitems::pick_save(
        &env.tr(kind),
        &format!("*.{extension}"),
        extension,
        &suggested(env, "cap-file-video", extension),
        &env.tr("cap-save-as"),
    )?;
    // Copying a file onto itself would empty it.
    if to == from {
        return Some(Ok(to));
    }
    Some(std::fs::copy(from, &to).map(|_| to))
}

/// Deletes the copies made for other programs before yesterday.
pub fn tidy() {
    let Ok(files) = std::fs::read_dir(std::env::temp_dir().join(TEMPORARY)) else {
        return;
    };
    for f in files.flatten() {
        let age = f
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok());
        let ours = ["png", "html", GIF, VIDEO]
            .iter()
            .any(|e| f.path().extension().is_some_and(|x| x == *e));
        if ours && age.is_some_and(|a| a > KEPT) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// Bytes as base64, the way a web form carries them.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let v = c.iter().fold(0u32, |v, b| v << 8 | u32::from(*b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            let at = (v >> (18 - 6 * i)) & 63;
            out.push(if i <= c.len() {
                LETTERS[at as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

/// A page that sends the picture to Bing as soon as it opens.
fn bing_page(jpeg: &[u8]) -> String {
    format!(
        "<!doctype html><meta charset=utf-8><title>Bing</title>\
         <form method=post enctype=multipart/form-data action=\"{BING}\">\
         <input type=hidden name={BING_FIELD} value=\"{}\"></form>\
         <script>document.forms[0].submit()</script>",
        base64(jpeg)
    )
}

/// Looks the picture up with Bing, in the browser. It leaves this computer, so only a
/// click may lead here.
pub fn search_bing(env: &Env, p: &Picture) -> std::io::Result<()> {
    let folder = std::env::temp_dir().join(TEMPORARY);
    std::fs::create_dir_all(&folder)?;
    let page = new_file(env, &folder, "cap-file-picture", "html");
    std::fs::write(&page, bing_page(&encoded(p, Format::Jpeg)?))?;
    kabuk_win::shellitems::open(&page.to_string_lossy())
}

/// What is done by itself with a new screenshot (DECISIONS D117).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByItself {
    pub copy: bool,
    pub edit: bool,
}

/// What `then`, the button pressed, and the settings ask for: a button always does what it
/// says, whatever is switched off.
pub fn by_itself(c: &Capture, then: Then) -> ByItself {
    ByItself {
        copy: c.copy_pictures || then == Then::Copy,
        edit: then == Then::Edit || (c.open_editor && then == Then::Notice),
    }
}

/// Whether a screenshot is copied again when something is drawn on it.
pub fn copies_changes(c: &Capture) -> bool {
    c.copy_pictures && c.copy_changes
}

pub fn copy(p: &Picture, file: Option<&Path>) -> bool {
    let done = encoded(p, Format::Png).and_then(|png| kabuk_win::clipboard::set_picture(p, &png, file));
    if let Err(e) = &done {
        tracing::warn!(error = %e, "picture not copied");
    }
    done.is_ok()
}

#[cfg(test)]
mod tests {
    //! Edge cases: no folder chosen, a variable in it, blanks only, the border off; copying
    //! and the editor switched on and off, against a button that asks for them.
    use super::*;

    #[test]
    fn a_screenshot_is_copied_and_opened_as_the_settings_say() {
        let c = |copy_pictures, open_editor| Capture {
            copy_pictures,
            open_editor,
            ..Capture::default()
        };
        let does = |c: &Capture, then| {
            let b = by_itself(c, then);
            (b.copy, b.edit)
        };
        assert_eq!(does(&Capture::default(), Then::Notice), (true, false));
        assert_eq!(does(&c(false, false), Then::Notice), (false, false));
        assert_eq!(does(&c(true, true), Then::Notice), (true, true));
        assert_eq!(does(&c(false, true), Then::Notice), (false, true));
        // The buttons: Copy copies and does not open, Edit opens, Share does neither.
        assert_eq!(does(&c(false, true), Then::Copy), (true, false));
        assert_eq!(does(&c(false, false), Then::Edit), (false, true));
        assert_eq!(does(&c(false, true), Then::Share), (false, false));
    }

    #[test]
    fn changes_are_copied_only_where_screenshots_are() {
        for (pictures, changes, copied) in [(true, true, true), (true, false, false), (false, true, false)] {
            let c = Capture {
                copy_pictures: pictures,
                copy_changes: changes,
                ..Capture::default()
            };
            assert_eq!(copies_changes(&c), copied, "{pictures} {changes}");
        }
    }

    #[test]
    fn the_users_folder_wins() {
        let mut c = Capture::default();
        assert!(pictures_folder(&c).is_some_and(|f| f.is_absolute()));
        assert!(videos_folder(&c).unwrap().ends_with(RECORDINGS));
        c.pictures_folder = r"%SystemRoot%\shots".into();
        assert!(pictures_folder(&c).unwrap().ends_with("shots"));
        assert!(!pictures_folder(&c).unwrap().to_string_lossy().contains('%'));
        c.pictures_folder = "  ".into();
        assert!(!pictures_folder(&c).unwrap().as_os_str().is_empty());
    }

    #[test]
    fn bytes_travel_as_base64() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
        ] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
        assert!(bing_page(b"foo").contains("value=\"Zm9v\""));
    }

    #[test]
    fn a_border_is_put_on_only_when_asked_for() {
        let p = Picture::new(4, 4, vec![9; 64]).unwrap();
        let mut c = Capture {
            border_color: "#102030".into(),
            ..Capture::default()
        };
        assert_eq!(with_border(&c, p.clone()), p);
        c.border = true;
        let b = with_border(&c, p);
        assert_eq!(b.at(0, 0), [0x30, 0x20, 0x10, 255]);
    }
}
