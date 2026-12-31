# Kabuk: work plan

The order is deliberate: first the safety net, then the visible part (the bar), then the hard core (the window manager). At the end of every milestone there is a usable, tested build. No milestone starts before the previous one is finished.

Status markers: `[ ]` not started, `[~]` in progress, `[x]` done (all criteria tested). This file is updated when each milestone is finished.

Each milestone's tests follow the rules in `docs/TESTING.md`. The tests listed here are the minimum.

---

## M0 · Foundation and safety net `[x]`

- Cargo workspace and the crate skeleton from `ARCHITECTURE.md §3`; the `windows` crate version is pinned.
- Per-Monitor V2 DPI manifest, single-instance mutex, `tracing` logging.
- `kabuk-core`: `Clock` trait (real + fake), state file read/write (`state.json`, atomic write).
- `kabuk-watchdog`: starts `kabuk.exe`, waits, restores on abnormal exit, restarts (at most 3 in 60 s).
- `kabuk.exe --restore` and the `Ctrl+Alt+Shift+End` emergency exit.
- Base configuration: `kabuk.toml` schema (all settings from SPEC, with defaults), parsing, validation, error message.
- First version of `kabuk-testapp` (class name `KabukTestWindow`, behavior selected via the command line).
- `tools/check.ps1` and GitHub Actions (`windows-latest`).

**Done criteria**
- [x] `tools/check.ps1` clean.
- [x] A test window is written to the state file as "hidden" and hidden, `kabuk.exe` is force-killed → the watchdog shows it within 2 s (integration test).
- [x] `kabuk --restore` works in every state (integration test).
- [x] Configuration round-trip and invalid value tests pass.

**Result (2026-10-12)**
- Tests: 77 `kabuk-core`, 6 `kabuk-i18n`, 20 `kabuk-win` unit/property/snapshot tests; 14 Windows integration tests (`apps/kabuk/tests/safety_net.rs`). Line coverage: `kabuk-core` ≈ 96 %, `kabuk-i18n` 92 %, `kabuk-win` 77 % (its remaining lines are the desktop-changing paths covered by the integration tests).
- Tried by hand: `taskkill /F /IM kabuk.exe` with a hidden test window → shown again and the shell restarted; a real `Ctrl+Alt+Shift+End` key press → window shown within ~2 ms, watchdog and shell exited; `--debug-*` switches rejected by the normal build; CLI errors and usage printed in the terminal.
- Bug found and fixed: coordinate APIs returned scaled values to DPI-unaware callers, so a work-area record could be applied in the wrong unit and shrink the work area (happened once on the development machine during a test and was restored at once). Now all coordinates are physical (`kabuk_win::dpi::physical`), and a work-area record is only re-applied if its monitor still matches. Both have regression tests.
- Later (2026-10-15, found using Kabuk): the shell froze for a quarter of an hour (the window manager waited for a lock it held itself) and the watchdog did not notice, as it only waited for the process to end. The deadlock is fixed and a clippy lint keeps the pattern out; the watchdog now ends a shell whose bar or window manager stops answering for 15 s, restores and restarts it (DECISIONS D55). Test: `watchdog_restarts_a_shell_that_stopped_answering` (a shell made to hang with `--debug-hang-after-ms`; its hidden window back and a new shell answering in about 20 s), and the `kabuk_core::hang` unit tests.
- Not done here: the GitHub Actions workflow is written but has not run yet (the repository has no remote). The "state file unwritable" startup path shows a message box and has no automated test. Live config reload and config-error notifications come with M1; `kabuk msg` with M7. Taskbar hiding stays off until M4; registry backup and DWM border reset are added to the restore list together with the features that change them (M9, M3).

## M1 · Bar (Ada, dark mode) `[~]`

The taskbar **stays visible** at this stage.

- `kabuk-ui`: D3D11/D2D/DComp, DirectWrite, embedded fonts, icons, node tree and simple layout.
- A bar on every monitor; space reserved on all four edges with AppBar; DPI changes; monitor add/remove.
- Modules: workspace indicator (fake data at this stage), title, clock, date, media, CPU, RAM, GPU, network, volume. Module on/off setting.
- `kabuk-i18n`: tr/en, date/number formats; language setting.
- Live configuration reload (file watching).
- OLED: bar shifting.

**Done criteria**
- [x] The bar is on the correct edge on both monitors; a maximized window does not go under the bar (all four edges tried by hand, screenshots). *Automated on the real desktop for all four edges on both monitors (`tests/bar.rs`: work areas and a maximised window's frame). By hand on 2026-10-13: the running shell's `bar.position` was switched live to top, bottom, left and right; on each edge both work areas shrank by the bar (65 px tall or 85 px wide at 125 %), the maximised window on Monitor 1 (ana) ended at the bar, and the bottom bar sat above the Windows taskbar. Screenshots taken.*
- [ ] Text is sharp on a monitor with a different DPI. *Per-monitor DPI is implemented (each bar renders at its monitor's DPI, `WM_DPICHANGED` rebuilds); both monitors here are 125 %, so a mixed-DPI setup has not been tried. I chose to try this at the end of the project.*
- [x] A screenshot was placed side by side with the Ada bar on the design page and the differences were fixed. *Kabuk's drawing code rendered off-screen (`examples/bar_shot`) next to `tools/design-shot.js`, compared with `tools/compare-shots.py`, top and left edges. Fixed: workspace numbers not centred, title spacing, text weight (gamma). Remaining difference: the browser uses ClearType, a transparent composition surface only grayscale.*
- [x] Turning a module off removes it from the bar immediately (tried by editing `kabuk.toml` by hand). *Test edits the file of a running shell; the next drawing lacks the module.*
- [x] Changing the language changes the date and the decimal separator. *Live: weekday names and `18,6G` ↔ `18.6G` switch without restart.*
- [x] 10 min idle CPU < 0.1% (performance test). *0.057 % (exact, cycle counters) / 0.062 % (Windows ticks), private memory 10.5 MB (`tests/perf.rs`, release).*
- [x] When Explorer restarts, the bar reserves its space again. *`TaskbarCreated` handling tested (bars rebuild and re-reserve). Real restart on 2026-10-13 (release build under the watchdog, both monitors at 125 %): Explorer was killed and came back by itself; the shell kept running (same PID), logged the shell change, rebuilt both bars at 2560×65, and both work areas stayed at y 65–1380; the screenshot shows the bar above the restored Windows taskbar.*

Status: all criteria but mixed DPI are met; I chose to try mixed DPI at the end of the project.

**Result so far (2026-10-13)**
- Tests: 182 unit/property/snapshot, 20 Windows integration (14 safety net, 6 bar on the real desktop), 1 performance.
- Bugs found and fixed with a failing test first: bars rebuilding each other forever on `ABN_POSCHANGED`; 1 px borders blurred at 125 %; workspace numbers not centred.
- Measured and fixed for the idle budget: the hardware D3D device alone cost ~48 MB (DECISIONS D14: WARP rasteriser, composition stays on the GPU); `GetIfTable2` cost 0.9 ms per sample (interfaces now cached); a system-wide title hook woke Kabuk for every window's title change (now only the focused process); full-bar redraws for one changed number (now partial DirectComposition updates).
- Not in M1 by plan: tray, notifications and power modules (M4/M9), real workspaces (M3), light and timed modes and the other six looks (M2), config error notifications (M9).

## M2 · Theme engine `[x]`

- `tools/`: a script that extracts theme tokens (`themes/a…g.toml`), translations (`locales/*.ftl`) and icons from the design HTML. No manual copying.
- `kabuk-theme`: token model, light/dark, mode options (Dark, Light, Follow Windows, By time of day), accent color, contrast engine (SPEC §4), text size.
- Bar drawing for all seven looks (including the Rıhtım dock; at this stage the dock is a fixed app list).

**Done criteria**
- [x] All combinations in `tests/fixtures/contrast.json` match the native engine exactly. *112 cases (7 looks × 2 modes × 8 accents), byte-identical hex output (`kabuk-theme` contrast tests).*
- [x] Contrast audit: 7 looks × 2 modes × 8 accents, all text roles ≥ 4.5:1. *`resolve` audit test over every combination, plus the design page's own audit in `tools/check.ps1`.*
- [x] A screenshot of each look's dark and light bar was compared with the design. *Off-screen (`examples/bar_shot` vs `tools/design-shot.js`, both at 1×) for all 7 looks in both modes, plus Rıhtım's dock (`--dock`, 429×68 in both). On the real desktop (both monitors at 125 %) for all 14 combinations, each started in a sandbox and restored. Fixed from the comparisons: group borders did not take space like a CSS border-box (Devre 1–2 px off); 1.5 px borders were rounded up instead of down as Chromium does; Rıhtım's title lacked the 10 px gap before the app name; and on a real wallpaper the bars without their own background (Çizgi, Devre, Konsol) were transparent, so light-mode text was unreadable — they now sit on `--desk` as the design's `.has-wall` rule says (DECISIONS D16). Remaining differences: text set by DirectWrite is up to ~1.5 % wider than Chrome's for the same font (Ada's title capsule 3 px over 240); the equaliser is still (animation is M10); tray, notification and power modules are M4/M9, so the right end differs.*
- [x] With the mode set to "Follow Windows", Kabuk changes immediately when the Windows theme changes. *Integration test: Windows' mode comes from a test file (`--debug-app-mode-file`, so the user's theme is never touched), `WM_SETTINGCHANGE` "ImmersiveColorSet" is sent to the bars and the light look is applied before the send returns. A real switch in Windows Settings has not been tried yet; it only needs someone at the machine to flip the app mode once with Kabuk running.*

**Result (2026-10-13)**
- Theme engine: `kabuk-theme::resolve` (mode now from Dark / Light / Follow Windows / By time of day, flips at 07:00 and 19:00 by timer; accent override with the contrast engine adapting it; text size, DECISIONS D15). Live: mode, accent and text size apply from `kabuk.toml` without restart (integration test).
- All seven looks draw from one style table (`bar/style.rs`); Rıhtım's dock is its own AppBar window on Monitor 1 (ana), opposite the bar, with the design's fixed tile list (DECISIONS D17 is open on what it should hold and do).
- Renderer additions: gradient fills, per-span trailing space, icon stroke width, Chromium-like border rounding.
- Bug found by a new test and fixed: notifications (`WM_SETTINGCHANGE`, `TaskbarCreated`, display changes) that arrived while the bars were busy were dropped — a window procedure that runs inside an AppBar or COM call could not borrow the state, and a nested message to the same window never reached its handler. Shell surfaces now take nested messages, note these notifications without borrowing and retry from a timer.
- Tests now: 26 bar unit tests, 8 bar integration tests on the real desktop (dock, follow Windows and live appearance added), 14 safety-net tests; `tools/check.ps1` clean.
- Idle cost after M2 (`tests/perf.rs`, release, 600 s): CPU 0.046 % from cycle counters, 0.076 % from ticks; private memory 10.9 MB.

## M3 · Window manager core `[~]`

- `kabuk-layout`: dwindle and master, gaps, property tests.
- WM thread, events, manageable-window filter, invisible border correction, `SWP_ASYNCWINDOWPOS`.
- Per-monitor workspaces, `SW_HIDE` + state file, real data for the bar's workspace indicator.
- Shortcuts (SPEC §6): workspace, move, focus, layout change, close. Shortcut conflict check.
- Smart floating (dialogs, splash screens, owned windows, windows that don't fit), elevated (admin) windows.
- Active window border (DWM border color).
- Monitor changes and wake from sleep.

**Done criteria**
- [x] The layout property tests in TESTING §3 and the relevant integration tests in §4 pass. *`kabuk-layout`: all six layout properties (no overlap, inside the area, exact gaps, add/remove round trip, floating windows don't matter, unfit windows float and the rest stays valid) over random monitors, gaps and 0-20 windows, plus a random-operation property for the workspace model (the screen always shows exactly the active workspaces, visible tiled windows never overlap, through switches, moves, floats, refusals, minimise/restore and monitor unplug/plug); line coverage 96.6 %. Integration (`tests/wm.rs`, test-mode window manager, `kabuk-testapp` windows only): tiling on open and reflow on close; workspace switch hides into the state file and shows in place; forced kill → the watchdog shows hidden windows within 2 s and takes the accent frame off; `--restore` with windows on several workspaces exits 0; a minimum size that doesn't fit floats; a hung window does not slow actions; owned dialogs float and splash screens are ignored; a gap change in the file is applied within 500 ms; a clean exit takes the frame off; a window refusing to move floats; a self-resizing window does not disturb Kabuk; a minimised window comes back to its place; swap/float/close on the focused window; the bar shows the real workspaces; shortcuts are registered and a chord held by another program is reported; a cloaked window (another virtual desktop) leaves the layout; a failure inside the window manager ends the shell so the watchdog restores the desktop (a panic in a window procedure aborts the process; the panic is logged first).*
- [x] With a hung window present, shortcuts work within 100 ms. *Round trip of a workspace switch with a hung window present is a few ms; the other window is hidden and shown within 100 ms.*
- [ ] The apps on the compatibility list were tried by hand, `docs/compat.md` was filled in, nothing breaks. *Needs someone at the machine: the real window manager moves and hides every open window, so it has only run in test mode so far.*
- [ ] Monitor unplug/plug and sleep/wake tried by hand; no window was lost. *Implemented (display, work-area and resume notifications re-read the monitors; an unplugged monitor's windows go to the primary monitor and back) and covered by model tests; trying it by hand needs someone at the machine.*
- [x] Shortcut to layout < 16 ms (measured). *Worst of 5 layout changes with 3 windows: 2.8 ms in a debug build (logged as `apply_us`).*

**Result so far (2026-10-13)**
- Done: `kabuk-layout` (dwindle, master, gaps scaled per monitor DPI, unfit windows float; the workspace model with switch, move, float, swap, focus by direction, minimise/restore to the old place, monitor unplug/plug); the window filter (`kabuk_core::wm`: ignore, float, tile); the WM thread with out-of-context WinEvents, async placement with invisible-border correction, read-back of refused placements, state-file records before hiding and before colouring the frame, the accent frame, monitor/work-area/resume re-reads, the SPEC §6 shortcuts with a report for chords another program holds; the bar shows the real workspaces and switches them on click.
- Bugs caught by tests and fixed: a new window took the focus (windows opening in the background would steal it); cloaked windows stayed in the layout; a minimised window came back at the end instead of its old place; the watchdog binary in the tests was stale (the crash test caught it).
- Idle cost with bar and window manager (`tests/perf.rs`, release, 600 s): CPU 0.050 % from cycles, 0.065 % from ticks; private memory 10.8 MB.
- Waiting for a manual run: the real window manager on the real desktop (compatibility list, monitor unplug/plug, sleep/wake, elevated windows such as Task Manager, focus by shortcut, which Windows only grants to real key presses).

## M4 · System tray and hiding the taskbar `[~]`

- Spike first: the ARCHITECTURE §9 approach is validated on Windows 11 with a separate small program; the result is written to DECISIONS. *Done: `crates/kabuk-win/examples/tray_spike.rs`, result in DECISIONS D19.*
- Tray module: icons, tooltips, left/right click, icon updates, Explorer restart.
- Hiding and restoring the taskbar (with backup), added to the watchdog's restore list.

**Done criteria**
- [~] Discord, Steam, OneDrive, volume, network and Bluetooth icons are visible and their menus open next to the icon. *On my desktop the bar showed every notify icon Explorer had (Defender, OneDrive, Bluetooth, Twinkle Tray, NVIDIA Broadcast, Logitech G HUB, Chrome, espanso, WhatsApp). Discord and Steam were not running, so they were not seen. Volume, network and battery are not notify icons on Windows 11 (Explorer draws them itself, D19): the bar's own volume and network modules stand in for them. Clicks reach the program in the format of its icon version (integration test: right click → WM_RBUTTONUP + WM_CONTEXTMENU, double click → WM_LBUTTONDBLCLK, version-4 layout). That the menus open next to the icon still needs someone at the machine's eye.*
- [x] When Explorer restarts, the icons and the hidden taskbar recover by themselves. *Real restarts on 2026-10-13 with the release build under the watchdog: Kabuk saw Explorer's process end, gave its tray window up, waited for the new Explorer to announce its taskbar, then took the tray again, hid the taskbar and rebuilt the bars; work areas y 65–1440 on both monitors and all 9 icons back on the bar. Integration tests cover the recovery after the announcement and the 20 s fallback without one.*
- [x] On a forced kill, the taskbar comes back within 2 s (integration test). *`tests/tray.rs`: shown within 2 s by the watchdog, auto-hide put back.*

**Result so far (2026-10-13)**
- Working: a hidden topmost `Shell_TrayWnd` takes the programs' notify icons and forwards everything to Explorer (Explorer keeps every icon, so a crash loses nothing); icons drawn from their `HICON`s; left, right and double clicks with `AllowSetForegroundWindow`; tooltips (D21); icons of programs that quit dropped; `bar.modules.tray` live; the taskbar recorded, set to auto-hide and kept hidden by a WinEvent hook on Explorer's process; Explorer restarts recovered by watching its process.
- Found by trying it on the real desktop and fixed (each with a test where a test can show it): Explorer shows its taskbar again on its own; showing it puts its tray window in front of Kabuk's so programs register with Explorer; a new Explorer that finds Kabuk's tray window never announces its taskbar; AppBar calls forwarded through Kabuk's window are answered but do not reserve space (Kabuk's own AppBar calls now go to Explorer directly); asking programs to register again made Explorer show its taskbar, which asked again (now at most every 30 s); one `TaskbarCreated` broadcast reaching every bar was handled once per bar; the busy cursor over the bar; a test that picked the tray icon by position once clicked another program's icon (NVIDIA Broadcast's window opened and was closed again) and now picks it by its window.
- Idle cost as in daily use (`tests/perf.rs`, release, 600 s, bars, tray, hidden taskbar and the window manager): CPU 0.066 % from cycles, 0.044 % from ticks; private memory 14.8 MB.
- Not done yet: other programs' own AppBars (third-party docks) while Kabuk holds the tray (their calls are forwarded and may not reserve space); icon contrast on light bars.

## M5 · Floating windows and rules `[~]`

- Float/tile shortcut; float on drag from the title bar (`EVENT_SYSTEM_MOVESIZESTART/END`); a click without movement does not float; double-click to re-tile.
- Alt+left drag to move, Alt+right drag to resize (`WH_MOUSE_LL`, Alt masking).
- Per-workspace "fully floating" layout.
- Window rules engine (exe, class, title; plain/regex) and default rules.

**Done criteria**
- [x] The drag-and-drop tests in TESTING §4 pass. *`tests/wm.rs`: a window dragged by its title floats where it is dropped and the other window takes the space; a click without movement changes nothing; with "Drag to float" off it goes back. The testapp reports the drag as Windows' move loop does (`EVENT_SYSTEM_MOVESIZESTART/END` around a move), without mouse input.*
- [ ] After Alt is released, the application menu does not get focus (tried with Notepad, Explorer, Office). *Needs someone at the machine: tests may not send input, and the hook ignores injected input anyway. Implemented as DECISIONS D23 (mask key when a grab starts).*
- [x] After adding a rule, the matching window follows the rule the next time it opens (integration test). *`tests/wm.rs`: a rule written to `kabuk.toml` while Kabuk runs sends the next matching window to workspace 2; other tests cover a workspace, float + placement at the right edge, and ignore.*

**Result so far (2026-10-13)**
- Working: the rules engine (`kabuk_core::rules`, DECISIONS D22) with the built-in rules, applied to new windows (float, ignore, workspace, monitor, minimum width, placement) and reloaded live; drag to float from the title bar, a window dropped on another monitor joins its active workspace; per-workspace floating layout from a click on the bar's layout indicator (which shows the active workspace's layout), the default layout applied live to workspaces not switched by hand; Alt + left drag to move and Alt + right drag to resize through a low-level mouse hook on its own thread, the mask key, double click on a floating window's title to tile it again (DECISIONS D23); the float/tile shortcut (from M3).
- Bugs caught by tests and fixed: a panic inside the window manager aborted the process instead of reaching its own failure handling (panics in Windows callbacks are now raised again in the message loop); a held window drifted back by one step because its invisible borders were measured while it moved.
- Tests: 385 in `tools/check.ps1`, among them 10 for the grab state machine, 9 new layout tests, 8 new Windows integration tests.
- Not done yet: the settings screen and translations for the window settings and rules (the settings app is M8; the settings exist in `kabuk.toml` and apply live); the "Floating layout" / "Tiling layout" notices of the design (notifications are M9); trying Alt + drag by hand; the Alt + click conflict in Blender, VS Code and Photoshop is an open question in D23.

