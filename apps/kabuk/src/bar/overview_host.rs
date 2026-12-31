//! The overview on the bar thread (DECISIONS D34, D123), Kabuk's Task View. On the
//! monitor the mouse is on, a sheet over its work area shows a column per monitor with the
//! windows of its workspace on screen as live DWM thumbnails, laid out large, each with
//! its icon and title; along the bottom, a strip with a cell per workspace, a small
//! picture of the whole desk. The other monitors get a quiet sheet with their name. So
//! the windows of a monitor the user cannot see (switched to another computer) are in
//! reach on the one they look at.
//!
//! A click on a window brings it forward; a click on a cell goes to that workspace; Esc
//! or a click on nothing closes it. A window dragged onto another monitor's column (or
//! that monitor's quiet sheet) goes to that monitor; onto a workspace's cell, to that
//! workspace, on the monitor of the cell it is dropped on. On the keyboard (PLAN M19 U9)
//! the arrow keys ring a window, Enter or Space brings it forward, Shift with Left or
//! Right moves it to the monitor beside, Shift with a digit to that workspace, and a
//! digit alone goes to that workspace. Screen readers find the windows and the cells as
//! list items (PLAN M19 U17).
//!
//! With full motion the windows fly from their places into theirs as it opens (the ones
//! of other monitors fading in from their side), and back when it closes; a chosen window
//! flies back to its place before it comes forward; when another workspace is chosen they
//! go into their own cell first. A dragged window shrinks to a handy size under the mouse;
//! dropped, it goes into what it was dropped on, and the windows that stay make room for
//! the ones that come as the overview follows the window manager.

use std::path::Path;

use kabuk_core::config::shortcut::Chord;
use kabuk_layout::desk::Toward;
use kabuk_layout::overview::{self, Map, Spot};
use kabuk_ui::geom::{Point, Rect, Scale, Size};
use kabuk_ui::render::WindowSurface;
use kabuk_win::msgloop::{self, msg, vk, Msg, PxRect, Window};
use kabuk_win::thumbnail::Thumbnail;
use kabuk_win::window::Hwnd;

use super::Shared;
use crate::bar::apps;
use crate::overview::view::{self, Cell, Column, Marks, Scene, Slot, WindowBox, STYLE};
use crate::wm;

type LRect = kabuk_layout::Rect;

const OVERVIEW_CLASS: &str = "Kabuk.Overview";
/// `kabuk msg overview`: open or close the overview (posted to the control window).
pub const MSG_OPEN_OVERVIEW: u32 = msg::APP + 32;
/// Integration tests open (`wparam` 1) the overview without taking the keyboard, or close it.
pub const MSG_TEST_OVERVIEW: u32 = msg::APP + 33;
/// The overview's global shortcuts take these hotkey ids (the launcher's start at 100).
const HOTKEY_FIRST: i32 = 200;
/// A flight of the overview's windows is over (posted by the flight to the control window).
pub const MSG_OVERVIEW_FLOWN: u32 = msg::APP + 40;

/// The flights' curve, the window moves' own (ease-out).
pub(super) fn ease(u: f32) -> f32 {
    kabuk_ui::motion::ease_out(0.0, 1.0, 1.0).at(u)
}

/// What comes when the windows are where they fly to.
#[derive(Clone, Debug, PartialEq)]
enum After {
    Stay,
    Close,
    /// The overview closes, then this goes to the window manager.
    Then(wm::Command),
    /// The overview is laid out again from the window manager's summary.
    Refresh,
}

/// A window of the workspace on screen with its live thumbnail on the main sheet.
struct Flier {
    hwnd: u64,
    thumb: Thumbnail,
    /// Its way now (the main sheet's pixels) and its opacity at both ends.
    from: LRect,
    to: LRect,
    alpha: (u8, u8),
}

/// The fliers' flight, played on a thread of its own a step per compositor frame (a timer
/// here stuttered; found by the user).
struct Flight {
    since: std::time::Instant,
    seconds: f32,
    after: After,
    _runner: Option<kabuk_win::thumbnail::Flight>,
}

/// The overview over one monitor (the surface goes before the window).
struct Sheet {
    surface: Option<WindowSurface>,
    window: Window,
    device: String,
    /// Its work area (screen pixels) and its scale.
    rect: PxRect,
    scale: Scale,
    /// What it is called ("Monitor 2"), on a quiet sheet and over its column.
    name: String,
    /// Windows frosts the desktop behind it, so it is drawn on nothing.
    frosted: bool,
}

/// A window on the main sheet.
#[derive(Clone, Debug)]
struct Placed {
    hwnd: u64,
    column: usize,
    workspace: u32,
    title: String,
    /// Its picture's place (the main sheet's pixels).
    slot: LRect,
    /// Its window's place, in the main sheet's pixels (off it for another monitor's).
    home: LRect,
    /// It is on another monitor: it fades as it flies from or to there.
    away: bool,
    /// Its box in its workspace's cell, if that cell is shown.
    boxed: Option<LRect>,
}

/// The main sheet as laid out.
struct Built {
    scene: Scene,
    map: Map,
    /// Each column's monitor and the workspace on screen there.
    columns: Vec<(String, u32)>,
    placed: Vec<Placed>,
    /// The cells' workspaces, and the cell of the one on screen.
    numbers: Vec<u32>,
    shown: Option<usize>,
    /// What a screen reader calls each cell.
    said: Vec<String>,
    /// What it was built from, to see when the window manager changed it.
    signature: Vec<(u64, String, u32)>,
}

