//! Settings › Plugins (DECISIONS D111): the installed plugins, Kabuk's catalog when the
//! user asks for it, and installing, updating, opening and removing.
//!
//! - `{"op":"plugins"}` → the page's list (`{"op":"plugins","items":[…],"fetched":…,"busy":…,"error":…}`);
//!   nothing is asked of the network.
//! - `{"op":"plugins-catalog"}` asks GitHub for the catalog on a thread of its own and
//!   sends the list again when it has it (or why not, in `error`).
//! - `{"op":"plugin-install","id":…}` downloads and installs a plugin of the catalog on a
//!   thread, sending `{"op":"plugin-progress","id":…,"got":…,"total":…}` on the way and the
//!   list at the end; `plugin-remove`, `plugin-open` and `plugin-source` (the catalog's
//!   GitHub page of the plugin) act at once.
//! - `{"op":"plugin-default","id":…,"on":…}` makes a plugin that can be the default file
//!   manager the default, or gives that back to File Explorer; a plugin that is the default
//!   gives it back before it is removed.

use std::sync::{Arc, Mutex};

use kabuk_core::plugins::{self, Catalog, Standing};
use serde_json::{json, Value};

/// What the page's list knows besides the disk: the catalog once asked for, the plugin
/// being installed, the last thing that went wrong.
#[derive(Clone, Default)]
pub struct Shelf(Arc<Mutex<ShelfInner>>);

#[derive(Default)]
struct ShelfInner {
    catalog: Option<Catalog>,
    busy: Option<String>,
    error: Option<String>,
}

impl Shelf {
    fn with<T>(&self, f: impl FnOnce(&mut ShelfInner) -> T) -> Option<T> {
        self.0.lock().ok().map(|mut s| f(&mut s))
    }
}

/// The page's list: every plugin of the catalog (when asked for) and every installed one,
/// in `lang`.
fn list(state_dir: &std::path::Path, shelf: &Shelf, lang: &str) -> Value {
    let installed = plugins::installed_all(state_dir);
    let (catalog, busy, error) = shelf
        .with(|s| (s.catalog.clone(), s.busy.clone(), s.error.clone()))
        .unwrap_or_default();
    let mut items: Vec<Value> = Vec::new();
    for p in catalog.iter().flat_map(|c| c.plugins.iter()) {
        let mine = installed
            .iter()
            .find(|(id, _)| *id == p.id)
            .map(|(_, i)| i.version.as_str());
        let (standing, version) = match plugins::standing(mine, &p.version) {
            Standing::NotInstalled => ("not-installed", None),
            Standing::Installed { version } => ("installed", Some(version)),
            Standing::Update { from, .. } => ("update", Some(from)),
        };
        items.push(json!({
            "id": p.id,
            "name": plugins::name_in(p, lang),
            "description": plugins::description_in(p, lang),
            "license": p.license,
            "source": p.source,
            "listed": p.version,
            "installed": version,
            "standing": standing,
            "theme": p.theme,
            "for_this_pc": p.files.contains_key(plugins::ARCH),
            "size": p.files.get(plugins::ARCH).map_or(0, |f| f.size),
            "can_default": p.default_folders && mine.is_some(),
            "is_default": mine.is_some() && p.default_folders && kabuk_win::plugins::is_default(state_dir, &p.id),
        }));
    }
    // Installed but not (or not yet) in the catalog shown.
    for (id, i) in &installed {
        if !items.iter().any(|v| v["id"] == json!(id)) {
            items.push(json!({
                "id": id, "name": id, "description": "", "license": "", "source": "",
                "listed": null, "installed": i.version, "standing": "installed", "theme": i.theme,
                "for_this_pc": true, "size": 0, "can_default": i.default_folders,
                "is_default": i.default_folders && kabuk_win::plugins::is_default(state_dir, id),
            }));
        }
    }
    json!({ "op": "plugins", "items": items, "fetched": catalog.is_some(), "busy": busy, "error": error })
}

