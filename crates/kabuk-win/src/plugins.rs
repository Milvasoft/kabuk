//! Plugins on this machine (DECISIONS D111; the rules are [`kabuk_core::plugins`]): the
//! catalog asked of GitHub, a plugin downloaded and installed, an installed one started.
//! Nothing here runs unless the user asks for it (Settings › Plugins, the launcher).

use std::path::Path;
use std::time::Duration;

use kabuk_core::plugins::{self, Catalog, Installed, Plugin, CATALOG_URL, THEME_ENV, THEME_FILE};

/// How long the catalog may take.
const CATALOG_TIMEOUT: Duration = Duration::from_secs(15);
/// How long each step of a download may take (it may take minutes in all).
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);
/// Another catalog for testing: an https address or a file (`KABUK_PLUGINS_CATALOG`).
const CATALOG_ENV: &str = "KABUK_PLUGINS_CATALOG";

/// Kabuk's catalog of plugins, from GitHub (or the one [`CATALOG_ENV`] names). The
/// reason in words for the log and the page when it cannot be had.
pub fn catalog() -> Result<Catalog, String> {
    let source = std::env::var(CATALOG_ENV).ok().filter(|s| !s.is_empty());
    let text = match source.as_deref() {
        Some(file) if !file.starts_with("https://") => std::fs::read_to_string(file).map_err(|e| e.to_string())?,
        other => {
            let url = other.unwrap_or(CATALOG_URL);
            let r = crate::http::send(url, &[], None, CATALOG_TIMEOUT).map_err(|e| e.to_string())?;
            if r.status != 200 {
                return Err(format!("GitHub answered {}", r.status));
            }
            r.body
        }
    };
    plugins::parse_catalog(&text).map_err(|e| e.to_string())
}

/// Downloads and installs `plugin` for this processor; `progress` hears the bytes so far
/// and the whole (0 when the catalog gives no size).
pub fn install(state_dir: &Path, plugin: &Plugin, progress: &mut dyn FnMut(u64, u64)) -> Result<Installed, String> {
    let file = plugin
        .files
        .get(plugins::ARCH)
        .ok_or_else(|| format!("{} has no build for {}", plugin.id, plugins::ARCH))?;
    let dir = plugins::dir(state_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let zip = dir.join(format!(".download-{}.zip", plugin.id));
    let max = if file.size > 0 {
        file.size
    } else {
        plugins::MAX_DOWNLOAD
    };
    tracing::info!(id = %plugin.id, version = %plugin.version, "plugin download started");
    crate::http::download(&file.url, &zip, max, DOWNLOAD_TIMEOUT, &mut |got| {
        progress(got, file.size)
    })
    .map_err(|e| e.to_string())?;
    let installed = plugins::install_zip(state_dir, plugin, &file.sha256, &zip).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&zip);
    match &installed {
        Ok(i) => tracing::info!(id = %plugin.id, version = %i.version, "plugin installed"),
        Err(e) => tracing::warn!(id = %plugin.id, error = %e, "plugin not installed"),
    }
    installed
}

/// How long a plugin's program may take to set or give back the default file manager.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);

/// Whether installed plugin `id` is Windows' default file manager now: the user's folder
/// command starts its program.
pub fn is_default(state_dir: &Path, id: &str) -> bool {
    let Some(program) = plugins::program(state_dir, id) else {
        return false;
    };
    crate::registry::read_text(plugins::FOLDER_OPEN_KEY, "").is_some_and(|c| plugins::command_starts(&c, &program))
}