/// A window being dragged.
#[derive(Clone, Copy, Debug)]
enum Drag {
    /// The button went down on window `slot` at `at`; it has not moved far yet.
    Pressed { slot: usize, at: (i32, i32) },
    /// Window `slot` follows the mouse at `size`, held at `grab` (a share of its size).
    Moving {
        slot: usize,
        grab: (f64, f64),
        size: (i32, i32),
    },
}

/// Fields go in this order: the flight stops before its thumbnails go, and those before
/// the windows they are drawn on.
#[derive(Default)]
pub(super) struct OverviewState {
    hotkeys: Vec<kabuk_win::keyhook::Bound>,
    flight: Option<Flight>,
    fliers: Vec<Flier>,
    sheets: Vec<Sheet>,
    /// The sheet the windows are on.
    main: usize,
    built: Option<Built>,
    marks: Marks,
    drag: Option<Drag>,
    /// The quiet sheet a dragged window would be dropped on.
    quiet_target: Option<usize>,
}

fn px(r: LRect) -> PxRect {
    PxRect {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
    }
}

fn layout_rect(r: kabuk_core::state::Rect) -> LRect {
    LRect {
        x: r.left,
        y: r.top,
        w: r.right - r.left,
        h: r.bottom - r.top,
    }
}

fn dips(r: LRect, s: Scale) -> Rect {
    Rect::new(s.dips(r.x), s.dips(r.y), s.dips(r.w), s.dips(r.h))
}

fn contains(r: LRect, (x, y): (i32, i32)) -> bool {
    x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
}

fn fade((a, b): (u8, u8), u: f32) -> u8 {
    (f32::from(a) + (f32::from(b) - f32::from(a)) * u.clamp(0.0, 1.0)).round() as u8
}

/// What the overview shows of the window manager's summary: every window's monitor and
/// workspace (minimised ones left out) and each monitor's workspace on screen.
fn signature(view: &wm::WmView) -> Vec<(u64, String, u32)> {
    let mut s: Vec<(u64, String, u32)> = view
        .windows
        .iter()
        .filter(|w| !w.minimized)
        .map(|w| (w.hwnd, w.device.clone(), w.workspace))
        .collect();
    for m in &view.monitors {
        let active = m.workspaces.iter().find(|w| w.active).map_or(0, |w| w.number);
        s.push((0, m.device.clone(), active));
    }
    s.sort();
    s
}

impl Shared {
    pub(super) fn bind_overview_keys(&mut self) {
        if !self.shortcuts {
            return;
        }
        let chords = self.config().shortcuts.overview.clone();
        let Some(control) = self.control.as_ref() else { return };
        self.overview.hotkeys.clear();
        for (i, text) in chords.iter().enumerate() {
            let Ok(chord) = Chord::parse(text) else {
                tracing::warn!(chord = %text, "overview shortcut not understood");
                continue;
            };
            match kabuk_win::keyhook::bind(control, HOTKEY_FIRST + i as i32, chord) {
                Ok(h) => self.overview.hotkeys.push(h),
                Err(e) => tracing::warn!(chord = %text, error = %e, "overview shortcut taken by another program"),
            }
        }
    }

    /// `WM_HOTKEY` on the control window; true when it was the overview's.
    pub(super) fn overview_hotkey(&mut self, id: usize) -> bool {
        let first = HOTKEY_FIRST as usize;
        let ours = (first..first + self.overview.hotkeys.len()).contains(&id);
        if ours {
            self.toggle_overview(true);
        }
        ours
    }

    pub(super) fn toggle_overview(&mut self, activate: bool) {
        if self.overview.sheets.is_empty() {
            self.open_overview(activate);
        } else {
            self.close_overview_flying();
        }
    }

    pub(super) fn close_overview(&mut self) {
        let o = &mut self.overview;
        o.flight = None;
        o.fliers.clear();
        if o.drag.take().is_some() {
            if let Some(s) = o.sheets.get(o.main) {
                s.window.capture_mouse(false);
            }
        }
        o.built = None;
        o.marks = Marks::default();
        o.quiet_target = None;
        if !o.sheets.is_empty() {
            o.sheets.clear();
            tracing::info!("overview closed");
        }
    }

    fn flies(&self) -> bool {
        self.motion_level() == kabuk_ui::motion::Level::Full
    }

    /// How far the flight is now (eased, 0-1); 1 with none.
    fn flown(&self) -> f32 {
        let Some(f) = &self.overview.flight else { return 1.0 };
        if f.seconds <= 0.0 {
            return 1.0;
        }
        ease((f.since.elapsed().as_secs_f32() / f.seconds).min(1.0))
    }

    /// Where flier `i` is now and how opaque.
    fn flier_now(&self, i: usize) -> Option<(LRect, u8)> {
        let f = self.overview.fliers.get(i)?;
        let u = self.flown();
        Some((overview::flying(f.from, f.to, u), fade(f.alpha, u)))
    }

    /// Every flier stops where it is now.
    fn settle_fliers(&mut self) {
        let now: Vec<(LRect, u8)> = (0..self.overview.fliers.len())
            .filter_map(|i| self.flier_now(i))
            .collect();
        self.overview.flight = None;
        for (f, (r, a)) in self.overview.fliers.iter_mut().zip(now) {
            f.from = r;
            f.to = r;
            f.alpha = (a, a);
            f.thumb.place_faded(px(r), a);
        }
    }