impl super::bridge::Bridge {
    fn lang(&self) -> &'static str {
        if kabuk_win::system::i18n(Some(&self.state_config())).lang() == kabuk_i18n::Lang::Tr {
            "tr"
        } else {
            "en"
        }
    }

    /// The Plugins page's messages; `None` for an op that is not one of them.
    pub fn plugins_message(&self, op: &str, m: &Value) -> Option<Value> {
        // The Microsoft Store's copy installs no programs from elsewhere (DECISIONS D111, as D89).
        if kabuk_win::package::is_packaged() && matches!(op, "plugins-catalog" | "plugin-install") {
            tracing::info!(op, "plugins are not offered in the Store's copy");
            return Some(
                json!({ "op": "plugins", "items": [], "fetched": false, "busy": null, "error": null, "store": true }),
            );
        }
        let state_dir = self.state_dir.clone();
        let lang = self.lang();
        match op {
            "plugins" => Some(list(&state_dir, &self.plugins, lang)),
            "plugins-catalog" => {
                let (shelf, outbox) = (self.plugins.clone(), self.outbox.clone());
                std::thread::spawn(move || {
                    let got = kabuk_win::plugins::catalog();
                    if let Err(e) = &got {
                        tracing::warn!(error = %e, "plugin catalog not read");
                    }
                    shelf.with(|s| match got {
                        Ok(c) => {
                            s.catalog = Some(c);
                            s.error = None;
                        }
                        Err(e) => s.error = Some(e),
                    });
                    outbox(list(&state_dir, &shelf, lang).to_string());
                });
                Some(json!({ "op": "plugins-catalog", "started": true }))
            }
            "plugin-install" => {
                let id = m.get("id")?.as_str()?.to_string();
                let plugin = self
                    .plugins
                    .with(|s| {
                        s.catalog
                            .as_ref()
                            .and_then(|c| c.plugins.iter().find(|p| p.id == id).cloned())
                    })
                    .flatten()?;
                // One at a time: a second click while one is coming is answered with the list.
                let free = self
                    .plugins
                    .with(|s| {
                        let free = s.busy.is_none();
                        if free {
                            s.busy = Some(id.clone());
                        }
                        free
                    })
                    .unwrap_or(false);
                if !free {
                    return Some(list(&state_dir, &self.plugins, lang));
                }
                let (shelf, outbox, dir) = (self.plugins.clone(), self.outbox.clone(), state_dir.clone());
                std::thread::spawn(move || {
                    let mut last = 0u64;
                    let done = kabuk_win::plugins::install(&dir, &plugin, &mut |got, total| {
                        // A word to the page every megabyte, not every chunk.
                        if got - last >= PROGRESS_STEP || got == total {
                            last = got;
                            outbox(
                                json!({ "op": "plugin-progress", "id": plugin.id, "got": got, "total": total })
                                    .to_string(),
                            );
                        }
                    });
                    shelf.with(|s| {
                        s.busy = None;
                        s.error = done.err();
                    });
                    outbox(list(&dir, &shelf, lang).to_string());
                });
                Some(list(&state_dir, &self.plugins, lang))
            }
            "plugin-default" => {
                let id = m.get("id")?.as_str()?;
                let on = m.get("on")?.as_bool()?;
                if let Err(e) = kabuk_win::plugins::set_default(&state_dir, id, on) {
                    tracing::warn!(id, on, error = %e, "default file manager not set");
                    self.plugins.with(|s| s.error = Some(e.to_string()));
                } else {
                    self.plugins.with(|s| s.error = None);
                }
                Some(list(&state_dir, &self.plugins, lang))
            }
            "plugin-remove" => {
                let id = m.get("id")?.as_str()?;
                // A default file manager gives folders back to File Explorer first: removed while
                // still registered, Windows could open no folder at all.
                if kabuk_win::plugins::is_default(&state_dir, id) {
                    if let Err(e) = kabuk_win::plugins::set_default(&state_dir, id, false) {
                        tracing::warn!(id, error = %e, "plugin not removed: still the default file manager");
                        self.plugins.with(|s| s.error = Some(e.to_string()));
                        return Some(list(&state_dir, &self.plugins, lang));
                    }
                }
                match plugins::remove(&state_dir, id) {
                    Ok(()) => tracing::info!(id, "plugin removed"),
                    Err(e) => {
                        tracing::warn!(id, error = %e, "plugin not removed");
                        self.plugins.with(|s| s.error = Some(e.to_string()));
                    }
                }
                Some(list(&state_dir, &self.plugins, lang))
            }
            "plugin-source" => {
                // Only a catalog plugin's own GitHub page, never an address from the message.
                let id = m.get("id")?.as_str()?;
                let source = self
                    .plugins
                    .with(|s| {
                        s.catalog
                            .as_ref()
                            .and_then(|c| c.plugins.iter().find(|p| p.id == id).map(|p| p.source.clone()))
                    })
                    .flatten()
                    .filter(|u| u.starts_with("https://github.com/"))?;
                let opened = kabuk_win::shellitems::open(&source)
                    .map_err(|e| tracing::warn!(id, error = %e, "plugin source not opened"))
                    .is_ok();
                Some(json!({ "op": "plugin-source", "id": id, "opened": opened }))
            }
            "plugin-open" => {
                let id = m.get("id")?.as_str()?;
                let opened = kabuk_win::plugins::start(&state_dir, id)
                    .map_err(|e| tracing::warn!(id, error = %e, "plugin not started"))
                    .is_ok();
                Some(json!({ "op": "plugin-open", "id": id, "opened": opened }))
            }
            _ => None,
        }
    }
}

