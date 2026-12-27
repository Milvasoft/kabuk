//! Reads the snippets of an installed espanso, from its documented match file format:
//! <https://espanso.org/docs/matches/basics/>. What Kabuk does not do (scripts, forms,
//! pictures, other variables) is skipped and told, never half done.

use std::path::{Path, PathBuf};

use kabuk_i18n::I18n;
use yaml_rust2::{Yaml, YamlLoader};

use super::text::{clipboard_placeholder, date_placeholder, known_format};
use crate::config::Snippet;

/// The keys of a match that change nothing Kabuk does.
const HARMLESS: [&str; 5] = ["label", "description", "search_terms", "comment", "force_mode"];
const UNDERSTOOD: [&str; 6] = ["trigger", "triggers", "replace", "word", "propagate_case", "vars"];
const EXTENSION: &str = "yml";

/// A match Kabuk leaves out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// Empty when it has none.
    pub trigger: String,
    /// What Kabuk does not do, for the log.
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Read {
    pub snippets: Vec<Snippet>,
    pub skipped: Vec<Skipped>,
}

/// Where espanso keeps its match files, under `%APPDATA%`.
pub fn folder(app_data: &Path) -> PathBuf {
    app_data.join("espanso").join("match")
}

/// The snippets of every match file in `folder` (not its subfolders), files by name. A file
/// that cannot be read is logged and left out; no folder gives none.
pub fn load(folder: &Path, i18n: &I18n) -> Vec<Snippet> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        tracing::info!(folder = %folder.display(), "no espanso snippets to import");
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION)))
        .collect();
    files.sort();
    let mut all = Vec::new();
    for file in files {
        let read = std::fs::read_to_string(&file)
            .map_err(|e| e.to_string())
            .and_then(|text| read(&text, i18n));
        match read {
            Ok(r) => {
                for s in &r.skipped {
                    tracing::info!(file = %file.display(), trigger = %s.trigger, why = %s.why, "espanso snippet skipped");
                }
                tracing::info!(file = %file.display(), snippets = r.snippets.len(), "espanso snippets imported");
                all.extend(r.snippets);
            }
            Err(e) => tracing::warn!(file = %file.display(), error = %e, "espanso file not read"),
        }
    }
    all
}

/// The user's own snippets, then the imported ones whose trigger is not taken yet.
pub fn merged(own: &[Snippet], imported: Vec<Snippet>) -> Vec<Snippet> {
    let mut all = own.to_vec();
    for s in imported {
        if !all.iter().any(|a| a.trigger == s.trigger) {
            all.push(s);
        }
    }
    all
}

/// The snippets of one match file's text; the error when it is not YAML.
pub fn read(text: &str, i18n: &I18n) -> Result<Read, String> {
    let documents = YamlLoader::load_from_str(text).map_err(|e| e.to_string())?;
    let mut out = Read::default();
    for d in &documents {
        for m in d["matches"].as_vec().into_iter().flatten() {
            let triggers = triggers(m);
            match one(m, &d["global_vars"], i18n) {
                Ok(s) if !triggers.is_empty() => out
                    .snippets
                    .extend(triggers.into_iter().map(|trigger| Snippet { trigger, ..s.clone() })),
                Ok(_) => out.skipped.push(Skipped {
                    trigger: String::new(),
                    why: "no trigger".into(),
                }),
                Err(why) => out.skipped.push(Skipped {
                    trigger: triggers.join(", "),
                    why,
                }),
            }
        }
    }
    Ok(out)
}

/// The triggers of a match that can be typed.
fn triggers(m: &Yaml) -> Vec<String> {
    let several = m["triggers"].as_vec().into_iter().flatten().filter_map(Yaml::as_str);
    m["trigger"]
        .as_str()
        .into_iter()
        .chain(several)
        .filter(|t| !t.trim().is_empty() && !t.contains(char::is_control))
        .map(str::to_string)
        .collect()
}

/// A match as a snippet, its trigger left empty; or what Kabuk does not do.
fn one(m: &Yaml, global: &Yaml, i18n: &I18n) -> Result<Snippet, String> {
    let keys = m.as_hash().ok_or("not a match")?.keys().filter_map(Yaml::as_str);
    if let Some(k) = keys
        .into_iter()
        .find(|k| !UNDERSTOOD.contains(k) && !HARMLESS.contains(k))
    {
        return Err(format!("`{k}` is not supported"));
    }
    let replace = m["replace"].as_str().ok_or("no text to replace it with")?;
    let text = with_kabuks_placeholders(replace, |name| variable(name, &m["vars"], global, i18n))?;
    if text.is_empty() {
        return Err("no text to replace it with".into());
    }
    Ok(Snippet {
        trigger: String::new(),
        text,
        word: m["word"].as_bool().unwrap_or(false),
        propagate_case: m["propagate_case"].as_bool().unwrap_or(false),
    })
}

/// `text` with each `{{name}}` replaced by what `value` gives for it.
fn with_kabuks_placeholders(text: &str, value: impl Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let mut out = String::new();
    let mut left = text;
    while let Some((before, rest)) = left.split_once("{{") {
        let (name, after) = rest.split_once("}}").ok_or("a variable is not closed")?;
        out.push_str(before);
        out.push_str(&value(name.trim())?);
        left = after;
    }
    out.push_str(left);
    Ok(out)
}

