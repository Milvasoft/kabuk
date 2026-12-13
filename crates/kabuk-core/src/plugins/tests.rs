//! Edge cases: a catalog read and every rule that refuses one (id, program, address,
//! SHA-256, a plugin twice, not JSON); paths that stay in their folder and ones that do
//! not; names by language; where a plugin stands; a zip installed, one with the wrong
//! SHA-256, one leaving its folder, one without its program; an update that fails
//! keeping the old version; removal; the theme file written only on a change.
use super::*;
use std::io::Write;

const SHA_A: &str = "0779ffed9e0d0930eabe5405fd5c88f9eb9806bed1a697372a1c05aac85bb412";

fn catalog_text(id: &str, exe: &str, url: &str, sha: &str) -> String {
    format!(
        r#"{{"plugins":[{{"id":"{id}","name":{{"tr":"Dosya yöneticisi","en":"File manager"}},
        "description":{{"en":"Tabs and previews"}},"version":"1.2.1","license":"MIT",
        "source":"https://github.com/Milvasoft/rustyfiles","exe":"{exe}","theme":true,
        "files":{{"x64":{{"url":"{url}","sha256":"{sha}","size":10}}}}}}]}}"#
    )
}

fn files() -> String {
    catalog_text("files", "rustyfiles.exe", "https://github.com/x/y.zip", SHA_A)
}

#[test]
fn a_catalog_is_read() {
    let c = parse_catalog(&files()).unwrap();
    let p = &c.plugins[0];
    assert_eq!(p.id, "files");
    assert_eq!(name_in(p, "tr"), "Dosya yöneticisi");
    assert_eq!(name_in(p, "de"), "File manager");
    assert_eq!(description_in(p, "tr"), "Tabs and previews");
    assert!(p.theme);
    assert_eq!(p.files["x64"].size, 10);
}

#[test]
fn a_catalog_that_breaks_a_rule_is_refused() {
    let bad = [
        catalog_text("Files", "a.exe", "https://x/y.zip", SHA_A),
        catalog_text("../x", "a.exe", "https://x/y.zip", SHA_A),
        catalog_text("files", "..\\a.exe", "https://x/y.zip", SHA_A),
        catalog_text("files", "C:\\a.exe", "https://x/y.zip", SHA_A),
        catalog_text("files", "a.bat", "https://x/y.zip", SHA_A),
        catalog_text("files", "a.exe", "http://x/y.zip", SHA_A),
        catalog_text("files", "a.exe", "https://x/y.zip", "abc"),
        "not json".to_string(),
    ];
    for text in bad {
        assert!(parse_catalog(&text).is_err(), "{text}");
    }
    let twice = files().replace("}]}", "},") + &files()["{\"plugins\":[".len()..];
    assert_eq!(parse_catalog(&twice), Err(CatalogError::Twice("files".into())));
}

#[test]
fn paths_stay_in_their_folder() {
    assert_eq!(safe_relative("bin/a.exe"), Some(PathBuf::from("bin/a.exe")));
    assert_eq!(safe_relative("./a.exe"), Some(PathBuf::from("./a.exe")));
    for bad in [
        "",
        "/a",
        "\\a",
        "C:a",
        "C:\\a",
        "..",
        "a/../../b",
        "a\\..\\..\\b",
        "\\\\host\\share\\a",
    ] {
        assert_eq!(safe_relative(bad), None, "{bad}");
    }
    assert!(valid_id("rusty-files2") && !valid_id("-x") && !valid_id("") && !valid_id(&"a".repeat(41)));
}

#[test]
fn where_a_plugin_stands() {
    assert_eq!(standing(None, "1.0"), Standing::NotInstalled);
    assert_eq!(
        standing(Some("1.0"), "1.0"),
        Standing::Installed { version: "1.0".into() }
    );
    assert_eq!(
        standing(Some("1.0"), "1.2.1"),
        Standing::Update {
            from: "1.0".into(),
            to: "1.2.1".into()
        }
    );
    assert_eq!(
        standing(Some("2.0"), "1.2.1"),
        Standing::Installed { version: "2.0".into() }
    );
}