/// How many bytes pass between two progress messages.
const PROGRESS_STEP: u64 = 1024 * 1024;

#[cfg(test)]
mod tests {
    //! Edge cases: nothing installed and no catalog asked for gives an empty list; an
    //! installed plugin is listed without the catalog; with it, its standing against the
    //! listed version, its name in the language, whether it is built for this PC.
    use super::*;

    fn catalog(version: &str) -> Catalog {
        plugins::parse_catalog(&format!(
            r#"{{"plugins":[{{"id":"files","name":{{"tr":"Dosya yöneticisi","en":"File manager"}},
            "version":"{version}","license":"MIT","source":"https://github.com/Milvasoft/rustyfiles",
            "exe":"rustyfiles.exe","theme":true,"default_folders":true,
            "files":{{"x64":{{"url":"https://x/y.zip","sha256":"{sha}"}}}}}}]}}"#,
            sha = "0".repeat(64)
        ))
        .unwrap()
    }

    fn install_fake(state: &std::path::Path, version: &str) {
        let dir = plugins::plugin_dir(state, "files");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(plugins::INSTALLED_FILE),
            format!(r#"{{"version":"{version}","exe":"rustyfiles.exe","theme":true}}"#),
        )
        .unwrap();
    }

    #[test]
    fn the_list_shows_what_is_installed_and_what_the_catalog_offers() {
        let state = tempfile::tempdir().unwrap();
        let shelf = Shelf::default();
        let empty = list(state.path(), &shelf, "tr");
        assert_eq!(
            (empty["items"].as_array().unwrap().len(), &empty["fetched"]),
            (0, &json!(false))
        );

        install_fake(state.path(), "1.0.0");
        let local = list(state.path(), &shelf, "tr");
        assert_eq!(local["items"][0]["installed"], "1.0.0");
        assert_eq!(local["items"][0]["standing"], "installed");

        shelf.with(|s| s.catalog = Some(catalog("1.2.1")));
        let offered = list(state.path(), &shelf, "tr");
        let item = &offered["items"][0];
        assert_eq!(offered["items"].as_array().unwrap().len(), 1, "listed once");
        assert_eq!(
            (item["name"].as_str(), item["standing"].as_str()),
            (Some("Dosya yöneticisi"), Some("update"))
        );
        assert_eq!(item["for_this_pc"], json!(plugins::ARCH == "x64"));
        assert_eq!(
            (&item["can_default"], &item["is_default"]),
            (&json!(true), &json!(false)),
            "installed, not the default"
        );
        assert_eq!(list(state.path(), &shelf, "en")["items"][0]["name"], "File manager");

        plugins::remove(state.path(), "files").unwrap();
        assert_eq!(
            list(state.path(), &shelf, "tr")["items"][0]["standing"],
            "not-installed"
        );
    }
}
