// The introduction (PLAN M26, DECISIONS D116): six steps that greet a new user, let them
// choose the look, how windows stand and where the bar is, and try the main shortcuts.
// Beside the words stands a small desktop that does what is being talked about. It runs in
// the settings window (`kabuk-settings --module welcome`); what is chosen is written to
// kabuk.toml as any setting is, so the real desktop changes with it. Every word comes from
// the language files.
"use strict";
window.kabukWelcome = function (host) {
  const { t, tv, icon, escapeHtml, set, post, art, lookNames, code, kbds, motion } = host;
  const STEPS = ["hello", "look", "windows", "bar", "keys", "done"];
  const EDGES = ["top", "bottom", "left", "right"];
  // How long each picture of the windows step stays, and how long a tried shortcut shows.
  const SCENE_MS = 1500;
  const TRIED_MS = 1600;
  let step = 0;
  let forward = true;
  let drawn = null; // what the page was built for: step, language and mode
  let scene = 0;
  let sceneTimer = 0;
  let triedTimer = 0;
  let tried = new Set();
  let holding = false; // the shortcuts step has the keyboard

  const S = () => host.state();
  const cfg = () => S().config;
  const root = () => document.querySelector(".wel");
  const first = (v) => (Array.isArray(v) ? v[0] : v) || "";

  /** The shortcuts to try, as the user bound them; one bound to nothing is left out. */
  function shortcuts() {
    const s = cfg().shortcuts;
    return [
      ["launcher", first(s.launcher)],
      ["workspace", s.workspace ? `${s.workspace}+2` : ""],
      ["overview", first(s.overview)],
      ["float", first(s.toggle_float)],
    ].filter(([, chord]) => chord);
  }

  const edge = () => {
    const p = cfg().bar.position;
    return p === "default" ? art().lookPos[code()] : p;
  };
  const tiled = () => cfg().windows.default_layout === "tiling";

  /* ---------- the parts ---------- */
  /* Kabuk's mark (assets/logo): its five ribs open one after another, as a shell does. */
  const RIBS = [
    "M39.75 75.4L6.61 61.34A58 58 0 0 1 18.99 42.99L44.44 68.44A22 22 0 0 0 39.75 75.4Z",
    "M46.15 66.9L23.5 38.93A58 58 0 0 1 43.04 28.53L53.57 62.96A22 22 0 0 0 46.15 66.9Z",
    "M55.8 62.4L48.93 27.07A58 58 0 0 1 71.07 27.07L64.2 62.4A22 22 0 0 0 55.8 62.4Z",
    "M66.43 62.96L76.96 28.53A58 58 0 0 1 96.5 38.93L73.85 66.9A22 22 0 0 0 66.43 62.96Z",
    "M75.56 68.44L101.01 42.99A58 58 0 0 1 113.39 61.34L80.25 75.4A22 22 0 0 0 75.56 68.44Z",
  ];
  const mark = () => `<svg class="wel-mark" viewBox="4 23 112 65" aria-hidden="true">
    ${RIBS.map((d, i) => `<path class="rib${i === 2 ? " mid" : ""}" style="--r:${Math.abs(i - 2)};--turn:${(2 - i) * 34}deg" d="${d}"/>`).join("")}
    <rect class="foot" x="44" y="80" width="32" height="6" rx="3"/></svg>`;

  const words = (k) => `<h2 class="wel-t" tabindex="-1">${t(`wel-${k}`)}</h2><p class="wel-d">${t(`wel-${k}-d`)}</p>`;

  function pick(path, value, now, label, hint, picture) {
    const on = value === now;
    return `<button class="wel-pick${on ? " on" : ""}" type="button" data-wel-set="${path}" data-val='${escapeHtml(JSON.stringify(value))}' aria-pressed="${on}">
      ${picture}<span><b>${label}</b>${hint ? `<span class="h">${hint}</span>` : ""}</span><i class="wel-tick">${icon("check")}</i></button>`;
  }

  const BODY = {
    hello: () => words("hello"),
    look: () => {
      const A = art();
      const accent = cfg().appearance.accent;
      const own = accent === "theme";
      const cards = A.looks.filter((d) => lookNames[d]).map((d, i) => {
        const on = d === code();
        return `<button class="theme-card wel-look${on ? " on" : ""}" style="--i:${i}" type="button" data-wel-set="appearance.look" data-val='"${lookNames[d]}"' data-code="${d}" aria-pressed="${on}"><span class="tp">${A.miniLook[d].replaceAll("VAR", on && !own ? accent : A.lookDefaults[d])}</span><span class="tn">${t("looks-" + d)}</span></button>`;
      }).join("");
      const modes = [["dark", t("dark")], ["light", t("light")], ["system", t("modeSystem")]].map(([v, n]) => {
        const on = cfg().appearance.mode === v;
        return `<button type="button" data-wel-set="appearance.mode" data-val='"${v}"' class="${on ? "on" : ""}" aria-pressed="${on}">${n}</button>`;
      }).join("");
      const swatches = `<button class="swatch def${own ? " on" : ""}" type="button" data-wel-set="appearance.accent" data-val='"theme"' aria-pressed="${own}" aria-label="${t("themeAccent")}" title="${t("themeAccent")}"></button>`
        + A.accentList.map((x) => `<button class="swatch${x === accent ? " on" : ""}" type="button" style="background:${x}" data-wel-set="appearance.accent" data-val='"${x}"' aria-pressed="${x === accent}" aria-label="${t("accents-" + x.slice(1))}" title="${t("accents-" + x.slice(1))}"></button>`).join("");
      return `${words("look")}<div class="wel-looks">${cards}</div>
        <div class="wel-line"><span class="seg" role="group" aria-label="${escapeHtml(t("modeLbl"))}">${modes}</span><span class="swatches" role="group" aria-label="${escapeHtml(t("accent"))}">${swatches}</span></div>`;
    },
    windows: () => `${words("windows")}<div class="wel-picks">
      ${pick("windows.default_layout", "tiling", cfg().windows.default_layout, t("wel-tiled"), t("wel-tiled-h"), `<span class="wel-pic tiled"><i></i><i></i><i></i></span>`)}
      ${pick("windows.default_layout", "floating", cfg().windows.default_layout, t("wel-free"), t("wel-free-h"), `<span class="wel-pic free"><i></i><i></i></span>`)}</div>`,
    bar: () => `${words("bar")}<div class="wel-picks two">${EDGES.map((e) =>
      pick("bar.position", e, edge(), t("positions-" + e), "", `<span class="wel-pic edge" data-edge="${e}"><i></i></span>`)).join("")}</div>
      <div class="set-row wel-row"><span><b>${t("autohide")}</b><span class="h">${t("autohideH")}</span></span><button class="tgl" type="button" role="switch" data-wel-set="bar.autohide" data-val="flip" aria-checked="${!!cfg().bar.autohide}" aria-label="${escapeHtml(t("autohide"))}"></button></div>`,
    keys: () => `${words("keys")}<div class="wel-keys">${shortcuts().map(([k, chord], i) =>
      `<button class="wel-key${tried.has(k) ? " done" : ""}" style="--i:${i}" type="button" data-wel-try="${k}"><span class="wel-caps">${kbds(chord)}</span><span class="wel-kt">${t(`wel-key-${k}`)}</span><i class="wel-tick">${icon("check")}</i></button>`).join("")}</div>`,
    done: () => {
      const card = first(cfg().shortcuts.keys_card);
      const line = (chord, words) => `<div class="wel-note"><span class="wel-caps">${kbds(chord)}</span><span>${words}</span></div>`;
      return `${words("done")}<div class="wel-notes">${card ? line(card, t("wel-help-keys")) : ""}${line("Ctrl+Alt+Shift+End", t("wel-help-exit"))}</div>`;
    },
  };

  /* The small desktop: a bar with workspaces, an app row and a clock; three windows; the
     launcher and the overview, which the shortcuts bring. */
  const stage = () => `<div class="wel-stage" aria-hidden="true"><div class="wel-screen">
      <div class="wd-space">
        <div class="wd-win w1"><b></b><i></i><i></i><i></i></div>
        <div class="wd-win w2"><b></b><i></i><i></i></div>
        <div class="wd-win w3"><b></b><i></i><i></i></div>
      </div>
      <div class="wd-space other"><div class="wd-win w4"><b></b><i></i><i></i></div><div class="wd-win w5"><b></b><i></i><i></i></div></div>
      <div class="wd-launch"><span></span><i></i><i></i><i></i></div>
      <div class="wd-bar"><span class="wd-ws"><i></i><i></i><i></i></span><span class="wd-apps"><i></i><i></i><i></i><i></i></span><span class="wd-clock"></span></div>
    </div>${mark()}</div>`;

  function build() {
    const k = STEPS[step];
    const last = step === STEPS.length - 1;
    return `<div class="screen settings-screen wel-page" data-dir="${code()}" data-mode="${S().mode}" data-motion="${cfg().appearance.animations}">
      <main class="wel" data-step="${k}">
        <section class="wel-side">
          <div class="wel-body ${forward ? "next" : "prev"}">${BODY[k]()}</div>
          <div class="wel-foot">
            <div class="wel-dots" role="img" aria-label="${escapeHtml(tv("wel-step", `${step + 1} / ${STEPS.length}`))}">${STEPS.map((_, i) => `<i class="${i === step ? "on" : i < step ? "past" : ""}"></i>`).join("")}</div>
            <div class="wel-go">
              ${step > 0 ? `<button class="set-btn ghost" type="button" data-wel-back>${t("wel-back")}</button>` : `<button class="set-btn ghost" type="button" data-wel-skip>${t("wel-skip")}</button>`}
              ${last ? `<button class="set-btn ghost" type="button" data-wel-settings>${t("wel-settings")}</button>` : ""}
              <button class="set-btn wel-next" type="button" ${last ? "data-wel-finish" : "data-wel-next"}>${t(step === 0 ? "wel-start" : last ? "wel-finish" : "wel-next")}</button>
            </div>
          </div>
        </section>
        ${stage()}
      </main></div>`;
  }

  /* ---------- the small desktop ---------- */
  function pose() {
    const el = root();
    if (!el) return;
    const k = STEPS[step];
    const screen = el.querySelector(".wel-screen");
    screen.dataset.edge = edge();
    screen.dataset.hides = String(k === "bar" && !!cfg().bar.autohide);
    screen.dataset.layout = tiled() ? "tiled" : "free";
    screen.dataset.count = k === "windows" ? String((scene % 3) + 1) : "3";
  }
  /** The windows step opens one window after another, for as long as it is looked at. */
  function play() {
    clearTimeout(sceneTimer);
    if (STEPS[step] !== "windows" || motion() !== "full" || document.hidden) { scene = 2; pose(); return; }
    pose();
    sceneTimer = setTimeout(() => { scene++; play(); }, SCENE_MS);
  }
  /** What a shortcut does, shown on the small desktop. */
  function tryOut(k) {
    if (STEPS[step] !== "keys") return;
    tried.add(k);
    const el = root();
    const row = el.querySelector(`[data-wel-try="${k}"]`);
    row?.classList.add("done");
    row?.classList.remove("hit");
    void row?.offsetWidth; // so pressing it again plays again
    row?.classList.add("hit");
    const screen = el.querySelector(".wel-screen");
    screen.dataset.does = k;
    clearTimeout(triedTimer);
    triedTimer = setTimeout(() => { delete screen.dataset.does; }, TRIED_MS);
    if (shortcuts().every(([x]) => tried.has(x))) el.querySelector(".wel-next").classList.add("ready");
  }

  /* While the shortcuts are tried Kabuk and Windows must not act on them: Rust takes the
     keys and sends each chord, as for the shortcut recorder. */
  function hold(on) {
    if (on === holding) return;
    holding = on;
    post({ op: "capture-keys", on });
  }
  function chord(c) {
    if (!holding) return false;
    const hit = shortcuts().find(([, x]) => x === c);
    if (hit) { tryOut(hit[0]); return true; }
    if (c === "Enter") { go(1); return true; }
    // The keyboard's other ways through the page work again.
    if (c === "Tab" || c === "Shift+Tab" || c === "Esc") { hold(false); root()?.querySelector(".wel-next")?.focus(); }
    return true;
  }

  /* ---------- steps ---------- */
  function go(by) {
    const to = Math.min(Math.max(step + by, 0), STEPS.length - 1);
    if (to === step) return;
    forward = to > step;
    step = to;
    scene = 0;
    render();
    root()?.querySelector(".wel-t")?.focus({ preventScroll: true });
  }
  function leave() {
    clearTimeout(sceneTimer);
    clearTimeout(triedTimer);
    hold(false);
    drawn = null;
    step = 0;
    forward = true;
    tried = new Set();
  }

  /** Draws the step; one already there takes the new state in place, so nothing on it
      starts over when a setting changes. */
  function render() {
    const app = document.getElementById("app");
    const now = `${step} ${S().lang}`;
    if (drawn !== now || !root()) {
      drawn = now;
      app.innerHTML = build();
      if (tried.size && shortcuts().every(([x]) => tried.has(x))) root().querySelector(".wel-next").classList.add("ready");
    } else {
      const page = app.querySelector(".wel-page");
      page.dataset.dir = code();
      page.dataset.mode = S().mode;
      page.dataset.motion = cfg().appearance.animations;
      // What is chosen now, on the controls that stay.
      const fresh = document.createElement("template");
      fresh.innerHTML = BODY[STEPS[step]]();
      const controls = (el) => [...el.querySelectorAll("[data-wel-set]")];
      const next = controls(fresh.content);
      controls(app).forEach((el, i) => {
        const n = next[i];
        if (!n) return;
        el.className = n.className;
        for (const a of ["aria-pressed", "aria-checked"]) if (n.hasAttribute(a)) el.setAttribute(a, n.getAttribute(a));
        const [tp, from] = [el.querySelector(".tp"), n.querySelector(".tp")];
        if (tp && from && tp.innerHTML !== from.innerHTML) tp.innerHTML = from.innerHTML;
      });
    }
    host.tokens(app.querySelector(".screen"));
    hold(STEPS[step] === "keys" && document.hasFocus());
    play();
    document.title = t("setBrand");
  }

  function click(e) {
    const on = (sel) => e.target.closest(sel);
    let el;
    if ((el = on("[data-wel-set]"))) {
      const path = el.dataset.welSet;
      set(path, el.dataset.val === "flip" ? el.getAttribute("aria-checked") !== "true" : JSON.parse(el.dataset.val));
    } else if ((el = on("[data-wel-try]"))) tryOut(el.dataset.welTry);
    else if (on("[data-wel-next]")) go(1);
    else if (on("[data-wel-back]")) go(-1);
    else if (on("[data-wel-settings]")) { leave(); post({ op: "resizable" }); host.open("look"); }
    else if (on("[data-wel-skip]") || on("[data-wel-finish]")) {
      // Asked for again from the About page it goes back there; on the first start it is done.
      const back = host.back();
      if (back) { leave(); host.open(back); } else { hold(false); post({ op: "close" }); }
    }
  }
  const here = () => host.page() === "welcome" && S();
  window.addEventListener("blur", () => { if (here()) hold(false); });
  window.addEventListener("focus", () => { if (here()) hold(STEPS[step] === "keys"); });
  document.addEventListener("visibilitychange", () => { if (here()) play(); });

  return { render, click, chord, leave };
};