/// A zip holding `entries` (name, bytes), with its SHA-256.
fn zip_of(dir: &Path, name: &str, entries: &[(&str, &[u8])]) -> (PathBuf, String) {
    let path = dir.join(name);
    let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (n, bytes) in entries {
        w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(bytes).unwrap();
    }
    w.finish().unwrap();
    let sha = sha256_hex(std::fs::File::open(&path).unwrap()).unwrap();
    (path, sha)
}

fn plugin(version: &str) -> Plugin {
    let mut p = parse_catalog(&files()).unwrap().plugins.remove(0);
    p.version = version.into();
    p
}

#[test]
fn a_zip_is_installed_and_its_program_found() {
    let state = tempfile::tempdir().unwrap();
    let dl = tempfile::tempdir().unwrap();
    let (zip, sha) = zip_of(
        dl.path(),
        "a.zip",
        &[("rustyfiles.exe", b"MZ"), ("assets/x.svg", b"<svg/>")],
    );
    let i = install_zip(state.path(), &plugin("1.2.1"), &sha.to_uppercase(), &zip).unwrap();
    assert_eq!(i.version, "1.2.1");
    assert!(i.theme);
    assert_eq!(
        (i.name_in("files", "tr"), i.name_in("files", "de")),
        ("Dosya yöneticisi", "File manager")
    );
    assert_eq!(installed(state.path(), "files"), Some(i));
    let exe = program(state.path(), "files").unwrap();
    assert_eq!(std::fs::read(&exe).unwrap(), b"MZ");
    assert!(exe.starts_with(state.path().join("plugins").join("files").join("1.2.1")));
    assert!(state.path().join("plugins/files/1.2.1/assets/x.svg").is_file());
    assert_eq!(installed_all(state.path()).len(), 1);
}

#[test]
fn a_zip_that_is_not_the_listed_one_is_not_installed() {
    let state = tempfile::tempdir().unwrap();
    let dl = tempfile::tempdir().unwrap();
    let (zip, _) = zip_of(dl.path(), "a.zip", &[("rustyfiles.exe", b"MZ")]);
    let e = install_zip(state.path(), &plugin("1.2.1"), SHA_A, &zip).unwrap_err();
    assert!(matches!(e, InstallError::Sha256 { .. }), "{e}");
    assert_eq!(installed(state.path(), "files"), None);
    assert!(!state.path().join("plugins/files/1.2.1").exists());
}

#[test]
fn a_zip_leaving_its_folder_or_without_its_program_is_not_installed() {
    let state = tempfile::tempdir().unwrap();
    let dl = tempfile::tempdir().unwrap();
    let (zip, sha) = zip_of(
        dl.path(),
        "evil.zip",
        &[("rustyfiles.exe", b"MZ"), ("../../evil.exe", b"MZ")],
    );
    let e = install_zip(state.path(), &plugin("1.2.1"), &sha, &zip).unwrap_err();
    assert!(matches!(e, InstallError::Escape(_)), "{e}");
    assert!(!state.path().join("evil.exe").exists() && !dl.path().join("evil.exe").exists());
    let (zip, sha) = zip_of(dl.path(), "none.zip", &[("other.exe", b"MZ")]);
    let e = install_zip(state.path(), &plugin("1.2.1"), &sha, &zip).unwrap_err();
    assert!(matches!(e, InstallError::NoProgram(_)), "{e}");
    assert_eq!(installed(state.path(), "files"), None);
    assert!(
        !state.path().join("plugins/files/1.2.1").exists(),
        "nothing half unpacked left"
    );
}