    /// Sends every flier from where it is now to where `to` says (unchanged with none),
    /// then does `after`; at once without full motion.
    fn fly(&mut self, to: impl Fn(&Flier) -> Option<(LRect, u8)>, after: After) {
        self.settle_fliers();
        for f in &mut self.overview.fliers {
            if let Some((r, a)) = to(f) {
                f.to = r;
                f.alpha.1 = a;
            }
        }
        if !self.flies() {
            for f in &mut self.overview.fliers {
                f.from = f.to;
                f.alpha.0 = f.alpha.1;
                f.thumb.place_faded(px(f.to), f.alpha.1);
            }
            self.after_flight(after);
            return;
        }
        let ways: Vec<kabuk_win::thumbnail::Way> = self
            .overview
            .fliers
            .iter()
            .map(|f| kabuk_win::thumbnail::Way {
                thumb: f.thumb.id(),
                from: px(f.from),
                to: px(f.to),
                opacity: f.alpha,
            })
            .collect();
        let seconds = kabuk_ui::motion::OVERVIEW_FLY;
        let done = self.control.as_ref().map(|c| (c.hwnd(), MSG_OVERVIEW_FLOWN));
        match kabuk_win::thumbnail::Flight::start(ways, seconds, ease, done) {
            Ok(r) => {
                self.overview.flight = Some(Flight {
                    since: std::time::Instant::now(),
                    seconds,
                    after,
                    _runner: Some(r),
                });
            }
            Err(e) => {
                tracing::warn!(error = %e, "overview windows do not fly");
                for f in &mut self.overview.fliers {
                    f.thumb.place_faded(px(f.to), f.alpha.1);
                }
                self.after_flight(after);
            }
        }
    }

    fn after_flight(&mut self, after: After) {
        match after {
            After::Stay => {}
            After::Close => self.close_overview(),
            After::Then(c) => {
                self.close_overview();
                if let Some(link) = &self.wm {
                    link.send(c);
                }
            }
            After::Refresh => self.refresh_overview(true),
        }
    }

    /// A flight is over: what was to come after it comes (a message of a flight that was
    /// stopped and replaced is not this one's).
    pub(super) fn overview_flown(&mut self) {
        let over = self
            .overview
            .flight
            .as_ref()
            .is_some_and(|f| f.since.elapsed().as_secs_f32() >= f.seconds);
        if over {
            let after = self.overview.flight.take().map_or(After::Stay, |f| f.after);
            for f in &mut self.overview.fliers {
                f.from = f.to;
                f.alpha.0 = f.alpha.1;
            }
            self.after_flight(after);
        }
    }

    /// Closes the overview with its windows flying back to their places first.
    fn close_overview_flying(&mut self) {
        self.fly_home(After::Close);
    }

    /// Every window flies back to its place (fading out towards another monitor).
    fn fly_home(&mut self, after: After) {
        if self
            .overview
            .flight
            .as_ref()
            .is_some_and(|f| f.after != After::Stay && f.after != After::Refresh)
        {
            return;
        }
        let homes: Vec<(u64, LRect, bool)> = self
            .overview
            .built
            .as_ref()
            .map(|b| b.placed.iter().map(|p| (p.hwnd, p.home, p.away)).collect())
            .unwrap_or_default();
        self.fly(
            |f| {
                homes
                    .iter()
                    .find(|h| h.0 == f.hwnd)
                    .map(|h| (h.1, if h.2 { 0 } else { u8::MAX }))
            },
            after,
        );
    }

    pub(super) fn open_overview(&mut self, activate: bool) {
        self.close_launcher();
        self.close_power_menu();
        self.close_tray_panel();
        self.close_drawer();
        self.close_overview();
        let monitors = kabuk_win::shell::monitors();
        let view = self.wm.as_ref().map(wm::WmLink::view).unwrap_or_default();
        let mouse = msgloop::mouse_at();
        let main_device = monitors
            .iter()
            .find(|m| contains(layout_rect(m.rect), mouse))
            .or_else(|| monitors.iter().find(|m| m.primary))
            .or(monitors.first())
            .map(|m| m.device.clone());
        let level = self.motion_level();
        let veil = self
            .look
            .tokens
            .color("desk")
            .map_or([0, 0, 0, STYLE.veil], |d| [d.r, d.g, d.b, STYLE.veil]);
        for m in &monitors {
            if !view.monitors.iter().any(|v| v.device == m.device) {
                continue;
            }
            let scale = Scale(m.dpi as f32 / Scale::BASE_DPI);
            let area = px(layout_rect(m.work_area));
            let weak = self.me.clone();
            let index = self.overview.sheets.len();
            let window = match Window::input_surface(OVERVIEW_CLASS, &self.instance, area, move |m| {
                let rc = weak.upgrade()?;
                let mut s = rc.try_borrow_mut().ok()?;
                s.on_overview(index, m)
            }) {
                Ok(w) => w,
                Err(e) => {
                    tracing::warn!(error = %e, "overview window failed");
                    continue;
                }
            };
            window.set_rect(area);
            // The desktop frosted and veiled in the desk colour, as Task View shows it
            // (asked for by the user: not pitch black); the desk colour where Windows has
            // no such blur.
            let frosted = window.hwnd().set_blur_behind(Some(veil));
            let surface = WindowSurface::new(&self.gpu, window.hwnd().0 as isize, area.w as u32, area.h as u32)
                .map_err(|e| tracing::warn!(error = %e, "overview surface failed"))
                .ok();
            let key = if m.primary {
                "overview-monitor-main"
            } else {
                "overview-monitor"
            };
            let name = self.i18n.tr_args(key, &[("value", m.number.into())]);
            if Some(&m.device) == main_device.as_ref() {
                self.overview.main = index;
            }
            self.overview.sheets.push(Sheet {
                surface,
                window,
                device: m.device.clone(),
                rect: area,
                scale,
                name,
                frosted,
            });
        }
        if self.overview.sheets.is_empty() {
            return;
        }
        self.overview.built = self.build_overview(&view);
        self.draw_overview();
        for s in &mut self.overview.sheets {
            if let Some(surface) = s.surface.as_ref() {
                super::motion_host::play_entrance(&self.gpu, surface, (kabuk_ui::motion::OVERVIEW, s.scale), level);
            }
        }
        let _ = self.gpu.commit();
        let fly = self.flies();
        let main = self.overview.main;
        let dest = self.overview.sheets[main].window.hwnd();
        let placed = self
            .overview
            .built
            .as_ref()
            .map(|b| b.placed.clone())
            .unwrap_or_default();
        self.overview.fliers = placed
            .iter()
            .filter_map(|p| {
                let (start, alpha) = if fly {
                    (p.home, if p.away { 0 } else { u8::MAX })
                } else {
                    (p.slot, u8::MAX)
                };
                let thumb = Thumbnail::faded(dest, Hwnd(p.hwnd), px(start), alpha)?;
                Some(Flier {
                    hwnd: p.hwnd,
                    thumb,
                    from: start,
                    to: start,
                    alpha: (alpha, alpha),
                })
            })
            .collect();
        for (i, s) in self.overview.sheets.iter().enumerate() {
            // The keyboard goes to the sheet the windows are on.
            if activate && i == main {
                s.window.activate();
            } else {
                s.window.show();
            }
        }
        let cells = self.overview.built.as_ref().map_or(0, |b| b.numbers.len());
        tracing::info!(
            device = %self.overview.sheets[main].device,
            sheets = self.overview.sheets.len(),
            cells,
            thumbnails = self.overview.fliers.len(),
            "overview shown"
        );
        self.tell_overview();
        if fly && !self.overview.fliers.is_empty() {
            tracing::info!("overview windows fly in");
        }
        self.fly_to_slots(After::Stay);
    }

