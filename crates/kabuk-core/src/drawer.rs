//! The bar's drawer (DECISIONS D112): files dropped on its icon wait there until they are
//! dragged out to where they are wanted. The drawer keeps where a file is, not a copy: the
//! file stays in its folder. Only what has no place of its own (a picture dragged out of a
//! browser, a file an archiver unpacked for the drag) is kept in the drawer's own folder.
//! What it holds outlives a restart of Kabuk. Pure, but for reading and writing its list.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

const LIST_FILE: &str = "drawer.json";
const OWN_DIR: &str = "drawer";
/// How long a file of the drawer's own folder stays once it left the list: the program it
/// was dropped into may still be reading it (an upload).
pub const KEEP_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

pub fn list_file(state_dir: &Path) -> PathBuf {
    state_dir.join(LIST_FILE)
}

/// The drawer's own folder, for files that have no place of their own.
pub fn own_dir(state_dir: &Path) -> PathBuf {
    state_dir.join(OWN_DIR)
}

/// What the drawer holds, the newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Drawer {
    pub files: Vec<PathBuf>,
}

/// Windows' file names do not tell capitals apart.
fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

impl Drawer {
    /// The saved list; an empty drawer when there is none or it cannot be read.
    pub fn load(state_dir: &Path) -> Drawer {
        std::fs::read(list_file(state_dir))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, state_dir: &Path) -> std::io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        crate::fsutil::write_atomic(&list_file(state_dir), &json)
    }

    /// Puts `files` in, before what is there and in their own order; one already in the
    /// drawer comes to the front instead of being there twice.
    pub fn add(&mut self, files: &[PathBuf]) {
        let mut all: Vec<PathBuf> = Vec::with_capacity(files.len() + self.files.len());
        for f in files.iter().chain(&self.files) {
            if !all.iter().any(|a| same(a, f)) {
                all.push(f.clone());
            }
        }
        self.files = all;
    }

    /// Takes `files` out of the list; whether any was in it.
    pub fn remove(&mut self, files: &[PathBuf]) -> bool {
        let before = self.files.len();
        self.files.retain(|f| !files.iter().any(|r| same(r, f)));
        self.files.len() != before
    }
}

/// Whether `file` was moved or deleted elsewhere: it is gone while its folder is there. A
/// file whose folder is gone too (a USB stick taken out, a network drive away) is kept.
pub fn is_gone(file: &Path, exists: impl Fn(&Path) -> bool) -> bool {
    !exists(file) && file.parent().is_some_and(exists)
}

/// Whether `file` is in a folder programs empty by themselves (`temp`): an archiver's or a
/// browser's copy made for the drag is deleted soon after it.
pub fn is_passing(file: &Path, temp: &Path) -> bool {
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    lower(file).starts_with(lower(temp))
}

/// `name` in `dir` when it is free there, else with a number before its extension, as
/// Explorer names a second copy.
pub fn free_name(dir: &Path, name: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !exists(&first) {
        return first;
    }
    let path = Path::new(name);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2u32..)
        .map(|n| dir.join(format!("{stem} ({n}){extension}")))
        .find(|p| !exists(p))
        .unwrap_or(first)
}

/// Deletes from the drawer's own folder what left the list more than [`KEEP_AFTER`] ago
/// (by when it was put there). Errors leave the file for the next time.
pub fn sweep(state_dir: &Path, kept: &Drawer) {
    let Ok(entries) = std::fs::read_dir(own_dir(state_dir)) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // A whole folder is kept while anything of it is in the drawer.
        let held = kept.files.iter().any(|f| is_passing(f, &path));
        let old = entry
            .metadata()
            .and_then(|m| m.created())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > KEEP_AFTER);
        if held || !old {
            continue;
        }
        let _ = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: an empty drawer, several files at once, one already there (in other
    //! capitals), no list yet and a broken one, a file gone with and without its folder, a
    //! name taken once and twice and one without an extension, a fresh file not swept.
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn the_newest_come_first_and_none_is_there_twice() {
        let mut d = Drawer::default();
        d.add(&[p(r"C:\a.txt"), p(r"C:\b.txt")]);
        d.add(&[p(r"D:\c.png")]);
        assert_eq!(d.files, [p(r"D:\c.png"), p(r"C:\a.txt"), p(r"C:\b.txt")]);
        d.add(&[p(r"c:\B.TXT")]);
        assert_eq!(d.files, [p(r"c:\B.TXT"), p(r"D:\c.png"), p(r"C:\a.txt")]);
    }

    #[test]
    fn files_taken_out_leave_the_others() {
        let mut d = Drawer::default();
        d.add(&[p(r"C:\a.txt"), p(r"C:\b.txt")]);
        assert!(d.remove(&[p(r"C:\A.txt")]));
        assert_eq!(d.files, [p(r"C:\b.txt")]);
        assert!(!d.remove(&[p(r"C:\not there.txt")]));
    }

    #[test]
    fn it_is_the_same_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Drawer::load(dir.path()), Drawer::default());
        let mut d = Drawer::default();
        d.add(&[p(r"C:\İş\rapor.pdf")]);
        d.save(dir.path()).unwrap();
        assert_eq!(Drawer::load(dir.path()), d);
        std::fs::write(list_file(dir.path()), "broken").unwrap();
        assert_eq!(Drawer::load(dir.path()), Drawer::default());
    }

    #[test]
    fn a_file_is_gone_only_when_its_folder_is_still_there() {
        let folder_there = |x: &Path| x == Path::new(r"C:\f");
        assert!(is_gone(&p(r"C:\f\a.txt"), folder_there));
        assert!(!is_gone(&p(r"E:\usb\a.txt"), folder_there));
        assert!(!is_gone(&p(r"C:\f\a.txt"), |_| true));
    }

    #[test]
    fn a_file_in_the_temp_folder_is_passing() {
        let temp = p(r"C:\Users\x\AppData\Local\Temp");
        assert!(is_passing(&p(r"c:\users\X\appdata\local\temp\7z1\a.txt"), &temp));
        assert!(!is_passing(&p(r"C:\Users\x\AppData\Local\Temporary\a.txt"), &temp));
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir = p(r"C:\d");
        assert_eq!(free_name(&dir, "a.png", |_| false), p(r"C:\d\a.png"));
        let taken = [p(r"C:\d\a.png"), p(r"C:\d\a (2).png"), p(r"C:\d\read me")];
        let exists = |x: &Path| taken.iter().any(|t| t == x);
        assert_eq!(free_name(&dir, "a.png", exists), p(r"C:\d\a (3).png"));
        assert_eq!(free_name(&dir, "read me", exists), p(r"C:\d\read me (2)"));
    }

    #[test]
    fn a_file_that_just_left_is_not_swept() {
        let dir = tempfile::tempdir().unwrap();
        let own = own_dir(dir.path());
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("a.png"), "x").unwrap();
        sweep(dir.path(), &Drawer::default());
        assert!(own.join("a.png").exists());
    }
}
