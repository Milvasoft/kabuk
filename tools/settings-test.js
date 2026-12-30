// The settings page end to end without WebView2 (docs/PLAN.md M8): the page runs in
// Playwright's Chromium, its messages go to the real Rust bridge
// (apps/kabuk-settings/examples/bridge_stdio.rs) and the settings land in a temporary
// kabuk.toml, which the checks read back.
//
//   node tools/settings-test.js [--shots <dir>]
//
// Needs `cargo build -p kabuk-settings --example bridge_stdio` first (tools/check.ps1
// does it). With --shots every page is also saved as <dir>/<page>.png. KABUK_TEST_BROWSER=chrome
// takes the Chrome that is installed instead of Playwright's own.
//
// Checked: all 15 pages render without script errors; every choice, switch and chip on
// every page writes a value the bridge accepts; the main settings land in the file as
// TOML; the custom dimming delay refuses below 10 s, above 60 min and an empty value
// and saves a valid one; a shortcut is recorded from the keyboard; a window rule is
// added with every field, refused under the field at fault, edited in place, filled from
// an open window and removed; every control on every page has a name for screen readers
// and every part the page's clicks reach is a control; switching the language rewords the
// page; the Create tab makes a
// wallpaper with a local stand-in for Ollama (the first answer too bright and sent back,
// the second kept and applied), and an API key typed in is stored in Windows Credential
// Manager and in no file or log, then removed. PLAN M19: a change is answered with only
// what it changed; search finds a setting by its label, hint or page and opens it; the
// settings file is exported, imported (a refused one not taken) and reset behind a
// confirmation, each undone from kabuk.toml.bak; the gallery shows placeholders until its
// previews come; a rule's monitor is one of the connected ones;
// workspace names by number and Kabuk's do not disturb (PLAN M19 U20).
"use strict";
const fs = require("fs");
const os = require("os");
const path = require("path");
const readline = require("readline");
const { spawn } = require("child_process");
const http = require("http");
const { chromium } = require("playwright");

const root = path.resolve(__dirname, "..");
const exe = path.join(root, "target", "debug", "examples", "bridge_stdio.exe");
const ORIGIN = "https://kabuk.settings/";
const PAGES = ["look", "wall", "saver", "bar", "windows", "desktops", "rules", "game", "launcher", "capture", "expansion", "keys", "lang", "oled", "plugins", "about"];
const TIMEOUT = 5000;
// Creating a wallpaper asks the model twice and checks each answer on the GPU.
const CREATE_TIMEOUT = 120000;
const SAMPLE_TOML = 'name = "Yavaş kurdeleler"\nauthor = "test"\nversion = 1\ntokens = ["accent"]\n';
const SAMPLE_HLSL = "float3 wall(float2 px)\n{\n    float2 uv = px / resolution.y;\n    float d = abs(uv.y - 0.5 - 0.18 * sin(uv.x * 1.3 + time * 0.2));\n    return tok_accent * (0.002 / (d + 0.002)) * 0.3;\n}\n";
const BRIGHT_HLSL = "float3 wall(float2 px)\n{\n    return float3(1, 1, 1) * step(0.7, frac(px.x / resolution.x + time * 0.05));\n}\n";
const KEY = "sk-ant-kabuk-settings-test-5d1f0c";

/** A stand-in for Ollama: its model list, and answers to /api/chat in turn. */
function fakeOllama(answers) {
  const seen = [];
  const server = http.createServer((req, res) => {
    let body = "";
    req.on("data", (c) => { body += c; });
    req.on("end", () => {
      seen.push({ url: req.url, body });
      res.setHeader("Content-Type", "application/json");
      if (req.url === "/api/tags") return res.end(JSON.stringify({ models: [{ name: "llama3:8b" }, { name: "test-coder:7b" }] }));
      const content = answers[Math.min(seen.filter((r) => r.url === "/api/chat").length - 1, answers.length - 1)];
      res.end(JSON.stringify({ message: { role: "assistant", content }, done: true }));
    });
  });
  return new Promise((ok) => server.listen(0, "127.0.0.1", () => ok({ server, seen, port: server.address().port })));
}

/** Every file under `dir` that holds `text`. */
function filesHolding(dir, text) {
  const found = [];
  const walk = (d) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const f = path.join(d, e.name);
      if (e.isDirectory()) walk(f);
      else if (fs.readFileSync(f).includes(text)) found.push(f);
    }
  };
  walk(dir);
  return found;
}

function arg(name) {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : null;
}

const MIME = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".svg": "image/svg+xml", ".ttf": "font/ttf" };
let failures = 0;
function check(ok, what) {
  if (ok) console.log(`ok    ${what}`);
  else { console.log(`FAIL  ${what}`); failures++; }
}