    /// Every window flies to its place in its column.
    fn fly_to_slots(&mut self, after: After) {
        let slots: Vec<(u64, LRect)> = self
            .overview
            .built
            .as_ref()
            .map(|b| b.placed.iter().map(|p| (p.hwnd, p.slot)).collect())
            .unwrap_or_default();
        self.fly(|f| slots.iter().find(|s| s.0 == f.hwnd).map(|s| (s.1, u8::MAX)), after);
    }

    /// Lays the main sheet out from the window manager's summary.
    fn build_overview(&mut self, view: &wm::WmView) -> Option<Built> {
        let s = &STYLE;
        let sheet = self.overview.sheets.get(self.overview.main)?;
        let (origin, scale) = ((sheet.rect.x, sheet.rect.y), sheet.scale);
        let main_device = sheet.device.clone();
        let frosted = sheet.frosted;
        let local = LRect {
            x: 0,
            y: 0,
            w: sheet.rect.w,
            h: sheet.rect.h,
        };
        let p = |d: f32| scale.px(d);
        let (gap, cell_h, title) = (p(s.gap), p(s.cell), p(s.title));
        // The monitors in their order across, as Windows lays them out.
        let mut monitors: Vec<(String, LRect, String)> = self
            .overview
            .sheets
            .iter()
            .map(|x| {
                let r = x.rect;
                (
                    x.device.clone(),
                    LRect {
                        x: r.x,
                        y: r.y,
                        w: r.w,
                        h: r.h,
                    },
                    x.name.clone(),
                )
            })
            .collect();
        monitors.sort_by_key(|m| (m.1.x, m.1.y));
        let active_of = |device: &str| {
            view.monitors
                .iter()
                .find(|m| m.device == device)
                .and_then(|m| m.workspaces.iter().find(|w| w.active))
                .map_or(1, |w| w.number)
        };
        let strip_area = LRect {
            x: gap,
            y: local.h - 2 * gap - cell_h,
            w: local.w - 2 * gap,
            h: cell_h,
        };
        let top = LRect {
            x: gap,
            y: gap,
            w: local.w - 2 * gap,
            h: (strip_area.y - 2 * gap).max(0),
        };
        let widths: Vec<i32> = monitors.iter().map(|m| m.1.w).collect();
        let column_rects = overview::columns(&widths, top, gap);
        let named = monitors.len() > 1;
        let mut placed = Vec::new();
        let mut columns = Vec::new();
        let mut scene = Scene {
            frosted,
            ..Scene::default()
        };
        for (c, ((device, _, name), rect)) in monitors.iter().zip(&column_rects).enumerate() {
            let active = active_of(device);
            columns.push((device.clone(), active));
            scene.columns.push(Column {
                rect: dips(*rect, scale),
                label: named.then(|| name.clone()),
            });
            let head = if named { title } else { 0 };
            let area = LRect {
                y: rect.y + head,
                h: (rect.h - head).max(0),
                ..*rect
            };
            let mut windows: Vec<(u64, LRect)> = view
                .windows
                .iter()
                .filter(|w| &w.device == device && w.workspace == active && !w.minimized)
                .filter_map(|w| {
                    let r = w.rect?;
                    // By its visible frame: its thumbnail shows that.
                    Some((w.hwnd, Hwnd(w.hwnd).frame_rect().map_or(r, layout_rect)))
                })
                .collect();
            windows.sort_by_key(|(_, r)| (r.y / (r.h.max(1)), r.x, r.y));
            let sizes: Vec<(i32, i32)> = windows.iter().map(|(_, r)| (r.w, r.h)).collect();
            let slots = overview::arrange(&sizes, area, gap, title, s.most);
            for ((hwnd, r), slot) in windows.iter().zip(slots) {
                let home = LRect {
                    x: r.x - origin.0,
                    y: r.y - origin.1,
                    ..*r
                };
                placed.push(Placed {
                    hwnd: *hwnd,
                    column: c,
                    workspace: active,
                    title: Hwnd(*hwnd).title(),
                    slot,
                    home,
                    away: device != &main_device,
                    boxed: None,
                });
            }
        }
        // The workspaces the bar shows, on any monitor (D48: they span them all).
        let shown_count = self
            .config()
            .windows
            .shown_workspaces
            .min(self.config().windows.workspaces)
            .max(1);
        let mut numbers: Vec<u32> = view
            .monitors
            .iter()
            .flat_map(|m| super::view::visible_workspaces(&m.workspaces, shown_count))
            .map(|w| w.number)
            .collect();
        numbers.sort_unstable();
        numbers.dedup();
        let main_active = active_of(&main_device);
        let shown = numbers.iter().position(|n| *n == main_active);
        let desk: Vec<LRect> = monitors.iter().map(|m| m.1).collect();
        let bbox = overview::bounds(&desk);
        let cells = overview::strip(numbers.len(), (bbox.w, bbox.h), strip_area, cell_h, gap);
        let mut cell_monitors = Vec::new();
        let mut said = Vec::new();
        for (i, (number, cell)) in numbers.iter().zip(&cells).enumerate() {
            let minis: Vec<LRect> = desk.iter().map(|m| overview::place_in(*m, bbox, *cell)).collect();
            let mut boxes = Vec::new();
            let mut titles = Vec::new();
            for w in view.windows.iter().filter(|w| w.workspace == *number && !w.minimized) {
                let Some(r) = w.rect else { continue };
                let place = overview::place_in(r, bbox, *cell);
                if Some(i) == shown {
                    if let Some(p) = placed.iter_mut().find(|p| p.hwnd == w.hwnd) {
                        p.boxed = Some(place);
                    }
                }
                boxes.push(WindowBox {
                    rect: dips(place, scale),
                    image: self.window_picture(w.hwnd, scale),
                });
                titles.push(Hwnd(w.hwnd).title());
            }
            said.push(crate::bar::access::workspace_cell(&self.i18n, *number, &titles));
            scene.cells.push(Cell {
                rect: dips(*cell, scale),
                number: *number,
                name: self.config().windows.workspace_name(*number),
                shown: Some(i) == shown,
                monitors: minis.iter().map(|m| dips(*m, scale)).collect(),
                boxes,
            });
            cell_monitors.push(minis);
        }
        for p in &placed {
            let image = self.window_picture(p.hwnd, scale);
            scene.slots.push(Slot {
                rect: dips(p.slot, scale),
                image,
                title: p.title.clone(),
            });
        }
        let map = Map {
            windows: placed
                .iter()
                .map(|p| LRect {
                    y: p.slot.y - title,
                    h: p.slot.h + title,
                    ..p.slot
                })
                .collect(),
            window_columns: placed.iter().map(|p| p.column).collect(),
            columns: column_rects,
            cells,
            cell_monitors,
        };
        Some(Built {
            scene,
            map,
            columns,
            placed,
            numbers,
            shown,
            said,
            signature: signature(view),
        })
    }

