//! Every look with its colours resolved in dark and light mode, and its name in both
//! languages, as JSON on standard output: what a plugin carries to offer Kabuk's looks
//! when Kabuk is not running (DECISIONS D111; the file manager's `kabuk_looks.json`).
//!
//!   cargo run -q -p kabuk-theme --example plugin_looks > kabuk_looks.json

use std::collections::BTreeMap;

use kabuk_theme::resolve::resolve;
use kabuk_theme::Mode;

/// The looks' codes, in the design page's order (`k` was never a look).
const CODES: &str = "abcdefghijlm";

/// `looks-<code> = <name>` lines of a translation file.
fn names(file: &str) -> BTreeMap<String, String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../locales/design")
        .join(file);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(" = ")?;
            let code = k.trim().strip_prefix("looks-")?;
            (code.len() == 1).then(|| (code.to_string(), v.trim().to_string()))
        })
        .collect()
}

fn tokens(code: &str, mode: Mode) -> BTreeMap<String, String> {
    resolve(code, mode, None)
        .unwrap_or_else(|| panic!("look {code} does not resolve"))
        .tokens
        .entries()
        .into_iter()
        .collect()
}

fn main() {
    let (tr, en) = (names("tr.ftl"), names("en.ftl"));
    let looks: Vec<serde_json::Value> = CODES
        .chars()
        .map(|c| c.to_string())
        .map(|code| {
            serde_json::json!({
                "code": code,
                "name": { "tr": tr.get(&code), "en": en.get(&code) },
                "dark": tokens(&code, Mode::Dark),
                "light": tokens(&code, Mode::Light),
            })
        })
        .collect();
    let out = serde_json::json!({ "version": 1, "looks": looks });
    println!("{}", serde_json::to_string_pretty(&out).expect("JSON"));
}
