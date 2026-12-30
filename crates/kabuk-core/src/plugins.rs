//! Plugins (DECISIONS D111): programs of their own that Kabuk installs on the user's
//! click, starts and gives its look to. A plugin is never code loaded into Kabuk or into
//! any other program: it runs in its own process from its own folder, so its crashes,
//! its licence and its updates stay its own. The first is the file manager, a fork of
//! rustyfiles (`Milvasoft/rustyfiles`).
//!
//! **Where they come from.** The catalog is `plugins.json` in Kabuk's own repository:
//! each plugin's version and, for each processor, the address of its zip and that zip's
//! SHA-256. A zip whose SHA-256 is not the listed one is not installed. Nothing is
//! downloaded until the user asks (Settings › Plugins).
//!
//! **Where they go.** `<state>\plugins\<id>\<version>\`, with `<state>\plugins\<id>\installed.json`
//! naming the version in use. An update unpacks beside the old version and then switches
//! `installed.json`, so a failed update leaves the old one working.
//!
//! **Their look.** Kabuk keeps the look in use, its colours resolved, in
//! `<state>\plugin-theme.json` ([`Theme`]) and starts every plugin with [`THEME_ENV`]
//! naming that file; a plugin that reads it follows Kabuk's look, and the file is written
//! again whenever the look, the mode or the accent changes.
//!
//! Pure apart from the file reading and writing it is named for; the download, the
//! process and the settings page are elsewhere.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Kabuk's catalog of plugins.
pub const CATALOG_URL: &str = "https://raw.githubusercontent.com/Milvasoft/kabuk/main/plugins.json";
/// The folder of the state directory plugins are installed in.
pub const DIR: &str = "plugins";
/// The file in a plugin's folder naming the version in use.
pub const INSTALLED_FILE: &str = "installed.json";
/// The file holding the look for plugins.
pub const THEME_FILE: &str = "plugin-theme.json";
/// The environment variable a plugin is started with, naming [`THEME_FILE`].
pub const THEME_ENV: &str = "KABUK_THEME";
/// What a plugin that can be the default file manager is started with, then `on` or `off`
/// (Settings › Plugins' "Make default").
pub const DEFAULT_ARG: &str = "--kabuk-default";
/// Where Windows reads the program that opens folders for the user.
pub const FOLDER_OPEN_KEY: &str = r"Software\Classes\Folder\shell\open\command";

/// Whether `command` (Windows' folder-opening command) starts `program`. Pure.
pub fn command_starts(command: &str, program: &Path) -> bool {
    let c = command.trim();
    let first = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(""),
        None => c.split_whitespace().next().unwrap_or(""),
    };
    !first.is_empty() && first.eq_ignore_ascii_case(&program.to_string_lossy())
}

/// The version of [`Theme`]'s layout; a plugin reads the ones it knows.
pub const THEME_VERSION: u32 = 1;
/// The processor Kabuk is built for, as the catalog names it.
pub const ARCH: &str = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
/// The largest zip taken when the catalog gives no size.
pub const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;
/// The longest plugin id.
const MAX_ID: usize = 40;

/// What the catalog says.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Catalog {
    pub plugins: Vec<Plugin>,
}

/// A plugin in the catalog.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Plugin {
    /// A short name of lower-case letters, digits and hyphens, also its folder's.
    pub id: String,
    /// Its name and what it does, by language code (`tr`, `en`).
    pub name: BTreeMap<String, String>,
    #[serde(default)]
    pub description: BTreeMap<String, String>,
    pub version: String,
    pub license: String,
    /// Its source code (shown as a link).
    pub source: String,
    /// The program to start, relative to the version's folder.
    pub exe: String,
    /// Whether it follows Kabuk's look ([`Theme`]).
    #[serde(default)]
    pub theme: bool,
    /// Whether it can be Windows' default file manager: its program takes [`DEFAULT_ARG`]
    /// `on` or `off` and sets or gives back the folder registration itself.
    #[serde(default)]
    pub default_folders: bool,
    /// One zip per processor: `x64`, `arm64`.
    pub files: BTreeMap<String, FileRef>,
}

/// A zip to download.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct FileRef {
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

/// What `installed.json` says.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Installed {
    pub version: String,
    /// The program to start, relative to the version's folder.
    pub exe: String,
    /// Whether it follows Kabuk's look.
    #[serde(default)]
    pub theme: bool,
    /// Its name by language code, as the catalog gave it (the launcher shows it).
    #[serde(default)]
    pub name: BTreeMap<String, String>,
    /// Whether it can be Windows' default file manager ([`Plugin::default_folders`]).
    #[serde(default)]
    pub default_folders: bool,
}

impl Installed {
    /// Its name in `lang`, else in English, else `id`.
    pub fn name_in<'a>(&'a self, id: &'a str, lang: &str) -> &'a str {
        self.name
            .get(lang)
            .or_else(|| self.name.get("en"))
            .map_or(id, String::as_str)
    }
}