#[test]
fn an_update_switches_only_once_it_is_whole_and_removal_takes_all() {
    let state = tempfile::tempdir().unwrap();
    let dl = tempfile::tempdir().unwrap();
    let (old, sha) = zip_of(dl.path(), "old.zip", &[("rustyfiles.exe", b"MZ old")]);
    install_zip(state.path(), &plugin("1.0.0"), &sha, &old).unwrap();
    let (broken, sha) = zip_of(dl.path(), "broken.zip", &[("readme.txt", b"no program")]);
    assert!(install_zip(state.path(), &plugin("1.2.1"), &sha, &broken).is_err());
    assert_eq!(
        installed(state.path(), "files").unwrap().version,
        "1.0.0",
        "the old one still in use"
    );
    assert_eq!(
        std::fs::read(program(state.path(), "files").unwrap()).unwrap(),
        b"MZ old"
    );
    let (new, sha) = zip_of(dl.path(), "new.zip", &[("rustyfiles.exe", b"MZ new")]);
    install_zip(state.path(), &plugin("1.2.1"), &sha, &new).unwrap();
    assert_eq!(
        std::fs::read(program(state.path(), "files").unwrap()).unwrap(),
        b"MZ new"
    );
    assert!(
        !state.path().join("plugins/files/1.0.0").exists(),
        "the old version removed"
    );
    remove(state.path(), "files").unwrap();
    assert_eq!(installed(state.path(), "files"), None);
    assert!(remove(state.path(), "files").is_ok(), "removing twice is no error");
    assert!(remove(state.path(), "..").is_err());
}

#[test]
fn an_installed_file_naming_a_program_outside_is_ignored() {
    let state = tempfile::tempdir().unwrap();
    let dir = state.path().join("plugins/files");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(INSTALLED_FILE), r#"{"version":"1","exe":"..\\..\\x.exe"}"#).unwrap();
    assert_eq!(installed(state.path(), "files"), None);
    assert_eq!(program(state.path(), "files"), None);
}

#[test]
fn the_theme_file_is_written_only_when_it_changes() {
    let state = tempfile::tempdir().unwrap();
    let mut theme = Theme {
        version: THEME_VERSION,
        look: "cam".into(),
        mode: "dark".into(),
        accent: "#b9a7ff".into(),
        tokens: [("bg".to_string(), "#000000".to_string())].into(),
    };
    assert!(write_theme(state.path(), &theme).unwrap());
    assert!(!write_theme(state.path(), &theme).unwrap(), "the same again");
    theme.mode = "light".into();
    assert!(write_theme(state.path(), &theme).unwrap());
    let read: Theme = serde_json::from_str(&std::fs::read_to_string(state.path().join(THEME_FILE)).unwrap()).unwrap();
    assert_eq!(read, theme);
}

/// The folder-opening command names the plugin's program, quoted or not, in any case.
#[test]
fn the_folder_command_is_read() {
    let p = Path::new(r"C:\Users\me\AppData\Local\kabuk\plugins\files\1.2.1.4\rustyfiles.exe");
    assert!(command_starts(
        r#""C:\Users\me\AppData\Local\kabuk\plugins\files\1.2.1.4\rustyfiles.exe" "%1""#,
        p
    ));
    assert!(command_starts(
        r#""c:\users\ME\appdata\local\kabuk\plugins\files\1.2.1.4\RUSTYFILES.EXE" "%1""#,
        p
    ));
    assert!(!command_starts(r#""C:\Other\rustyfiles.exe" "%1""#, p));
    assert!(!command_starts(r"C:\WINDOWS\Explorer.exe", p));
    assert!(!command_starts("", p));
}

#[test]
fn sha256_is_the_known_one() {
    assert_eq!(
        sha256_hex(&b"abc"[..]).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

/// DECISIONS D111: the catalog in Kabuk's repository is one Kabuk takes, and every plugin
/// in it has an x64 build.
#[test]
fn the_repositorys_catalog_is_valid() {
    let c = parse_catalog(include_str!("../../../../plugins.json")).unwrap();
    assert!(!c.plugins.is_empty());
    assert!(
        c.plugins
            .iter()
            .all(|p| p.files.contains_key("x64") && p.files["x64"].size > 0),
        "{c:?}"
    );
}