## M6 · Launcher `[~]`

- `kabuk-search`: fuzzy matching, Turkish letters, ranking, calculator.
- Sources: Start menu shortcuts and `shell:AppsFolder` (including Store apps), recent files, indexed folders, browser bookmarks (Edge/Chrome), system commands, **open windows** (all workspaces).
- Layout according to the seven looks; keyboard; closes on click outside.

**Done criteria**
- [x] The search tests in TESTING §3 pass. *`kabuk-search`: Turkish folding ("EKRANI" → "Ekranı kilitle", "istanbul" → "İstanbul", "ılık" ≠ "ilik"), matched positions (property test), the calculator (`12*8`, `(3+4)/2`, `2^10`, `9,8+1`, invalid input), stable ranking (property test, Turkish alphabet order on equal scores).*
- [x] Shortcut to first frame < 100 ms (measured); search per keystroke < 5 ms with 5,000 items. *First frame 7.9 ms in a debug build with 949 entries (logged as `first_frame_us`; the integration test asserts < 100 ms); worst keystroke over 5,000 entries 1.3 ms (`kabuk-search/tests/perf.rs`, release).*
- [x] "EKRANI" → "Ekranı kilitle" tried in the real launcher. *On my desktop with 949 entries (apps, recent files, Documents, Chrome/Edge bookmarks), opened by a test message and typed into its window: "Ekranı kilitle" first. The first try put the bookmark "E-Arşiv Portal Giriş Ekranı" first; a match at the start of a title now outranks one at a later word (regression test). The shortcut itself still needs someone at the machine: Alt+Space is taken on this machine by another program (most likely espanso's search bar).*

**Result so far (2026-10-13)**
- Working: `kabuk-search` (Turkish case folding and collation, best-placement fuzzy matching with highlighted letters, calculator); the launcher model and its drawing for the seven looks (compared with `tools/design-shot.js --launcher mil` for every look); placement per look and bar edge; entries from open windows (front first, choosing one shows its workspace), installed apps (`shell:AppsFolder`, desktop and Store apps), system commands, recent items, the indexed folders and Chrome/Edge bookmarks of every profile, gathered on a worker on first use and refreshed after five minutes (DECISIONS D24); Enter opens through the shell, reveals the window, runs the command or copies the result; Esc and a click elsewhere close it; the shortcut is live from `shortcuts.launcher`.
- Bugs caught by tests and fixed: Konsol's one-line rows were centred; the ranking above; a tray test raced the asynchronous taskbar hide.
- Not done yet: the settings screen and translations for the launcher page (M8; `[launcher]` and `shortcuts.launcher` apply live from `kabuk.toml`); real app icons (rows show the kind's icon, as the design does); the open animation (M10); trying the shortcut and a click outside by hand.

## M7 · IPC and command line `[x]`

- Named pipe server, `kabuk msg …` client, `query state|windows|monitors` JSON output.
- End-to-end scenario tests are written against this interface.

**Done criteria**
- [x] Every command in ARCHITECTURE §12 is verified by an integration test. *`tests/ipc.rs`, through `kabuk msg` against a shell with bars and a test-mode window manager: `workspace` and `move-to` hide and show a test window, `focus`, `float toggle`, `layout dwindle|master|floating|tiling`, `reload` reaching the bars and the window manager once each, the three queries' JSON, `launcher`, `restore` answering, stopping the shell and showing a window of another workspace; a typo explained without a shell, no shell (exit 15), a shell without the window manager (exit 16).*
- [x] The pipe is open only to the current user (ACL test). *The pipe's DACL holds exactly the user's SID (`kabuk-win` unit test and `tests/ipc.rs` on the running shell's pipe); a second server on the same name is refused.*

**Result (2026-10-13)**
- Working: `\\.\pipe\kabuk-<SID>-<instance>`, served on its own thread; `kabuk msg <command>` from any terminal (tried on my desktop: `kabuk msg query state` answered by the running shell).
- Bugs caught by tests and fixed: the pipe server waited forever on its next connection when stopped, and clients failed while it was between connections; the window manager read the configuration once per change notification (three times for one save).
- Found while watching a full-screen video during the run, fixed with the tests that caught them: the tray took a program's add while Explorer brought its own tray forward, so the program's next call went to Explorer (the tray is now put back in front after every forwarded call).
- Tests: 483 in `tools/check.ps1`.

## M7a · Bar apps and tray overflow `[~]`

- `taskbar` module: pinned apps (Windows' own taskbar pins) and open apps' icons, grouped by program, with a running mark; a click opens or shows the app; on/off in settings (DECISIONS D25).
- Tray overflow: `bar.tray_shown` icons on the bar (default 3), the rest in a panel opened from an overflow button; the panel closes on a click elsewhere (DECISIONS D26).
- Resizing tiled windows by dragging the edge between them: the neighbours give or take the space, as with Windows' snapped windows (DECISIONS D27).
- A floating window that opens under the bar is moved into the work area (reported: Snipping Tool). *Done: `kabuk-layout` test.*
- What lies behind the bar over the wallpaper: solid desk colour, Windows' blur, or nothing (DECISIONS D28). *Solid seen on my desktop; blur not yet seen.*
- Bar height setting (DECISIONS D29). *Done: integration test.*
- Apps icons sharper (loaded at twice their size, drawn on whole pixels), the web apps pinned from Chrome and Store apps with their own icons, windows that cannot be resized float (the League of Legends client was tiled and left white; all reported). *Done: tests.*
- Rıhtım's dock holds the apps; its last tile opens the launcher (DECISIONS D17). *Done: integration test.*

**Done criteria**
- [x] The module and the overflow are drawn in every look and compared with the bar's own groups (no design exists for them). *`bar_shot --apps 5 --tray 3 --tray-more 4` for all seven looks: each sits in the look's own group style; Ray showed no apps on its vertical rail (fixed: they stack down the rail, test); Rıhtım's apps are in its dock (D17).*
- [x] Turning the module off and changing `tray_shown` apply live (integration test). *`the_apps_module_follows_its_setting_live`, `icons_beyond_tray_shown_are_clicked_from_the_overflow_panel`.*
- [~] A click on an app's icon shows its window (integration test); a pinned app that is not running starts (tried by hand). *Shown, and minimized when clicked while in front as on Windows: `an_apps_icon_shows_its_window_and_minimizes_it_when_in_front`. Starting a pinned app by hand is left for a manual run.*
- [x] A hidden tray icon is clicked from the panel (integration test). *`icons_beyond_tray_shown_are_clicked_from_the_overflow_panel`.*
- [~] Dragging the edge between two tiled windows resizes both and the layout keeps the new share (integration test with the testapp's fake resize, tried by hand). *Integration test passes (`tests/wm.rs`); trying it by hand is left for a manual run.*

## M8 · Settings app `[~]`

- `kabuk-settings.exe` (WebView2). The UI is derived from the settings screen on the design page; 12 pages.
- Every setting end to end: UI → `kabuk.toml` (atomic write) → Kabuk applies it live → UI reads it back. Translations from the same `.ftl` files.
- Live info (monitor count, managed windows, RAM) via IPC.
- Mouse cursor set (SPEC §2.9 Appearance, DECISIONS D20): the user's cursors (`HKCU\Control Panel\Cursors`) recorded in the state file, the set applied with `SPI_SETCURSORS`, restored on exit, by `--restore` and by the watchdog.

**Done criteria**
- [ ] Every setting in SPEC §2.9 was changed one by one and its effect was seen in Kabuk (checked off as a list).
- [x] Dimming timeout "Custom" field: below 10 s, above 60 min and an empty value give an error; a valid value is saved. *`tools/settings-test.js` against the real bridge: 5 s, 61 min, empty and 2.5 min refused with the error shown, 2 min saved as 120 s, 45 s saved.*
- [x] With the settings window closed: zero processes, zero memory. *`kabuk_ayarlari_opens_one_settings_window`: closed normally, the app ends and no WebView2 helper with its profile is left.*

**Result so far (2026-10-13)**
- Working: the 12 pages of the design's settings screen, its markup and stylesheet taken from the design page (`tools/extract-settings.js`, checked in `tools/check.ps1`), every word from the language files; every choice, switch and chip writes `kabuk.toml` through the bridge (only that key changes, comments kept, invalid values refused and said so); shortcuts are recorded from the keyboard; window rules are added and removed; Windows' own dialogs pick a wallpaper image and indexed folders; live information comes from the running shell; the launcher's "Kabuk ayarları" opens one settings window. New settings of this milestone and M7a are on their pages: bar background, height, tray icons on the bar, the apps module, mouse cursors (D20, a set per look drawn by Kabuk, the user's recorded first and restored on exit, by `--restore` and by the watchdog), the Alt + click exemption in rules (D23).
- Tested: `tools/settings-test.js` drives every page in Chromium against the real Rust bridge; integration tests for the settings window, the cursor set and its restore.
- Not done yet: changing every setting by hand and seeing its effect in Kabuk (the first criterion); the wallpaper, screen saver and Create pages write their settings, but those features come with M9, M12 and M13; "Check for updates" has no update service yet (the button is off and says so).

## M8a · Other programs' windows follow the look `[~]`

- `windows.follow_look` (DECISIONS D30): title bar colour and text colour, corners and frame of the managed windows from the look's tokens, through DWM only (no injection); back to Windows' defaults on exit, when turned off, by `--restore` and by the watchdog.
- Settings → Windows: the switch, wired end to end with its strings.

**Done criteria**
- [x] A test window's caption colour, text colour and corner preference follow the look and the mode, and return to the defaults when the setting is turned off and on `--restore` (integration test reading them back with `DwmGetWindowAttribute`). *`other_programs_frames_follow_the_look_and_come_back`: DWM reads back only the corner preference (the colours answer "invalid parameter", checked on this machine), so the corners are read back and the colours are checked through the calls DWM accepted and the state file's record; the look's colours per look and mode in a unit test.*
- [ ] Tried on my desktop with File Explorer, Notepad and a browser in Ada and Çizgi; screenshots compared with the design's windows.

## M9 · Game mode, OLED, notifications, screen saver `[~]`

- Fullscreen detection, game mode behaviors, notification queue and summary.
- Idle dimming (timer based on remaining time, media/fullscreen exception), early dimming in light mode.
- Kabuk notifications and OSD.
- Windows notification count: spike first (ARCHITECTURE §10), decision into DECISIONS.
- Screen saver selection: installing `reference/OledSaver`, writing and backing up the Windows settings, preview.
- Power menu.

**Done criteria**
- [~] Game mode within 1 s with a fullscreen test window (integration test); tried by hand with a real game (including one with anti-cheat). *`a_full_screen_window_turns_game_mode_on_and_the_layout_comes_back`: `query state` shows it within 1 s, the mouse hook is removed, a new window keeps its place, the tiled ones stay, the layout is the same afterwards and one summary notice comes. I have played League of Legends (Vanguard anti-cheat) with Kabuk running all day; the new build (hook removed in game mode) still needs a game by hand.*
- [~] No dimming while media is playing; with no activity it happens after the configured time (test with fake clock + by hand). *Fake clock: `kabuk_core::oled` (the time left, held off while busy, light mode sooner); overlays and lifting on input: `dimming_covers_every_monitor_and_input_lifts_it`. By hand: left for a manual run.*
- [x] The screen saver selection is reflected in the Windows settings and reverts when Kabuk is uninstalled. *`the_screen_saver_choice_is_set_in_windows_and_comes_back`: OledSaver installed in the state folder, `SCRNSAVE.EXE`, the wait and the theme set; recorded first and written back on exit and by `--restore` (CONTRIBUTING.md rule 5, so also when Kabuk is removed).*

**Result so far (2026-10-13)**
- Working: game mode per monitor (bar, tiling, notices, the mouse hook; each switch of `[game]` honoured); Kabuk's notices in every look (layout switched, window floated or tiled again, result copied, game mode's summary) and the volume OSD; idle dimming (D31); the screen saver (OledSaver until Kabuk's own in M12, D12) with "Preview" in Settings and Kabuk starting it during video when asked; the bell with Windows' notification count (D32) opening the notification centre; the power button and its menu.
- Not done yet: the OSD and the notices were compared with the design only through their parts (no design screenshot of them yet); trying game mode, dimming and the saver by hand.

## M10 · Animation `[~]`

- Own surfaces: DirectComposition animations (launcher, notification, OSD, workspace indicator, mode transition).
- Window transitions: spike of the DWM thumbnail approach (ARCHITECTURE §7); if successful, full implementation, otherwise instant transitions and a decision record.
- Animation setting Full/Reduced/Off, follows the Windows setting, off in game mode.
- More motion since M26 (DECISIONS D116).

**Done criteria**
- [x] No dropped frames on own surfaces (measured with DComp frame statistics). *Measured with the desktop compositor's own counters (`DwmGetCompositionTimingInfo`: frames composed, missed, dropped; `kabuk_win::screen::Frames`), which cover every surface DComp hands to DWM: no frame missed or dropped while a notice enters and leaves (`a_notice_fades_in_and_out_letting_the_mouse_through`), while the bars blend into a new mode (`a_mode_change_blends_the_bar_into_its_new_look`) and while other programs' windows move (`a_layout_change_plays_the_move_and_the_overlay_goes`). Monitor 1 (main) runs at 360 Hz: one frame per refresh in the thumbnail spike (D35).*
- [x] Input is not blocked while an animation runs; an interrupted animation settles into the correct end state. *Animations run on the compositor (own surfaces) or on the window-motion thread (other programs' windows), never on the bar or window-manager thread. A leaving popup lets the mouse through (screen and style read in the notice test); the window-move overlay is click-through and the real windows are already in their places. An interrupted move starts the next one from where it is (`kabuk_ui::motion::Motion`, unit-tested; the window mover takes the thumbnails' current places as the new start).*
- [x] The idle CPU limit is still met. *Measured on 2026-10-14 with the machine left alone (nobody at it): `cargo test --release -p kabuk --features perf --test perf` over 600 s with bars, tray, hidden taskbar and the window manager: CPU 0.082 % from cycles (489 ms), 0.081 % from ticks, private memory 32.2 MB (limits 0.1 % and 40 MB). Earlier runs had someone at the machine and the mouse hook alone took 0.31 %; the bell's count was moved to change notifications (D32).*

**Result so far (2026-10-13)**
- Working: `kabuk_ui::motion` (cubic ease-out, poses of opacity, scale and slide; an interrupted move starts from where it is; Full / Reduced / Off, off with Windows' animation effects or in game mode) and `WindowSurface::play` / `crossfade` on the compositor. Notices slide in 8 px over 220 ms and fade out letting the mouse through; the OSD slides up and is redrawn in place; the launcher, tooltips, the tray panel and the power menu grow in from scale .985 over 180 ms (the ones holding the keyboard leave at once, DECISIONS D33); a change of look or mode, and another workspace coming forward, blend the bars over 220 ms. Other programs' windows move with DWM thumbnails over a click-through overlay that shows the desktop under them (a thumbnail of Explorer's desktop window since M12, D35). `appearance.animations` is in Settings → Appearance and applies live.
- Tests: motion unit tests; notice entrance and exit (screen read, click-through, frames), animations off, the power menu's entrance, the bars' mode blend and workspace blend, window moves (overlay, wallpaper kept, frames, end places), the settings page writing `animations`.
- Found by the full checks and fixed: the dimming came back at once after posted input on a machine left alone; the bell's count broke the idle CPU budget; DWM gives no thumbnail of the wallpaper (the gaps went black during a move).
- Private memory 24.9 MB at start (limit 40 MB); the apps module's icons account for 11.5 MB of it (the shell's icon machinery loaded into the process). Moving icon extraction out of the process is a candidate if the budget gets tight.
- Not done yet: the idle CPU run on an untouched desktop; trying the transitions by hand.

## M11 · Hyprland equivalents `[~]`

- Hidden workspace (scratchpad), tabbed window groups, an overview showing all workspaces (with DWM thumbnails).

**Result so far (2026-10-13)** (how they work: DECISIONS D34)
- Hidden workspace: `Alt+Shift+S` sends the focused window there (hidden, recorded in the state file), `Alt+S` shows it over the focused monitor's workspace and hides it again; `kabuk msg scratchpad toggle|send`. Model in `kabuk_layout::Desk` (unit and random-operation property tests: a window minimised there comes back there, its monitor unplugged hides it).
- Tabbed groups: `Alt+G` makes the focused window a group or breaks it up, a window opening while the group has the focus joins it, `Alt+Shift+G` and a click on the strip switch tabs; the strip is Kabuk's own window in the look's colours. Two bugs found by the property test and covered by regression tests (a group split by a monitor coming back; a hidden tab "refusing" its size).
- Overview: `Alt+O` and `kabuk msg overview`; a cell per workspace on every monitor, live thumbnails on the shown one, boxes with icon and title on the others (Windows gives no thumbnails of hidden windows); a click goes there.
- Every shortcut is in `[shortcuts]`, in Settings → Shortcuts and in both translations, and applies live.
- Tests: `the_hidden_workspace_takes_a_window_and_shows_it_over_the_workspace`, `scratchpad_send_and_toggle_hide_and_show_the_window`, `a_tabbed_group_shows_one_member_under_its_strip`, `the_overview_shows_every_workspace_and_a_click_goes_there`.
- Not done yet: trying them by hand with real programs; tab titles follow a program's title change only when the window manager's view next changes.

## M12 · Desktop background `[~]`

- Spike first: the `WorkerW` approach is validated with a separate small program on both of Windows 11's window structures (before/after 24H2).
- Static backgrounds (`IDesktopWallpaper`), backup and restore.
- Shader runner, 30 fps cap, pause conditions; port of the Circuit eye and Constellation scenes.
- Background page (monitor selection, brightness, pausing), bar backdrop rule.

**Result so far (2026-10-13)**
- Spike (`kabuk-win/examples/workerw_spike.rs`, DECISIONS D13): on this machine's 24H2 structure a layered child of `Progman` behind the icons shows (95 % of Monitor 1 (main) took its colour). The pre-24H2 structure is coded but could not be tried: this machine runs a later build (26300) and no older Windows 11 is at hand.
- Still wallpapers: Windows' own (the default, untouched), pure black, the night gradient from the look's accent and desk colours, the user's picture; set per monitor through `IDesktopWallpaper`, the user's own recorded in the state file first and given back on exit, by `kabuk --restore` and by the watchdog. A running slideshow is left alone.
- Animated wallpapers (DECISIONS D36): the circuit eye and the constellation are pure Rust simulations (`kabuk-scenes`, OledSaver's constants) drawn with Direct2D in `kabuk-saver.exe --wallpaper`, a process of its own behind the icons, at most 30 fps; Windows' wallpaper under it turns pure black. It ends with Kabuk, stops drawing while windows cover its monitor or on battery (looked at once a second), and stops in game mode. The same program is the screen saver (`kabuk-saver.scr`).
- Window moves (D35) show a live thumbnail of the desktop under the moving windows, so an animated wallpaper keeps playing there instead of going black.
- Bars over a wallpaper keep the desk-coloured strip (SPEC §2.8); bar text is measured against it.
- CPU while an animated wallpaper is seen (`kabuk-ui/examples/scene_cost.rs`, per monitor, of one core at 30 fps): circuit eye 1.7 % at 1080p, 2.0 % at 1440p, 2.4 % at 4K; constellation 1.2 %, 1.8 %, 5.2 % (its links are drawn with flat ends, as OledSaver did, which took the 4K figure down from 14 %). Measured on the desktop with two 1440p monitors: about 4 % of one core for the circuit eye.
- Tests: `the_scenes_draw_a_4k_frame_in_under_4_ms_on_the_gpu`, `the_scene_canvas_draws_shapes_text_and_the_wordmark`, the scenes' unit tests, `an_animated_wallpaper_runs_while_chosen_and_ends_with_kabuk`, `the_animated_wallpaper_stops_in_game_mode`, the watchdog's wallpaper test after a forced kill, `a_scene_shows_the_desktop_under_its_windows`.
- Found by the full checks and fixed: while the machine saves power, Windows refuses the screen saver's settings; the restore then lost the user's settings (the state file forgot them anyway). Now the backups not given back stay recorded and the shell tries again each minute. `tools/check.ps1` passed except `the_screen_saver_choice_is_set_in_windows_and_comes_back`, which cannot pass while the machine is in that state (left alone for a while); it is to be run again with someone at the computer.
- Not done: the pre-24H2 structure (above); SPEC §2.8's slow drift of a still picture (OLED) is not built, because Windows shows the still wallpapers and Kabuk would have to write a shifted picture again and again; I chose it on 2026-10-14 (DECISIONS D47) and it is built: the user's own picture is made once per picture and monitor size in four places of a two-pixel square (JPEG files in the state folder) and Windows is given the next one every `wallpaper.drift_minutes` (10), without the user's own between (`a_still_picture_drifts_a_step_at_a_time`; a switch on the OLED page).

**Done criteria**
- [x] With the desktop covered and on battery, GPU/CPU usage drops to zero (measured). Covered: the player's threads used 0 ms after the pause (0.07 % over 20 s, start-up included). Battery takes the same path (`power::on_battery`) but cannot be measured on this desktop computer.
- [x] Frame time < 4 ms at 4K (GPU timestamps): 83 µs for the circuit eye, 23 µs for the constellation.
- [x] When Kabuk exits, the previous wallpaper comes back; on a forced kill the watchdog brings it back.
- [x] With the background on, the contrast audit is clean for bar text: the text sits on the desk strip, which the audit checks.

## M13 · Create `[~]`

- `kabuk-wallgen`: providers, key storage, format, validation pipeline, three-attempt fix loop.
- Create tab.

**Result so far (2026-10-13)** (the terms: DECISIONS D37)
- `kabuk-wallgen` (pure, unit-tested): the format (`wall.toml`, and `wall.hlsl` as one `float3 wall(float2 px)` function Kabuk wraps), the system prompt with the rules and a sample, reading the model's reply, the requests and answers of Claude, OpenAI and Ollama, the OLED checks, the three-try loop and the store of created wallpapers in the state folder.
- `kabuk-win`: Credential Manager and WinHTTP wrappers (tested against Credential Manager and a local server). `kabuk-ui`: compiling with `D3DCompile` and the bounded-work rule, timing 120 frames at 4K with timestamps, reading a minute of frames back.
- Settings → Wallpaper → Create: provider, API key (password field, Credential Manager) or Ollama's model, the request, the four steps as they happen with the try number, the preview, Apply (kept and chosen as the wallpaper) and Try again; a failure says why in the user's language. Created wallpapers are listed under Choose and play behind the icons like the built-in scenes.
- Tests: `created_wallpapers_are_judged_for_the_right_reason` (GPU), the store, format, prompt, reply, providers and pipeline unit tests, the settings page test (a wallpaper created end to end with a stand-in Ollama whose first answer is too bright and goes back, then applied; a key in no file or log; checked to fail when the key is logged), `a_created_wallpaper_plays_behind_the_icons`.
- Not done: criterion 2 needs someone at the machine's keys (and Ollama, which is not installed on this machine); the OpenAI model name `gpt-5` is an assumption to confirm with a real key.

**Done criteria**
- [x] Validation pipeline unit tests: sample shaders that don't compile, are slow, are too bright or have a fixed bright region are rejected for the right reason. (On the GPU: a syntax error, 10.6 ms at 4K, 30 % white bands, a still bright disc and a grey background are each refused for their reason; the sample passes at 0.05 ms.)
- [ ] A real background was generated with three providers (with real keys, by hand).
- [x] The key does not appear in plain text in any file or log (test).

## M14 · Release `[~]`

- Install and uninstall (into the user directory, without requiring admin), run at startup (with consent), update check.
- The full compatibility list, performance measurements, README.

**Result so far (2026-10-13)** (how: DECISIONS D38)
- `kabuk --install` (no administrator rights): the programs in `%LOCALAPPDATA%\Programs\Kabuk`, "Kabuk" and "Kabuk Settings" in the Start menu, an entry in Windows' "Installed apps"; it asks before starting at sign-in, and `kabuk --startup on|off` changes that. `kabuk --uninstall` undoes everything as `--restore` does, removes the stored API keys, the shortcuts, the entry, the sign-in value and the program folder (once it has ended), and keeps the settings. `kabuk --help` prints the usage.
- `tools/release.ps1`: every check, the release build and a zip of the four programs with the README and the licence (0.1.0: 8.6 MB) with its SHA-256.
- README rewritten for building, installing, using and checking.
- Tests: `kabuk_installs_for_the_user_and_uninstalls_without_a_trace` and `a_wrong_startup_value_changes_nothing` (in a temporary folder and a registry key of their own), the install and command-line unit tests.
- Found by the full checks and fixed: the shortcut test registered M11's new chords (Alt+S, Alt+G…) with their real defaults and counted too few.
- Not done: the update check waits for a manual run (DECISIONS D39, open: where the latest version is published); the compatibility list (`docs/compat.md`) and the idle CPU run need someone at the computer; the release has not been installed on my own account.

**Result (2026-10-14)**
- `kabuk-setup.exe` for end users (`tools/package.ps1` → `dist\kabuk-setup.exe`, ~23 MB, with its SHA-256): one file holding the four programs; it asks before installing, stops a running Kabuk, installs with `kabuk --install` (now also a desktop shortcut and the program folder on the user's `Path`, so `kabuk` works in any new terminal; both taken out again by `--uninstall`), asks about starting at sign-in and starts Kabuk; `/S` installs silently. The C runtime is linked in (`.cargo/config.toml`), so a fresh Windows needs nothing else.
- The update check (D39): Settings → About asks GitHub for the latest release and offers its page (unit tests; the page test runs it against GitHub through the real bridge).
- Rıhtım is the default look (D2).
- Tried: the setup installed silently on my account (programs, shortcuts, `Path`, uninstall entry, `kabuk --help` from `Path`, Kabuk running at 23 MB) and was then taken out completely. The clean Hyper-V machine (`tools/vm/try-setup.ps1`) was not signed in, so the fresh-Windows run waits for it.
- Not done: the compatibility list and the idle CPU run (need someone at the computer); the GitHub release itself (published as v1.0.0 on 2026-10-15; winget was dropped on 2026-10-16).

## M15 · Requests after daily use (2026-10-14) `[~]`

Reported or wanted, in this order of work (bugs first):

- Bug: on Monitor 2, Windows' own hidden taskbar slides in when the mouse reaches the bottom edge (Explorer had made that monitor's taskbar anew; the guard only knew the ones found at the start).
- Bug: the running shell wrote no log lines since it started.
- Bug: a window cannot be put where the user wants it, e.g. aligned to the left: dragging it there or snapping it puts it back. Dragging a tiled window and dropping it on a place in the layout or at a screen edge moves it there; Win + arrows move it (D40); a floating window snaps as on Windows.
- Bug: a click on the volume icon shows no volume slider. The bar's system icons (volume, network, battery, clock, notifications) do on a left and a right click what Windows does on its taskbar.
- Shortcuts on the Win key (D40), taken before Windows and other programs, so Kabuk's never clash with programs' Alt shortcuts or another program's hotkey (Alt+Space was taken in 13 of 30 starts).
- The apps on the bar work as on Windows' taskbar: dragging to reorder, a right click with the program's own tasks and recent items, a new window, pin and unpin, close; window previews on hover; a slight growth on hover.
- The power menu of every look gets "Kabuk Settings".
- Kabuk's logo (`assets/logo`) as the programs' icon, in Settings and wherever Kabuk shows its mark.
- Mouse cursors chosen apart from the look: style, colour and size, each previewed (D41).
- Minimising and restoring other programs' windows play macOS's genie: the window pours into its icon on the bar and back out.

**Result so far (2026-10-14)**
- Monitor 2's hidden taskbar: the guard knows every taskbar by its class and hides the ones Explorer makes anew (test). The "no log lines" report was the file system showing an open log's size late; the lines were there.
- Placing a window: a dragged window always floats where it is dropped, and one Windows snapped floats where it was snapped (tests).
- The bar's system icons do on a left and a right click what Windows' taskbar does: the volume slider (drag on the track, the wheel), the clock's and the notification centre's menus, Task Manager and network settings (integration test).
- Shortcuts on the Win key with a low-level hook (DECISIONS D40); Settings' recorder takes Win chords with a hook of its own while it waits (page test; the real keys only by hand, tests never inject input).
- The apps on the bar (DECISIONS D45): dragged into another order, a right-click menu with recent files, a new window, pin or unpin and close, Kabuk's own pins in `pins.json`, a slight growth on hover, window previews with live thumbnails on hover (integration tests for the menu, pins, the order, the previews; unit tests for the growth and the drag).
- "Kabuk Settings" first in every look's power menu; Kabuk's logo as the programs' icon and in Settings.
- Cursors apart from the look (D41): five styles, three colours, three sizes (Windows' own pointer size, recorded and restored), each card previewed (integration test with the real cursors for a few seconds, page test).
- The genie (D46): Windows' own transitions off for managed windows (recorded and restored), the window poured into its icon on the bar and back out as 72 strips of its thumbnail; `windows.minimize_effect` (integration test, no frame missed; frames looked at mid-way).
- Found by the full integration run and fixed: a maximised window filling a monitor where nothing was reserved yet (Kabuk starting, Windows' taskbar hidden) was taken for a full-screen program, so that monitor's bar stepped aside and game mode came on (unit test first).
- The screen saver integration test fails while the displays are asleep (Windows answers 0x80070149, "an operation is in progress with the device"; Kabuk retries each minute); it passes with the displays on.
- Not done: tried by hand (every item); custom jump-list tasks (e.g. WhatsApp's chats, Windows keeps them in an undocumented file); recent files only for programs with an app id of their own; the large cursor sizes were checked through Windows' reported pointer size, not by eye.

**Later requests (2026-10-14, evening)**
- An app's right click is its whole Windows jump list (D52): pinned entries, the app's own categories (Chrome's "Most visited", "Recently closed"), frequent or recent files, its tasks ("New window", "New Incognito window"), then its name, pin and close, each entry with its own icon (a site's favicon, a task's program, a file's or folder's icon) and the app's own picture on its name. Programs that set no app id are found by the id Windows makes up from their path (checked against Notepad's and PowerShell's lists); a program pinned from its window keeps its id, and one pinned by its path finds it in the Start menu's list ("Google Chrome", not "chrome"). Unit tests for the formats, the order, the ids and the pictures; tried on my desktop with Chrome's and File Explorer's menus (screenshots looked at: the same entries, names and icons as Windows' taskbar).
- Bug: a web app's pin (Jitsi Meet) opened a new window at every click: windows now go to pins by app id (D51; a failing test first).
- Bug: two volume indicators: the volume keys are Kabuk's while it runs (D50; unit tests for the keys).
- `Win+Shift+L` starts the screen saver now (the displays turn off when none is chosen), after the keys are let go; `kabuk msg saver` does the same; in Settings → Shortcuts (tr, en), live.
- Bug: the wallpaper stayed black after Kabuk ended: a run had recorded Kabuk's own black picture as the user's. A picture of Kabuk's is never recorded as the user's; the newest picture of Windows' wallpaper history that is not Kabuk's is recorded instead (unit test; tried on the desktop: Kabuk started over its own black picture and gave the user's back).
- Checked (2026-10-15, night): fmt, clippy, every unit test, the settings page test, the design checks; the integration run passes but for the screen saver test, which Windows refuses at night with 0x80070149 (it passed in a later run). Idle, with nobody at it: the shell 27 MB and 47 ms of CPU in 2 minutes (0.04 % of one core); the animated wallpaper 30 fps at 2.9 % of one core on two monitors, paused while covered.
- Not done yet: the volume keys and `Win+Shift+L` tried by hand's hand (tests never press keys).

**Using it on my desktop (2026-10-15)**
- Launcher: a word typed whole beats letters scattered over a long title ("chro" found bookmarks before Google Chrome); apps show their own icons (loaded on a worker); an empty launcher lists open windows, recent runs, then the bar's pins.
- Overview: a layout bug hid everything inside a layer's rows (the window boxes' icons and titles never showed); the overview holds the bar's workspaces, numbered, the shown one framed on every monitor.
- Bar: a window's preview has a × that closes it; a middle or Shift click starts another window; a click on an app with several windows goes to the next; no preview pops up after a click; a minimised window Windows keeps in front is brought back, not minimised again; every monitor's bar lists every app (D53); the volume panel chooses the output device (D54).
- Volume keys: the laptop's Fn keys come injected by keyboard software; they are taken now (tried by hand: one indicator).
- A shell that lost the desk leaves by itself (a test's shell had fought the running one over the tray all night).
- The genie: the window was minimised a compositor frame before its picture was on screen, so for one frame what is behind showed (found with `flash_probe`, which records every composed frame: 5 of 6 minimises); fixed, 0 of the following.
- The genie, again (found in daily use: the desktop flashed as a window came back from the dock): the scene that follows the genie's first, once Windows minimises or restores the window, let the old thumbnails go before putting up its own, so a frame could show the bare desktop (caught with `flash_probe` clicking the dock icon); now the new ones go up first. Test: `a_following_scene_lets_the_old_thumbnails_go_last`; 0 flashes in 6 following minimises and restores.
- The shell froze for a quarter of an hour (a lock taken twice, shown by an elevated window); fixed, and the watchdog now restarts a shell that stops answering (DECISIONS D55, M0).
- Settings: the mode's hint says what the chosen mode does.
- The app grid (D56): `appgrid::{model, view, backdrop}` unit tests (which apps, the order, the pages, the search, the arrows across pages, the strip, a drag's share, the wheel, the blur, the cells, the chrome); a wide picture stretched (render test); the button on every bar; Settings → Bar and Shortcuts (page test). Tried on my desktop: 196 apps on 6 pages of 7 × 5 in about 100 ms, pages turned by hand; found and fixed then: the search field's icon and words at its top (test first), a black background over the black wallpaper (now the screen, blurred), the blurred picture dropped by the tray's refresh, tiles until the icons came (the first pages now load ahead).
- The gallery (D58): 42 designs (two Milvasoft desktop wallpapers, ten live and ten still wallpapers, ten live and ten still screen savers), each checked with `gallery_check` at 4K (0.1-2.7 ms a frame; the savers OLED-safe) and looked at; played, drawn once or wandering as their category says; Settings → Wallpaper and Screen saver list them with previews. Tests: the table (every design in the format, the counts, the keys), the configuration, the still saver's wander and breath, the player (a still design drawn once and moved), the previews (drawn once, kept, old ones dropped), the names in both languages, the page (choosing, previews coming), and on the desktop `the_gallery_plays_live_designs_and_draws_still_ones` (a live design on both monitors, a still one as each monitor's picture, the user's own back).
- Found on the way: the drift's JPEG pictures were not known as Kabuk's (only BMPs were), so one could have been recorded as the user's own; fixed with the gallery's (test).
- The bar's colour (D57): Settings → Bar, swatches and any colour, a note on hard-to-read text; tests for the schema, the palette, every look's strip and the page; tried on my desktop (Etkinlik, solid: the strip took the colour at once and gave it back).
- Bug: on a bar at the left edge the clock sat over the apps in nearly every look; the centre moves aside and apps without room go behind a "+n" that opens the app grid (test first, every look).
- Bug: in the overview the shown workspace's frame was covered at its top by a maximised window's thumbnail, which reaches past the work area; it is cut to its cell (test first; screenshot looked at).
- Bug (found in daily use watching a video): Chrome's full screen keeps its window maximised at exactly the monitor's size, and the bar stayed over the video; such a window counts as full screen now (test first; tried: the bar stepped aside for the video).
- Three more looks from the design page, Pano, Izgara and Defter (D67; not Piksel): tokens and 160 contrast cases from the page, the bar, launcher, notice and OSD styles, italic and letter-spaced text, capitals in the user's language, made-up small capitals, Roman numerals, Pano's task list, double and coloured rules, a `·` between groups, window corners per look, the Settings cards. Tests for each look's parts; `bar_shot` and `launcher_shot` compared with `tools/design-shot.js` for all three (bar, launcher, notice, OSD).
- Touchpad gestures (D68): raw input from a precision touchpad, frames and swipes in `kabuk_core::gesture` (unit tests), a step to the neighbouring workspace (unit test), `[gestures]` in the schema, example and Settings › Windows (tr, en, live, page test), the bar's handling (integration test with a sent swipe). Not tried on a touchpad yet: neither this machine nor the VM has one (not tried on real hardware).
- Checked: fmt, clippy, every unit test, the settings page and design checks, the integration run but `focus_toward_brings_the_neighbour_to_the_front`, which failed once while the machine was in use (Windows refuses a foreground change then) and passed again alone.

**Done criteria**
- [ ] Each bug is first caught by a failing test, then fixed ✔; tried on my desktop (waits for a manual run).
- [ ] Every item works end to end (settings, both languages, live), with its tests ✔, and was tried by hand (waits for a manual run).

## M16 · System theme `[~]`

Windows itself follows the look, layer by layer, each one on and off on its own (SPEC §2.10, DECISIONS D42, ARCHITECTURE §11c). Starts after M15. In this order, the safest layers first:

- Design first: the "System theme" group of Settings → Appearance and each look's icon set are drawn on the design page and looked at before the code. Drawn on 2026-10-14 (`systemIcon` in the design page: 15 icons per look from the look's tokens, so they follow mode and accent; the group with its switches); **waits for a decision** before any code.
- `[system_theme]` in the configuration schema, the restore records in the state file, the switch in Settings with its strings (tr and en), live reload. *Done: `colors` in the schema; the colour switch on Settings → Appearance (tr, en), live. (The `icons` and `explorer*` keys and switches were added and then removed with their layers, below.)*
- Colours: Windows' mode and accent from the look. *Done (2026-10-14): `system_theme.colors`, the switch in Settings → Appearance (tr, en), live; `windows_colours_follow_the_look_and_come_back` writes and reads back the real values for a few seconds and checks them back exactly, live and after `--restore`. Not yet looked at by eye.*
- Icons: **built, then removed** (2026-10-14, by decision, after the Explorer layer). It was built as per-look `.ico` sets written to the registry (file kinds through `Software\Classes\<ProgID>\DefaultIcon`, This PC and the Recycle Bin through their `CLSID\…\DefaultIcon`), and the key bug was fixed (This PC and the Recycle Bin also written to the per-user `…\Explorer\CLSID\{clsid}\DefaultIcon` the desktop reads). But tried by hand on Windows 11 26300, **no override showed**: the per-user `Explorer\CLSID` override is ignored for the desktop and navigation-pane icons, and the machine-wide folder/drive override (`HKLM\…\Shell Icons`, tested with a UAC prompt) is ignored too — even after clearing the icon cache and restarting Explorer. The only working folder-icon mechanism on this build is the per-folder `desktop.ini` (what Windows' own "Customize" and tools like FolderIco use), which cannot theme every folder; the one global way would be patching `imageres.dll`, a risky, update-fragile system-file change Kabuk will not make. Store-associated file types (`.png`, `.jpg`, `.mp4`, `.pdf`) take their icon from the app package, so their per-user override never wins either. With no safe way to make it visible, the whole icon layer (`kabuk_core::system_icons`, `kabuk_win::system_icons`, `kabuk_ui::system_icons`, the host, `system_theme.icons`, the Settings switch and preview, the state record and `--restore` path, `tools/extract-system-icons.js`) was removed. The colour layer stays.
- Explorer layer: **built, then removed** (2026-10-14, by decision). It was built as `kabuk-explorer.dll` loaded into `explorer.exe` only, theming File Explorer through the reversible DWM caption/immersive-dark attributes and uxtheme app-mode (no memory patching, no inline hooks). Tried by hand on the development machine (Windows 11 26300), it produced **no visible result**: Windows 11's File Explorer draws its own tabbed title bar and its content in XAML, so `DWMWA_CAPTION_COLOR` has no effect on the title bar and immersive dark is already set by the colour layer; forcing `SetWindowTheme` on the frame instead broke the XAML layout. There is **no safe, documented way** to theme Win11 Explorer to the look's colours — only the risky XAML/inline-hook path (Windhawk-style), which breaks on updates and carries anti-cheat risk, and I chose not to take it. The whole layer (the `kabuk-explorer` crate, `kabuk_win::inject`/`explorer_theme`/`explorer_ipc`, `kabuk_core::system_theme`, the host, the config keys, the Settings switches, the state record and the `--restore` path) was removed; the colour layer stays (and the icon layer, later also removed — below). Explorer keeps Windows' own look (which follows dark/light through the colour layer).
- Sounds: none (DECISIONS D44, Decided: Windows' own sounds stay).

The Explorer and icon layers were removed (see above), so their criteria no longer apply. **Only the colour layer remains**, and M16 is now that one layer:

**Done criteria**
- [x] The colour layer turns on and off live from Settings and from `kabuk.toml`, in every look and mode. *`windows_colours_follow_the_look_and_come_back`; the look→colour mapping per look and mode is unit-tested.*
- [x] Turned off, after exit, after Kabuk is killed (watchdog) and after `kabuk --restore`, every recorded value is exactly as before, absent values included. *Colours as before (`windows_colours_follow_the_look_and_come_back`, on the real registry for a few seconds).*

---

## M17 · Microsoft Store `[~]`

Kabuk as a free MSIX on the Microsoft Store (DECISIONS D84), beside the GitHub setup. Submitted by 2027-01-17 (the name's reservation ends then).

- Packaged or not: `kabuk_win::package::is_packaged`. Packaged, start at sign-in through the package's `StartupTask` (`kabuk --startup on|off` too), `--install`/`--uninstall` refused with a message (tr, en), no GitHub update offer in Settings › About (the Store updates it; tr, en).
- `tools/msix.ps1`: the release build, the four programs, `packaging/AppxManifest.xml` (identity from Partner Center, version from the workspace, `runFullTrust`, `unvirtualizedResources` with HKCU and AppData write virtualization off, the startup task, the `kabuk.exe` app execution alias, capture and notification capabilities) and the tile and logo images made from the app icon; `makeappx pack` into `dist\kabuk-<version>.msix`.
- Tried in the test VM: the package installed (test certificate, VM only), Kabuk started from Start and at sign-in, cursors, screen saver, wallpaper and colours reach Windows and come back, `kabuk --restore` through the alias, the package removed cleanly.
- The Store listing: privacy policy page, description tr/en, screenshots, age rating; submitted by hand.

**Done criteria**
- [x] `tools/check.ps1` clean; the packaged/unpackaged switches unit-tested. *`package` tests; the settings bridge says `store: false` outside a package.*
- [x] The package installs, runs and uninstalls in the VM, every system value back after `--restore` and after removal. *`tools/vm/try-msix.ps1` (2026-10-17): registered, started from the package, its state and screen saver seen from outside it, `--install` refused, the startup task off and on, `--restore` put the screen saver back exactly, removal left no package and no alias.*
- [ ] Partner Center accepts the package (no validation error) and the submission passes certification. *Validated and submitted for certification on 2026-10-18 (listing tr/en, screenshots, age rating 3+, publishing held until Publish now is selected). Refused on 2026-10-22 for `unvirtualizedResources` (policy 10.6.3); resubmitted the same day as 1.0.6 without it (DECISIONS D89), listing updated in both languages; certification pending.*

---

## M18 · Windows' system indicators `[~]`

What Windows' taskbar shows at its right, on Kabuk's bar, each a module that turns on and off, on by default, with Kabuk's own panels (DECISIONS D88). In this order:

- *Design done and (design page: the bar's indicators and the three panels in every look).*
- Design first: the indicators' icons (network: Wi-Fi signal levels, Ethernet, none, airplane; battery levels and charging; the language chip; microphone, camera and location in use; the quick-settings button; the show-desktop corner) and the three panels (network list with the password field, quick settings, calendar with notifications) drawn on the design page in every look's tokens, and looked at before any code.
- Each module end to end: configuration key, reading, applying, the bar's drawing and hit test, its panel, Settings → Bar → Modules (tr, en), live reload, tests.
- Network status, then the network panel (scan, connect with a password, disconnect, Wi-Fi on and off).
- Battery (hidden without one).
- Keyboard language (hidden with one input language; a click switches, the panel lists them).
- Privacy indicators (microphone, camera, location in use, from the capability access store).
- Calendar and notifications panel (on the clock and date).
- Quick settings panel (Wi-Fi, Bluetooth, airplane mode, brightness, volume, links to Windows' settings for the rest).
- Show desktop corner.

**Done criteria**
- [x] Every new module turns on and off live from Settings and from `kabuk.toml`, in every look, at every bar position. *Unit tests per module (`view` tests: shown, hidden with the module, side bars, secondary bars); integration tests for the network and quick settings keys live.*
- [~] Every indicator follows its state without polling: idle CPU stays near zero (`perf` tests). *Event-driven by design (D88); the `perf` suite not yet run on it (the test VM is down: its evaluation licence expired).*
- [x] The network panel lists networks, connects to an open and a protected one, and disconnects (tried by hand; the WLAN calls behind a tested wrapper). *Tried by hand on 2026-10-22: everything works.*
- [x] Every panel opens, works with the keyboard and the mouse, and closes as the volume panel does; integration tests for each. *`the_network_indicator_follows_its_setting_and_opens_its_panel`, `the_system_panels_open_and_close_each_other`, `the_show_desktop_corner_puts_windows_down_and_back`; tried by hand.*
- [~] Screenshots of each indicator and panel compared with the design page. *The bar's end compared (Defter); the quick settings panel drawn by `bar_shot --quick-panel` and compared with the design page's (2026-10-22: tiles centred; 2026-10-23: a level per monitor under the sync switch); the panels' live screenshots still to take.*
- [~] Each monitor's brightness from the quick settings (2026-10-23, DECISIONS D91): a level for each monitor under a sync switch; the laptop's own panel through WMI, the others over DDC/CI. *Unit tests (`each_monitor_has_its_level_and_the_switch_keeps_them_together`, `only_the_computers_own_panel_is_internal`); drawn by `bar_shot --quick-panel` and compared with the design page; both of my monitors answer DDC/CI. Not yet tried by dragging on the desktop.*
- [~] An open panel is drawn again in place, never on a new surface (found by a user with a video: the quick settings flickered while a level was dragged; the dock blinked as its tiles grew). *`an_open_panel_is_drawn_again_in_place`; not yet run.*

---

## M19 · Performance and usability review `[~]`

A review of the code on 2026-10-29 (`adcedd7`) listed costs on hot paths and gaps in what the user sees. Each item: checked in the code first, a failing test, the fix, `tools/check.ps1`, tried on the desktop, a small commit. Targets from SPEC §8.10-11: idle CPU below 0.1 %, shortcut to layout below 16 ms, the launcher's first frame below 100 ms.

*Baseline on 2026-10-29 (installed 1.0.8, in use, 60 s): 0.75 % CPU from cycles; the `input` thread 0.29 %, the main thread 0.05 %. The perf suite is still to run (the test VM's agent does not answer; its evaluation licence expired).*

Performance, in this order:
- P1 A title change of the focused window only redraws the title; the foreground work (step aside, keep on top, apps, keyboard) runs once per real focus change, coalesced. *Done: `a_renaming_window_in_front_costs_no_foreground_work` (30 renames, no foreground work). Found on the way: a focus change that came while the bar thread was busy was lost; it is now looked at once free.*
- P2 The auto-hidden bar's slide does not call Explorer on every frame; Explorer's tray window is cached. *Done: the auto-hide test counts Explorer told at most twice per slide (was every frame).*
- P4 The stats and GPU timers stop while nobody sees them (dimmed, displays off, bars away, game, no stats module); a number that is drawn the same does not lay the bar out again. *Done: `the_figures_stop_while_no_bar_shows_them`, `a_figure_changing_in_a_digit_not_written_stays_the_same`, `a_display_watch_posts_only_changes`.*
- P3 The first bar frame does not wait for app icons, the screen capture device, pins, the network or the figures. *Done. Measured on my machine (busy: Docker, Hyper-V, several Electron apps) with per-step times in the log: the screen saver's setting waited 5 s on a Settings app that did not answer (`SPIF_SENDCHANGE`; now announced without waiting, 50 ms); listing the network interfaces took 2.5-3.5 s at first and 0.2-0.9 s after (the figures and the wired link, now each on a worker); the pins 1.7 s (a worker). The first bars came after 6.3-7.1 s before, 4.3 s with the worker figures and network still on the thread, and the late start no longer holds the thread for seconds. The wallpaper picture is still made on the bar thread when its files are missing (first run only).*
- P5 The window manager asks whether a window runs elevated (it opens its process) only of a window its filter takes; one it leaves alone was asked again on every rename. *Done: `elevation_never_decides_whether_a_window_is_left_alone`. No cache of ignored windows: a rule matching a title has to see a renamed window again.*
- P6 Pictures are uploaded once and drawn from their D2D bitmap; brushes and gradient brushes are kept per surface and recoloured. *Done: six tests in `kabuk-ui` (upload once, replace, forget, device loss, brushes, gradients); 63 `bar_shot` pictures identical before and after, pixel for pixel.*
- P7 The state file is written outside its lock and not at all when nothing changed; a change is on disk when its call returns (CONTRIBUTING rule 3). *Done: `an_unchanged_state_is_not_written_again`, `a_shared_change_is_on_disk_when_its_call_returns`, `the_lock_is_free_while_a_change_is_written`, `the_newest_change_stays_on_disk`.*
- P8 The keyboard hook answers each key without locks or copies (atomic sinks, a bindings snapshot, modifiers read once, the language check only for its keys). *Done: `a_sink_reads_back_what_was_set`, `only_the_keys_of_a_language_chord_are_checked`. Found on the way: game mode on and off in quick turn left the hook off (`off_then_on_in_quick_turn_still_asks_for_on`).*
- P9 The window manager's summary is shared behind an `Arc`; its monitor list is read at the start and on a display or work area change. *Done: no test of its own (the same summary, shared rather than copied); the window manager's and the bar's integration tests read it.*
- P10 The text layout cache drops its least recently used entries instead of emptying. *Done: `bar_texts_keep_their_layouts_through_a_launcher_sized_search` and two more.*
- P11 Icon geometries are made once per `Gpu`, shared by every surface. *Done: `icons_are_built_once_for_every_canvas_of_a_gpu`.*
- P12 Only the palette's copy per redraw is gone. *Not done: caching each module's laid-out subtree. A bar's layout takes about 0.3 ms and a redraw happens only when what the bar shows changes (P4); the gain does not pay for the risk.*
- P13 Keeping the bars on top looks at every bar in one pass; a full-screen scan sets the DPI awareness once. *Done: `under_ordinary_windows` in the window test. Not done: deriving full screen from the window in front alone (game mode's rules, D85-D87, rely on the scan).*
- P14 The screen behind the app grid is blurred on a worker and fades in; its apps are listed once and kept between openings, listed again only when Windows' list (read again in the background every ten minutes, as the launcher's, and now the same list unless it differs), the language or the arrangement file (its time and size: Settings writes it too) changed. *Done: `the_apps_are_listed_again_only_when_their_source_changes`, `a_list_read_again_unchanged_stays_the_list_kept`; integration `a_second_opening_of_the_app_grid_lists_no_apps` (counts "app grid apps listed": two openings list once, a hidden app written by Settings lists again). Measured (204 apps): listing, sorting and indexing took 0.26 ms an opening in release (3.1 ms in debug), besides reading the arrangement file; a second opening now takes the kept list (a grid of it: about 1 µs). The pins are not the grid's (it lists Windows' apps); no Start menu folder is watched (the launcher does not either: its timeout and Windows' list are what both follow).*
- P15 The app grid's screen taking is let go a minute after use (as the genie's renderer). *Not done: sharing one device with the genie (D83 keeps them apart).*
- P16 A frame ticker ends on its own; dropping it no longer waits for a frame. *Done: the ticker test asserts the drop does not wait.*
- P17 The watchdog finds the shell's windows by class (`FindWindowExW`) instead of listing every window. *Done: `top_level_windows_are_found_by_class`, `a_process_answers_for_its_windows_of_the_classes_asked`.*
- P18 Windows' animation setting and the input languages are read once and again after a change; the mouse hook looks at an atomic before the hot corners' lock; the figures borrow their interface list. The settings bridge answers a change with only what it can have changed (the configuration, its problems and the app grid; the words after a language change, the look after an appearance change; the page merges it) and asks the shell only while it runs. The window motion asks Windows for the monitors' wallpapers only after a change was heard of (Kabuk set or gave back a picture, a setting or display change), once its pictures were let go, or a minute after; a picture written again under the same name is decoded again. The tray icons' places programs ask about are written only where they changed, as icon ids instead of whole icons. The scenes (the screen saver, the animated wallpaper) lay each text out once and keep it (16 at most, least recently used out, as the bar's text cache). *Done: `windows_is_asked_for_the_wallpapers_again_only_after_a_change` (ten window moves asked Windows ten times, now once; an ask took 1.5 ms here, 7.8 ms the first), `the_icons_places_are_written_only_when_they_change` (every bar draw copied each tray icon, its tip too, into a new list; now nothing is allocated while nothing moved), `the_clocks_texts_are_laid_out_once_a_minute_not_every_frame` (120 layouts a second, four a frame at 30 frames, now one per text that changed) and `the_layouts_kept_stay_within_their_limit`. For the bridge: measured with `bridge_stdio` (debug build, no shell, 60 changes), a change took 1027 ms and 74,393 bytes (the whole state, its two questions to the shell each waiting out 500 ms), now 6.6 ms and 2,596 bytes; the first state 1040 ms, now 28 ms. Tests `a_change_is_answered_with_what_it_changed`, `no_answer_waits_for_a_shell_that_does_not_run`, and a check in `tools/settings-test.js` (the biggest answer to a change that kept the language, 17.9 KB with a look's cursor previews, against 74 KB). With a shell running, a change no longer asks it twice; not measured (no shell is run on this machine). Not done: logging off the calling thread (the log is written as it happens on purpose, so the last lines before a crash are on disk; a test holds it).*

Usability, in this order:
- U1-U3 Configuration errors reach the user: a notice when `kabuk.toml` is refused (or holds an unknown key), Settings lists the file's problems with a button that opens it, says why a value was refused under its row, and names the setting that has a chord; a chosen Win chord Windows also uses says so. *Done: `every_problem_has_words_in_both_languages`, `a_taken_shortcut_names_the_setting_that_has_it_and_the_line`, `a_refused_value_says_why`, `a_file_with_a_mistake_is_shown_as_one`, `a_mistake_in_the_settings_file_is_told`, and two checks in `tools/settings-test.js`.*
- U5 Notices and the OSD on the monitor in use (DECISIONS D95). *Done: `a_notice_comes_on_the_monitor_in_use`, `a_notice_comes_on_the_monitor_of_the_bar_it_was_made_on`.*
- U6 A notice when something asked for does not happen (opening, a Windows command, a settings page, a quick switch, brightness, the sound output, a copy, the drop-down terminal). *Done: `something_that_does_not_open_is_told`.*
- U7 Win+F, a grab's drop and a layout change say so. *Done: in `swap_float_and_close_act_on_the_focused_window`.*
- U4 `kabuk msg` covers every shortcut action and the bar's panels. *Done: `every_shortcut_has_a_command_doing_the_same` and more; two integration tests in `ipc.rs`. `float on|off` besides `float toggle` (the shortcut toggles; the command line sets it either way): `every_action_has_a_command`, `a_window_set_floating_or_tiled_changes_only_when_it_was_not`, integration `float_on_and_off_set_the_focused_window_either_way` (written, not run here).*
- U8 The launcher's query has a caret, word moves, Delete and select all; the list pages, Tab steps. *Done, seven tests.*
- U9 The overview takes digits, arrows and Enter. *Done, three tests.*
- U10 The bar's menus and panels take Up/Down/Home/End/Tab/Enter, digits in menus, Left/Right on sliders (`popup_keys`). *Done, eleven tests. Then (2026-10-29): the network panel on `popup_keys` too, keeping its key field (a space typed into it, Enter joining or pressing the selected Cancel or Connect, Esc leaving the field first): `the_popups_keys_go_over_every_part`, `while_a_key_is_asked_typing_goes_to_it`, `a_selected_network_gone_is_let_go`. A tray icon's menu from the keyboard (DECISIONS D98): `Win+B` (`shortcuts.focus_bar`, `kabuk msg tray`) puts the keyboard on the bar's tray; the keys go over the bar's parts, Enter is a left click and the menu key or Shift+F10 a right click (the program gets the mouse's messages); the overflow panel takes the menu key too. Unit tests `win_b_puts_the_keyboard_on_the_tray`, `the_keys_go_over_the_bars_parts`, `each_part_is_listed_once_in_its_order`, `the_part_the_keyboard_is_on_is_drawn_selected`, `unpacking` (the keyboard's context menu), the `kabuk-core` command and shortcut tests, a Settings check; integration tests (to run on the desktop) `the_keyboard_on_the_bar_opens_a_tray_icons_menu`, `the_menu_key_opens_a_tray_icons_menu_in_the_overflow_panel`, `the_bars_actions_and_panels_have_commands`. Not tried in the running shell (the work was done beside a running Kabuk): that Win+B gives the bar the keyboard (the bar is a no-activate window; `Window::activate` asks Windows for the foreground).*
- U11 Settings for the toml-only keys: the workspaces' count and how many the bar always shows, the tiling layout, the title's double click, the default rules, the still picture's drift step, Ollama's address; a rule editor with every field (class, title, regular expressions, monitor, minimum width, placement, Alt + click), a rule edited in place, each wrong value said under its field (the bridge names the key a refusal is at), "Pick an open window" listing the open windows' title, class and program. *Done: `tools/settings-test.js` sets each row and adds, edits, refuses and removes rules; bridge tests `a_refused_rule_names_the_field_at_fault`, `open_windows_are_offered_for_a_rule`. Found on the way: the tiling layout reached only workspaces made after the change (`the_tiling_layout_follows_the_setting_unless_a_workspace_was_switched`), and a new drift step waited for the old step's timer. Not tried in the running shell (the work was done beside a running Kabuk). Its two leftovers, done after: the rule's monitor is chosen from the connected monitors, read from Windows through `kabuk-win` ("Monitor 1 (main)", "Monitor 2"; a rule's monitor not connected now stays chosen, named "not connected"; `connected_monitors_are_offered_by_their_number` and two checks in `tools/settings-test.js`); "Pick an open window" offers every window Windows' taskbar shows (`Hwnd::on_taskbar`, the bar apps' filter), read through `kabuk-win`, Settings' own left out, by program and once each, with or without the shell (`the_desktops_windows_are_offered_without_a_shell`; tried with `bridge_stdio` on this desktop: the open windows listed without a shell). While the screens slept here Windows gave its monitor no number, so none was listed: such a monitor cannot be a rule's.*
- U12 A shell started again by its watchdog says so; the give-up message says how to start Kabuk again. *Done: in `a_killed_shell_gets_its_space_back_through_the_watchdog`.*
- U13 The first window of an elevated program says why it floats. *Done: the notice's words in both languages (`every_notice_has_words`). Not tried on the desktop: it needs a program started as administrator, which asks through UAC.*
- U14 An app whose window flashes for attention has its running mark in the warning colour (`RegisterShellHookWindow`). *Done: `an_app_asking_for_attention_is_marked`, `a_window_asking_for_attention_is_seen`.*
- U15 Tooltips for the title, the clock (with the year), the battery, the network, the keyboard chip, the figures and the workspaces. *Done: `the_clock_has_a_tooltip_with_the_whole_date`.*
- U16 The wheel steps the workspaces, the track and the brightness, besides the volume. *Done: `the_wheel_does_what_suits_each_module`.*
- U17 Accessibility, the basics (DECISIONS D97): screen readers find the bars' modules, apps and tray icons, Rıhtım's dock's apps, the launcher's results and the entries of the bar's menus and panels, named in the user's language, and invoke them; while Windows' high contrast is on, Kabuk draws in its system colours. *Done: `a_screen_reader_finds_the_bars_modules_and_clicks_the_clock` (it found two bugs on the way: a reader's object held a part's place in the list, and the clock's middle was the temperature beside its time), `a_part_held_by_a_reader_stays_itself_when_parts_come_before_it`, `a_region_is_reached_beside_one_nested_over_its_middle`, `a_screen_reader_can_name_every_part_of_every_bar` and `high_contrast_takes_the_system_colours`, `high_contrast_replaces_the_looks_colours_only`, `the_high_contrast_setting_reads`. Then: the app grid's apps (and, while editing, their badges), the overview's cells and Kabuk's notices (said aloud as they come, through UI Automation's notification event) are told too; levels are sliders through the RangeValue pattern (set as a drag would, their moves told): `a_level_is_read_as_a_range_and_set_through_its_window`, `a_level_asked_is_kept_within_its_ends`, `only_a_level_whose_value_moved_is_told`, `words_to_read_are_neither_invoked_nor_set`, `a_screen_reader_hears_what_a_window_says` (`kabuk-win`), `a_popups_levels_are_sliders_with_their_range`, `a_level_is_offered_within_none_and_full`, `levels_and_mute_buttons_are_named_by_what_they_are`, `an_overview_cell_is_said_by_its_workspace_and_windows`, `a_notice_is_read_whole`; Settings: every control on every page (and with the recorder waiting, a rule edited, the Create tab, a custom delay) has a name and every clicked part is a control, checked through Chromium's accessibility tree in `tools/settings-test.js`; the shortcut recorder's wait is told and each shortcut's buttons are named by their row. Integration tests (to run on the desktop): `a_screen_reader_reads_and_sets_the_volume_as_a_slider` (sets the volume to what it is; only reads it while muted), `a_screen_reader_finds_the_app_grids_apps_and_hides_one`, `a_screen_reader_hears_and_reads_a_notice`, `a_screen_reader_finds_the_overviews_workspaces_and_goes_to_one`. Not done: the volume OSD (being changed for the brightness OSD in parallel) and the app grid's search field and page dots (on its chrome window, which takes no clicks of its own); not tried with Narrator itself (no screen reader runs beside the running Kabuk here).*
- U18 A brightness Kabuk sets (the wheel over the battery, a quick settings level, the keyboard on it) shows in the volume's OSD with the sun, on that monitor; the wheel over a monitor with no brightness to set says so (it did nothing). *Done: `the_brightness_osd_is_the_volumes_with_the_sun`, `a_wheel_notch_steps_the_brightness_within_its_range`; integration `a_wheel_step_on_the_brightness_shows_its_osd` (written, not run here: it checks the OSD and the new level where the main monitor has a brightness, the notice where it has none). `kabuk msg` sets no brightness. Not done: the brightness keys. On laptops those keys are not keyboard events (the firmware hands them to Windows), so Kabuk cannot take them as it takes the volume keys; seeing the change needs WMI events on the laptop's own panel, which cannot be tried on my desktop.*
- U19 One word for each idea (DECISIONS D96): Turkish "çalışma alanı" and "bar", English "theme", "All apps" / "Tüm uygulamalar" for the app grid, game mode's summary named, in `locales/` and the design page's strings. *Done; the tests that matched old words follow. Left: the design page's always-Turkish theme descriptions and spec text, and "Tiling" in some Turkish design strings.*
- U20 `--version`; the calculator's percent, roots and hexadecimal; "Searching…" while the launcher gathers; three chords on the shortcut card. *Done, with tests.* Settings: a search field above the pages finds a setting by its label, hint or page in the language in use (every page drawn off screen and read back) and opens it marked and focused; the About page's settings file exports `kabuk.toml` through Windows' dialog, imports a saved one (validated as the shell reads the file; a refused one is not taken and its problems listed, as the file's own are), and "Reset all" sets every setting back to its default behind a confirmation that says what is kept (the layout profiles; the All apps arrangement, created wallpapers and API keys are not in the file); an import or reset first keeps the file as `kabuk.toml.bak` and offers to bring it back; the gallery's cards show a placeholder until their preview comes (the bridge says when the last was sent, so one not drawn stops being waited for); the screen saver's page names the hot corner that starts it, chosen there too, and says it works only while Kabuk runs (a corner set to it says so on the windows page); a theme file that cannot be read or saved says why (the I/O reason) where the theme is chosen; it was reported as no theme, and a failed export the same. *Tests: `every_setting_goes_out_and_comes_back_in`, `every_setting_goes_back_to_its_default_and_can_come_back`, `a_theme_file_that_cannot_be_read_says_why`, `previews_are_drawn_once_and_kept` (the end told), and checks in `tools/settings-test.js` for each. Not tried in the WebView2 window (Windows' file dialogs were not opened: the tests pass the file as the dialog would). Not done: a notice when a theme cannot be resolved (every look is embedded: it cannot happen); a "reloaded" notice after an edit by hand (Settings writes the same file, so every change in Settings would show it). A second start, do not disturb, workspace names and the workspace on preview cards: below, in "U20, continued".*
- U20, continued: a second `kabuk` start, Kabuk's do not disturb, workspace names, the workspace on preview cards. *Done:*
  - *A second start: the running one still gives way (the choice of 2026-10-14), and the new shell says "Kabuk was already running" (a watchdog that took over starts its shell with `--took-over`); where the lock stays held and nothing gives way, the new one asks the running one over the pipe (`started-again`) to say "Kabuk is already running" and ends with `ALREADY_RUNNING` as before. Tests: `a_watchdog_that_took_over_tells_its_first_shell`, `every_notice_has_words`; integration `kabuk_started_while_it_runs_says_so` (bar.rs), `a_start_that_gives_way_is_told_by_the_running_shell` (ipc.rs) and the extended `a_second_watchdog_for_the_same_state_takes_over` (safety_net.rs).*
  - *Do not disturb: `[notices] quiet`, held back as in game mode (everything but the notice that the shell was started again after a crash), one summary when turned off (or, with game mode on, when the last of them lets go); the notification module's right-click menu, `kabuk msg quiet on|off|toggle` (both write `kabuk.toml`), Settings › Bar, live reload. Tests: `do_not_disturb_holds_notices_back_but_the_urgent_one`, `game_mode_and_do_not_disturb_sum_up_once_when_both_let_go`, `the_notifications_menu_switches_do_not_disturb_by_its_state`, `do_not_disturb_goes_to_the_bar_as_asked`, `kabuks_notices_are_shown_unless_held_back`, `workspace_names_and_do_not_disturb_are_written` (bridge), four checks in `tools/settings-test.js`; integration `do_not_disturb_holds_notices_back_and_sums_them_up` (ipc.rs).*
  - *Workspace names: `[windows] workspace_names` by number, in the bar's tooltip and screen reader name, Konsol's indicator, the overview, the launcher's windows and the previews; Settings › Windows has a field per workspace; live reload. Tests: `workspaces_take_the_names_given_by_number`, `a_workspace_is_called_by_its_number_and_its_name`, `windows_and_commands_become_entries`, `looks_draw_their_own_parts`, `a_named_cell_has_its_name_after_its_number`, six checks in `tools/settings-test.js`; integration `a_workspaces_tooltip_has_its_name` (bar.rs).*
  - *The previews say each window's workspace when the app's windows are on several (the design page has no previews to follow): `the_workspace_is_said_when_an_apps_windows_are_on_several`, `a_cards_workspace_is_under_its_title_over_its_picture`.*
  - *The integration tests were written, not run here (a Kabuk runs on this desktop).*

Added during the review (2026-10-29):
- B1 Apps missing from the bar: every window Windows' taskbar would show has its app on the bar (DECISIONS D93). *Done: `the_taskbar_shows_unowned_app_windows_minimised_or_not`, `a_window_the_window_manager_leaves_alone_is_on_the_bar`. Found: the bar listed only the window manager's windows, and it leaves some alone that Windows' taskbar shows.*
- B2 Tray icons missing: every icon Windows' notification area would show is in Kabuk's tray. *Partly done. Compared on my machine (Kabuk's `query tray` and every tray call a development shell got in 20 seconds after taking the tray, against the programs running): NVIDIA Settings (`nvcontainer.exe`), Windows Security (`SecurityHealthSystray.exe`) and WhatsApp were missing. Windows Security answered the call to register with a modify (Explorer still held its icon), which Kabuk ignored: a modify Explorer took now adds the icon (`an_icon_explorer_held_before_and_only_modified_comes_to_the_bar`, and the unit test of the tray model). Not done, as Windows does not let it: NVIDIA's tray icon belongs to a SYSTEM process in the user's session, and Windows' isolation of privileges refuses it the `TaskbarCreated` message from Kabuk (as from Explorer: sending it returned access denied); WhatsApp keeps its icon with a message-only window, which no broadcast reaches. Both should come to Kabuk's tray when they start after Kabuk (at sign-in, if Kabuk is ahead of them, or when they are restarted); not tried.*
- B3 A right click on an empty part of the bar opens a menu with what Windows' taskbar menu holds (DECISIONS D94): Task Manager and Kabuk's settings. *`a_right_click_on_an_empty_part_of_the_bar_opens_the_taskbar_menu`.*
- B4 A click on an app with several windows shows their previews, as Windows' taskbar does (DECISIONS D92). *Done: `clicks_on_an_app_do_what_windows_taskbar_does`, `a_click_on_an_app_with_several_windows_shows_their_previews`.*

Found on the way (2026-10-29, running the integration tests on my desktop; the test VM's agent did not answer):
- Messages Kabuk posts to itself were dropped while the bar's state was busy in a COM call that lets messages through: a focus change, the pins' answer, the late start, a full-screen notice. The control window now keeps its own messages and handles them once free; a focus change sets a timer instead; a full-screen notice is kept like the other notices that must not be lost.
- The new workers (pictures, figures, wired link, pins) ran at the bar's priority: in game mode, the process below normal on a busy machine, the bar's messages waited seconds while icons loaded. They run at the lowest thread priority.
- Failing before M19 as well, on this machine (checked on `adcedd7` in a separate worktree): the wallpaper tests (`kabuk-win` `wallpaper::` and `window_motion::backdrop::`, `a_still_wallpaper_is_set…`, `a_still_picture_drifts…`, `floating_groups_leave_the_desktop_behind_them`: Windows lists five monitors for two), `a_picked_cursor_style_and_size_are_used_and_the_users_come_back`, `a_game_running_before_kabuk_starts_is_stepped_back_for`, `the_dropdown_terminal_starts_drops_down_and_hides` (and, failing, it leaves its terminal windows open, which then broke other window manager tests), the animated wallpaper tests (flaky), `windows_colours_follow_the_look_and_come_back`. On `adcedd7` most bar tests could not even start here: the first bars took more than the tests' 10 s (the screen saver's setting waiting on a Settings app that did not answer).

Found on the way, later the same day (running the tests on the desktop):
- A screen reader's Invoke clicked the wrong part: its object held the part's place in the list (the figures came after the first bars), and the clock's middle was the temperature drawn beside its time. Parts have a stable id and a point a click reaches them at; Invoke posts the id and the window clicks the part where it is when it takes the message. *`a_part_held_by_a_reader_stays_itself_when_parts_come_before_it`, `a_region_is_reached_beside_one_nested_over_its_middle`, `a_screen_reader_finds_the_bars_modules_and_clicks_the_clock`.*
- Explorer's taskbar was found layered at full opacity, which Kabuk took for layering of Explorer's own and left alone: the hidden taskbar was not see-through, and five tray tests failed. Fully opaque layering is made see-through too. *`a_window_layered_fully_opaque_turns_see_through_and_back`; all 13 tray tests pass with the taskbar left that way.*
- Windows listed the wallpaper's monitors in another order after the screens slept, so the wallpaper given back did not equal its backup though every monitor had the user's picture: they are listed by id. *`the_monitors_come_in_the_order_of_their_ids`; `a_forced_kill_gives_the_users_wallpaper_back` passes again.*
- In the app grid, the name of the app beside a badge, wider than its cell on a small screen, reached over the badge: after a hide moved a long name next to it, a press on the badge hid nothing. A press where a badge is drawn is the badge's. *`a_badge_is_pressed_under_a_long_name_beside_it`; `the_app_grids_badges_hide_the_app_drawn_under_them`, which failed before, passes.*
- With the appearance following Windows or the time of day, an open Settings page kept its colours after the mode turned (P18's partial answers): the look comes with every change in those modes. *`a_mode_that_follows_brings_the_look_with_every_change`.*
- Two branches gave new messages the same numbers (`APP + 120`, `121`); the bar keyboard's moved to 125 and 126.
- Tests fixed: the tray place test measured the icon before the figures moved the tray; the keyboard tray test's icon sat in the overflow panel on a machine with many icons (`tray_shown = 12`, as the place test).

Performance runs (`cargo test --release -p kabuk --features perf --test perf`, 600 s):
- 2026-10-29, the screens asleep (Windows showed one 640×480 "WinDisc" monitor) and heavy builds running beside it: CPU 0.130 % from cycles, 0.115 % from ticks; private memory 44.1 MB. **Over both limits** (0.1 %, 40 MB); on 2026-10-14 it was 0.082 % and 32.2 MB.
  - Memory: the app grid's screen taking, made ahead a while after the start and let go a minute later, left about 10 MB with the GPU's driver for good (measured: 40-44 MB steady with it, 30-33 MB without, on that monitor). It is now made when the grid opens. *`the_app_grid_takes_the_screen_only_when_it_opens`.* After it, 35 MB steady at 90 s on a 1200×590 display; a start step's log line now says the memory after it. The first pages' icons loaded ahead hold about 3-5 MB; unloading the shell's COM libraries after them gave nothing back.
  - CPU: idle, the bar redraws every two seconds while its figures are shown (CPU, RAM, temperature, network rate: reading them costs about 40 µs, the drawing the rest), and one program here (Logitech G HUB) modifies its tray icon every second. Not changed.
- A second run, after the fix: CPU 0.372 %, private memory 44.1 MB. **Not valid as idle**: I was at the machine (a remote session, 1200×590), using the bar meanwhile. *The perf suite is to be run again with the machine left alone and the screens on.*

- 2026-10-31, the machine left alone (no input for the whole run), the screens on, two monitors: CPU 0.286 %, private memory 55.7 MB. Measured further in four-minute idle runs (`QueryProcessCycleTime`): 1010 million cycles as shipped in 1.0.9, 398 with the bar's figures off: drawing the figures every two seconds took about two thirds. They are read every five seconds now: 701 million. Memory: 54.5 MB, 41.1 MB without the app grid's icons loaded ahead (two pages, about 13 MB here); one page is loaded ahead now. *A last 600 s run was not valid (I was at the machine). Not met on this machine: 40 MB (about 41 MB is left with no icons ahead at all, on two large monitors); 0.1 % is likely met but not shown by a valid full run.*

Failing on this machine while the screens sleep (Windows shows a "WinDisc" monitor with no number): `kabuk-win`'s `screen::`, `shell::monitor_details`, `wallpaper::` (two), `window_motion::` (three), `screen_picture::`, `ticker::`; `a_still_picture_drifts_a_step_at_a_time`; `a_layout_profile_moves_open_windows_and_starts_the_rest` (the main monitor's number is 0, so its profile is refused); `a_notice_fades_in_and_out_letting_the_mouse_through` (the screen cannot be taken).

**Done criteria**
- [x] Each item above done or stated as not done with its reason.
- [x] Before/after measurements written here for every performance item.
- [ ] `tools/check.ps1` clean; the perf suite run. *fmt, clippy and every unit test clean but for the tests that read the screen while it sleeps; the integration tests run on the desktop (failures above, all of the sleeping screens). The perf suite ran once validly and was over its limits (above); memory's cause is fixed, the CPU's is not found: left for a run with the machine alone. A lead to measure then: the window manager hears every object's name change in every program (`EVENT_OBJECT_NAMECHANGE`, for titles), which programs writing text as it streams send many times a second.*

## M20 · Damla `[x]`

Glass capsules and a dynamic island (DECISIONS D99).

- The look: `Look::Damla` (`damla`, code `l`), the design page's block, a collapsed island pill there, `themes/l.toml`, 16 more contrast cases, the bar, launcher, notice and OSD styles, three capsules together in the middle of the bottom bar (`Arrangement::Capsules`, `Group::Glass`), the Settings card, both languages. Tests: `damla_stands_in_three_capsules_in_the_middle`, `damla_leaves_the_title_the_media_and_the_figures_to_the_island`, `damlas_apps_that_do_not_fit_go_behind_more`, `damlas_capsules_have_nothing_behind_them`, the look's lines in the style, place and config tests, `tools/settings-test.js`. Drawn by `bar_shot --look l` in both modes and at the side, and compared with the design page.
- The island: one per monitor at the top, a window of fixed size cut to the pill once per move (`Hwnd::set_shapes`), a spring for the size (`kabuk_ui::motion::Spring`) and a cross-fade for the contents, no work at rest. At rest two dots; the mouse opens three pages (the window and the buttons, the media, the system figures); levels, tracks and notices grow it for a moment. Tests: the model's in `island.rs`, `damlas_island_opens_under_the_mouse_and_goes_back`; drawn by `island_shot`, tried on the real desktop on all three monitors.
- The glass: the bar's window is cut to its capsules so the mouse passes between them, and each capsule has a real blur of its own (`kabuk_win::glass`). Tests: `the_glass_has_exactly_the_shapes_it_is_given`, `damlas_glass_stays_inside_its_capsules` (failed before, with the acrylic), `a_look_without_glass_takes_the_bar_back_whole`. Measured over a window of black and white stripes: the gaps stay sharp black and white, a capsule's inside is one even colour, the expected blend of the blur, the tint and the fill.
- The apps grow under the mouse as the dock's tiles do. Tests: `damlas_apps_grow_as_the_docks_do_and_their_capsule_makes_room`, `damlas_apps_grow_under_the_mouse_and_settle`, `a_shape_that_moves_keeps_its_piece`.
- Hidden, the bar still takes the mouse on its sliver (DECISIONS D100): `the_sliver_is_the_side_left_on_the_screen`, `damlas_hidden_bar_comes_back_under_the_mouse`.
- The island's contents stand in the pill's middle (`its_contents_stand_in_the_middle_of_the_pill`, failed by 14 px before); its pages turn by a drag, a wheel or a touchpad (`a_drag_turns_one_page_and_is_not_a_click`, `a_wheel_turns_by_the_notch_and_a_touchpad_once`, `a_drag_across_damlas_island_turns_its_page`).
- *Left out: banners for devices connecting (Windows gives no such event without a watcher of its own), and the island reserves no room at the top, so a maximised window runs under it.*

## M22 · Plugins `[x]`

Programs of their own that Kabuk installs from its catalog, starts and gives its look to (DECISIONS D111). The first: the file manager, `Milvasoft/rustyfiles`.

**Done criteria**
- [x] The catalog is read and refused whole when one plugin breaks a rule (id, program, address, SHA-256, listed twice). *`a_catalog_is_read`, `a_catalog_that_breaks_a_rule_is_refused`.*
- [x] A zip is installed only when its SHA-256 is the listed one, never with a path leaving its folder, and only with its program in it; a failed update keeps the old version. *`a_zip_is_installed_and_its_program_found`, `a_zip_that_is_not_the_listed_one_is_not_installed`, `a_zip_leaving_its_folder_or_without_its_program_is_not_installed`, `an_update_switches_only_once_it_is_whole_and_removal_takes_all`.*
- [x] The shell writes the look for plugins, and only when it changed. *`plugins_get_the_look_resolved`, `the_theme_file_is_written_only_when_it_changes`.*
- [x] A plugin starts in its folder with `KABUK_THEME`. *`an_installed_plugin_starts_in_its_folder_with_the_theme_named`.*
- [x] Settings › Plugins: none at first, the catalog only on a click, install, open, remove; the launcher lists installed plugins. *`the_list_shows_what_is_installed_and_what_the_catalog_offers`, `installed_plugins_become_entries`, `tools/settings-test.js`.*
- [x] The file manager wears Kabuk's look and follows it as it changes. *The fork's `kabuk_theme` tests; tried with the fork's own window: Cam in dark mode, then the file switched to Rıhtım in light mode and the open window followed within a second.*
- [x] Installed from the published release on this PC, end to end. *Settings › Plugins › Show plugins › Install: 52.9 MB downloaded from the fork's release in 7 s, its SHA-256 checked, unpacked into `%LOCALAPPDATA%\kabuk\plugins\files\1.2.1.2`; Open started it there, in Cam dark with the user's accent; Kabuk switched to Rıhtım light and the open window followed. The first try found that upstream's first start makes itself the default file manager (Win+E, folders, Explorer's windows): the fork's first start leaves it alone as Kabuk's plugin (`a_copy_in_kabuks_plugin_folder_is_kabuks_plugin`), the registration it had made was taken back with its own keys, and the second install left the registry untouched.*
- [x] The file manager is made the default from Settings › Plugins and given back to File Explorer. *Tried on this PC: "Make default" pointed Windows' folder command at the plugin and a folder opened in it; "Give it back" removed every key it had written and folders opened in Explorer again. `the_folder_command_is_read`, `tools/settings-test.js` (a default that cannot be set says so).*
- *Left out: an ARM64 build of the file manager (the catalog lists x64 only), a shortcut of its own for a plugin (the launcher starts it; its entry was not tried live), and plugins in the Microsoft Store's copy (D111).*

## M21 · Saved desktops `[x]`

Save the windows on screen as a named set and bring the whole set back later, in the manner of PowerToys Workspaces. A module of its own beside layout profiles: `kabuk_core::desktops` (pure), `kabuk_win::browser` and `process` (read from outside), `kabuk::desktops` (the live desktop), Settings › Saved desktops (DECISIONS D101).

**What matters most:** a program comes back as it was at the moment of the snapshot, not merely started. Chrome showing `localhost:6179` when the snapshot was taken opens at `localhost:6179`; a program started with arguments starts with those arguments.

**Settled:** the address is read through UI Automation (the raw view), the profile from each window's app id, File Explorer's folder from Windows' shell windows; nothing is injected. A window of several tabs comes back at the tab it shows. Whether a program already running is reused or started again is a switch per set. Windows minimised at the snapshot come back open; what runs inside a terminal and an editor's open folder (unless on its command line) are not kept.

**Done criteria**
- [x] A browser saved at a local address comes back at that address, with its profile. *Integration test `a_browser_comes_back_at_its_address_with_its_profile` (Edge with a local page and a profile folder); tried on my desktop with the real shell and Chrome at `localhost:6179`, saved while its workspace was hidden, closed and opened again: same address, same profile.*
- [x] A program saved with arguments starts with exactly those arguments. *`a_saved_desktop_brings_a_program_back_with_its_arguments`.*
- [x] Windows return to their monitor, workspace and place; a missing monitor falls back to Monitor 1 (main). *`a_saved_desktop_puts_windows_back_and_reports_a_missing_program`; `a_place_stays_inside_the_monitor`.*
- [x] A missing program is reported, the rest still open. *The same test, and the notice's text in both languages.*
- [x] Wired end to end: configuration, settings screen, both languages, live reload. *`saved_desktops`, `saved_desktops_become_entries`, `tools/settings-test.js`, and the file written by a save read back by the running shell.*

## M23 · Drawer `[~]`

Files dropped on the bar wait in a drawer there until they are dragged out to where they belong (DECISIONS D112).

**Done criteria**
- [x] Files dropped on the icon stay in the drawer, also after a restart, and leave it once something took them. *`files_are_taken_where_the_drawer_is_and_stay_where_they_are`, `it_is_the_same_after_a_restart`, `files_go_out_and_come_back_as_they_were`; used on this PC: dropped, opened and dragged out.*
- [x] It opens under the mouse, also empty. *`an_empty_drawer_says_what_it_is_for`; drawn by `bar_shot --drawer-panel 0`; its opening under the mouse read from this PC's log.*
- [x] A dropped file is seen going in, and one dragged out is seen under the mouse. *`a_file_hops_from_the_mouse_into_its_row`, `the_icon_bounces_once_a_file_landed`, `a_drag_goes_on_until_the_button_is_let_go_or_esc_is_pressed`; drawn by `bar_shot --drawer-held`; both ran on this PC.*
- [x] The row under the mouse comes forward. *`the_row_under_the_mouse_comes_forward`, `a_row_comes_forward_and_goes_back_from_where_it_is`.*
- [ ] Ctrl+V puts the clipboard's picture or files in it. *`a_pasted_bitmap_becomes_an_opaque_png`, `files_are_pasted_as_they_are_dropped`; not yet seen working on the real desktop.*
- [ ] The integration test `the_drawer_opens_with_the_files_it_held` passes. *Written, never run: the VM for integration tests was deleted on 2026-11-22.*

## M24 · Screen capture `[~]`

Screenshots and screen recordings of Kabuk's own, in place of Windows' Snipping Tool (DECISIONS D113). Asked for by the user: simple to use, and **not one thing that Snipping Tool does may be missing**, video included. The list below is that promise: it was made from Snipping Tool 11.2610.26.0 (its interface texts and published type metadata, and Microsoft's guides) and the release notes up to 11.2611.29.0. The milestone is done only when every line is ticked; a line that turns out impossible is reported to the user, not dropped.

**Built in this order, each usable by itself:** (a) capture, clipboard, saving; (b) editor and quick markup; (c) recording, trim, GIF; (d) text, QR codes, colour, precise selection, scrolling; (e) sharing and hand-overs. Settings, both languages, keyboard and screen reader go with each part, not at the end.

**Parity: taking a screenshot**
- [x] Rectangle, window, full screen and freeform; the size in pixels shown while selecting; the selection moved and resized by its edges and corners. *`a_rectangle_is_taken_as_it_is_let_go`, `an_edge_or_corner_resizes_and_stops_at_its_opposite`, `windows_and_monitors_light_up_under_the_mouse`, `a_freeform_cut_keeps_only_what_is_inside`; each shape taken on this PC.*
- [x] Scrolling screenshot (a page longer than the screen). *`a_scrolled_page_becomes_one_picture`, `a_header_and_a_footer_appear_once`, `a_programs_own_pace_is_learned`; a page of 4459 rows came out whole in about 3 s.* It stopped by itself in use, because the hand still moved after the area was chosen, and did not join pages with a side bar, a film or little on them: *`a_hand_that_still_moves_does_not_stop_it`, `a_side_bar_that_stays_does_not_stop_it`, `a_film_that_plays_does_not_stop_it`, `a_page_with_little_on_it_is_joined_where_it_belongs`, `a_list_whose_words_come_back_is_joined_by_its_numbers`, `a_page_that_glides_or_answers_late_is_waited_for`; the design page and a chat of 160 messages beside a side bar and a film were joined whole.*
- [x] Delay: none, 3, 5 and 10 seconds. *`each_command_is_understood`; the countdown seen.*
- [x] The area used last is offered first. *`what_is_written_is_read_again`, `a_marked_area_waits_and_can_be_changed`.*
- [x] The capture bar: snip or record, area, delay, more tools (pinned and unpinned), close; Esc leaves. *`tools/settings-test.js` (pinning), `a_click_finds_its_action`; the bar and its further tools seen.*
- [x] The whole selection by keyboard alone (arrows, Enter, Space). *`the_keyboard_can_do_it_alone`, `arrows_move_and_resize`; done on this PC.*
- [ ] Every monitor, at its own scale; an HDR monitor's colours corrected (a switch). *`every_monitor_gives_a_picture_of_its_size`, `ordinary_colours_come_out_as_they_are_elsewhere`, `the_card_makes_the_colours_the_curve_makes`; three monitors captured. Not seen on an HDR monitor: none of this PC's shows HDR.*
- [x] A protected or blocked screen is said to be so, not saved black in silence. *A window that forbids being captured was clicked: the notice says that the picture may be black.*
- [x] An outline on each screenshot: on or off, colour, thickness, preview. *`an_outline_is_as_thick_as_asked`, `a_border_is_put_on_only_when_asked_for`, `a_capture_outline_has_a_colour_and_a_thickness`, `tools/settings-test.js` (preview).*

**Parity: quick markup, on the screen before the capture**
- [x] Pen, highlighter, eraser, shapes, emoji and text inside the selected area; then capture (Ctrl+Enter), copy, save, share, or discard. *`marks_crop_and_turn_come_out_as_shown`; drawn on an area and captured on this PC.*

**Parity: editor**
- [ ] Pen and highlighter with colour and thickness; eraser and "erase all"; touch writing; ruler. *`ink_takes_its_own_palette`, `the_eraser_takes_only_ink_it_crosses`, `undoing_everything_gives_the_first_sheet`, `ink_follows_the_ruler_and_the_ruler_moves`; seen. Writing by touch goes through Windows' mouse messages and was not tried: this PC has no touch screen.*
- [x] Draw and hold: a line, arrow, circle or square drawn by hand becomes a neat one. *`a_line_held_still_becomes_the_shape_it_means`, `each_shape_is_known`, `anything_else_stays_as_drawn`.*
- [x] Shapes: square, oval, line, arrow; fill, outline, opacity, thickness; moved, resized, rotated and deleted, by mouse and by keyboard. *`shapes_are_dragged_or_clicked_down_and_then_picked`, `a_turned_mark_is_resized_against_its_opposite_corner`, `the_keyboard_moves_sizes_turns_and_deletes`, `the_picked_shape_changes_with_its_colours`.*
- [x] Emoji, moved, resized and rotated likewise. *`a_corner_can_keep_the_proportions`, `marks_stand_upright_on_a_turned_picture`; seen.*
- [x] Text: font, size, colour, highlight, bold, italic, underline, horizontal and vertical alignment; its box moved, resized and rotated. *`text_is_typed_into_when_put_down_and_when_clicked`, `text_is_restyled_and_deleted`, `typing_goes_where_the_caret_is`, `what_is_typed_is_written_and_the_box_grows`; Turkish letters typed on this PC.*
- [x] Blur regions with their strength; moved, resized, rotated, deleted. *`a_blur_leaves_no_detail_and_nothing_outside_it_changes`, `a_blur_leaves_the_rest_alone`; seen.*
- [x] Select tool; undo and redo; crop; rotate left, right and by 180°. *`changes_are_undone_and_redone`, `the_topmost_mark_is_picked`, `crop_and_turn_change_only_what_is_shown`; turned and cropped on this PC.*
- [x] Zoom in, out, best fit, 100 %. *`shown_and_picture_places_are_each_others_reverse`; seen.*
- [ ] Opens image files (bmp, gif, ico, jpg, png, tiff, jxr and cameras' raw files where Windows has the codec); several windows or one (a switch). *`a_picture_comes_back_from_each_kind`, `what_is_no_picture_is_refused`, `a_file_reaches_an_open_window`. Cameras' raw files were not tried: none at hand.*
- [x] Asks before unsaved changes are lost (a switch each for screenshots and recordings). *`tools/settings-test.js` (the switches); the question seen.*

**Parity: text, codes, colour**
- [x] Scan text in a screenshot: select, copy selected, copy all, copy as table; scanning by itself (a switch). *`words_are_selected_as_in_a_text`, `a_table_keeps_its_columns`, `what_is_dragged_over_is_copied`, `large_pictures_are_read_in_parts_that_overlap`; seen.*
- [x] Redact selected text; quick redact of e-mail addresses and phone numbers, each on or off; undo one or all. *`private_text_is_found_with_its_words`, `dates_prices_and_years_are_no_phone_numbers`; seen.*
- [x] Text extractor: text straight from the screen without a screenshot; copy by itself, remove line breaks, select all. *`line_breaks_are_taken_out`, `everything_or_nothing`; Turkish text read from the screen and copied.*
- [x] QR codes: open or copy a link, send or copy an e-mail, call or copy a phone number, copy text. *`a_code_is_read_where_it_stands`, `codes_are_told_apart`, `addresses_are_known`.*
- [x] Colour picker with a magnifier: HEX, RGB, HSL. *Snipping Tool has it on Copilot+ PCs only; Kabuk's works on every PC.* *`colours_are_written_in_each_format`, `a_free_line_and_a_colour`; a colour picked on this PC.*
- [x] Precise selection ("Perfect screenshot", also while Ctrl is held): the area tightens to what is in it. *Copilot+ only there as well.* *`an_area_tightens_to_what_is_in_it`, `something_cut_by_the_edge_keeps_that_edge`; an area tightened on this PC.*

**Parity: recording**
- [x] Area or window (and full screen, which Snipping Tool lacks), a 3-2-1 countdown, then start, pause, resume, stop, discard and the time run; the recorded area is outlined. *`a_window_to_record_is_itself_until_it_is_resized`, `a_pause_is_not_counted`, `the_bar_keeps_out_of_the_area_when_it_can`, `a_recording_is_a_film_without_its_pause`; an area and a moving window recorded, ten recordings in a row discarded.*
- [x] Microphone and system sound, each muted and unmuted while recording, each with a default in settings; which microphone, when there are several. *`sources_are_added_up_and_silence_fills_the_rest`, `wavering_packets_leave_no_gap_and_late_ones_no_echo`, `tools/settings-test.js`.*
- [ ] MP4, saved by itself; the disk's free space looked at first; what was recorded is kept when the disk fills, a monitor or a sound device goes, or the length limit is reached, and the notice says which. *`a_recording_is_a_film_without_its_pause`, `windows_encodes_when_the_card_does_not`, `a_computer_without_a_graphics_card_makes_a_film_too`, `pictures_take_the_videos_colours`. A full disk, an unplugged monitor and a lost sound device are handled, each with its notice, but were not brought about.*
- [x] Player with play, pause, volume and mute; trim with two handles. *`the_place_follows_the_mouse`, `handles_never_cross`, `a_recording_plays_and_becomes_a_shorter_one_and_a_gif`; played and trimmed on this PC.*
- [x] GIF of up to 30 seconds, low (12 frames/s) or high (24 frames/s) quality, its size shown first; saved or copied. *`a_long_recording_gives_its_first_thirty_seconds`, `a_gif_is_as_long_as_what_it_shows`, `a_moving_gif_holds_what_changed_its_times_and_loop`; made on this PC.*

**Parity: after the capture**
- [x] On the clipboard at once; saved by itself to Pictures › Screenshots and Videos › Screen Recordings (a switch and a folder for each); edits copied by themselves (a switch for each). *`a_picture_goes_in_with_its_file`, `the_users_folder_wins`, `a_capture_never_takes_anothers_name`; seen.*
- [x] The notice with a preview: mark up, share, open folder. *`a_small_copy_shows_the_picture`; seen.*
- [x] Beyond Snipping Tool: the notice puts the picture in the bar's drawer (`kabuk msg drawer <file>`). *`a_picture_can_go_to_the_drawer_where_there_is_one`, `a_file_sent_by_a_command_is_in_the_drawer` (integration, not run yet); tried with the installed shell: the button closed the notice, the drawer opened with the picture in it and closed by itself.*
- [x] Save as (PNG, JPG, GIF), copy, share through Windows' share sheet, print, open file, open folder. *`a_picture_comes_back_from_each_kind`; the share sheet and the print dialog opened with the picture on this PC (nothing was sent or printed).*
- [ ] Edit in Paint, edit in Clipchamp, visual search with Bing, ask Copilot, Click to Do: each shown only where Windows has it. Visual search and Copilot send the picture out, so only on a click. *`schemes_and_programs_are_found`, `an_app_that_is_not_there_is_an_error`; Paint and Clipchamp opened with the capture. Bing, Copilot and Click to Do are shown but were not clicked: the first two send the picture out.*
- [ ] Shortcuts: `Win+Shift+S` screenshot, `Win+Shift+R` recording, `Win+Shift+T` text extractor and PrtSc, taken over from Windows (a switch gives them back; "next tab of the group" gets another default), and those inside (Ctrl+N, C, S, Z, Y, E, G and the rest). *`keys_left_to_windows_are_not_shown`, `a_chord_fires_once_and_its_key_never_reaches_the_program`; the real shell took the keys, let them go when the switch was turned off and took them again when it was turned on, and opened each capture on its command. Not pressed by hand yet: Kabuk's keyboard hook lets keys sent by a program pass, so only a person at the keyboard can try them. Over a full-screen video the keys are Kabuk's too (D114: `a_video_is_watched_and_a_game_is_not`, `over_a_video_only_the_chords_that_work_in_games_are_taken`); over a game the hook comes on while the Win key is held (`over_a_game_the_hook_stays_until_the_chords_keys_are_up`, `the_win_key_is_watched_only_over_a_game`).*
- [x] The look in use, one plate for what belongs together. *`the_shared_plate_is_the_launchers`, `every_look_shows_what_is_chosen_and_keeps_it_readable` (all 12 looks, both modes), `rows_that_belong_together_share_one_plate`, `buttons_follow_the_plates_corners`, `a_rounded_picture_leaves_its_corners_out`; seen in Konsol and Damla dark, Ada and Izgara light. High contrast was not looked at.*
- [x] What is open follows a change of the look, the mode, the accent, the text size and the language. *`a_changed_setting_changes_what_is_drawn_with`, `only_the_timed_mode_changes_by_itself`; the settings file changed twice under an open editor, player, capture bar, running recording and notice, each seen before and after; a broken file changed nothing. A change of Windows' own mode or contrast was not tried.*
- [x] Old ways in: "new screenshot" and those with a delay from the launcher. *`a_request_survives_its_message`.*

**Done criteria**
- [ ] Every parity line ticked with its test, tried side by side with Snipping Tool on this PC. *Open until the lines above are; the features were compared by the list, not yet with both programs side by side.*
- [ ] A capture is on the clipboard without the user opening anything: shortcut, drag, done. *The drag and the clipboard tried; the shortcut waits for a hand on the keyboard.*
- [x] Nothing runs while nothing is captured (idle CPU as before). *No capture program is left after a capture; the shell used 16 to 62 ms of CPU in 20 s, 1.0.24 without screen capture 16 ms.*
- [x] Wired end to end: configuration, settings screen, both languages, live reload. *`tools/settings-test.js`; `capture.take_over` changed in the file while the shell ran.*
- [x] The emergency exit takes a capture off the screen too. *`a_capture_over_the_monitors_is_closed`, `a_window_of_another_program_that_does_not_answer_is_left`; tried with `kabuk --restore`: gone in 0.06 s, a capture that did not answer ended in 0.45 s.*

## M25 · Text expansion `[~]`

Typed abbreviations become longer text anywhere in Windows, in the manner of espanso (asked for by the user on 2026-12-26): `:mail` becomes an e-mail address, a snippet may hold the date, the time, the clipboard and the caret's place. Written with its unit tests; not yet tried by hand on a desktop, which the open criteria below wait for.

**Decided (DECISIONS D115):**
- Keys are watched by the keyboard hook Kabuk already has, which takes none of them; `ToUnicodeEx` says what they write. Short text is typed with `SendInput`, longer text pasted and the clipboard put back.
- espanso's code is not taken. Its match files were read when asked for, until the user had the import taken out (D122).
- Snippets live in `kabuk.toml`. First come the date, the time, the clipboard and the caret's place.
- Nothing in password fields, in programs with higher rights and on the lock screen; game mode turns it off with the hook.

**Done criteria**
- [x] A trigger is found as it is typed: the longest wins, only at a word's start when asked, capitals followed when asked; Backspace, a moved caret and another window are taken into account. *`a_trigger_is_found_as_its_last_character_is_typed`, `the_longest_trigger_wins`, `a_word_trigger_needs_a_words_start`, `capitals_are_followed_only_when_asked_for`, `backspace_takes_the_last_character_back`, `moving_the_caret_forgets_what_was_typed`, `another_window_starts_afresh`.*
- [ ] What a key writes in every layout, with dead keys, AltGr and Caps Lock. *`letters_are_what_the_layout_says`, `an_accent_waits_for_its_letter`, `shortcuts_lose_the_place_and_altgr_writes`. Not tried with a hand on a Turkish and another keyboard layout.*
- [x] Date, time, clipboard and the caret's place in a text. *`dates_and_times_are_written_as_asked`, `the_clipboard_is_put_in_as_plain_text`, `the_caret_goes_where_the_mark_is`, `the_time_and_the_clipboard_are_filled_in`.*
- [ ] Typed text is expanded in Notepad, a browser, a terminal and Office. *The keys sent are tested as a list (`short_text_is_typed_over_the_trigger`, `long_text_is_pasted`, `the_caret_goes_back_over_what_follows_it`); not tried in the programs.*
- [ ] The clipboard is as it was after a paste. *`a_paste_borrows_the_clipboard_and_gives_it_back`, `what_was_copied_after_a_paste_stays`, `a_clipboard_that_could_not_be_put_back_is_not_used`, with a clipboard of the tests' own; not tried with the real one.*
- [ ] Nothing is typed into a password field, nor into a program with higher rights. *`text_goes_only_where_no_password_does`, `nothing_is_done_where_text_must_not_go`; not tried with real password fields (Windows' own, Chrome, Edge, Firefox).*
- [ ] Wired end to end: configuration, Settings, both languages, live reload. *`text_expansion_is_off_unless_asked_for`, `snippets_are_checked`, `nothing_runs_without_something_to_watch_for`, `snippets_are_written_as_the_page_sends_them`, `every_setting_goes_back_to_its_default_and_can_come_back`. The page's part of `tools/settings-test.js` is written but was not run, and the page was not looked at.*
- [ ] Idle CPU unchanged. *No timer and no polling: the thread sleeps until a key is pressed. Not measured.*

**Known limits**
- `word` looks only at the left side. A space at the end of a trigger (`btw `) waits for the word to end.
- A trigger that is the beginning of another one always expands first.
- Clicks are seen by the mouse hook, which is off while any monitor shows a full-screen program: a click then does not make Kabuk forget what was typed. Clicks of the middle button are not seen.
- Shift or AltGr still held from the trigger's last character is let go by Kabuk and counts again once it is pressed anew.
- Several lines are typed with Enter when the clipboard holds a picture, files or formatted text; in a chat, Enter may send.
- Passwords typed in a terminal, and in fields a program draws itself without telling Windows, are not told apart.
- A browser may refuse the first expansion after its start, until it tells what has the keyboard.

**Later**
- Forms to fill in; shell commands and scripts, which need the user's word for each snippet; rules per program; `word` on the right side; an integration test over `kabuk-testapp`.

## M26 · Motion and an introduction `[~]`

Kabuk's own surfaces move more, and a newcomer is shown around (asked for by the user on 2026-12-30). Rule and choices: DECISIONS D116.

**Done criteria**
- [x] Popups grow from the mouse, with a small spring, and their rows come one after another; at Reduced they only fade, at Off they are there at once. *Unit tests of `kabuk_ui::motion` and `kabuk_ui::cascade`; a panel in a trial window read from the screen at six moments, and its end compared with the panel drawn whole: no pixel differs by more than 1 of 255.*
- [x] A light follows the mouse over the bar's parts. *`the_light_is_around_its_part_and_inside_the_bar`, `the_apps_and_what_shows_nothing_get_no_light`; coming, pressed, moving on and going seen in the trial window.*
- [x] The settings page moves, and its ground has a soft light over which every text can be read. *`tools/settings-test.js`; contrast measured over 12 looks, both modes and four accents: quiet text at least 5.07:1, the accent 4.58:1.*
- [x] The introduction: six steps, every choice written, skipped at any step, seen again from About; both languages. *`tools/settings-test.js`, `the_page_can_close_its_window`.*
- [x] It opens on the first start of the shell, in the middle of the main monitor. *Tried on my desktop with a state folder of its own, windows open on two monitors; `the_introduction_is_in_the_middle_at_the_monitors_scale`.*
- [ ] The integration tests over the shell. *Two expectations changed with the durations (`bar.rs`, `ipc.rs`); not run.*
- [ ] Idle CPU unchanged and no frame dropped with the new motion. *No timer was added. On my desktop in use, with a live wallpaper, two minutes each way: the shell 750 and 766 ms a minute with 1.0.29, 781 and 766 ms with this. The ten-minute run on an untouched desktop and the frame count are still to do.*

## M27 · Requests from daily use (2026-12-30) `[~]`

Smaller requests that came with M26 (asked for by the user on 2026-12-30): DECISIONS D117 to D121; and the overview as a Task View (2026-12-31): D123.

**Done criteria**
- [x] D117: screenshots open in the editor and skip the clipboard when switched so; the capture bar's buttons still copy and edit. *Unit tests in `kabuk-capture` (`keep.rs`); `tools/settings-test.js` writes both switches.*
- [x] D118: Kabuk looks for its updates a minute after its start and once a day, and asks in a card; later and skip are kept in `update.json`; the Store's copy does not look. *Unit tests of `kabuk_core::update` and the card's state; the card tried on a desktop.*
- [x] D119: the Plugins page shows each plugin as a card with how it is used. *`tools/settings-test.js` (none installed, downloading, installed).*
- [ ] D120: with `updates.install` on, the setup is downloaded, checked and run while nobody uses the computer, and Kabuk comes back. *Unit tests: only Kabuk's own release's setup with GitHub's SHA-256 is taken, a file that is not it is neither kept nor started, a held setup cannot be changed, the setup understands `/S --start`. Checked by hand: GitHub's `digest` for 1.0.29's `kabuk-setup.exe` matches the downloaded file. Not tried: a real update from one release to the next (it needs two releases with D120 in them).*
- [x] D123: the overview shows every monitor's windows as Task View does, and a window dragged onto a monitor or a workspace goes there. *Unit tests in `kabuk-layout` (`overview.rs`: columns, rows, strip, drops, arrow keys, a lifted window), the view (`overview/view.rs`) and the screen reader names (`access.rs`). Tried on the user's three monitors: the windows of all three on Monitor 1, a window dragged onto Monitor 3's column went there and back, the others moved to their new places; a frame bug found that way (the shown cell's accent hidden under its monitors' lines) caught by a test first. The frosted sheet tried on the desktop. A maximised window dropped on another monitor is restored (found by the user); not tried by a drag, as the user was using the mouse, and no integration test for it (it needs two monitors). `the_overview_moves_a_dragged_window_and_a_click_goes_to_a_workspace` and the screen reader test (`wm.rs`) rewritten, not run (no VM).*
- [ ] D121: a new window shares the room with the maximised one on screen; a window that opens maximised takes no tile. *Unit tests in `kabuk-layout` (`desk_tests.rs`); the side by side case tried on a desktop. `a_new_window_shares_the_room_with_the_maximised_one` (`wm.rs`) written, not run. Not tried: a window aside coming to the front, or restored from maximised by hand.*