/// Why the catalog or a plugin in it is not taken.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CatalogError {
    #[error("the catalog is not valid JSON: {0}")]
    Json(String),
    #[error("plugin id {0:?} is not lower-case letters, digits and hyphens")]
    Id(String),
    #[error("plugin {0}: its program {1:?} is not a program inside its folder")]
    Exe(String, String),
    #[error("plugin {0}: {1:?} is not an https address")]
    Url(String, String),
    #[error("plugin {0}: {1:?} is not a SHA-256")]
    Sha256(String, String),
    #[error("plugin {0} is listed twice")]
    Twice(String),
}

/// Reads the catalog; a plugin that breaks a rule makes the whole catalog refused, as a
/// catalog that was tampered with should be.
pub fn parse_catalog(text: &str) -> Result<Catalog, CatalogError> {
    let catalog: Catalog = serde_json::from_str(text).map_err(|e| CatalogError::Json(e.to_string()))?;
    let mut seen = Vec::new();
    for p in &catalog.plugins {
        if !valid_id(&p.id) {
            return Err(CatalogError::Id(p.id.clone()));
        }
        if seen.contains(&&p.id) {
            return Err(CatalogError::Twice(p.id.clone()));
        }
        seen.push(&p.id);
        if !valid_exe(&p.exe) {
            return Err(CatalogError::Exe(p.id.clone(), p.exe.clone()));
        }
        for f in p.files.values() {
            if !f.url.starts_with("https://") {
                return Err(CatalogError::Url(p.id.clone(), f.url.clone()));
            }
            if !valid_sha256(&f.sha256) {
                return Err(CatalogError::Sha256(p.id.clone(), f.sha256.clone()));
            }
        }
    }
    Ok(catalog)
}

/// A plugin id: what may name a folder and nothing else.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// A program inside the plugin's folder: relative, no way out, an `.exe`.
pub fn valid_exe(exe: &str) -> bool {
    safe_relative(exe).is_some() && exe.to_ascii_lowercase().ends_with(".exe")
}

pub(crate) fn valid_sha256(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// `name` (a path inside a zip, or a plugin's program) as a relative path that stays in
/// the folder it is joined to: no drive, no root, no `..`. `None` otherwise.
pub fn safe_relative(name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    if name.is_empty() || name.starts_with('/') || name.contains(':') {
        return None;
    }
    let path = PathBuf::from(&name);
    path.components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        .then_some(path)
}

/// The plugin's name in `lang`, else in English, else its id.
pub fn name_in<'a>(p: &'a Plugin, lang: &str) -> &'a str {
    p.name
        .get(lang)
        .or_else(|| p.name.get("en"))
        .map_or(p.id.as_str(), String::as_str)
}

/// The plugin's description in `lang`, else in English, else nothing.
pub fn description_in<'a>(p: &'a Plugin, lang: &str) -> &'a str {
    p.description
        .get(lang)
        .or_else(|| p.description.get("en"))
        .map_or("", String::as_str)
}

/// Where a plugin stands against the catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    NotInstalled,
    Installed { version: String },
    Update { from: String, to: String },
}

/// `installed` (the version in use, if any) against the catalog's `listed` version.
pub fn standing(installed: Option<&str>, listed: &str) -> Standing {
    match installed {
        None => Standing::NotInstalled,
        Some(v) if crate::install::newer(v, listed) => Standing::Update {
            from: v.to_string(),
            to: listed.to_string(),
        },
        Some(v) => Standing::Installed { version: v.to_string() },
    }
}

/// `<state>\plugins`.
pub fn dir(state_dir: &Path) -> PathBuf {
    state_dir.join(DIR)
}

/// `<state>\plugins\<id>`.
pub fn plugin_dir(state_dir: &Path, id: &str) -> PathBuf {
    dir(state_dir).join(id)
}

/// `<state>\plugins\<id>\<version>`; the version is made a folder name (letters,
/// digits, dots, hyphens).
pub fn version_dir(state_dir: &Path, id: &str, version: &str) -> PathBuf {
    let v: String = version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    plugin_dir(state_dir, id).join(v.trim_matches('.'))
}

/// What `installed.json` of plugin `id` says; `None` when it is not installed (or its
/// file names a program outside its folder).
pub fn installed(state_dir: &Path, id: &str) -> Option<Installed> {
    if !valid_id(id) {
        return None;
    }
    let text = std::fs::read_to_string(plugin_dir(state_dir, id).join(INSTALLED_FILE)).ok()?;
    let i: Installed = serde_json::from_str(&text).ok()?;
    valid_exe(&i.exe).then_some(i)
}