/// Kabuk's placeholder for the variable `name`, looked for in the match, then the file.
fn variable(name: &str, own: &Yaml, global: &Yaml, i18n: &I18n) -> Result<String, String> {
    let v = [own, global]
        .into_iter()
        .filter_map(Yaml::as_vec)
        .flatten()
        .find(|v| v["name"].as_str() == Some(name))
        .ok_or_else(|| format!("variable `{name}` is not known"))?;
    let params = &v["params"];
    match v["type"].as_str() {
        Some("clipboard") => Ok(clipboard_placeholder()),
        Some("date") => {
            let mut keys = params.as_hash().into_iter().flat_map(|h| h.keys());
            if let Some(k) = keys.find_map(|k| k.as_str().filter(|k| *k != "format")) {
                return Err(format!("a date's `{k}` is not supported"));
            }
            let format = params["format"].as_str().ok_or("a date without a format")?;
            if format.contains('}') || !known_format(format, i18n) {
                return Err(format!("date format `{format}` is not supported"));
            }
            Ok(date_placeholder(format))
        }
        other => Err(format!(
            "variables of type `{}` are not supported",
            other.unwrap_or("?")
        )),
    }
}

#[cfg(test)]
mod tests {
    //! The sample files are in `testdata/espanso`. Edge cases: one trigger and several;
    //! dates and the clipboard, from the match and the file; every kind of match Kabuk does
    //! not do; text in braces that is no variable; a file that is not YAML, an empty one,
    //! one without matches, one of another kind in the folder; no folder; a trigger the
    //! user has already.
    use super::*;
    use kabuk_i18n::Lang;

    fn samples() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join("espanso")
    }

    fn sample(name: &str) -> Result<Read, String> {
        let text = std::fs::read_to_string(samples().join(name)).unwrap();
        read(&text, &I18n::new(Lang::En))
    }

    fn snippet(trigger: &str, text: &str) -> Snippet {
        Snippet {
            trigger: trigger.into(),
            text: text.into(),
            ..Snippet::default()
        }
    }

    #[test]
    fn plain_matches_are_read() {
        let r = sample("base.yml").unwrap();
        assert_eq!(r.skipped, []);
        assert_eq!(
            r.snippets,
            [
                snippet(":espanso", "Hi there!"),
                snippet(":adres", "Örnek Sokak 5\nİzmir\n"),
                Snippet {
                    word: true,
                    ..snippet("brb", "be right back")
                },
                Snippet {
                    propagate_case: true,
                    ..snippet("alh", "although")
                },
                snippet(":hi", "Hello $|$!"),
                snippet(":hello", "Hello $|$!"),
                snippet(":now", "It's {{date:%H:%M}}"),
                snippet(":copy", "<{{clipboard}}> {{date:%d/%m/%Y}}"),
            ]
        );
    }

    #[test]
    fn what_kabuk_does_not_do_is_skipped_and_told() {
        let r = sample("unsupported.yml").unwrap();
        assert_eq!(r.snippets, [snippet(":kept", "still here")]);
        let told: Vec<(&str, &str)> = r.skipped.iter().map(|s| (s.trigger.as_str(), s.why.as_str())).collect();
        assert_eq!(
            told,
            [
                (":ip", "variables of type `shell` are not supported"),
                (":form", "`form` is not supported"),
                (":cat", "`image_path` is not supported"),
                ("", "`regex` is not supported"),
                (":tomorrow", "a date's `offset` is not supported"),
                (":week", "date format `%U` is not supported"),
                (":braces", "variable `date` is not known"),
                (":open", "a variable is not closed"),
                (":nothing", "no text to replace it with"),
                (":empty", "no text to replace it with"),
                ("", "no trigger"),
                ("", "not a match"),
            ]
        );
    }

    #[test]
    fn a_file_without_matches_gives_none() {
        let i18n = I18n::new(Lang::En);
        for text in ["", "matches:\n", "imports:\n  - a.yml\n", "just text", "matches: 5"] {
            assert_eq!(read(text, &i18n), Ok(Read::default()), "{text:?}");
        }
        assert!(sample("broken.yml").is_err());
    }

    #[test]
    fn every_file_of_the_folder_is_read() {
        let i18n = I18n::new(Lang::En);
        let all = load(&samples(), &i18n);
        // The broken file and the one that is no `.yml` are left out.
        assert_eq!(all.len(), 9);
        assert!(all.iter().all(|s| s.trigger != ":other"));
        assert_eq!(load(&samples().join("missing"), &i18n), []);
        assert!(folder(Path::new("C:/a")).ends_with("espanso/match"));
    }

    #[test]
    fn the_users_own_snippets_come_first() {
        let own = [snippet(":a", "mine")];
        let all = merged(
            &own,
            vec![snippet(":a", "theirs"), snippet(":b", "b"), snippet(":b", "again")],
        );
        assert_eq!(all, [snippet(":a", "mine"), snippet(":b", "b")]);
    }
}