    /// Draws every sheet as it is now. The caller commits.
    fn draw_overview(&mut self) {
        let main = self.overview.main;
        let text_scale = self.look.style.text_scale;
        for (i, sheet) in self.overview.sheets.iter_mut().enumerate() {
            let size = Size {
                w: sheet.scale.dips(sheet.rect.w),
                h: sheet.scale.dips(sheet.rect.h),
            };
            let node = if i == main {
                let Some(b) = &self.overview.built else { continue };
                view::scene(size, &b.scene, &self.overview.marks, &STYLE, text_scale)
            } else {
                let targeted = self.overview.quiet_target == Some(i);
                view::quiet(size, Some(&sheet.name), (targeted, sheet.frosted), &STYLE, text_scale)
            };
            let layout = kabuk_ui::node::layout(&node, Point::default(), &self.gpu.text);
            if let Some(s) = sheet.surface.as_mut() {
                if let Err(e) = s.render(&self.gpu, &layout, &self.look.palette, sheet.scale, (0.0, 0.0), None) {
                    tracing::warn!(error = %e, "overview not drawn");
                }
            }
        }
    }

    fn redraw_overview(&mut self) {
        self.draw_overview();
        let _ = self.gpu.commit();
    }

    /// The window manager's summary changed while the overview is open (a window was
    /// dropped, opened or closed): it is laid out again, the windows that stay flying to
    /// their new places, new ones fading in. Unless `force`, only when what it shows
    /// changed; never while a window is dragged.
    pub(super) fn refresh_overview(&mut self, force: bool) {
        if self.overview.sheets.is_empty() || matches!(self.overview.drag, Some(Drag::Moving { .. })) {
            return;
        }
        // Not while it closes.
        if self
            .overview
            .flight
            .as_ref()
            .is_some_and(|f| matches!(f.after, After::Close | After::Then(_)))
        {
            return;
        }
        let view = self.wm.as_ref().map(wm::WmLink::view).unwrap_or_default();
        let same = self
            .overview
            .built
            .as_ref()
            .is_some_and(|b| b.signature == signature(&view));
        if same && !force {
            return;
        }
        let selected = self
            .overview
            .marks
            .selected
            .and_then(|i| self.overview.built.as_ref()?.placed.get(i).map(|p| p.hwnd));
        let Some(built) = self.build_overview(&view) else {
            return;
        };
        self.settle_fliers();
        let dest = self.overview.sheets[self.overview.main].window.hwnd();
        let mut old = std::mem::take(&mut self.overview.fliers);
        let mut fliers = Vec::new();
        for p in &built.placed {
            if let Some(i) = old.iter().position(|f| f.hwnd == p.hwnd) {
                fliers.push(old.swap_remove(i));
            } else if let Some(thumb) = Thumbnail::faded(dest, Hwnd(p.hwnd), px(p.slot), 0) {
                fliers.push(Flier {
                    hwnd: p.hwnd,
                    thumb,
                    from: p.slot,
                    to: p.slot,
                    alpha: (0, 0),
                });
            }
        }
        drop(old);
        self.overview.fliers = fliers;
        self.overview.marks = Marks {
            selected: selected.and_then(|h| built.placed.iter().position(|p| p.hwnd == h)),
            ..Marks::default()
        };
        tracing::info!(
            thumbnails = built.placed.len(),
            cells = built.numbers.len(),
            "overview laid out again"
        );
        self.overview.built = Some(built);
        self.redraw_overview();
        self.tell_overview();
        self.fly_to_slots(After::Stay);
    }