/// Every installed plugin, by id.
pub fn installed_all(state_dir: &Path) -> Vec<(String, Installed)> {
    let mut out: Vec<(String, Installed)> = std::fs::read_dir(dir(state_dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            installed(state_dir, &id).map(|i| (id, i))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The program of an installed plugin.
pub fn program(state_dir: &Path, id: &str) -> Option<PathBuf> {
    let i = installed(state_dir, id)?;
    Some(version_dir(state_dir, id, &i.version).join(safe_relative(&i.exe)?))
}

/// The SHA-256 of what `reader` gives, in lower-case hexadecimal.
pub fn sha256_hex(mut reader: impl Read) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Why a zip was not installed.
#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("the download's SHA-256 is {found}, the catalog lists {listed}")]
    Sha256 { listed: String, found: String },
    #[error("the zip has no {0}")]
    NoProgram(String),
    #[error("the zip holds a path that leaves its folder: {0}")]
    Escape(String),
    #[error("the zip cannot be read: {0}")]
    Zip(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Installs the downloaded `zip` as `plugin`'s listed version: checks its SHA-256 against
/// `listed_sha256`, unpacks it into the version's folder (made new; one left by an
/// earlier try is cleared first), checks the program is there and only then writes
/// `installed.json`. The version in use before stays until that last step; older
/// versions than it are removed afterwards.
pub fn install_zip(
    state_dir: &Path,
    plugin: &Plugin,
    listed_sha256: &str,
    zip: &Path,
) -> Result<Installed, InstallError> {
    let found = sha256_hex(std::fs::File::open(zip)?)?;
    if !found.eq_ignore_ascii_case(listed_sha256) {
        return Err(InstallError::Sha256 {
            listed: listed_sha256.to_ascii_lowercase(),
            found,
        });
    }
    let target = version_dir(state_dir, &plugin.id, &plugin.version);
    if target.exists() {
        std::fs::remove_dir_all(&target)?;
    }
    std::fs::create_dir_all(&target)?;
    let unpacked = unpack(zip, &target).and_then(|()| {
        let exe = safe_relative(&plugin.exe).ok_or_else(|| InstallError::NoProgram(plugin.exe.clone()))?;
        if target.join(exe).is_file() {
            Ok(())
        } else {
            Err(InstallError::NoProgram(plugin.exe.clone()))
        }
    });
    if let Err(e) = unpacked {
        let _ = std::fs::remove_dir_all(&target);
        return Err(e);
    }
    let installed = Installed {
        version: plugin.version.clone(),
        exe: plugin.exe.clone(),
        theme: plugin.theme,
        name: plugin.name.clone(),
        default_folders: plugin.default_folders,
    };
    let text = serde_json::to_string_pretty(&installed).map_err(std::io::Error::other)?;
    crate::fsutil::write_atomic(&plugin_dir(state_dir, &plugin.id).join(INSTALLED_FILE), text.as_bytes())?;
    remove_other_versions(state_dir, &plugin.id, &target);
    Ok(installed)
}

/// Unpacks every entry of `zip` into `target`, refusing the whole zip when one entry
/// would land outside it.
fn unpack(zip: &Path, target: &Path) -> Result<(), InstallError> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip)?).map_err(|e| InstallError::Zip(e.to_string()))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| InstallError::Zip(e.to_string()))?;
        let name = entry.name().map_err(|e| InstallError::Zip(e.to_string()))?.to_string();
        let relative = safe_relative(&name).ok_or_else(|| InstallError::Escape(name.clone()))?;
        let out = target.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = std::fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut file)?;
    }
    Ok(())
}

/// Removes a plugin's version folders other than `keep` (one still running is left for
/// the next time).
fn remove_other_versions(state_dir: &Path, id: &str, keep: &Path) {
    for e in std::fs::read_dir(plugin_dir(state_dir, id))
        .into_iter()
        .flatten()
        .flatten()
    {
        let path = e.path();
        if path.is_dir() && path != keep {
            if let Err(err) = std::fs::remove_dir_all(&path) {
                tracing::info!(path = %path.display(), error = %err, "old plugin version not removed yet");
            }
        }
    }
}

/// Removes a plugin: its folder, every version in it.
pub fn remove(state_dir: &Path, id: &str) -> std::io::Result<()> {
    if !valid_id(id) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a plugin id"));
    }
    match std::fs::remove_dir_all(plugin_dir(state_dir, id)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// The look as plugins read it ([`THEME_FILE`]).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Theme {
    pub version: u32,
    /// The look's name (`rihtim`, `cam` …).
    pub look: String,
    /// `dark` or `light`, as now.
    pub mode: String,
    /// The accent in use, `#rrggbb`.
    pub accent: String,
    /// Every colour of the look, resolved for the mode and the accent, by the design's
    /// token names (`surf`, `fg-s`, `dim`, `accent-s`, `line-s`, `win-bg` …).
    pub tokens: BTreeMap<String, String>,
}

/// Writes `theme` to `<state>\plugin-theme.json` when it differs from what is there, so a
/// plugin that watches the file wakes only for a change. Whether it wrote.
pub fn write_theme(state_dir: &Path, theme: &Theme) -> std::io::Result<bool> {
    let path = state_dir.join(THEME_FILE);
    let text = serde_json::to_string_pretty(theme).map_err(std::io::Error::other)?;
    if std::fs::read_to_string(&path).is_ok_and(|now| now == text) {
        return Ok(false);
    }
    crate::fsutil::write_atomic(&path, text.as_bytes())?;
    Ok(true)
}

#[cfg(test)]
mod tests;