/// Makes installed plugin `id` Windows' default file manager (`on`) or gives that back to
/// File Explorer: its own program does it (`--kabuk-default on|off`), so whatever it
/// registers it also takes back.
pub fn set_default(state_dir: &Path, id: &str, on: bool) -> std::io::Result<()> {
    let mut child = command(state_dir, id)?
        .args([plugins::DEFAULT_ARG, if on { "on" } else { "off" }])
        .spawn()?;
    let until = std::time::Instant::now() + DEFAULT_TIMEOUT;
    loop {
        if let Some(status) = child.try_wait()? {
            if status.success() {
                tracing::info!(id, on, "default file manager set");
                return Ok(());
            }
            return Err(std::io::Error::other(format!("the plugin answered {status}")));
        }
        if std::time::Instant::now() >= until {
            let _ = child.kill();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "the plugin did not finish",
            ));
        }
        std::thread::sleep(DEFAULT_WAIT);
    }
}

/// How often `set_default` looks whether the plugin's program is done.
const DEFAULT_WAIT: Duration = Duration::from_millis(50);

/// Starts installed plugin `id` in its own folder, with [`THEME_ENV`] naming Kabuk's look
/// for plugins.
pub fn start(state_dir: &Path, id: &str) -> std::io::Result<()> {
    command(state_dir, id)?.spawn()?;
    tracing::info!(id, "plugin started");
    Ok(())
}

/// How installed plugin `id` is started: its program, in its folder, with [`THEME_ENV`].
fn command(state_dir: &Path, id: &str) -> std::io::Result<std::process::Command> {
    let program = plugins::program(state_dir, id)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "the plugin is not installed"))?;
    let folder = program.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut c = std::process::Command::new(&program);
    c.current_dir(folder).env(THEME_ENV, state_dir.join(THEME_FILE));
    Ok(c)
}

#[cfg(test)]
mod tests {
    //! Edge cases: a catalog from a file (the testing switch); a plugin that is not
    //! installed is not started; an installed one is started in its folder with the
    //! theme's file named (cmd.exe stands in for its program and writes what it got).
    use super::*;

    #[test]
    fn a_plugin_that_is_not_installed_is_not_started() {
        let state = tempfile::tempdir().unwrap();
        assert_eq!(
            start(state.path(), "files").unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
    }

    #[test]
    fn an_installed_plugin_starts_in_its_folder_with_the_theme_named() {
        let state = tempfile::tempdir().unwrap();
        let version = plugins::version_dir(state.path(), "probe", "1.0.0");
        std::fs::create_dir_all(&version).unwrap();
        // cmd.exe stands in for a plugin's program: it writes where it runs and what it was told.
        let cmd = crate::system::system_dir().join("cmd.exe");
        std::fs::copy(&cmd, version.join("probe.exe")).unwrap();
        let installed = r#"{"version":"1.0.0","exe":"probe.exe","theme":true}"#;
        std::fs::write(
            plugins::plugin_dir(state.path(), "probe").join(plugins::INSTALLED_FILE),
            installed,
        )
        .unwrap();
        let out = state.path().join("out.txt");
        use std::os::windows::process::CommandExt;
        // cmd.exe reads its line as written; Rust's own quoting would hide the quotes from it.
        let status = command(state.path(), "probe")
            .unwrap()
            .raw_arg(format!(
                "/c cd > \"{}\" & echo %{THEME_ENV}%>> \"{}\"",
                out.display(),
                out.display()
            ))
            .status()
            .unwrap();
        assert!(status.success());
        let got = std::fs::read_to_string(&out).unwrap();
        assert!(
            got.lines()
                .next()
                .unwrap()
                .trim()
                .eq_ignore_ascii_case(&version.display().to_string()),
            "{got}"
        );
        assert!(got.contains(THEME_FILE), "{got}");
    }

    #[test]
    fn a_catalog_can_come_from_a_file_for_testing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("plugins.json");
        std::fs::write(&file, r#"{"plugins":[]}"#).unwrap();
        // SAFETY: only this test reads the variable.
        unsafe { std::env::set_var(CATALOG_ENV, &file) };
        assert_eq!(catalog().unwrap().plugins.len(), 0);
        // SAFETY: as above.
        unsafe { std::env::remove_var(CATALOG_ENV) };
    }
}