    /// A program's icon for window `hwnd`, at the overview's size.
    fn window_picture(&mut self, hwnd: u64, scale: Scale) -> Option<u64> {
        let pid = Hwnd(hwnd).pid()?;
        // A window of Windows' frame host shows the packaged app it frames.
        let framed = self.apps.framed.get(&hwnd).cloned();
        let icon = match (framed, self.apps.exes.get(&pid)) {
            (Some(app), _) => app,
            (None, Some((_, icon))) => icon.clone(),
            (None, None) => kabuk_win::process::Process::query(pid).ok()?.image_path()?,
        };
        let side = u32::try_from(scale.px(STYLE.icon)).unwrap_or(1).max(1) * super::apps_host::OVERSAMPLE;
        let key = apps::image_key(&format!("{icon}@{side}"));
        if !self.gpu.images.contains(key) {
            let px = kabuk_win::icon::shell_item_icon_pixels(&icon, side)
                .or_else(|| kabuk_win::icon::file_icon_pixels(Path::new(&icon), side))?;
            self.gpu.images.set(key, side, px);
        }
        Some(key)
    }

    /// Window `slot` chosen (a click, Enter): every window flies back to its place, then
    /// it comes forward.
    fn choose_overview_window(&mut self, slot: usize) {
        let Some(hwnd) = self
            .overview
            .built
            .as_ref()
            .and_then(|b| b.placed.get(slot))
            .map(|p| p.hwnd)
        else {
            return;
        };
        tracing::info!(hwnd, "overview window chosen");
        self.fly_home(After::Then(wm::Command::Reveal(hwnd)));
    }

    /// Cell `cell` chosen (a click, a digit): the workspace on screen closes the overview
    /// as Esc does; another one takes the windows into their own cell, then comes on screen.
    fn choose_overview_cell(&mut self, cell: usize) {
        let Some(b) = &self.overview.built else { return };
        let Some(number) = b.numbers.get(cell).copied() else {
            return;
        };
        if Some(cell) == b.shown {
            self.close_overview_flying();
            return;
        }
        let device = self.overview.sheets[self.overview.main].device.clone();
        tracing::info!(device = %device, number, "overview cell chosen");
        let boxes: Vec<(u64, LRect)> = b.placed.iter().filter_map(|p| p.boxed.map(|r| (p.hwnd, r))).collect();
        let fallback = b.shown.and_then(|i| b.map.cells.get(i)).copied();
        self.fly(
            |f| {
                boxes
                    .iter()
                    .find(|x| x.0 == f.hwnd)
                    .map(|x| x.1)
                    .or(fallback.map(|c| overview::shrunk(c, 0.0)))
                    .map(|r| (r, 0))
            },
            After::Then(wm::Command::SwitchOn { device, number }),
        );
    }

    /// Window `slot` dropped on `spot`: it goes there in the window manager and flies
    /// into it; dropped on nothing (or where it is), it flies back to its place.
    fn drop_overview_window(&mut self, slot: usize, spot: Option<Spot>) {
        let Some(b) = &self.overview.built else { return };
        let Some(p) = b.placed.get(slot).cloned() else { return };
        let actives: Vec<u32> = b.columns.iter().map(|c| c.1).collect();
        let to = spot.and_then(|s| overview::destination(s, p.column, p.workspace, &actives, &b.numbers));
        let Some((column, number)) = to else {
            self.fly(|f| (f.hwnd == p.hwnd).then_some((p.slot, u8::MAX)), After::Stay);
            return;
        };
        let device = b.columns[column].0.clone();
        let lift = self.overview.sheets[self.overview.main].scale.px(STYLE.lift);
        // Into the monitor of the cell it was dropped on, fading; or towards the column
        // it goes to, where the next layout puts it.
        let (into, alpha) = match spot {
            Some(Spot::Workspace { cell, .. }) => (
                b.map
                    .cell_monitors
                    .get(cell)
                    .and_then(|ms| ms.get(column))
                    .or(b.map.cells.get(cell))
                    .copied()
                    .unwrap_or(p.slot),
                0,
            ),
            _ => (
                b.map.columns.get(column).map_or(p.slot, |c| overview::lifted(*c, lift)),
                u8::MAX,
            ),
        };
        tracing::info!(hwnd = p.hwnd, device = %device, number, "overview window dropped");
        if let Some(link) = &self.wm {
            link.send(wm::Command::MoveWindow {
                hwnd: p.hwnd,
                device,
                number,
            });
        }
        self.fly(|f| (f.hwnd == p.hwnd).then_some((into, alpha)), After::Refresh);
    }