async function main() {
  const shots = arg("shots");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "kabuk-settings-"));
  const config = path.join(dir, "kabuk.toml");
  fs.writeFileSync(config, "schema = 1\n# the user's own comment\n[language]\nlanguage = \"tr\"\n");
  const res = path.join(dir, "res");
  // DECISIONS D111: the plugin catalog from a file, so the test never goes online.
  const pluginCatalog = path.join(dir, "plugins.json");
  fs.writeFileSync(pluginCatalog, JSON.stringify({ plugins: [{
    id: "files", name: { tr: "Dosya yöneticisi", en: "File manager" }, description: { tr: "Sekmeler ve önizlemeler" },
    version: "1.2.1", license: "MIT", source: "https://github.com/Milvasoft/rustyfiles", exe: "rustyfiles.exe", theme: true, default_folders: true,
    files: { x64: { url: "https://github.com/Milvasoft/rustyfiles/releases/download/x/y.zip", sha256: "0".repeat(64), size: 57093013 } },
  }] }));
  process.env.KABUK_PLUGINS_CATALOG = pluginCatalog;
  const bridge = spawn(exe, ["--config", config, "--state-dir", dir, "--resources", res], { stdio: ["pipe", "pipe", "inherit"] });
  const lines = readline.createInterface({ input: bridge.stdout });
  // Wait for the resources to be written: the first answer.
  const first = new Promise((ok) => lines.once("line", ok));
  bridge.stdin.write('{"op":"info"}\n');
  await first;

  const browser = await chromium.launch({ channel: process.env.KABUK_TEST_BROWSER });
  const ctx = await browser.newContext({ viewport: { width: 1200, height: 740 } });
  const page = await ctx.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => { if (m.type() === "error") errors.push(m.text()); });
  await page.route(`${ORIGIN}**`, (route) => {
    const file = path.join(res, decodeURIComponent(new URL(route.request().url()).pathname));
    if (!fs.existsSync(file)) return route.fulfill({ status: 404, body: "" });
    route.fulfill({ status: 200, contentType: MIME[path.extname(file)] || "application/octet-stream", body: fs.readFileSync(file) });
  });
  // The bridge answers in order; the page sees each answer as WebView2's message event.
  // The Create tab's steps, the update check's result and the gallery's previews come from
  // another thread and answer nothing.
  const UNASKED = ["gen-step", "gen-done", "gen-failed", "gallery-preview", "gallery-previews-done"];
  const unasked = (m) => UNASKED.includes(m.op) || (m.op === "update" && m.state !== "checking");
  let sent = 0, answered = 0, refused = 0;
  const pending = [];
  // The size of each whole state and of each answer to a change that kept the language
  // (PLAN M19 P18).
  const sizes = { full: [], partial: [] };
  lines.on("line", async (line) => {
    const m = line ? JSON.parse(line) : {};
    const op = m.op ?? null;
    if (!unasked(m)) answered++;
    if (!line) return;
    if (op === "refused") refused++;
    // Another language brings its words again, as it must.
    if (op === "state" && !m.strings) sizes.partial.push(line.length);
    if (op === "state" && !m.partial) sizes.full.push(line.length);
    pending.push(page.evaluate((text) => window.__fromRust(text), line));
  });
  const ops = []; // every op the page sent, in order
  await page.exposeFunction("__toRust", (text) => {
    // An answer more than asked for (the plugin catalog comes twice) must not make every
    // later wait end one answer early.
    answered = Math.min(answered, sent);
    sent++;
    const m = JSON.parse(text);
    ops.push(m.op);
    // Not asked of Rust: its hook would take the keys of whoever types on this PC meanwhile
    // and record them. The hook has its own test; chords come from this test (`fromRust`).
    if (m.op === "capture-keys") {
      answered++;
      pending.push(page.evaluate((t) => window.__fromRust(t), JSON.stringify({ op: "capturing", on: !!m.on })));
      return;
    }
    bridge.stdin.write(text.replace(/\n/g, " ") + "\n");
  });
  await page.addInitScript(() => {
    const listeners = [];
    window.__posts = [];
    window.chrome = { webview: { postMessage: (m) => { window.__posts.push(window.__toRust(m)); }, addEventListener: (_, f) => listeners.push(f) } };
    window.__fromRust = (text) => listeners.forEach((f) => f({ data: text }));
  });
  const settled = async () => {
    const until = Date.now() + TIMEOUT;
    // What the page just posted may not have reached this side yet: on a slow machine it
    // would look as if nothing were asked.
    await page.evaluate(() => Promise.all(window.__posts.splice(0)));
    while ((answered < sent || pending.length) && Date.now() < until) {
      await Promise.all(pending.splice(0));
      await new Promise((r) => setTimeout(r, 20));
    }
    await page.waitForTimeout(30);
  };
  const toml = () => fs.readFileSync(config, "utf8");
  // For answers that take longer than a round trip: waits until `f()` holds.
  const until = async (f, ms = TIMEOUT) => {
    const end = Date.now() + ms;
    while (!(await f()) && Date.now() < end) await page.waitForTimeout(50);
    await settled();
    return f();
  };
  const go = async (p) => { await page.click(`[data-page="${p}"]`); await settled(); };

  await page.goto(`${ORIGIN}index.html`);
  await page.waitForSelector(".set-nav");
  await settled();
  check((await page.locator(".set-nav").count()) === PAGES.length, `${PAGES.length} pages in the navigation`);
  check((await page.locator(".set-nav").first().innerText()).includes("Görünüm"), "Turkish words from the language files");

  // PLAN M19 U20: search finds a setting by its label, its hint or its page, in the page's
  // language (Turkish letters as Turkish), and takes the user to it, marked and focused.
  const hits = () => page.locator(".set-found button").allInnerTexts();
  const search = async (text) => { await page.fill("#set-search", ""); await page.type("#set-search", text); await settled(); };
  await search("dizme düzeni");
  const typed = await page.inputValue("#set-search");
  const byLabel = await hits();
  check(typed === "dizme düzeni" && byLabel.length >= 1 && byLabel[0].startsWith("Dizme düzeni") && byLabel[0].includes("Pencereler"), `search: by its label, typed key by key (${typed}: ${byLabel[0]})`);
  await search("ekran kenarı");
  check((await hits()).some((h) => h.startsWith("Pencere aralığı")), "search: by its hint");
  await search("DİZME");
  check((await hits()).some((h) => h.startsWith("Dizme düzeni")), "search: Turkish capitals as Turkish");
  await search("zzqx");
  check((await page.locator(".set-found button").count()) === 0 && (await page.locator(".set-main [role=status]").innerText()).length > 0, "search: nothing found, said so");
  await page.press("#set-search", "Escape"); await settled();
  check((await page.inputValue("#set-search")) === "" && (await page.locator(".set-found").count()) === 0, "search: Esc empties it");
  await search("otomatik gizle");
  await page.press("#set-search", "Enter"); await settled();
  const autohide = await page.evaluate(() => ({ marked: !!document.querySelector(".set-row.found [data-tgl='bar.autohide']"), focused: document.activeElement?.dataset?.tgl }));
  check((await page.locator(`[data-page="bar"].on`).count()) === 1 && autohide.marked && autohide.focused === "bar.autohide" && (await page.inputValue("#set-search")) === "", `search: Enter opens the first one, marked and focused (${JSON.stringify(autohide)})`);
  await search("sıcak köşeler");
  await page.click(".set-found button"); await settled();
  const corners = await page.$eval(".set-main .found", (e) => { const r = e.getBoundingClientRect(); return { text: e.textContent, seen: r.top >= 0 && r.bottom <= window.innerHeight }; }).catch(() => ({}));
  check((await page.locator(`[data-page="windows"].on`).count()) === 1 && (corners.text || "").startsWith("Sıcak köşeler") && corners.seen, `search: a click opens it, in view (${corners.text})`);
  check(!ops.includes("gallery-previews"), "search: the pages read for it ask for no gallery previews");
  if (shots) { await search("ekran"); await page.screenshot({ path: path.join(shots, "search.png") }); await page.press("#set-search", "Escape"); await settled(); }

  // A short window: the menu scrolls, so its last page can be reached (found by the user:
  // the last pages were cut off).
  await page.setViewportSize({ width: 900, height: 420 });
  const side = await page.$eval(".set-side", (s) => ({ scroll: s.scrollHeight, client: s.clientHeight, overflow: getComputedStyle(s).overflowY }));
  check(side.overflow === "auto" && side.scroll > side.client, `the short window's menu scrolls (${side.scroll} in ${side.client})`);
  await page.locator(`[data-page="about"]`).scrollIntoViewIfNeeded();
  const last = await page.$eval(`[data-page="about"]`, (b) => { const r = b.getBoundingClientRect(); return r.bottom <= window.innerHeight && r.top >= 0; });
  check(last, "the menu's last page scrolled into view");
  await page.click(`[data-page="about"]`);
  await settled();
  check((await page.locator(`[data-page="about"].on`).count()) === 1, "the menu's last page opens in a short window");
  await page.setViewportSize({ width: 1200, height: 740 });
  await page.$eval(".set-side", (s) => { s.scrollTop = 0; });

  // How much wider the page is than its place; empty when it fits.
  const sideways = () => page.$eval(".set-main", (m) => (m.scrollWidth > m.clientWidth ? `${m.scrollWidth} in ${m.clientWidth}` : ""));

  // Every page draws; every choice, switch and chip on it writes an accepted value.
  for (const p of PAGES) {
    await go(p);
    check((await page.locator(".set-main h3").count()) >= 1, `${p}: drawn`);
    const wide = await sideways();
    check(!wide, `${p}: as wide as its window (${wide})`);
    if (p === "wall") {
      // PLAN M19 U20: a gallery card whose preview has not come yet shows a placeholder.
      const waiting = await page.locator("img[data-gprev]:not([src])").count();
      const placeholders = await page.locator(".saver[aria-busy=true] .sp.skel img[data-gprev]:not([src])").count();
      check(waiting > 0 && placeholders === waiting, `gallery: a placeholder for each preview to come (${placeholders} of ${waiting})`);
    }
    if (shots) {
      fs.mkdirSync(shots, { recursive: true });
      await page.screenshot({ path: path.join(shots, `${p}.png`) });
    }
    const controls = await page.locator("[data-set], [data-tgl], [data-wall]:not([data-wall=image])").count();
    const before = refused;
    for (let i = 0; i < controls; i++) {
      const c = page.locator("[data-set], [data-tgl], [data-wall]:not([data-wall=image])").nth(i);
      if (!(await c.count()) || !(await c.isEnabled())) continue;
      await c.click();
      await settled();
    }
    check(refused === before, `${p}: ${controls} controls written, none refused`);
  }
  check(toml().includes("# the user's own comment"), "the user's comment kept");
  // PLAN M19 P18: a change is answered with what it changed, not the whole state again.
  const biggest = Math.max(...sizes.partial);
  check(sizes.partial.length > 50 && biggest * 4 < Math.min(...sizes.full), `a change's answer is small (${biggest} bytes at most, the whole state ${Math.min(...sizes.full)})`);

  // Specific values land in the file as TOML.
  const restart = async () => { fs.writeFileSync(config, "schema = 1\n[language]\nlanguage = \"tr\"\n"); await page.evaluate(() => window.chrome.webview.postMessage('{"op":"load"}')); await settled(); };
  await restart();
  await go("bar");
  await page.click(`[data-set="bar.background"][data-val='"blur"']`); await settled();
  check(/background = "blur"/.test(toml()), "bar background: blur");
  await page.click(`[data-tgl="bar.autohide"]`); await settled();
  check(/autohide = true/.test(toml()), "bar auto-hide on");
  await page.click(`[data-tgl="bar.modules.taskbar"]`); await settled();
  check(/taskbar = false/.test(toml()), "apps module off");
  // DECISIONS D56: the app grid's button, named in the page's language.
  const gridChip = await page.$eval(`[data-tgl="bar.modules.app_grid"]`, (el) => el.textContent);
  check(gridChip.includes("Tüm uygulamalar"), `app grid button chip named: ${gridChip}`);
  await page.click(`[data-tgl="bar.modules.app_grid"]`); await settled();
  check(/app_grid = false/.test(toml()), "app grid button off");
  // DECISIONS D57: the bar's colour from a swatch; a light one warns about the text; the
  // look's own takes it away again.
  await page.click(`[data-set="bar.color"][data-val='"#1E1433"']`); await settled();
  check(/color = "#1E1433"/.test(toml()) && (await page.locator(".sw-warn").count()) === 0, "bar colour: a dark swatch, no warning");
  await page.click(`[data-set="bar.color"][data-val='"#E9E6E1"']`); await settled();
  check(/color = "#E9E6E1"/.test(toml()) && (await page.locator(".sw-warn").count()) === 1, "bar colour: a light swatch warns about the text");
  await page.$eval("#bar-color", (el) => { el.value = "#204060"; el.dispatchEvent(new Event("change", { bubbles: true })); });
  await settled();
  check(/color = "#204060"/.test(toml()), "bar colour: any colour from the picker");
  await page.click(`[data-set="bar.color"][data-val='""']`); await settled();
  check(!/color = "#/.test(toml()), "bar colour: the look's own again");
  await page.$eval("#bar-height", (el) => { el.value = "48"; el.dispatchEvent(new Event("input", { bubbles: true })); el.dispatchEvent(new Event("change", { bubbles: true })); });
  await settled();
  check(/height = 48/.test(toml()), "bar height 48");
  await page.click(`[data-reset="bar.height"]`); await settled();
  check(!/height =/.test(toml()), "bar height back to the theme's");
  await page.$eval("#tray-shown", (el) => { el.value = "5"; el.dispatchEvent(new Event("change", { bubbles: true })); });
  await settled();
  check(/tray_shown = 5/.test(toml()), "tray icons on the bar: 5");

  await go("wall");
  await page.click(`[data-wall="gradient"]`); await settled();
  check(/kind = "gradient"/.test(toml()), "wallpaper: night gradient");
  await page.click(`[data-wall="windows"]`); await settled();
  check(/kind = "windows"/.test(toml()), "wallpaper: Windows' own");
  // DECISIONS D58: the gallery's wallpapers, live and still, each with its preview as the
  // bridge draws it; one chosen.
  check((await page.locator(`[data-wall="gallery"]`).count()) >= 20, "gallery: twenty wallpapers or more");
  check((await page.locator(".set-main").innerText()).includes("Galeri · canlı duvar kâğıtları"), "gallery: its sections named");
  await page.click(`[data-gal="wall-live/aurora-shore"]`); await settled();
  check(/kind = "gallery"/.test(toml()) && /gallery = "wall-live\/aurora-shore"/.test(toml()), "gallery: a live wallpaper chosen");
  await page.click(`[data-gal="wall-still/agate-slice"]`); await settled();
  check(/gallery = "wall-still\/agate-slice"/.test(toml()), "gallery: a still wallpaper chosen");
  await page.waitForFunction(() => document.querySelectorAll("img[data-gprev][src^='data:image/jpeg']").length >= 20, null, { timeout: 120000 }).catch(() => {});
  check((await page.locator("img[data-gprev][src^='data:image/jpeg']").count()) >= 20, "gallery: the previews came");
  await page.waitForFunction(() => !document.querySelector(".sp.skel"), null, { timeout: 120000 }).catch(() => {});
  check((await page.locator(".sp.skel, .saver[aria-busy]").count()) === 0, "gallery: no placeholder left once the previews came");
  await page.click(`[data-wall="windows"]`); await settled();
  await go("saver");
  check((await page.locator(`[data-saver-gal]`).count()) >= 20, "gallery: twenty screen savers or more");
  await page.click(`[data-saver-gal="saver-still/ember-enso"]`); await settled();
  check(/\[screensaver\][^[]*kind = "gallery"/.test(toml()) && /gallery = "saver-still\/ember-enso"/.test(toml()), "gallery: a still screen saver chosen");
  // The live wallpapers play as screen savers too, saying they are not for OLED screens.
  await page.click(`[data-saver-gal="wall-live/aurora-shore"]`); await settled();
  check(/\[screensaver\][^[]*gallery = "wall-live\/aurora-shore"/.test(toml()), "gallery: a live wallpaper chosen as the screen saver");
  check((await page.locator(`[data-saver-gal="wall-live/aurora-shore"]`).innerText()).includes("OLED"), "gallery: a live wallpaper as a saver warns about OLED");
  await page.click(`[data-set="screensaver.kind"][data-val='"circuit"']`); await settled();
  // The screen saver turned off and on again (asked for by the user on 2026-10-31).
  await page.click(`[data-tgl="screensaver.enabled"]`); await settled();
  check(/\[screensaver\][^[]*enabled = false/.test(toml()) && /\[screensaver\][^[]*kind = "circuit"/.test(toml()), "screen saver: turned off, its choice kept");
  check((await page.locator(".set-row:has([data-tgl='screensaver.enabled'])").innerText()).match(/Kısayol|shortcut/i), "screen saver: off says what still starts it");
  await page.click(`[data-tgl="screensaver.enabled"]`); await settled();
  check(!/enabled = false/.test(toml().split("[screensaver]")[1] || ""), "screen saver: on again");

  // The drop-down terminal (DECISIONS D62): its program and height written.
  await go("windows");
  await page.fill(`[data-text="dropdown.command"]`, "pwsh -NoLogo");
  await page.press(`[data-text="dropdown.command"]`, "Tab"); await settled();
  check(/\[dropdown\][^[]*command = "pwsh -NoLogo"/.test(toml()), "dropdown: its program written");
  await page.$eval(`[data-range="dropdown.height"]`, (el) => { el.value = "60"; el.dispatchEvent(new Event("change", { bubbles: true })); }); await settled();
  check(/\[dropdown\][^[]*height = 60/.test(toml()), "dropdown: its height written");
  check((await page.locator(`[data-chord="shortcuts.dropdown"]`).first().innerText()).includes("Enter"), "dropdown: its shortcut beside it");

  // Screen capture (PLAN M24): every `[capture]` setting has its control, the values land
  // in the file, and another Kabuk program can open the page.
  await go("capture");
  const fields = ["take_over", "open_editor", "save_pictures", "copy_pictures", "copy_changes", "ask_pictures", "several_windows", "hdr", "border", "save_videos", "copy_videos", "ask_videos", "microphone", "system_sound", "pointer", "scan_text", "copy_text", "join_lines", "hide_emails", "hide_phones"];
  const unset = [];
  for (const f of fields) {
    const at = page.locator(`[data-tgl="capture.${f}"]`);
    const was = (await at.getAttribute("aria-checked")) === "true";
    await at.click(); await settled();
    if (!new RegExp(`\\[capture\\][^[]*\\n${f} = ${!was}`).test(toml())) unset.push(f);
    if (f !== "border") { await at.click(); await settled(); }
  }
  check(unset.length === 0, `capture: ${fields.length} switches written (${unset.join(", ")})`);
  // Without copying there is nothing to copy again (DECISIONS D117).
  await page.click(`[data-tgl="capture.copy_pictures"]`); await settled();
  check((await page.locator(`[data-tgl="capture.copy_changes"]`).count()) === 0, "capture: copying off, copying again is not offered");
  await page.click(`[data-tgl="capture.copy_pictures"]`); await settled();
  check((await page.locator(`[data-tgl="capture.copy_changes"]`).count()) === 1, "capture: copying on, it is again");
  check((await page.locator(".cap-shot").count()) === 1, "capture: the outline previewed once it is on");
  await page.$eval("#cap-border-color", (el) => { el.value = "#12ab34"; el.dispatchEvent(new Event("change", { bubbles: true })); }); await settled();
  await page.$eval("#cap-border-width", (el) => { el.value = "6"; el.dispatchEvent(new Event("change", { bubbles: true })); }); await settled();
  const outline = await page.$eval(".cap-shot", (el) => { const s = getComputedStyle(el); return `${s.borderTopWidth} ${s.borderTopColor}`; });
  check(/border_color = "#12ab34"/.test(toml()) && /border_width = 6/.test(toml()) && outline === "6px rgb(18, 171, 52)", `capture: the outline's colour and thickness, previewed (${outline})`);
  if (shots) { await page.locator(".cap-shot").scrollIntoViewIfNeeded(); await page.screenshot({ path: path.join(shots, "capture-outline.png") }); }
  await page.locator(".chip", { hasText: "Kaydırarak" }).click(); await settled();
  check(/pinned = \["extract_text", "pick_color", "scroll"\]/.test(toml()), "capture: a tool pinned to the bar");
  check((await page.locator(`[data-folder-for]`).count()) === 2, "capture: a folder for pictures and one for recordings");
  await page.evaluate(() => { window.__folder = window.chrome.webview.postMessage; window.chrome.webview.postMessage = () => {}; });
  await page.click(`[data-folder-for="capture.videos_folder"]`);
  await page.evaluate(() => { window.chrome.webview.postMessage = window.__folder; window.__fromRust(JSON.stringify({ op: "picked", what: "folder", path: "D:\\Clips" })); }); await settled();
  check(/videos_folder = ["']D:\\{1,2}Clips["']/.test(toml()) && (await page.locator(".set-main").innerText()).includes("D:\\Clips"), "capture: a folder chosen");
  // A path has no blanks to break at.
  await page.$eval(`[data-folder-for="capture.videos_folder"]`, (b) => { b.closest(".set-row").querySelector(".h").textContent = "D:\\" + "Clips".repeat(60); });
  const long = await sideways();
  check(!long, `capture: a long folder stays in its row (${long})`);
  await page.click(`[data-chord="shortcuts.capture"][data-index="2"]`); await page.keyboard.press("Control+PrintScreen"); await settled();
  check(toml().includes("Ctrl+PrtSc"), "capture: PrtSc recorded in a shortcut");
  await page.click(`[data-reset="shortcuts.capture"]`); await settled();
  await go("look");
  await page.evaluate(() => window.__fromRust('{"op":"open","page":"capture"}')); await settled();
  check((await page.locator(`[data-page="capture"].on`).count()) === 1, "capture: its page opened from outside");
  await page.evaluate(() => window.__fromRust('{"op":"open","page":"constructor"}')); await settled();
  check((await page.locator(`[data-page="capture"].on`).count()) === 1, "a page that is not there changes nothing");

  // Hot corners (asked for by the user): none by default, each corner's choice written.
  await go("windows");
  check((await page.locator(`[data-select^="hot_corners."]`).count()) === 4, "hot corners: four corners");
  check(!/\[hot_corners\]/.test(toml()), "hot corners: none by default");
  await page.selectOption(`[data-select="hot_corners.top_left"]`, "app_grid"); await settled();
  check(/\[hot_corners\][^[]*top_left = "app_grid"/.test(toml()), "hot corners: top left opens every app");
  await page.selectOption(`[data-select="hot_corners.top_left"]`, "none"); await settled();
  check(/top_left = "none"/.test(toml()), "hot corners: back to nothing");
  // PLAN M19 U20: the screen saver's page says which corner starts it, and that only while
  // Kabuk runs; a corner chosen there takes it from another; the corner's row says so.
  await go("saver");
  const cornerHint = () => page.$eval("[data-saver-corner]", (e) => e.closest(".set-row").querySelector(".h").textContent);
  check((await cornerHint()).startsWith("Hiçbir köşe"), `saver corner: none starts it (${await cornerHint()})`);
  await page.selectOption("[data-saver-corner]", "top_right"); await settled();
  check(/top_right = "screen_saver"/.test(toml()) && (await cornerHint()).includes("sağ üst köşeye") && (await cornerHint()).includes("Kabuk çalışırken"), `saver corner: top right starts it (${await cornerHint()})`);
  await page.selectOption("[data-saver-corner]", "bottom_left"); await settled();
  check(/top_right = "none"/.test(toml()) && /bottom_left = "screen_saver"/.test(toml()), "saver corner: another corner takes it");
  await go("windows");
  const saverRow = await page.$eval(`[data-select="hot_corners.bottom_left"]`, (e) => e.closest(".set-row").querySelector(".h").textContent);
  check(saverRow.includes("Kabuk çalışırken"), `hot corners: the screen saver's corner says what it does (${saverRow})`);
  await go("saver");
  await page.selectOption("[data-saver-corner]", "none"); await settled();
  check(!/screen_saver/.test(toml()), "saver corner: none again");
  await go("windows");

  // Touchpad swipes (DECISIONS D68): off by default, the ways shown once on, the fingers
  // and each way's choice written; Windows' touchpad page a button away (not pressed here).
  check((await page.locator(`[data-tgl="gestures.enabled"]`).getAttribute("aria-checked")) === "false", "gestures: off by default");
  check((await page.locator(`[data-select^="gestures."]`).count()) === 0, "gestures: no ways while off");
  check((await page.locator(`[data-touchpad-settings]`).count()) === 1, "gestures: Windows' touchpad page a button away");
  await page.click(`[data-tgl="gestures.enabled"]`); await settled();
  check(/\[gestures\][^[]*enabled = true/.test(toml()), "gestures: turned on");
  check((await page.locator(`[data-select^="gestures."]`).count()) === 4, "gestures: four ways");
  await page.click(`[data-set="gestures.fingers"][data-val='4']`); await settled();
  check(/fingers = 4/.test(toml()), "gestures: four fingers");
  await page.selectOption(`[data-select="gestures.swipe_up"]`, "launcher"); await settled();
  check(/swipe_up = "launcher"/.test(toml()), "gestures: up opens the launcher");
  if (shots) {
    await page.locator("[data-touchpad-settings]").scrollIntoViewIfNeeded();
    await page.screenshot({ path: path.join(shots, "windows-gestures.png") });
  }
  await page.click(`[data-tgl="gestures.enabled"]`); await settled();
  check(/enabled = false/.test(toml()), "gestures: off again");

  // The all-apps grid (asked for by the user): an app hidden on the grid is listed and
  // shown again, the order goes back to alphabetical.
  const gridFile = path.join(dir, "app-grid.json");
  fs.writeFileSync(gridFile, JSON.stringify({ order: ["b", "a"], hidden: [{ open: "shell:AppsFolder\\X", name: "Hidden app" }] }));
  await go("launcher");
  const chip = page.locator(`[data-tgl="launcher.sources.recent"]`);
  await chip.click(); await settled(); await chip.click(); await settled();
  check((await page.locator(".set-main").innerText()).includes("Hidden app"), "app grid: a hidden app listed");
  check((await page.locator(".set-part h4").innerText()).length > 0, "app grid: a part of its own, titled");
  await page.locator(`[data-grid-show]`).first().click(); await settled();
  check(JSON.parse(fs.readFileSync(gridFile, "utf8")).hidden.length === 0, "app grid: the hidden app shown again");
  check(!(await page.locator(".set-main").innerText()).includes("Hidden app"), "app grid: no longer listed");
  check(await page.locator(`[data-grid-reset]`).isEnabled(), "app grid: an order to reset");
  await page.click(`[data-grid-reset]`); await settled();
  check(JSON.parse(fs.readFileSync(gridFile, "utf8")).order.length === 0, "app grid: back to alphabetical order");
  check(!(await page.locator(`[data-grid-reset]`).isEnabled()), "app grid: nothing more to reset");

  await go("look");
  await page.click(`[data-set="appearance.look"][data-val='"cizgi"']`); await settled();
  check(/look = "cizgi"/.test(toml()) && (await page.getAttribute(".screen", "data-dir")) === "b", "look Çizgi, page restyled");
  // Twelve looks (DECISIONS D67, D99, D109): the design's but Piksel.
  check((await page.locator(`[data-set="appearance.look"]`).count()) === 12 && (await page.locator(`[data-val='"piksel"']`).count()) === 0, "looks: twelve cards, no Piksel");
  for (const [name, dir] of [["pano", "h"], ["izgara", "i"], ["defter", "j"], ["damla", "l"], ["cam", "m"]]) {
    await page.click(`[data-set="appearance.look"][data-val='"${name}"']`); await settled();
    check(new RegExp(`look = "${name}"`).test(toml()) && (await page.getAttribute(".screen", "data-dir")) === dir, `look ${name}, page restyled`);
  }
  // Found by the user: the design page's picture of Damla's island lay over this screen.
  check((await page.evaluate(() => getComputedStyle(document.querySelector(".screen"), "::after").content)) === "none", "Damla: no island drawn on the settings screen");
  await page.click(`[data-set="appearance.look"][data-val='"rihtim"']`); await settled();
  await go("bar");
  await page.click(`[data-set="bar.dock_autohide"]`); await settled();
  check(/dock_autohide = (true|false)/.test(toml()), "dock auto-hide on its own");
  // DECISIONS D108: the dock pushes the windows or lies over them.
  const dockOver = page.locator(`[data-set="bar.dock_over_windows"]`);
  const was = (await dockOver.getAttribute("aria-checked")) === "true";
  await dockOver.click(); await settled();
  check(new RegExp(`dock_over_windows = ${!was}`).test(toml()) && (await dockOver.getAttribute("aria-checked")) === String(!was), "dock over the windows: the switch");
  await go("look");
  await page.click(`[data-set="appearance.look"][data-val='"damla"']`); await settled();
  await go("bar");
  check((await dockOver.count()) === 1, "dock over the windows: Damla's too");
  await go("look");
  await page.click(`[data-set="appearance.look"][data-val='"ada"']`); await settled();
  await go("bar");
  check((await dockOver.count()) === 0, "dock over the windows: not where there is no dock");
  await go("look");
  await page.click(`[data-set="appearance.look"][data-val='"cizgi"']`); await settled();
  await page.click(`[data-set="appearance.accent"][data-val='"#fbc419"']`); await settled();
  check(/accent = "#fbc419"/.test(toml()), "accent Milva yellow");
  // Asked for by the user: any accent colour, not only the swatches.
  check((await page.locator("#accent-color").inputValue()) === "#fbc419", "accent: the picker starts at the colour in use");
  await page.$eval("#accent-color", (el) => { el.value = "#12ab9c"; el.dispatchEvent(new Event("change", { bubbles: true })); });
  await settled();
  check(/accent = "#12ab9c"/.test(toml()), "accent: any colour picked");
  check((await page.locator(".sw-label").first().innerText()) === "#12ab9c", "accent: a picked colour shown by its value");
  check((await page.locator(`[data-set="appearance.accent"].on`).count()) === 0 && (await page.locator("#accent-color.on").count()) === 1, "accent: the picker marked, no swatch");
  await page.click(`[data-set="appearance.accent"][data-val='"theme"']`); await settled();
  check(/^#[0-9a-f]{6}$/.test(await page.locator("#accent-color").inputValue()) && (await page.locator("#accent-color.on").count()) === 0, "accent: the theme's own again");
  await page.click(`[data-set="appearance.accent"][data-val='"#fbc419"']`); await settled();
  await page.click(`[data-set="appearance.animations"][data-val='"reduced"']`); await settled();
  check(/animations = "reduced"/.test(toml()), "animations reduced");
  // Cursors picked apart from the look (DECISIONS D41): the pickers show only for
  // "custom", each card previewed; the size shows with any of Kabuk's sets.
  check((await page.$$(".cursor-card")).length === 0 && (await page.$$(`[data-set="appearance.cursor_size"]`)).length === 0, "cursors: no pickers with the user's own");
  await page.click(`[data-set="appearance.cursors"][data-val='"kabuk"']`); await settled();
  check(/cursors = "kabuk"/.test(toml()) && (await page.$$(`[data-set="appearance.cursor_size"]`)).length === 3 && (await page.$$(".cursor-card")).length === 0, "cursors: the look's set, size shown");
  await page.click(`[data-set="appearance.cursors"][data-val='"custom"']`); await settled();
  const cards = await page.$$eval(".cursor-card", (els) => els.map((e) => e.querySelectorAll(".cp-i svg").length));
  check(cards.length === 10 && cards.every((n) => n === 3), `cursors: 7 styles and 3 colours, each previewed (${cards})`);
  await page.click(`[data-set="appearance.cursor_style"][data-val='"cartoon"']`); await settled();
  check(/cursor_style = "cartoon"/.test(toml()), "cursors: the cartoon set picked");
  await page.click(`[data-set="appearance.cursor_style"][data-val='"block"']`); await settled();
  await page.click(`[data-set="appearance.cursor_color"][data-val='"accent"']`); await settled();
  await page.click(`[data-set="appearance.cursor_size"][data-val='"huge"']`); await settled();
  check(/cursor_style = "block"/.test(toml()) && /cursor_color = "accent"/.test(toml()) && /cursor_size = "huge"/.test(toml()), "cursors: style, colour and size saved");
  check(await page.$eval(`[data-set="appearance.cursor_style"][data-val='"block"']`, (e) => e.classList.contains("on")), "cursors: the picked style is marked");
  if (shots) await page.screenshot({ path: path.join(shots, "look-cursors.png"), fullPage: true });
  await page.click(`[data-set="appearance.cursors"][data-val='"windows"']`); await settled();
  check(/cursors = "windows"/.test(toml()), "cursors: the user's own again");

  // The system theme's colour layer (DECISIONS D42): off by default, a switch on the look page.
  await go("look");
  check(await page.$eval(`[data-tgl="system_theme.colors"]`, (e) => e.getAttribute("aria-checked") === "false"), "system colours: off by default");
  await page.click(`[data-tgl="system_theme.colors"]`); await settled();
  check(/\[system_theme\]\s*colors = true/.test(toml()), "system colours: on");
  await page.click(`[data-tgl="system_theme.colors"]`); await settled();
  check(/colors = false/.test(toml()) || !/colors = true/.test(toml()), "system colours: off again");

  // PLAN M19 U20: a theme file that cannot be read says why, where the theme is chosen
  // (the file as Windows' dialog would give it).
  await page.evaluate((p) => window.chrome.webview.postMessage(JSON.stringify({ op: "theme-import", path: p })), path.join(dir, "gone.kabuktheme"));
  await settled();
  const themeSaid = await page.locator(".set-main .note[role=status]").last().innerText().catch(() => "");
  check(themeSaid.includes("okunamadı") && themeSaid.includes("orada değil"), `theme file: why it could not be read (${themeSaid})`);

  // The minimise effect: the genie by default, Windows' own when chosen.
  await go("windows");
  check(await page.$eval(`[data-set="windows.minimize_effect"][data-val='"genie"']`, (e) => e.getAttribute("aria-pressed") === "true" || e.classList.contains("on")), "minimise: the genie by default");
  await page.click(`[data-set="windows.minimize_effect"][data-val='"windows"']`); await settled();
  check(/minimize_effect = "windows"/.test(toml()), "minimise: Windows' own");
  await page.click(`[data-set="windows.minimize_effect"][data-val='"genie"']`); await settled();
  check(/minimize_effect = "genie"/.test(toml()), "minimise: the genie again");

  // PLAN M19 U11: the window manager's settings that were in kabuk.toml alone: how many
  // workspaces, how many on the bar, the tiling layout and the title's double click.
  const slide = async (id, value) => {
    await page.$eval(`#${id}`, (el, v) => { el.value = v; el.dispatchEvent(new Event("input", { bubbles: true })); el.dispatchEvent(new Event("change", { bubbles: true })); }, value);
    await settled();
  };
  await slide("ws-count", "6");
  check(/\[windows\][^[]*\nworkspaces = 6/.test(toml()) && (await page.locator(`[data-v="ws-count"]`).innerText()) === "6", "workspaces: six");
  await slide("ws-shown", "5");
  check(/shown_workspaces = 5/.test(toml()), "workspaces on the bar: five");
  check(await page.$eval(`[data-set="windows.tiling_layout"][data-val='"dwindle"']`, (e) => e.classList.contains("on")), "tiling layout: dwindle by default");
  await page.click(`[data-set="windows.tiling_layout"][data-val='"master"']`); await settled();
  check(/tiling_layout = "master"/.test(toml()), "tiling layout: master");
  check(await page.$eval(`[data-tgl="windows.double_click_to_tile"]`, (e) => e.getAttribute("aria-checked") === "true"), "double click: on by default");
  await page.click(`[data-tgl="windows.double_click_to_tile"]`); await settled();
  check(/double_click_to_tile = false/.test(toml()), "double click: off");
  for (const p of ["windows.workspaces", "windows.shown_workspaces", "windows.tiling_layout", "windows.double_click_to_tile"]) {
    await page.click(`[data-reset="${p}"]`); await settled();
  }
  check(!/workspaces =|tiling_layout|double_click_to_tile/.test(toml()), "window manager settings back to their defaults");

  // PLAN M19 U20: workspace names, a field for each workspace there is; an empty one
  // keeps its number, and a name past the workspaces shown stays for when they come back.
  const wsFields = () => page.$$eval("[data-ws-name]", (els) => els.length);
  const nameWs = async (i, v) => {
    await page.$eval(`[data-ws-name="${i}"]`, (el, value) => { el.value = value; el.dispatchEvent(new Event("change", { bubbles: true })); }, v);
    await settled();
  };
  check((await wsFields()) === 9, "workspace names: a field for each of nine workspaces");
  await nameWs(0, "Web");
  await nameWs(2, " Kod ");
  check(/workspace_names = \["Web", "", "Kod"\]/.test(toml()), "workspace names: by number, an empty one between");
  check((await page.$eval(`[data-ws-name="2"]`, (e) => e.value)) === "Kod", "workspace names: shown as saved");
  await slide("ws-count", "2");
  check((await wsFields()) === 2, "workspace names: as many fields as workspaces");
  await nameWs(0, "");
  check(/workspace_names = \["", "", "Kod"\]/.test(toml()), "workspace names: the third kept while there are two");
  await page.click(`[data-reset="windows.workspace_names"]`); await settled();
  await page.click(`[data-reset="windows.workspaces"]`); await settled();
  check(!/workspace_names|workspaces =/.test(toml()), "workspace names: back to the numbers");

  // PLAN M19 U20: Kabuk's do not disturb, a switch on the bar's page.
  await go("bar");
  check(await page.$eval(`[data-tgl="notices.quiet"]`, (e) => e.getAttribute("aria-checked") === "false"), "do not disturb: off by default");
  await page.click(`[data-tgl="notices.quiet"]`); await settled();
  check(/\[notices\]\s*quiet = true/.test(toml()), "do not disturb: on");
  check(await page.$eval(`[data-tgl="notices.quiet"]`, (e) => e.getAttribute("aria-checked") === "true"), "do not disturb: its switch on");
  await page.click(`[data-reset="notices.quiet"]`); await settled();
  check(!/quiet = true/.test(toml()), "do not disturb: off again");

  // The mode's hint says what the chosen mode does.
  await go("look");
  const modeHint = () => page.$eval(`[data-set="appearance.mode"]`, (e) => e.closest(".set-row").querySelector(".h").textContent);
  await page.click(`[data-set="appearance.mode"][data-val='"dark"']`); await settled();
  const darkHint = await modeHint();
  await page.click(`[data-set="appearance.mode"][data-val='"time"']`); await settled();
  const timeHint = await modeHint();
  check(darkHint.includes("koyu") && timeHint.includes("07:00") && darkHint !== timeHint, `mode: the hint follows the choice (${darkHint} / ${timeHint})`);

  // A still picture's drift (DECISIONS D47): on by default, a switch on the OLED page.
  await go("oled");
  check(await page.$eval(`[data-tgl="wallpaper.drift"]`, (e) => e.getAttribute("aria-checked") === "true"), "drift: on by default");
  await page.click(`[data-tgl="wallpaper.drift"]`); await settled();
  check(/drift = false/.test(toml()), "drift: off");
  const driftRow = () => page.$eval("#drift-minutes", (e) => e.closest(".set-row").classList.contains("off"));
  check(await driftRow(), "drift: its step is off while it does not drift");
  await page.click(`[data-tgl="wallpaper.drift"]`); await settled();
  // PLAN M19 U11: its step, which was in kabuk.toml alone.
  check(!(await driftRow()), "drift: its step can be set while it drifts");
  await slide("drift-minutes", "30");
  check(/drift_minutes = 30/.test(toml()) && (await page.locator(`[data-v="drift-minutes"]`).innerText()).startsWith("30"), "drift: a step every 30 minutes");
  check((await page.locator(".set-main").innerText()).includes("30 dakikada"), "drift: the switch's words follow the step");
  await page.click(`[data-reset="wallpaper.drift_minutes"]`); await settled();
  check(!/drift_minutes/.test(toml()), "drift: its step back to the default");

  // Dimming delay: 10 s to 60 min, whole numbers.
  await go("oled");
  await page.click(`[data-dim="custom"]`); await settled();
  // Value and unit typed together, as one entry.
  const dim = async (value, unit) => {
    await page.$eval("#dim-unit", (el, u) => { el.value = u; }, unit);
    await page.$eval("#dim-value", (el, v) => { el.value = v; el.dispatchEvent(new Event("change", { bubbles: true })); }, value);
    await settled();
    return page.$eval("#dim-hint", (el) => el.classList.contains("err"));
  };
  const saved = () => (toml().match(/dim_after_secs = (\d+)/) || [])[1];
  check((await dim("5", "s")) && saved() === undefined, "dimming: 5 s refused");
  check((await dim("61", "m")) && saved() === undefined, "dimming: 61 min refused");
  check((await dim("", "s")) && saved() === undefined, "dimming: empty refused");
  check((await dim("2.5", "m")) && saved() === undefined, "dimming: 2.5 min refused");
  check(!(await dim("2", "m")) && saved() === "120", "dimming: 2 min saved as 120 s");
  check(!(await dim("45", "s")) && saved() === "45", "dimming: 45 s saved");

  // A shortcut from the keyboard.
  await go("keys");
  const press = async (keys) => {
    await page.click(`[data-chord="shortcuts.launcher"][data-index="0"]`); await settled();
    await page.keyboard.press(keys); await settled();
  };
  // Ctrl+Alt is AltGr on a Turkish keyboard: refused, said so, the file unchanged.
  await press("Control+Alt+K");
  check(!/launcher =/.test(toml()) && (await page.locator("[role=alert]").count()) === 1, "Ctrl+Alt+K refused and said so");
  // PLAN M19 U2: under its row, and why.
  check((await page.locator("[data-refusal]").count()) === 1 && (await page.locator("[data-refusal]").innerText()).includes("AltGr"), "the refusal says why, under the shortcut");
  await press("Control+Shift+K");
  check(/launcher = \["Ctrl\+Shift\+K"\]/.test(toml()) && (await page.locator("[role=alert]").count()) === 0, "launcher shortcut recorded as Ctrl+Shift+K");
  // A Win chord never reaches the page: Rust takes it while the recorder waits and sends
  // it as {"op":"chord"} (D40); Esc that way cancels.
  const fromRust = async (m) => { await page.evaluate((t) => window.__fromRust(t), JSON.stringify(m)); await settled(); };
  await page.click(`[data-chord="shortcuts.launcher"][data-index="0"]`); await settled();
  await fromRust({ op: "chord", chord: "Win+Shift+R" });
  check(/launcher = \["Win\+Shift\+R"\]/.test(toml()), "launcher shortcut recorded as Win+Shift+R from Rust");
  await page.click(`[data-chord="shortcuts.launcher"][data-index="0"]`); await settled();
  await fromRust({ op: "chord", chord: "Esc" });
  check(/launcher = \["Win\+Shift\+R"\]/.test(toml()) && (await page.locator(".keys > kbd").count()) === 0, "Esc from Rust cancels the recorder");
  await fromRust({ op: "chord", chord: "Win+Q" });
  check(!/Win\+Q/.test(toml()), "a chord with no recorder waiting changes nothing");
  // DECISIONS D56: the app grid's shortcut is on the page, with its default, and records.
  check((await page.locator(".set-main").innerText()).includes("Tüm uygulamaları göster"), "app grid shortcut listed");
  await page.click(`[data-chord="shortcuts.app_grid"][data-index="0"]`); await settled();
  await fromRust({ op: "chord", chord: "Win+Shift+G" });
  check(/app_grid = \["Win\+Shift\+G"\]/.test(toml()), "app grid shortcut recorded as Win+Shift+G");
  await go("keys");
  await page.click(`[data-reset="shortcuts.app_grid"]`); await settled();
  check(!/app_grid = \[/.test(toml()), "app grid shortcut back to its default");

  // Back to the default (asked for by the user): a changed shortcut has its way back, and
  // the keys page resets them all; an unchanged setting shows none.
  await go("keys");
  check((await page.$$(`[data-reset="shortcuts.launcher"]`)).length === 1 && (await page.$$("[data-reset-keys]")).length === 1, "reset: offered for a changed shortcut");
  check((await page.$$(`[data-reset="shortcuts.close_window"]`)).length === 0, "reset: none for an unchanged one");
  await page.click(`[data-reset="shortcuts.launcher"]`); await settled();
  check(!/launcher =/.test(toml()) && (await page.$$("[data-reset-keys]")).length === 0, "reset: the launcher back to its default");
  await go("windows");
  await page.click(`[data-set="windows.minimize_effect"][data-val='"windows"']`); await settled();
  await page.click(`[data-reset="windows.minimize_effect"]`); await settled();
  check(!/minimize_effect/.test(toml()), "reset: a choice back to its default");

  // PLAN M19 U11 (SPEC §2.3): the default rules can be turned off; the table then lists
  // none of them.
  await go("rules");
  const defaultRows = () => page.locator(".rules-t .src:not(.mine):not(.h)").count();
  check((await defaultRows()) > 0, "default rules: listed while on");
  await page.click(`[data-tgl="rules.defaults"]`); await settled();
  check(/\[rules\][^[]*defaults = false/.test(toml()) && (await defaultRows()) === 0, "default rules: off, none listed");
  await page.click(`[data-tgl="rules.defaults"]`); await settled();
  check(/defaults = true/.test(toml()) && (await defaultRows()) > 0, "default rules: on again");

  // PLAN M19 U11: the window rule editor. Every field of a rule written; a wrong value
  // said under its field; a rule edited in place, not added again; "Pick an open window"
  // fills the form from the shell's windows; rules removed.
  await go("rules");
  // The connected monitors as Windows numbers them, here two (as the bridge's `info`
  // gives them from Windows).
  const screens = async (list) => { await fromRust({ op: "info", info: { running: false, monitors: list.length, screens: list } }); };
  await screens([{ number: 1, primary: true }, { number: 2, primary: false }]);
  await page.click(`[data-rule-new]`); await settled();
  const saveOff = () => page.locator("[data-rule-save]").isDisabled();
  const note = (g) => page.locator(`[data-rule-note="${g}"]`).innerText();
  check((await saveOff()) && (await note("match")).length > 0, "rule: nothing to match, nothing saved");
  await page.fill("#rule-exe", "Discord.exe");
  check((await saveOff()) && (await note("match")) === "" && (await note("action")).length > 0, "rule: a program but nothing to do, nothing saved");
  await page.selectOption("#rule-workspace", "5");
  check(!(await saveOff()) && (await note("action")) === "", "rule: a program and a workspace can be saved");
  // PLAN M19 U11: the monitor is one of the connected ones, the main one named so.
  const monitors = () => page.$$eval("#rule-monitor option", (os) => os.map((o) => [o.value, o.textContent]));
  const offered = await monitors();
  check(JSON.stringify(offered.map(([v]) => v)) === '["","1","2"]' && offered[1][1] === "Monitör 1 (ana)" && offered[2][1] === "Monitör 2", `rule: the connected monitors offered (${offered.map(([, n]) => n)})`);
  await page.selectOption("#rule-monitor", "2");
  const wrong = (id) => page.$eval(`#${id}`, (e) => e.getAttribute("aria-invalid") === "true" && document.getElementById(e.id + "-h").classList.contains("err"));
  await page.fill("#rule-min_width", "0");
  check((await saveOff()) && (await wrong("rule-min_width")), "rule: width 0 refused under its field");
  await page.fill("#rule-min_width", "800");
  check(!(await saveOff()), "rule: right again, it can be saved");
  await page.fill("#rule-class", "Chrome_WidgetWin_1");
  await page.selectOption("#rule-placement", "right");
  await page.click(`[data-rule-flag="float"]`); await settled();
  await page.click(`[data-rule-flag="no_grab"]`); await settled();
  check((await page.inputValue("#rule-min_width")) === "800" && (await page.inputValue("#rule-class")) === "Chrome_WidgetWin_1", "rule: a switch keeps what was typed");
  await page.click("[data-rule-save]"); await settled();
  const rulesIn = () => toml().split("[[rules.rule]]").slice(1).map((r) => r.split(/\n\[/)[0]);
  const r0 = rulesIn()[0] || "";
  check(rulesIn().length === 1 && [/exe = "Discord\.exe"/, /class = "Chrome_WidgetWin_1"/, /workspace = 5/, /monitor = 2/, /min_width = 800/, /placement = "right"/, /float = true/, /no_grab = true/].every((re) => re.test(r0)), `rule: every field written: ${r0.trim().replace(/\n/g, " ")}`);
  check((await page.locator("[data-rule-editor]").count()) === 0 && (await page.locator(".rules-t").innerText()).includes("Chrome_WidgetWin_1"), "rule: the editor closes, the rule is listed");

  // Fewer workspaces than the rule sends windows to: refused, the rule named.
  await go("windows");
  await slide("ws-count", "3");
  const wsWhy = await page.locator("[data-refusal]").innerText().catch(() => "");
  check(!/\nworkspaces = 3/.test(toml()) && wsWhy.includes("Discord.exe") && wsWhy.includes("1 ile 3"), `workspaces: three refused, the rule in the way named (${wsWhy})`);

  // Edited in place: a wrong regular expression is refused under the title, the file
  // unchanged; a right one replaces the rule.
  await go("rules");
  await page.click(`[data-rule-edit="0"]`); await settled();
  check((await page.locator(".rules-t .rule-edit-row [data-rule-editor]").count()) === 1 && (await page.inputValue("#rule-monitor")) === "2" && (await page.inputValue("#rule-workspace")) === "5", "rule: edited in place, its fields filled");
  // Its monitor disconnected meanwhile: still chosen, and said to be away.
  await screens([{ number: 1, primary: true }]);
  const away = await page.$eval("#rule-monitor", (s) => s.selectedOptions[0].textContent);
  check((await page.inputValue("#rule-monitor")) === "2" && away === "Monitör 2 (bağlı değil)" && (await monitors()).length === 3, `rule: a monitor not connected stays chosen, said so (${away})`);
  await page.fill("#rule-title", "(Discord");
  await page.click(`[data-rule-flag="regex"]`); await settled();
  const before = toml();
  await page.click("[data-rule-save]"); await settled();
  const titleWhy = await page.$eval("#rule-title", (e) => (e.closest(".set-row").querySelector("[data-refusal]") || {}).textContent || "");
  check(toml() === before && titleWhy.includes("düzenli ifade") && (await page.locator("[data-rule-editor]").count()) === 1, `rule: a wrong regular expression refused under the title (${titleWhy})`);
  await page.fill("#rule-title", "^Discord");
  await page.click("[data-rule-save]"); await settled();
  const r1 = rulesIn()[0] || "";
  check(rulesIn().length === 1 && /title = "\^Discord"/.test(r1) && /regex = true/.test(r1) && /min_width = 800/.test(r1), `rule: edited, not added: ${r1.trim().replace(/\n/g, " ")}`);
  await page.click(`[data-rule-edit="0"]`); await settled();
  await page.selectOption("#rule-workspace", "");
  await page.fill("#rule-min_width", "");
  await page.click(`[data-rule-flag="no_grab"]`); await settled();
  await page.click("[data-rule-save]"); await settled();
  const r2 = rulesIn()[0] || "";
  check(!/workspace|min_width|no_grab/.test(r2) && /monitor = 2/.test(r2) && /float = true/.test(r2), `rule: emptied fields leave it: ${r2.trim().replace(/\n/g, " ")}`);
  await page.click(`[data-rule-edit="0"]`); await settled();
  await page.click("[data-rule-cancel]"); await settled();
  check((await page.locator("[data-rule-editor]").count()) === 0 && toml().includes('title = "^Discord"'), "rule: Cancel leaves it as it was");

  // "Pick an open window": with no shell here, the desktop's windows as Windows' taskbar
  // shows them (PLAN M19 U11; a desktop without any says so); windows given as `query
  // windows` gives them listed by program; one picked fills the program, class and title.
  await page.click(`[data-rule-new="pick"]`); await settled();
  const desktop = await page.locator(".rule-win").count();
  const desktopSaid = desktop ? "" : await page.locator(".rule-edit [role=status]").first().innerText();
  check(desktop > 0 || desktopSaid.length > 0, `pick: the desktop's windows without the shell (${desktop})`);
  const shellWindows = [
    { hwnd: 7, exe: "Slack.exe", class: "Chrome_WidgetWin_1", title: "Slack | general", pid: 70 },
    { hwnd: 8, exe: "Code.exe", class: "Chrome_WidgetWin_1", title: "main.rs - kabuk", pid: 80 },
  ];
  await page.evaluate((w) => window.chrome.webview.postMessage(JSON.stringify({ op: "windows", windows: w })), shellWindows); await settled();
  if (shots) { await page.locator(".rule-wins").scrollIntoViewIfNeeded(); await page.screenshot({ path: path.join(shots, "rules-pick.png") }); }
  const picks = await page.locator(".rule-win b").allInnerTexts();
  check(picks.length === 2 && picks[0] === "main.rs - kabuk", `pick: the windows listed by program (${picks})`);
  await page.click(`[data-rule-win="1"]`); await settled();
  check((await page.inputValue("#rule-exe")) === "Slack.exe" && (await page.inputValue("#rule-class")) === "Chrome_WidgetWin_1" && (await page.inputValue("#rule-title")) === "Slack | general" && (await page.locator(".rule-win").count()) === 0, "pick: the window fills the program, class and title");
  await page.fill("#rule-title", "");
  await page.click(`[data-rule-flag="ignore"]`); await settled();
  await page.click("[data-rule-save]"); await settled();
  check(rulesIn().length === 2 && /exe = "Slack\.exe"/.test(rulesIn()[1]) && /ignore = true/.test(rulesIn()[1]), "pick: a second rule added after the first");
  if (shots) { await page.click(`[data-rule-edit="1"]`); await settled(); await page.screenshot({ path: path.join(shots, "rules-edit.png") }); await page.locator("[data-rule-save]").scrollIntoViewIfNeeded(); await page.screenshot({ path: path.join(shots, "rules-edit-2.png") }); await page.click("[data-rule-cancel]"); await settled(); }
  await page.click(`[data-rule-drop="0"]`); await settled();
  check(rulesIn().length === 1 && /Slack\.exe/.test(rulesIn()[0]), "rule: the first removed, the second kept");
  await page.click(`[data-rule-drop="0"]`); await settled();
  check(!/rules\.rule/.test(toml()), "rule: the last removed");

  // Text expansion (PLAN M25): the switches, a snippet added with a part put in at the
  // caret, one that has a trigger already refused, edited, removed.
  await go("expansion");
  await page.click(`[data-tgl="expansion.enabled"]`); await settled();
  await page.click(`[data-tgl="expansion.import_espanso"]`); await settled();
  check(/\[expansion\][^[]*enabled = true/.test(toml()) && /import_espanso = true/.test(toml()), "expansion: both switches written");
  const snippetsIn = () => toml().split("[[expansion.snippet]]").slice(1);
  await page.click("[data-snippet-new]"); await settled();
  check(await page.locator("[data-snippet-save]").isDisabled(), "snippet: an empty one cannot be saved");
  await page.fill("#snippet-trigger", ":sig");
  await page.fill("#snippet-text", "Regards,\nA");
  await page.click(`[data-snippet-part="$|$"]`); await settled();
  await page.click(`[data-snippet-flag="word"]`); await settled();
  check((await page.inputValue("#snippet-text")) === "Regards,\nA$|$", "snippet: the caret's mark put in, the text kept when a switch is clicked");
  await page.click("[data-snippet-save]"); await settled();
  check(snippetsIn().length === 1 && /trigger = ":sig"/.test(snippetsIn()[0]) && /word = true/.test(snippetsIn()[0]) && (await page.locator("[data-snippet-editor]").count()) === 0, "snippet: added");
  await page.click("[data-snippet-new]"); await settled();
  await page.fill("#snippet-trigger", ":sig");
  await page.fill("#snippet-text", "B");
  check(await page.locator("[data-snippet-save]").isDisabled(), "snippet: a trigger in use cannot be saved");
  await page.click("[data-snippet-cancel]"); await settled();
  await page.click(`[data-snippet-edit="0"]`); await settled();
  await page.fill("#snippet-trigger", ":s");
  await page.click("[data-snippet-save]"); await settled();
  check(snippetsIn().length === 1 && /trigger = ":s"/.test(snippetsIn()[0]), "snippet: edited in place");
  if (shots) await page.screenshot({ path: path.join(shots, "expansion.png") });
  await page.click(`[data-snippet-drop="0"]`); await settled();
  check(snippetsIn().length === 0, "snippet: the last removed");

  // Check for updates: Kabuk's latest GitHub release is asked for and what it said shown
  // (up to date, a newer version, or GitHub unreachable when offline).
  await go("about");
  await page.click(`[data-tgl="updates.check"]`); await settled();
  check(/\[updates\]\s*check = false/.test(toml()), "update: looking by itself turned off");
  await page.click(`[data-reset="updates.check"]`); await settled();
  check((await page.locator(`[data-tgl="updates.check"]`).getAttribute("aria-checked")) === "true", "update: and on again, as by default");
  await page.click(`[data-tgl="updates.install"]`); await settled();
  check(/\[updates\][^[]*install = true/.test(toml()), "update: installing by itself turned on");
  await page.click(`[data-tgl="updates.check"]`); await settled();
  check((await page.locator(`[data-tgl="updates.install"]`).count()) === 0, "update: not looked for, nothing to install");
  await page.click(`[data-tgl="updates.check"]`); await settled();
  if (shots) await page.screenshot({ path: path.join(shots, "about-updates.png") });
  await page.click(`[data-reset="updates.install"]`); await settled();
  check((await page.locator(`[data-tgl="updates.install"]`).getAttribute("aria-checked")) === "false", "update: installing by itself off by default");
  await page.click("[data-update-check]");
  const said = async () => page.locator("[data-update-said]").getAttribute("data-update-said").catch(() => null);
  check(await until(async () => ["latest", "newer", "failed"].includes(await said()), 15000), "update: checked and answered");
  check((await page.locator("[data-update-check][disabled]").count()) === 0, "update: can be checked again");

  // PLAN M19 U20: every setting out to a file and back in (the file as Windows' dialog would
  // give it), a refused one not taken and why said, the settings before an import brought
  // back; "Reset all" asks first, says what is kept and that kabuk.toml.bak keeps the file.
  const toRust = async (m) => { await page.evaluate((t) => window.chrome.webview.postMessage(t), JSON.stringify(m)); await settled(); };
  const fileSaid = () => page.locator("[data-file-said]").innerText().catch(() => "");
  const backup = config + ".bak";
  await restart();
  await go("about");
  const savedFile = path.join(dir, "saved.toml");
  await toRust({ op: "settings-export", path: savedFile });
  check(fs.readFileSync(savedFile, "utf8") === toml() && (await fileSaid()).includes(savedFile), `settings: exported (${await fileSaid()})`);
  fs.writeFileSync(path.join(dir, "bad.toml"), "schema = 1\n[bar]\nheight = 9999\n");
  const kept = toml();
  await toRust({ op: "settings-import", path: path.join(dir, "bad.toml") });
  const refusedSaid = await page.locator("[data-file-said][role=alert]").innerText().catch(() => "");
  check(toml() === kept && refusedSaid.includes("bad.toml") && (await page.locator("[data-file-said] li").count()) === 1, `settings: a file Kabuk cannot read is not taken, and why (${refusedSaid.replace(/\n/g, " ")})`);
  const other = "schema = 1\n[language]\nlanguage = \"tr\"\n[windows]\ngap = 20\n";
  fs.writeFileSync(path.join(dir, "other.toml"), other);
  await toRust({ op: "settings-import", path: path.join(dir, "other.toml") });
  check(toml() === other && fs.readFileSync(backup, "utf8") === kept && (await fileSaid()).includes(backup) && (await page.locator("[data-settings-undo]").count()) === 1, `settings: imported, the earlier file kept (${await fileSaid()})`);
  await page.click("[data-settings-undo]"); await settled();
  check(toml() === kept && fs.readFileSync(backup, "utf8") === other, "settings: the earlier ones brought back");
  // Security review KBK-CRT-08: a file that starts programs is listed and asked about.
  const runner = "schema = 1\n[language]\nlanguage = \"tr\"\n[dropdown]\ncommand = \"calc.exe\"\n";
  fs.writeFileSync(path.join(dir, "runner.toml"), runner);
  await toRust({ op: "settings-import", path: path.join(dir, "runner.toml") });
  const asked = await page.locator("[data-import-confirm][role=alertdialog]").innerText().catch(() => "");
  check(toml() === kept && asked.includes("runner.toml") && asked.includes("Açılır terminal: calc.exe") && (await page.evaluate(() => document.activeElement.hasAttribute("data-import-no"))), `settings: a file that starts programs is asked about (${asked.replace(/\n/g, " ")})`);
  if (shots) await page.screenshot({ path: path.join(shots, "about-import-runs.png") });
  await page.click("[data-import-no]"); await settled();
  check(toml() === kept && (await page.locator("[data-import-confirm]").count()) === 0, "settings: No takes nothing");
  await toRust({ op: "settings-import", path: path.join(dir, "runner.toml") });
  await page.click("[data-import-yes]"); await settled();
  check(toml() === runner && (await page.locator("[data-settings-undo]").count()) === 1, "settings: Yes takes the file");
  await page.click("[data-settings-undo]"); await settled();
  check(toml() === kept, "settings: and it can be undone");
  await page.click("[data-reset-all]"); await settled();
  const question = await page.locator("[data-reset-confirm][role=alertdialog]").innerText().catch(() => "");
  check(question.includes("kabuk.toml.bak") && question.includes("Düzen profillerin ve metin parçaların kalır") && toml() === kept && (await page.evaluate(() => document.activeElement.hasAttribute("data-reset-all-no"))), `reset all: asks first, says what is kept (${question.replace(/\n/g, " ")})`);
  if (shots) await page.screenshot({ path: path.join(shots, "about-reset.png") });
  await page.click("[data-reset-all-no]"); await settled();
  check((await page.locator("[data-reset-confirm]").count()) === 0 && toml() === kept, "reset all: Cancel changes nothing");
  await page.click(`[data-page="windows"]`); await settled();
  await page.click(`[data-set="windows.tiling_layout"][data-val='"master"']`); await settled();
  const beforeReset = toml();
  await go("about");
  await page.click("[data-reset-all]"); await settled();
  await page.click("[data-reset-all-yes]"); await settled();
  check(toml().trim() === "schema = 1" && fs.readFileSync(backup, "utf8") === beforeReset && (await fileSaid()).includes(backup), `reset all: every setting back to its default (${toml().trim()})`);
  await page.click("[data-settings-undo]"); await settled();
  check(toml() === beforeReset, "reset all: brought back");

  // DECISIONS D101: a saved desktop is listed with its windows, its switch is written, and
  // without Kabuk running saving and opening say so; removing it leaves the file's rest.
  await go("desktops");
  check((await page.locator(".set-main").innerText()).includes("Henüz kayıtlı masaüstü yok"), "saved desktops: none yet");
  await page.click("[data-desktop-save]"); await settled();
  check((await page.locator(".set-main .note[role=status]").count()) === 1, "saved desktops: a name is asked for");
  await page.fill("#desktop-name", "Akşam");
  await page.click("[data-desktop-save]"); await settled();
  check(ops[ops.length - 1] === "desktop-save" && (await page.locator(".set-main .note[role=status]").innerText()).includes("çalışmıyor"), "saved desktops: saving without Kabuk says so");
  fs.writeFileSync(config, toml() + '\n[[desktop]]\nname = "İş"\n[[desktop.window]]\nexe = "a.exe"\nopen = "a.exe"\nmonitor = 1\nworkspace = 1\n');
  await page.click(`[data-page="windows"]`); await settled();
  await page.click(`[data-set="windows.tiling_layout"][data-val='"dwindle"']`); await settled();
  await go("desktops");
  const desktopText = await page.locator(".set-main").innerText();
  check(desktopText.includes("İş") && desktopText.includes("1 pencere"), "saved desktops: listed with its windows");
  if (shots) await page.screenshot({ path: path.join(shots, "desktops-set.png") });
  await page.click(`[data-desktop-again="0"]`); await settled();
  check(/start_again = true/.test(toml()) && (await page.getAttribute(`[data-desktop-again="0"]`, "aria-checked")) === "true", "saved desktops: always start again is written");
  await page.click(`[data-desktop-open="0"]`); await settled();
  check(ops[ops.length - 1] === "desktop-open" && (await page.locator(".set-main .note[role=status]").innerText()).includes("çalışmıyor"), "saved desktops: opening without Kabuk says so");
  await page.click(`[data-desktop-drop="0"]`); await settled();
  check(!toml().includes('"İş"') && /language = "tr"/.test(toml()) && /tiling_layout = "dwindle"/.test(toml()), `saved desktops: removed, the rest of the file kept: ${toml()}`);

  // DECISIONS D111: no plugin at first and the catalog only on a click; then the file
  // manager offered with its licence and that it follows Kabuk's look; an installed one
  // can be opened and removed.
  await go("plugins");
  const pluginsText = async () => page.locator(".set-main").innerText();
  check((await pluginsText()).includes("Henüz eklentin yok") && (await page.locator("[data-plugins-catalog]").count()) === 1, "plugins: none installed, the catalog not asked for");
  check((await page.locator(".plg-none li").count()) === 3 && (await pluginsText()).includes("1. Listeye bak"), "plugins: what to do, step by step");
  if (shots) { await page.waitForTimeout(800); await page.screenshot({ path: path.join(shots, "plugins-none.png") }); }
  await page.click("[data-plugins-catalog]");
  check(await until(async () => (await page.locator('[data-plugin="files"]').count()) === 1, TIMEOUT), "plugins: the catalog came");
  const pluginOffered = await page.locator('[data-plugin="files"]').innerText();
  check(pluginOffered.includes("Dosya yöneticisi") && pluginOffered.includes("Sekmeler ve önizlemeler") && pluginOffered.includes("Lisans MIT") && pluginOffered.includes("Rengi ve görünümü Kabuk'a uyar") && (await page.locator('[data-plugin-install="files"]').count()) === 1, `plugins: the file manager offered (${pluginOffered.replace(/\n/g, " ")})`);
  check(pluginOffered.includes("Kur · 54 MB") && !pluginOffered.includes("Nasıl açılır"), "plugins: its size said, how it is used not yet");
  if (shots) await page.screenshot({ path: path.join(shots, "plugins.png") });
  fs.mkdirSync(path.join(dir, "plugins", "files", "1.2.1"), { recursive: true });
  fs.writeFileSync(path.join(dir, "plugins", "files", "installed.json"), JSON.stringify({ version: "1.2.1", exe: "rustyfiles.exe", theme: true, name: { tr: "Dosya yöneticisi" }, default_folders: true }));
  await toRust({ op: "plugins" });
  const installedText = await page.locator('[data-plugin="files"]').innerText();
  check(installedText.includes("Kurulu sürüm 1.2.1") && (await page.locator('[data-plugin-open="files"]').count()) === 1 && (await page.locator('[data-plugin-install="files"]').count()) === 0, `plugins: installed, can be opened (${installedText.replace(/\n/g, " ")})`);
  const byDefault = page.locator('[data-plugin-default="files"]');
  check((await byDefault.getAttribute("role")) === "switch" && (await byDefault.getAttribute("aria-checked")) === "false" && (await byDefault.getAttribute("data-on")) === "true", "plugins: the file manager can be made the default");
  check(installedText.includes("Nasıl açılır?") && installedText.includes("“Dosya yöneticisi” yaz") && (await page.locator('[data-plugin="files"] .plg-use kbd').count()) >= 3, "plugins: how it is opened, with the keys");
  const cut = await page.$$eval(".plg", (l) => l.filter((e) => e.scrollHeight > e.clientHeight + 1).length);
  check(cut === 0 && (await byDefault.isVisible()), "plugins: the card is as tall as what is in it");
  if (shots) await page.screenshot({ path: path.join(shots, "plugins-installed.png") });
  await page.evaluate(() => window.__fromRust(JSON.stringify({ op: "plugins", fetched: true, busy: "files", error: null, items: [{ id: "files", name: "Dosya yöneticisi", description: "", license: "MIT", source: "", listed: "1.2.1", installed: null, standing: "not-installed", theme: true, for_this_pc: true, size: 57093013, can_default: false, is_default: false }] })));
  await page.evaluate(() => window.__fromRust(JSON.stringify({ op: "plugin-progress", id: "files", got: 28546506, total: 57093013 }))); await settled();
  check((await page.getAttribute('[data-plugin="files"] [role=progressbar]', "aria-valuenow")) === "50" && (await page.locator("[data-plugin-install]").count()) === 0, "plugins: a download shown as it comes");
  if (shots) await page.screenshot({ path: path.join(shots, "plugins-progress.png") });
  await toRust({ op: "plugins" });
  await page.click('[data-plugin-default="files"]'); await settled();
  check(ops[ops.length - 1] === "plugin-default" && (await page.locator(".set-main .note[role=alert]").innerText()).startsWith("Olmadı"), "plugins: a default that could not be set says so");
  await page.click('[data-plugin-remove-ask="files"]'); await settled();
  check(fs.existsSync(path.join(dir, "plugins", "files")) && (await page.locator("[data-plugin='files'] [role=alertdialog]").innerText()).includes("Dosya yöneticisi kaldırılsın mı?"), "plugins: asked before it is removed");
  await page.click("[data-plugin-keep]"); await settled();
  check((await page.locator("[data-plugin='files'] [role=alertdialog]").count()) === 0 && fs.existsSync(path.join(dir, "plugins", "files")), "plugins: kept");
  await page.click('[data-plugin-remove-ask="files"]'); await settled();
  await page.click('[data-plugin-remove="files"]'); await settled();
  check(!fs.existsSync(path.join(dir, "plugins", "files")) && (await page.locator('[data-plugin-install="files"]').count()) === 1, "plugins: removed, offered again");

  // PLAN M19 U11: Ollama's address, in kabuk.toml alone before: one without http is
  // refused and says why, a right one is written and named in the status.
  await go("wall");
  await page.click(`[data-walltab="gen"]`); await settled();
  await page.click(`[data-set="create.provider"][data-val='"ollama"']`); await settled();
  const address = async (text) => { await page.fill("#gen-ollama-url", text); await page.press("#gen-ollama-url", "Tab"); await settled(); };
  await address("localhost:11434");
  check(!/ollama_url/.test(toml()) && (await page.locator("[data-refusal]").innerText()).includes("localhost:11434"), "ollama: an address without http refused, and why");
  await address("http://192.168.1.20:11434");
  check(await until(() => /ollama_url = "http:\/\/192\.168\.1\.20:11434"/.test(toml())), "ollama: its address written");
  check(await until(async () => (await page.locator(".conn .st").innerText()).includes("192.168.1.20")), "ollama: the status names the address");
  await page.click(`[data-set="create.provider"][data-val='"claude"']`); await settled();
  check(await until(async () => (await page.locator("#gen-ollama-url").count()) === 0), "ollama: its address only with Ollama chosen");

  // Create: a wallpaper from a stand-in Ollama; its first answer is too bright and goes
  // back to the model with the reason, the second passes, is previewed and applied.
  const reply = (hlsl) => "```toml\n" + SAMPLE_TOML + "```\n```hlsl\n" + hlsl + "```\n";
  const ollama = await fakeOllama([reply(BRIGHT_HLSL), reply(SAMPLE_HLSL)]);
  fs.writeFileSync(config, `schema = 1\n[language]\nlanguage = "tr"\n[create]\nprovider = "ollama"\nollama_url = "http://127.0.0.1:${ollama.port}"\n`);
  await page.evaluate(() => window.chrome.webview.postMessage('{"op":"load"}')); await settled();
  await go("wall");
  await page.click(`[data-walltab="gen"]`); await settled();
  check(await page.locator("[data-genrun]").isDisabled(), "create: waits for a connection");
  await page.click("[data-genconnect]"); await settled();
  check(await until(async () => (await page.locator(".conn .st").innerText()).includes("test-coder:7b")), "create: Ollama's coding model found");
  // A CI runner has no graphics card: every wallpaper takes too long a frame there and
  // is refused, as it would be on such a machine. The creation runs on the host and in
  // the test VM (docs/TESTING.md).
  if (process.env.CI) {
    console.log("skip  create: no graphics card on a CI runner");
  } else {
    await page.fill("#gen-prompt", "yavaş kurdeleler");
    await page.click("[data-genrun]");
    await page.waitForSelector("[data-genapply]", { timeout: CREATE_TIMEOUT });
    await settled();
    const chats = ollama.seen.filter((r) => r.url === "/api/chat").map((r) => JSON.parse(r.body));
    check(chats.length === 2 && chats[0].model === "test-coder:7b", `create: the model asked twice (${chats.length})`);
    const fix = chats[1] ? chats[1].messages[chats[1].messages.length - 1].content : "";
    check(/average brightness/.test(fix), "create: the refusal's reason went back to the model");
    check((await page.locator(".gen-steps li.ok").count()) === 4, "create: every step passed");
    check((await page.locator("[data-gentries]").innerText()).includes("2/3"), "create: the second try shown");
    check((await page.locator(".gen-res img").getAttribute("src") || "").startsWith("data:image/bmp;base64,"), "create: previewed");
    if (shots) await page.screenshot({ path: path.join(shots, "wall-create.png") });
    await page.click("[data-genapply]");
    check(await until(() => /kind = "generated"/.test(toml()) && /generated = "gen-\d+"/.test(toml())), `create: applied as the wallpaper${errors.length ? " " + errors.join(" | ") : ""}`);
    const kept = fs.readdirSync(path.join(dir, "walls"));
    check(kept.length === 1 && fs.readFileSync(path.join(dir, "walls", kept[0], "wall.hlsl"), "utf8") === SAMPLE_HLSL, "create: kept in the state folder");
    const card = page.locator(`[data-gen="${kept[0]}"]`);
    check((await card.count()) === 1 && (await card.getAttribute("aria-pressed")) === "true", "create: chosen in the list");
  }
  ollama.server.close();

  // A key typed in for Claude lands in Credential Manager only, and goes on Disconnect.
  await page.click(`[data-walltab="gen"]`); await settled();
  await page.click(`[data-set="create.provider"][data-val='"claude"']`); await settled();
  await page.click("[data-genkey]"); await settled();
  await page.fill("#gen-key", KEY);
  await page.click("[data-genkeysave]"); await settled();
  check(await until(async () => (await page.locator("[data-genforget]").count()) === 1), "key: stored, shown as connected");
  check(filesHolding(dir, KEY).length === 0, `key: in no file or log (${filesHolding(dir, KEY).join(", ")})`);
  check(!(await page.content()).includes(KEY), "key: not left in the page");
  await page.click("[data-genforget]"); await settled();
  check(await until(async () => (await page.locator("[data-genkey]").count()) === 1), "key: removed on Disconnect");

  // PLAN M19 U17: screen readers name every control. Chromium's own accessibility tree
  // (what Narrator reads through WebView2) on every page and in the states that draw more
  // (the shortcut recorder waiting, a rule being edited, the Create tab, a custom delay):
  // nothing one can press, switch, slide, pick or type into is unnamed, and everything the
  // page's clicks reach is a control the keyboard reaches too.
  {
    const cdp = await ctx.newCDPSession(page);
    await cdp.send("Accessibility.enable");
    const CONTROLS = new Set(["button", "checkbox", "switch", "slider", "combobox", "textbox", "searchbox", "spinbutton", "link", "radio", "tab", "menuitem", "listbox", "option"]);
    const src = fs.readFileSync(path.join(root, "apps", "kabuk-settings", "ui", "settings.js"), "utf8");
    const clicked = [...new Set([...src.matchAll(/on\("\[(data-[a-z-]+)/g)].map((m) => m[1]))];
    const unnamed = async () => {
      const { nodes } = await cdp.send("Accessibility.getFullAXTree");
      const bad = nodes.filter((n) => !n.ignored && CONTROLS.has(n.role && n.role.value) && !String((n.name && n.name.value) || "").trim());
      const html = [];
      for (const n of bad) {
        const { object } = await cdp.send("DOM.resolveNode", { backendNodeId: n.backendDOMNodeId }).catch(() => ({ object: null }));
        const text = object ? await cdp.send("Runtime.callFunctionOn", { objectId: object.objectId, functionDeclaration: "function () { return this.outerHTML.slice(0, 120); }", returnByValue: true }) : null;
        html.push(`${n.role.value}: ${text ? text.result.value : "?"}`);
      }
      return html;
    };
    const unreachable = () => page.$$eval(clicked.map((a) => `[${a}]`).join(","), (els) => els
      .filter((el) => !el.matches("button, input, select, textarea, a[href], [role][tabindex]"))
      .map((el) => el.outerHTML.slice(0, 120)));
    const audit = async (where) => {
      const names = await unnamed();
      check(names.length === 0, `${where}: every control named${names.length ? ": " + names.join(" | ") : ""}`);
      const reach = await unreachable();
      check(reach.length === 0, `${where}: every clicked part a control${reach.length ? ": " + reach.join(" | ") : ""}`);
    };
    check(clicked.length > 20, `the page's clicked parts found (${clicked.length})`);
    // The check itself finds an unnamed control and a clicked part that is none.
    await page.evaluate(() => document.body.insertAdjacentHTML("beforeend", '<button id="a11y-probe" type="button"></button><span id="a11y-probe-2" data-set="x"></span>'));
    check((await unnamed()).length === 1 && (await unreachable()).length === 1, "the screen reader check finds what is missing");
    await page.evaluate(() => { document.getElementById("a11y-probe").remove(); document.getElementById("a11y-probe-2").remove(); });
    for (const p of PAGES) {
      await go(p);
      await audit(p);
    }
    // The shortcut recorder waiting for keys says so as it comes.
    await go("keys");
    // PLAN M19 U10: the shortcut that puts the keyboard on the bar's tray (DECISIONS D98).
    const trayKeys = (await page.locator(`[data-chord="shortcuts.focus_bar"]`).first().innerText()).replace(/\s+/g, "");
    check(trayKeys === "WinB", `keys: the bar's tray shortcut shown (${trayKeys})`);
    // DECISIONS D107: the quick settings' shortcut, which works over a game too.
    const quickKeys = (await page.locator(`[data-chord="shortcuts.quick_settings"]`).first().innerText()).replace(/\s+/g, "");
    check(quickKeys === "WinAltS", `keys: the quick settings' shortcut shown (${quickKeys})`);
    await page.click(`[data-chord="shortcuts.launcher"]`); await settled();
    const waiting = page.locator(".keys [role=status]");
    check((await waiting.count()) === 1 && (await waiting.getAttribute("aria-live")) === "polite", "keys: the recorder's wait is told");
    await audit("keys, recording");
    await page.keyboard.press("Escape"); await settled();
    // Each shortcut's buttons are a group named by their row.
    const group = await page.locator(`[data-chord="shortcuts.launcher"]`).first().evaluate((b) => (b.closest("[role=group]") || {}).ariaLabel || "");
    check(group.trim().length > 0 && !group.includes("<"), `keys: a shortcut's buttons named by their row (${group})`);
    await go("rules");
    await page.click(`[data-rule-new="pick"]`); await settled();
    await until(async () => (await page.locator("[data-rule-win]").count()) > 0);
    await audit("rules, a rule edited");
    await go("wall");
    await page.click(`[data-walltab="gen"]`); await settled();
    await audit("wall, create");
    await page.click(`[data-walltab="pick"]`); await settled();
    await go("oled");
    if (await page.locator(`[data-dim="custom"]`).count()) {
      await page.click(`[data-dim="custom"]`); await settled();
      await audit("oled, a custom delay");
    }
    await cdp.detach();
  }

  // PLAN M26: the introduction, opened from the About page and as the shell opens it.
  {
    await restart();
    await go("about");
    await page.click("[data-welcome]"); await settled();
    const at = () => page.$eval(".wel", (el) => el.dataset.step);
    const next = async () => { await page.click(".wel-next"); await settled(); };
    const shot = async () => { if (shots) { await page.waitForTimeout(900); await page.screenshot({ path: path.join(shots, `welcome-${await at()}.png`) }); } };
    const seen = [];
    const drawn = async () => {
      const step = await at();
      seen.push(step);
      const said = await page.$eval(".wel", (el) => el.innerText);
      check(!/\bwel-|undefined/.test(said), `introduction, ${step}: every word there`);
      await shot();
    };
    await drawn();
    await next(); await drawn();
    await page.click(`[data-wel-set="appearance.look"][data-val='"konsol"']`); await settled();
    await page.click(`[data-wel-set="appearance.mode"][data-val='"light"']`); await settled();
    await page.click(`[data-wel-set="appearance.accent"][data-val='"#7fe0b5"']`); await settled();
    check(await until(() => /look = "konsol"/.test(toml()) && /mode = "light"/.test(toml()) && /accent = "#7fe0b5"/.test(toml())), `introduction: look, mode and accent written (${toml().match(/\[appearance\][^[]*/)?.[0].replace(/\n+/g, " ")})`);
    // Pressed while the look just chosen still opens, over the page: the click counts.
    const swatch = await page.locator(`[data-wel-set="appearance.accent"][data-val='"#fbc419"']`).boundingBox();
    await page.mouse.move(swatch.x + swatch.width / 2, swatch.y + swatch.height / 2);
    await page.mouse.down();
    await page.evaluate(() => window.chrome.webview.postMessage('{"op":"load"}')); await settled();
    const before = ops.filter((o) => o === "set").length;
    await page.mouse.up(); await settled();
    const kept = await until(() => /accent = "#fbc419"/.test(toml()));
    const given = ops.filter((o) => o === "set").length - before;
    check(kept && given === 1, `introduction: a click while a look opens counts, once (${given})`);
    check((await page.locator(`.wel-look.on`).getAttribute("data-code")) === "e", "introduction: the chosen look marked in place");
    await next(); await drawn();
    await page.click(`[data-wel-set="windows.default_layout"][data-val='"floating"']`); await settled();
    check(await until(() => /default_layout = "floating"/.test(toml())), "introduction: windows free");
    await next(); await drawn();
    await page.click(`[data-wel-set="bar.position"][data-val='"left"']`); await settled();
    await page.click(`[data-wel-set="bar.autohide"]`); await settled();
    check(await until(() => /position = "left"/.test(toml()) && /autohide = true/.test(toml())), "introduction: the bar at the left, hiding");
    check(await until(async () => (await page.$eval(".wel-screen", (el) => el.dataset.edge + el.dataset.hides)) === "lefttrue"), "introduction: the small desktop follows");
    await next(); await drawn();
    check(ops.at(-1) === "capture-keys", "introduction: the keys are held while they are tried");
    const keys = await page.locator("[data-wel-try]").count();
    await page.evaluate(() => window.__fromRust(JSON.stringify({ op: "chord", chord: "Win+R" })));
    await page.click(`[data-wel-try="overview"]`); await settled();
    check(keys === 4 && (await page.locator(".wel-key.done").count()) === 2, `introduction: a shortcut pressed and one clicked are tried (${keys})`);
    await next(); await drawn();
    check(seen.join() === "hello,look,windows,bar,keys,done", `introduction: its steps in order (${seen})`);
    await page.click("[data-wel-finish]"); await settled();
    check((await page.locator(`[data-page="about"].on`).count()) === 1 && !ops.includes("close"), "introduction: asked for from About, it ends there");
    await page.goto(`${ORIGIN}index.html?again#welcome`); await page.waitForSelector(".wel"); await settled();
    await page.click("[data-wel-skip]"); await settled();
    check(ops.at(-1) === "close", "introduction: skipped on the first start, the window closes");
    await page.goto(`${ORIGIN}index.html`); await page.waitForSelector(".set-nav"); await restart();
  }

  // The language switches the words.
  await go("lang");
  await page.click(`[data-set="language.language"][data-val='"en"']`); await settled();
  check(await until(async () => (await page.locator(".set-nav").first().innerText()).includes("Appearance")), "English after switching");
  await page.fill("#set-search", "hot corners"); await settled();
  check((await page.locator(".set-found button").first().innerText()).startsWith("Hot corners"), "search: in the language switched to");
  await page.press("#set-search", "Escape"); await settled();

  // PLAN M19 U1: a mistake in kabuk.toml is shown, with where, and a way to the file.
  const good = toml();
  fs.writeFileSync(config, good + "\nbroken = [\n");
  await page.reload(); await settled();
  const banner = await page.locator(".set-main .note[role=alert]").first().innerText().catch(() => "");
  check(banner.includes("kabuk.toml") && (await page.locator("[data-open-config]").count()) === 1, `the file's mistake is shown: ${banner}`);
  fs.writeFileSync(config, good);

  check(errors.length === 0, `no script errors${errors.length ? ": " + errors.join(" | ") : ""}`);
  await browser.close();
  bridge.stdin.end();
  fs.rmSync(dir, { recursive: true, force: true });
  if (failures) { console.log(`${failures} check(s) failed`); process.exit(1); }
  console.log("settings page checks passed");
}

main().catch((e) => { console.error(e); process.exit(1); });