    /// Moves the ringed window with the keyboard to monitor column `column`, or to
    /// workspace `number` of its own monitor.
    fn move_selected(&mut self, column: Option<isize>, number: Option<u32>) {
        let Some(b) = &self.overview.built else { return };
        let Some(p) = self.overview.marks.selected.and_then(|i| b.placed.get(i)).cloned() else {
            return;
        };
        let (device, number) = match (column, number) {
            (Some(by), _) => {
                let c = p.column as isize + by;
                let Some((device, active)) = usize::try_from(c).ok().and_then(|c| b.columns.get(c)).cloned() else {
                    return;
                };
                (device, active)
            }
            (None, Some(n)) => {
                if n == p.workspace || n > self.config().windows.workspaces {
                    return;
                }
                (b.columns[p.column].0.clone(), n)
            }
            (None, None) => return,
        };
        tracing::info!(hwnd = p.hwnd, device = %device, number, "overview window moved by keyboard");
        if let Some(link) = &self.wm {
            link.send(wm::Command::MoveWindow {
                hwnd: p.hwnd,
                device,
                number,
            });
        }
    }

    /// An arrow key: the first one rings the focused window (else the first), the next
    /// ones go to the nearest window that way.
    fn step_overview(&mut self, toward: Toward) {
        let Some(b) = &self.overview.built else { return };
        if b.placed.is_empty() {
            return;
        }
        let next = match self.overview.marks.selected {
            None => {
                let focused = self.wm.as_ref().and_then(|l| l.view().focused);
                Some(b.placed.iter().position(|p| Some(p.hwnd) == focused).unwrap_or(0))
            }
            Some(at) => overview::nearest(&b.map.windows, at, toward),
        };
        if next.is_none() || next == self.overview.marks.selected {
            return;
        }
        self.overview.marks.selected = next;
        self.redraw_overview();
        self.tell_overview();
    }

    /// Tells screen readers the main sheet's windows and cells (PLAN M19 U17), the ringed
    /// window holding the keyboard.
    fn tell_overview(&self) {
        let Some(sheet) = self.overview.sheets.get(self.overview.main) else {
            return;
        };
        let Some(b) = &self.overview.built else { return };
        let mut parts = crate::bar::access::overview_window_parts(
            &b.placed
                .iter()
                .map(|p| {
                    // Its monitor's name, when there are several.
                    let monitor = self
                        .overview
                        .sheets
                        .iter()
                        .find(|s| s.device == b.columns[p.column].0)
                        .filter(|_| self.overview.sheets.len() > 1);
                    (
                        p.title.clone(),
                        monitor.map(|s| s.name.clone()).unwrap_or_default(),
                        px(p.slot),
                    )
                })
                .collect::<Vec<_>>(),
            self.overview.marks.selected,
            &self.i18n,
        );
        let cells: Vec<(u32, PxRect, String)> = b
            .numbers
            .iter()
            .zip(&b.map.cells)
            .zip(&b.said)
            .map(|((n, c), said)| (*n, px(*c), said.clone()))
            .collect();
        parts.extend(crate::bar::access::cell_parts(&cells, None));
        sheet.window.set_accessible(
            kabuk_win::uia::Container::List,
            &self.i18n.tr("set-key-overview"),
            parts,
        );
    }

    /// What a dragged window at `(x, y)` (the main sheet's pixels) would be dropped on,
    /// and the quiet sheet it is over, if any.
    fn drop_spot(&self, (x, y): (i32, i32)) -> (Option<Spot>, Option<usize>) {
        let o = &self.overview;
        let Some(main) = o.sheets.get(o.main) else {
            return (None, None);
        };
        let Some(b) = &o.built else { return (None, None) };
        if x >= 0 && y >= 0 && x < main.rect.w && y < main.rect.h {
            return (b.map.drop_at(x, y), None);
        }
        let screen = (main.rect.x + x, main.rect.y + y);
        let Some(i) = o.sheets.iter().position(|s| {
            contains(
                LRect {
                    x: s.rect.x,
                    y: s.rect.y,
                    w: s.rect.w,
                    h: s.rect.h,
                },
                screen,
            )
        }) else {
            return (None, None);
        };
        let column = b.columns.iter().position(|c| c.0 == o.sheets[i].device);
        (column.map(Spot::Monitor), (i != o.main).then_some(i))
    }

    fn overview_mouse_move(&mut self, at: (i32, i32), held: bool) {
        let main = self.overview.main;
        let threshold = self.overview.sheets.get(main).map_or(1, |s| s.scale.px(STYLE.drag));
        if let Some(Drag::Pressed { slot, at: down }) = self.overview.drag {
            let far = (at.0 - down.0).abs().max((at.1 - down.1).abs()) >= threshold;
            if !held {
                self.overview.drag = None;
            } else if far {
                let Some(r) = self
                    .overview
                    .built
                    .as_ref()
                    .and_then(|b| b.placed.get(slot))
                    .map(|p| p.slot)
                else {
                    return;
                };
                self.settle_fliers();
                let lift = self.overview.sheets[main].scale.px(STYLE.lift);
                let l = overview::lifted(r, lift);
                let grab = (
                    (f64::from(down.0 - r.x) / f64::from(r.w.max(1))).clamp(0.0, 1.0),
                    (f64::from(down.1 - r.y) / f64::from(r.h.max(1))).clamp(0.0, 1.0),
                );
                self.overview.drag = Some(Drag::Moving {
                    slot,
                    grab,
                    size: (l.w, l.h),
                });
                self.overview.marks.hover = None;
                tracing::info!(slot, "overview window dragged");
            }
        }
        match self.overview.drag {
            Some(Drag::Moving { slot, grab, size }) => {
                let rect = LRect {
                    x: at.0 - (grab.0 * f64::from(size.0)).round() as i32,
                    y: at.1 - (grab.1 * f64::from(size.1)).round() as i32,
                    w: size.0,
                    h: size.1,
                };
                let hwnd = self
                    .overview
                    .built
                    .as_ref()
                    .and_then(|b| b.placed.get(slot))
                    .map(|p| p.hwnd);
                if let Some(f) = self.overview.fliers.iter_mut().find(|f| Some(f.hwnd) == hwnd) {
                    f.from = rect;
                    f.to = rect;
                    f.alpha = (u8::MAX, u8::MAX);
                    f.thumb.place(px(rect));
                }
                let (target, quiet) = self.drop_spot(at);
                if target != self.overview.marks.target || quiet != self.overview.quiet_target {
                    self.overview.marks.target = target;
                    self.overview.quiet_target = quiet;
                    self.redraw_overview();
                }
            }
            Some(Drag::Pressed { .. }) => {}
            None => {
                let hover = match self.overview.built.as_ref().and_then(|b| b.map.at(at.0, at.1)) {
                    Some(Spot::Window(i)) => Some(i),
                    _ => None,
                };
                if hover != self.overview.marks.hover {
                    self.overview.marks.hover = hover;
                    if let Some(s) = self.overview.sheets.get(main) {
                        msgloop::track_mouse_leave(s.window.hwnd());
                    }
                    self.redraw_overview();
                }
            }
        }
    }

    fn overview_button_up(&mut self, at: (i32, i32)) {
        let main = self.overview.main;
        let drag = self.overview.drag.take();
        if drag.is_some() {
            if let Some(s) = self.overview.sheets.get(main) {
                s.window.capture_mouse(false);
            }
        }
        match drag {
            Some(Drag::Pressed { slot, .. }) => self.choose_overview_window(slot),
            Some(Drag::Moving { slot, .. }) => {
                let target = self.overview.marks.target;
                self.overview.marks.target = None;
                self.overview.quiet_target = None;
                self.redraw_overview();
                self.drop_overview_window(slot, target);
            }
            None => match self.overview.built.as_ref().and_then(|b| b.map.at(at.0, at.1)) {
                Some(Spot::Window(i)) => self.choose_overview_window(i),
                Some(Spot::Workspace { cell, .. }) => self.choose_overview_cell(cell),
                Some(Spot::Monitor(_)) | None => self.close_overview_flying(),
            },
        }
    }

    fn on_overview(&mut self, index: usize, m: Msg) -> Option<isize> {
        let main = index == self.overview.main;
        match m.id {
            msg::LBUTTONDOWN if main => {
                let at = msg::point(m.lparam);
                if let Some(Spot::Window(slot)) = self.overview.built.as_ref().and_then(|b| b.map.at(at.0, at.1)) {
                    self.overview.drag = Some(Drag::Pressed { slot, at });
                    self.overview.sheets.get(index)?.window.capture_mouse(true);
                }
                Some(0)
            }
            msg::MOUSEMOVE if main => {
                self.overview_mouse_move(msg::point(m.lparam), m.wparam & msg::MK_LBUTTON != 0);
                Some(0)
            }
            msg::MOUSELEAVE if main => {
                if self.overview.drag.is_none() && self.overview.marks.hover.take().is_some() {
                    self.redraw_overview();
                }
                Some(0)
            }
            msg::LBUTTONUP if main => {
                self.overview_button_up(msg::point(m.lparam));
                Some(0)
            }
            msg::LBUTTONUP => {
                self.close_overview_flying();
                Some(0)
            }
            msg::KEYDOWN => {
                let shift = msgloop::shift_held();
                match m.wparam {
                    vk::LEFT if shift => self.move_selected(Some(-1), None),
                    vk::RIGHT if shift => self.move_selected(Some(1), None),
                    vk::LEFT => self.step_overview(Toward::Left),
                    vk::RIGHT => self.step_overview(Toward::Right),
                    vk::UP => self.step_overview(Toward::Up),
                    vk::DOWN => self.step_overview(Toward::Down),
                    vk::ESCAPE => self.close_overview_flying(),
                    vk::RETURN | vk::SPACE => match self.overview.marks.selected {
                        Some(i) => self.choose_overview_window(i),
                        None => self.close_overview_flying(),
                    },
                    key => {
                        let d = vk::digit(key)?;
                        if shift {
                            self.move_selected(None, Some(d));
                        } else if let Some(cell) = self
                            .overview
                            .built
                            .as_ref()
                            .and_then(|b| b.numbers.iter().position(|n| *n == d))
                        {
                            // A digit: the workspace of that number, as a click on its cell;
                            // one not in the strip is left alone.
                            self.choose_overview_cell(cell);
                        }
                    }
                }
                Some(0)
            }
            msg::ACTIVATE => {
                // Going to another program (not to another sheet) closes it.
                let to = Hwnd(m.lparam as u64);
                let ours = self.overview.sheets.iter().any(|s| s.window.hwnd() == to);
                if (m.wparam & 0xFFFF) == msg::WA_INACTIVE && !ours {
                    self.close_overview();
                }
                None
            }
            _ => None,
        }
    }

    #[cfg(feature = "integration")]
    pub(super) fn test_overview(&mut self, open: bool) {
        if open {
            if self.overview.sheets.is_empty() {
                self.open_overview(false);
            }
        } else {
            self.close_overview();
        }
    }
}
