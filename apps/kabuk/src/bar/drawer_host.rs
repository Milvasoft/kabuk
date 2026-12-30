//! The drawer on the bar thread (DECISIONS D112, asked for by the user: a file put on the
//! desktop only to be taken from there to somewhere else). Files dropped on the bar's
//! drawer icon, or on its open panel, wait in it ([`kabuk_core::drawer`]); the panel comes
//! when the mouse rests on the icon (without the keyboard) or on a click (with it), and
//! its rows are dragged out to wherever they are wanted. A file that was taken leaves the
//! drawer. On the keyboard: the arrows, Enter opens the file, Delete takes it out.
//!
//! A drag out runs OLE's own message loop, so it starts in the window's procedure with
//! nothing of [`Shared`] held: the bar goes on working meanwhile. The panel's window lives
//! until that loop is over; closing it only hides it.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kabuk_core::config::shortcut::{Chord, Key, Mods};
use kabuk_core::drawer::{self, Drawer};
use kabuk_ui::geom::{Point, Scale};
use kabuk_ui::node::Layout;
use kabuk_ui::render::WindowSurface;
use kabuk_win::droptarget::{self, DragWatch, Drops};
use kabuk_win::msgloop::{self, msg, vk, HotKey, Msg, PxRect, Window, MSG_HOTKEY};
use kabuk_win::ticker::FrameTicker;
use kabuk_win::window::Hwnd;

use super::drawer_fly_host::{move_held, Flying};
use super::motion_host::Shown;
use super::tooltip::{self, TIP};
use super::view::hit;
use super::{timer, Shared, MSG_DRAG};
use crate::bar::drawer_motion::{self, Lift, FLIGHT, LIFT};
use crate::bar::drawer_panel::{self, Item, DRAWER};
use crate::bar::pictures::Pictures;
use crate::bar::popup_keys::{self, Step};

const PANEL_CLASS: &str = "Kabuk.Drawer";
/// Files were dropped into the drawer ([`DrawerState::dropped`]).
pub(super) const MSG_DROPPED: u32 = msg::APP + 130;
/// Pictures of its files are loaded.
pub(super) const MSG_PICTURES: u32 = msg::APP + 131;
/// Its files were looked for ([`DrawerState::gone`]).
pub(super) const MSG_LOOKED: u32 = msg::APP + 132;
/// Integration tests open the drawer on the primary bar (`wparam` 1) or close it (0).
pub const MSG_TEST_DRAWER: u32 = msg::APP + 133;
/// A frame of the screen while files fly into the drawer ([`kabuk_win::ticker`]).
pub(super) const MSG_FLY_FRAME: u32 = msg::APP + 134;
/// A frame of the screen while a row comes forward under the mouse or goes back.
pub(super) const MSG_LIFT_FRAME: u32 = msg::APP + 135;
/// Ctrl+V while the drawer is open puts the clipboard's picture or files in it. Held as a
/// hotkey, as a drawer the mouse opened has no keyboard.
const PASTE: Chord = Chord {
    mods: Mods {
        ctrl: true,
        alt: false,
        shift: false,
        win: false,
    },
    key: Key::Letter('V'),
};
const PASTE_ID: i32 = 1;
/// Files another program sent with `kabuk msg drawer` (a screenshot's notice) are in
/// [`DrawerState::sent`].
pub const MSG_FOR_DRAWER: u32 = msg::APP + 137;
/// How long the mouse rests on the icon before the drawer opens, and how long it may be
/// off both before it closes.
const OPEN_AFTER: Duration = Duration::from_millis(150);
const GRACE: Duration = Duration::from_millis(350);
/// How far the mouse moves with the button down before a row is dragged (DIPs).
const DRAG_SLOP: f32 = 5.0;

struct Panel {
    /// These go before the window they are for.
    _drops: Option<DragWatch>,
    _paste: Option<HotKey>,
    shown: Shown,
    layout: Layout,
    scale: Scale,
    bar: usize,
    /// Opened by a click: it has the keyboard and stays until a click elsewhere.
    pinned: bool,
    /// The first file shown, and the one the keyboard is on.
    first: usize,
    selected: Option<u32>,
    /// The rows coming forward under the mouse or going back, since when, and what draws
    /// them meanwhile.
    lifts: Vec<(Lift, Instant)>,
    ticker: Option<FrameTicker>,
    /// The button went down here, on these files.
    press: Option<((i32, i32), Vec<PathBuf>)>,
}

#[derive(Default)]
pub(super) struct DrawerState {
    held: Drawer,
    pub(super) pictures: Pictures,
    /// Files of the last drop on their way into their rows, and their flight.
    pub(super) arriving: Vec<PathBuf>,
    pub(super) flying: Option<Flying>,
    /// The card of the files being dragged out.
    pub(super) held_card: Option<Shown>,
    /// The panel is to open soon ([`OPEN_AFTER`]).
    opening: bool,
    /// Pasted pictures written to their files meanwhile.
    pasted: Arc<Mutex<Vec<PathBuf>>>,
    /// Files sent to it by commands, until the control window takes them.
    pub(super) sent: Arc<Mutex<Vec<PathBuf>>>,
    side: u32,
    panel: Option<Panel>,
    /// A drag that would be taken is over the icon.
    over: bool,
    /// The bar whose icon the mouse is on.
    bar: usize,
    /// What was dropped, until the control window takes it.
    dropped: Rc<RefCell<Vec<PathBuf>>>,
    /// Files found gone from their folders.
    gone: Arc<Mutex<Vec<PathBuf>>>,
    /// Files to drag once nothing of the state is held, and while they are dragged.
    to_drag: Option<Vec<PathBuf>>,
    dragging: bool,
    /// The dragged files were dropped back into the drawer.
    back: bool,
}

/// What of a bar takes dropped files.
#[derive(Clone)]
pub(super) enum Place {
    /// The drawer's icon on the bar of this monitor.
    Icon(String),
    /// All of the drawer's panel.
    Panel,
}

struct Into {
    shared: Weak<RefCell<Shared>>,
    control: Option<Hwnd>,
    place: Place,
    folder: PathBuf,
    dropped: Rc<RefCell<Vec<PathBuf>>>,
}

impl Drops for Into {
    fn takes(&self, x: i32, y: i32) -> bool {
        match &self.place {
            Place::Panel => true,
            Place::Icon(device) => self.shared.upgrade().is_some_and(|rc| {
                rc.try_borrow()
                    .is_ok_and(|s| s.bar_part_at(device, (x, y)).is_some_and(|(m, _)| m == hit::DRAWER))
            }),
        }
    }

    fn folder(&self) -> PathBuf {
        self.folder.clone()
    }

    fn dropped(&self, files: Vec<PathBuf>) {
        self.dropped.borrow_mut().extend(files);
        post(self.control, MSG_DROPPED);
    }
}

fn post(control: Option<Hwnd>, id: u32) {
    if let Some(c) = control {
        let _ = msgloop::post_message(
            c,
            Msg {
                id,
                wparam: 0,
                lparam: 0,
            },
        );
    }
}

pub(super) fn source_of(file: &Path) -> String {
    file.to_string_lossy().into_owned()
}

impl Shared {
    fn drawer_dir(&self) -> Option<PathBuf> {
        self.state.path().parent().map(Path::to_path_buf)
    }

    /// Reads what the drawer held when Kabuk last ran (late in the start).
    pub(super) fn start_drawer(&mut self) {
        let Some(dir) = self.drawer_dir() else { return };
        self.drawer.held = Drawer::load(&dir);
        if let Some(control) = self.control.as_ref().map(Window::hwnd) {
            self.drawer.pictures = Pictures::of_files("drawer", control, MSG_PICTURES);
        }
        let held = self.drawer.held.clone();
        std::thread::spawn(move || drawer::sweep(&dir, &held));
        self.look_for_drawer_files();
    }

    /// The count on its icon, and whether a drag it would take is over it.
    pub(super) fn drawer_mark(&self) -> super::view::DrawerMark {
        let (over, flying) = (self.drawer.over, self.drawer.flying.as_ref());
        let still = self.motion_level() != kabuk_ui::motion::Level::Full;
        super::view::DrawerMark {
            count: self.drawer.held.files.len(),
            over,
            grown: if still {
                0.0
            } else {
                drawer_motion::icon_size(over, flying.and_then(Flying::landed), &FLIGHT) - 1.0
            },
        }
    }

    /// Takes the files dropped at `place` into the drawer.
    pub(super) fn drops_into_drawer(&self, place: Place) -> Option<Box<dyn Drops>> {
        Some(Box::new(Into {
            shared: self.me.clone(),
            control: self.control.as_ref().map(Window::hwnd),
            place,
            folder: drawer::own_dir(&self.drawer_dir()?),
            dropped: self.drawer.dropped.clone(),
        }))
    }

    /// A drag moved over bar `bar` or the open panel: while the drawer would take it, its
    /// icon lights up and it opens, as for the mouse.
    pub(super) fn drag_over_drawer(&mut self, bar: usize, taken: bool) {
        if std::mem::replace(&mut self.drawer.over, taken) == taken {
            return;
        }
        self.render_all(false);
        if self.drawer.held.files.is_empty() {
            self.draw_drawer();
        }
        self.drawer_hover(bar, taken);
    }

    /// Files were dropped: into the drawer, or, dragged out of it, back.
    pub(super) fn drawer_dropped(&mut self) {
        let mut files = std::mem::take(&mut *self.drawer.dropped.borrow_mut());
        if let Ok(mut pasted) = self.drawer.pasted.lock() {
            files.append(&mut pasted);
        }
        if files.is_empty() {
            return;
        }
        if self.drawer.dragging {
            self.drawer.back = true;
            return;
        }
        self.take_into_drawer(files);
    }

    /// Files sent by a command go in at the bar of the monitor the mouse is on.
    pub(super) fn sent_to_drawer(&mut self) {
        let files = self
            .drawer
            .sent
            .lock()
            .map(|mut s| std::mem::take(&mut *s))
            .unwrap_or_default();
        if files.is_empty() {
            return;
        }
        if self.drawer.panel.is_none() {
            let mouse = kabuk_win::input::cursor_pos();
            let on = |r: kabuk_core::state::Rect| {
                mouse.is_some_and(|(x, y)| r.left <= x && x < r.right && r.top <= y && y < r.bottom)
            };
            self.drawer.bar = self.bars.iter().position(|b| on(b.monitor.rect)).unwrap_or(0);
        }
        self.take_into_drawer(files);
    }

    fn take_into_drawer(&mut self, files: Vec<PathBuf>) {
        tracing::info!(files = files.len(), "files put in the drawer");
        for f in &files {
            // It may be another file under the same name.
            self.drawer.pictures.forget(&source_of(f));
        }
        self.drawer.held.add(&files);
        // Over a full-screen program the bar is away: the files are only put in.
        let covered = |b: &super::Bar| self.game_devices.contains(&b.monitor.device);
        if self.drawer.panel.is_none() && self.bars.get(self.drawer.bar).is_some_and(covered) {
            self.drawer_changed();
            return;
        }
        if let Some(p) = self.drawer.panel.as_mut() {
            p.first = 0;
            p.selected = None;
        }
        self.drawer.arriving = files.iter().take(FLIGHT.most).cloned().collect();
        self.drawer_changed();
        // The file is seen going in, also when it was let go before the drawer opened.
        self.open_drawer(self.drawer.bar, false);
        self.fly_into_drawer(&files);
        self.hide_drawer_soon();
    }

    /// Ctrl+V on the open drawer: the clipboard's files, or its picture as a file of the
    /// drawer's own, written off this thread (a large one takes a moment).
    fn paste_into_drawer(&mut self) {
        let Some(dir) = self.drawer_dir().map(|d| drawer::own_dir(&d)) else {
            return;
        };
        match kabuk_win::dragfiles::pasted(&dir, &std::env::temp_dir()) {
            Ok(Some(kabuk_win::dragfiles::Pasted::Files(files))) => {
                self.drawer.dropped.borrow_mut().extend(files);
                self.drawer_dropped();
            }
            Ok(Some(kabuk_win::dragfiles::Pasted::Picture(picture))) => {
                let t = kabuk_win::system::local_time();
                let time = format!(
                    "{}-{:02}-{:02} {:02}.{:02}.{:02}",
                    t.year, t.month, t.day, t.hour, t.minute, t.second
                );
                let name = format!("{}.png", self.i18n.tr_args("drawer-pasted", &[("time", time.into())]));
                let (out, control) = (self.drawer.pasted.clone(), self.control.as_ref().map(Window::hwnd));
                std::thread::spawn(move || {
                    kabuk_win::system::com_init();
                    match picture.save(&dir, &name) {
                        Ok(file) => {
                            if let Ok(mut o) = out.lock() {
                                o.push(file);
                            }
                            post(control, MSG_DROPPED);
                        }
                        Err(e) => tracing::warn!(error = %e, "the pasted picture not kept"),
                    }
                });
            }
            Ok(None) => tracing::info!("nothing to paste into the drawer"),
            Err(e) => tracing::warn!(error = %e, "not pasted into the drawer"),
        }
    }

    /// Saved, and drawn on the bars and in an open panel.
    fn drawer_changed(&mut self) {
        if let Some(dir) = self.drawer_dir() {
            if let Err(e) = self.drawer.held.save(&dir) {
                tracing::warn!(error = %e, "the drawer's list not saved");
            }
        }
        self.render_all(false);
        self.draw_drawer();
    }

    fn take_out_of_drawer(&mut self, files: &[PathBuf]) {
        if self.drawer.held.remove(files) {
            tracing::info!(files = files.len(), "files left the drawer");
            self.drawer_changed();
        }
    }

    /// Looks, off this thread (a network drive may take seconds), for files moved or
    /// deleted meanwhile: they leave the drawer.
    fn look_for_drawer_files(&self) {
        let files = self.drawer.held.files.clone();
        if files.is_empty() {
            return;
        }
        let (out, control) = (self.drawer.gone.clone(), self.control.as_ref().map(Window::hwnd));
        std::thread::spawn(move || {
            let gone: Vec<PathBuf> = files.into_iter().filter(|f| drawer::is_gone(f, Path::exists)).collect();
            if gone.is_empty() {
                return;
            }
            if let Ok(mut o) = out.lock() {
                o.extend(gone);
            }
            post(control, MSG_LOOKED);
        });
    }

    pub(super) fn drawer_looked(&mut self) {
        let gone = self
            .drawer
            .gone
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        self.take_out_of_drawer(&gone);
    }

    pub(super) fn drawer_open(&self) -> bool {
        self.drawer.panel.is_some()
    }

    /// The mouse is on the drawer's icon of bar `bar`, or on none: the panel comes after a
    /// moment, or goes a moment after the mouse left both.
    pub(super) fn drawer_hover(&mut self, bar: usize, on: bool) {
        if !on {
            self.kill(timer::DRAWER_OPEN);
            self.drawer.opening = false;
        }
        let timer = match (&self.drawer.panel, on) {
            // Counted from the first move on the icon, not from each.
            (None, true) if self.drawer.opening => None,
            (None, true) => {
                self.drawer.bar = bar;
                self.drawer.opening = true;
                Some((timer::DRAWER_OPEN, OPEN_AFTER))
            }
            (Some(_), true) => {
                self.kill(timer::DRAWER_HIDE);
                None
            }
            (Some(p), false) if !p.pinned => Some((timer::DRAWER_HIDE, GRACE)),
            _ => None,
        };
        if let (Some((id, after)), Some(c)) = (timer, &self.control) {
            c.set_timer(id, after);
        }
    }

    pub(super) fn drawer_open_due(&mut self) {
        self.kill(timer::DRAWER_OPEN);
        self.drawer.opening = false;
        self.open_drawer(self.drawer.bar, false);
    }

    /// Looks in a moment whether a drawer the mouse opened may close.
    fn hide_drawer_soon(&self) {
        let opened_by_mouse = self.drawer.panel.as_ref().is_some_and(|p| !p.pinned);
        if let (true, Some(c)) = (opened_by_mouse, &self.control) {
            c.set_timer(timer::DRAWER_HIDE, GRACE);
        }
    }

    /// The mouse left the icon a moment ago: the drawer closes, unless the mouse is on it
    /// or on the icon (the bar may tell that it left after the panel told that it came,
    /// and a drag that ends tells nothing more) or files are still flying in.
    pub(super) fn drawer_hide_due(&mut self) {
        self.kill(timer::DRAWER_HIDE);
        let on_panel = self
            .drawer
            .panel
            .as_ref()
            .is_some_and(|p| p.shown.window().hwnd().under_cursor());
        let on_icon = || {
            let bar = self.bars.get(self.drawer.bar)?;
            let part = self.bar_part_at(&bar.monitor.device, kabuk_win::input::cursor_pos()?)?;
            Some(part.0 == hit::DRAWER && bar.window.hwnd().under_cursor())
        };
        if on_panel || self.drawer.flying.is_some() || on_icon() == Some(true) {
            self.hide_drawer_soon();
        } else {
            self.close_drawer();
        }
    }

    /// A click on the icon: opens it with the keyboard, or closes it. One the mouse
    /// opened stays.
    pub(super) fn toggle_drawer(&mut self, bar: usize) {
        self.kill(timer::DRAWER_OPEN);
        match self.drawer.panel.as_mut() {
            Some(p) if p.pinned => self.close_drawer(),
            Some(p) => {
                p.pinned = true;
                p.shown.window().activate();
            }
            None => self.open_drawer(bar, true),
        }
    }

    pub(super) fn close_drawer(&mut self) {
        self.kill(timer::DRAWER_OPEN);
        self.kill(timer::DRAWER_HIDE);
        self.drawer.opening = false;
        if self.drawer.dragging {
            // Its window's procedure is running the drag.
            if let Some(p) = &self.drawer.panel {
                p.shown.window().hide();
            }
            return;
        }
        if let Some(p) = self.drawer.panel.take() {
            self.drawer.flying = None;
            self.drawer.arriving.clear();
            drop((p._drops, p._paste));
            self.retire(Some(p.shown));
            tracing::info!("drawer closed");
        }
    }

    pub(super) fn open_drawer(&mut self, bar: usize, pinned: bool) {
        if self.drawer.panel.is_some() || self.drawer.dragging {
            return;
        }
        self.hide_tooltip();
        self.close_tray_panel();
        self.close_app_menu();
        self.close_power_menu();
        self.close_volume_panel();
        self.close_quick_panel();
        self.close_calendar_panel();
        self.close_privacy_panel();
        self.close_keyboard_panel();
        self.close_network_panel();
        self.close_media_card();
        let weak = self.me.clone();
        let window = match Window::input_surface(PANEL_CLASS, "", PxRect::default(), move |m| drawer_proc(&weak, m)) {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!(error = %e, "drawer window failed");
                return;
            }
        };
        let Some(scale) = self.bars.get(bar).map(|b| b.scale) else {
            return;
        };
        let layout = self.drawer_layout(scale, 0, None);
        let Some(rect) = self.drawer_rect(bar, &layout) else {
            return;
        };
        window.set_rect(rect);
        let mut surface = WindowSurface::new(&self.gpu, window.hwnd().0 as isize, rect.w as u32, rect.h as u32)
            .map_err(|e| tracing::warn!(error = %e, "drawer surface failed"))
            .ok();
        if let Some(s) = surface.as_mut() {
            if let Err(e) = s.render(&self.gpu, &layout, &self.look.palette, scale, (0.0, 0.0), None) {
                tracing::warn!(error = %e, "drawer not drawn");
            }
        }
        let drops = DragWatch::register(window.hwnd(), MSG_DRAG, self.drops_into_drawer(Place::Panel))
            .map_err(|e| tracing::warn!(error = %e, "nothing can be dropped on the open drawer"))
            .ok();
        let paste = HotKey::register(&window, PASTE_ID, PASTE)
            .map_err(|e| tracing::warn!(error = %e, "Ctrl+V does not reach the drawer"))
            .ok();
        let level = self.motion_level();
        let shown = Shown::enter(&self.gpu, surface, window, (TIP.entrance, scale), level).cascade(
            &self.gpu,
            &layout,
            &self.look.palette,
            level,
        );
        let _ = self.gpu.commit();
        if pinned {
            shown.window().activate();
        } else {
            shown.window().show();
        }
        tracing::info!(files = self.drawer.held.files.len(), pinned, "drawer opened");
        self.drawer.panel = Some(Panel {
            _drops: drops,
            _paste: paste,
            shown,
            layout,
            scale,
            bar,
            pinned,
            first: 0,
            selected: None,
            lifts: Vec::new(),
            ticker: None,
            press: None,
        });
        self.tell_drawer();
        self.look_for_drawer_files();
    }

    /// Where the panel goes: by the icon, on the free side of its bar.
    fn drawer_rect(&self, bar: usize, layout: &Layout) -> Option<PxRect> {
        let b = self.bars.get(bar)?;
        let size = (
            (layout.size.w * b.scale.0).ceil() as i32,
            (layout.size.h * b.scale.0).ceil() as i32,
        );
        Some(tooltip::place(
            b.edge,
            b.rect,
            self.hit_rect(bar, hit::DRAWER, 0).unwrap_or(b.rect),
            size,
            b.scale.px(TIP.gap),
            super::px_rect(b.monitor.rect),
        ))
    }

    /// The monitor the open drawer is on and its scale.
    pub(super) fn drawer_monitor(&self) -> Option<(PxRect, Scale)> {
        let b = self.bars.get(self.drawer.panel.as_ref()?.bar)?;
        Some((super::px_rect(b.monitor.rect), b.scale))
    }

    /// The middle of `file`'s picture in the open drawer (screen pixels), when shown.
    pub(super) fn drawer_picture_at(&self, file: &Path) -> Option<(i32, i32)> {
        let p = self.drawer.panel.as_ref()?;
        let at = self.drawer.held.files.iter().position(|f| f == file)?;
        let at = drawer_panel::picture_at(&p.layout, u32::try_from(at).ok()?, &DRAWER)?;
        let r = p.shown.window().hwnd().window_rect()?;
        Some((r.left + p.scale.px(at.x), r.top + p.scale.px(at.y)))
    }

    /// The panel laid out from file `first`, with file `selected` drawn selected; asks for
    /// the pictures it misses.
    fn drawer_layout(&mut self, scale: Scale, first: usize, selected: Option<u32>) -> Layout {
        let moves = self.motion_level() == kabuk_ui::motion::Level::Full;
        let d = &mut self.drawer;
        let side = u32::try_from(scale.px(DRAWER.picture)).unwrap_or(1).max(1);
        if std::mem::replace(&mut d.side, side) != side {
            d.pictures.clear();
        }
        d.pictures.forget_dropped(&self.gpu.images);
        let shown = d.held.files.iter().skip(first).take(DRAWER.rows);
        d.pictures.ask(shown.map(|f| source_of(f)), side);
        let lifts = d.panel.as_ref().map(|p| p.lifts.as_slice()).unwrap_or_default();
        let items: Vec<Item> = d
            .held
            .files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let lift = lifts.iter().find(|(l, _)| l.row as usize == i);
                Item {
                    name: drawer_panel::name_of(f),
                    picture: d.pictures.loaded.get(&source_of(f)).copied(),
                    arriving: d.arriving.contains(f),
                    lit: lift.is_some(),
                    // Nothing changes size without full animations.
                    lift: match lift {
                        Some((l, since)) if moves => l.at(since.elapsed().as_secs_f32()),
                        _ => 0.0,
                    },
                }
            })
            .collect();
        let node = drawer_panel::view(
            &items,
            (first, d.over),
            &self.i18n,
            self.look.style.text_scale,
            &TIP,
            &DRAWER,
        );
        let node = popup_keys::marked(node, drawer_panel::HIT, selected, &TIP);
        kabuk_ui::node::layout(&node, Point::default(), &self.gpu.text)
    }

    /// Draws an open panel again in place.
    pub(super) fn draw_drawer(&mut self) {
        let count = self.drawer.held.files.len();
        let Some(p) = self.drawer.panel.as_mut() else { return };
        p.first = drawer_panel::scrolled(p.first, 0, count, DRAWER.rows);
        p.selected = p.selected.filter(|s| (*s as usize) < count);
        let (bar, scale, first, selected) = (p.bar, p.scale, p.first, p.selected);
        let layout = self.drawer_layout(scale, first, selected);
        let Some(rect) = self.drawer_rect(bar, &layout) else {
            return;
        };
        let Some(p) = self.drawer.panel.as_mut() else { return };
        p.shown.redraw(&self.gpu, rect, &layout, &self.look.palette, scale);
        p.layout = layout;
        let _ = self.gpu.commit();
        self.tell_drawer();
    }

    /// The row under the mouse comes forward; the one it left goes back.
    fn lift_drawer_row(&mut self) {
        let moves = self.motion_level() == kabuk_ui::motion::Level::Full;
        let under = self.drawer.panel.as_ref().and_then(|p| {
            let window = p.shown.window().hwnd();
            let r = window.window_rect().filter(|_| window.under_cursor())?;
            let (x, y) = kabuk_win::input::cursor_pos()?;
            match self.drawer_hit((x - r.left, y - r.top))? {
                (drawer_panel::HIT | drawer_panel::REMOVE, row) => Some(row),
                _ => None,
            }
        });
        let Some(p) = self.drawer.panel.as_mut() else { return };
        let up = p.lifts.iter().find(|(l, _)| l.up).map(|(l, _)| l.row);
        if up == under {
            return;
        }
        let now = Instant::now();
        for (l, since) in &mut p.lifts {
            let to = Some(l.row) == under;
            if l.up != to {
                *l = Lift {
                    from: l.at(since.elapsed().as_secs_f32()),
                    up: to,
                    ..*l
                };
                *since = now;
            }
        }
        if let Some(row) = under.filter(|r| p.lifts.iter().all(|(l, _)| l.row != *r)) {
            let from = 0.0;
            p.lifts.push((Lift { row, up: true, from }, now));
        }
        if !moves {
            p.lifts.retain(|(l, _)| l.up);
        } else if p.ticker.is_none() {
            p.ticker = self
                .control
                .as_ref()
                .and_then(|c| FrameTicker::start(c.hwnd(), MSG_LIFT_FRAME).ok());
        }
        self.repaint_drawer();
    }

    /// A frame of rows coming forward or going back; the last one ends it.
    pub(super) fn lift_frame(&mut self) {
        let Some(p) = self.drawer.panel.as_mut() else { return };
        let Some(t) = &p.ticker else { return };
        t.taken();
        let over = |since: &Instant| since.elapsed().as_secs_f32() >= LIFT;
        p.lifts.retain(|(l, since)| l.up || !over(since));
        if p.lifts.iter().all(|(_, since)| over(since)) {
            p.ticker = None;
        }
        self.repaint_drawer();
    }

    /// Draws an open panel again where only its rows' looks changed.
    fn repaint_drawer(&mut self) {
        let Some(p) = self.drawer.panel.as_ref() else { return };
        let (scale, first, selected) = (p.scale, p.first, p.selected);
        let layout = self.drawer_layout(scale, first, selected);
        let Some(p) = self.drawer.panel.as_mut() else { return };
        p.shown.repaint(&self.gpu, &layout, &self.look.palette, scale);
        p.layout = layout;
        let _ = self.gpu.commit();
    }

    pub(super) fn drawer_pictures_arrived(&mut self) {
        if self.drawer.pictures.arrived(&self.gpu.images) > 0 {
            self.draw_drawer();
        }
    }

    /// Tells screen readers its files (D97).
    fn tell_drawer(&self) {
        let Some(p) = self.drawer.panel.as_ref() else { return };
        let files = &self.drawer.held.files;
        super::access_host::tell_panel(
            &p.shown,
            &self.i18n.tr("mod-drawer"),
            (&p.layout, p.scale),
            drawer_panel::HIT,
            p.selected,
            |v, _| files.get(usize::try_from(v).ok()?).map(|f| drawer_panel::name_of(f)),
        );
    }

    fn drawer_file(&self, at: u32) -> Option<PathBuf> {
        self.drawer.held.files.get(usize::try_from(at).ok()?).cloned()
    }

    fn open_drawer_file(&mut self, at: u32) {
        if let Some(f) = self.drawer_file(at) {
            self.close_drawer();
            self.open_off_thread(f.to_string_lossy().into_owned(), crate::notify::Failure::Open);
        }
    }

    /// What of the panel is under client point `at`.
    fn drawer_hit(&self, (x, y): (i32, i32)) -> Option<(&'static str, u32)> {
        let p = self.drawer.panel.as_ref()?;
        let at = Point {
            x: p.scale.dips(x),
            y: p.scale.dips(y),
        };
        p.layout.hit_test(at).map(|h| (h.module, h.value))
    }

    fn drawer_key(&mut self, key: usize) -> Option<()> {
        let p = self.drawer.panel.as_ref()?;
        let selected = p.selected;
        match key {
            vk::ESCAPE => self.close_drawer(),
            vk::DELETE => {
                let f = self.drawer_file(selected?)?;
                self.take_out_of_drawer(&[f]);
            }
            _ => {
                let key = popup_keys::Key::of(key, msgloop::shift_held(), false)?;
                // Every file, the ones out of sight too.
                let all: Vec<u32> = (0..u32::try_from(self.drawer.held.files.len()).ok()?).collect();
                match popup_keys::step(&all, selected, key) {
                    Step::Select(i) => {
                        let p = self.drawer.panel.as_mut()?;
                        p.selected = Some(i);
                        p.first = drawer_panel::brought_in(p.first, i as usize, DRAWER.rows);
                        self.draw_drawer();
                    }
                    Step::Activate(i) => self.open_drawer_file(i),
                    Step::Same | Step::Adjust(..) => {}
                }
            }
        }
        Some(())
    }

    fn on_drawer(&mut self, m: Msg) -> Option<isize> {
        match m.id {
            msg::MOUSEACTIVATE => {
                let pinned = self.drawer.panel.as_ref().is_some_and(|p| p.pinned);
                (!pinned).then_some(msg::MA_NOACTIVATE)
            }
            MSG_DRAG => {
                self.drag_over_drawer(self.drawer.bar, m.wparam == droptarget::TAKEN);
                if m.wparam == droptarget::LEFT {
                    if self.drawer.dragging {
                        // Out of the way of what is under it.
                        self.close_drawer();
                    } else {
                        self.hide_drawer_soon();
                    }
                } else {
                    self.kill(timer::DRAWER_HIDE);
                }
                Some(0)
            }
            MSG_HOTKEY => {
                self.paste_into_drawer();
                Some(0)
            }
            msg::LBUTTONDOWN => {
                let at = msg::point(m.lparam);
                let files = match self.drawer_hit(at)? {
                    (drawer_panel::HIT, i) => vec![self.drawer_file(i)?],
                    (drawer_panel::ALL, _) => self.drawer.held.files.clone(),
                    _ => return Some(0),
                };
                self.drawer.panel.as_mut()?.press = Some((at, files));
                Some(0)
            }
            msg::MOUSEMOVE => {
                self.kill(timer::DRAWER_HIDE);
                let (x, y) = msg::point(m.lparam);
                let p = self.drawer.panel.as_mut()?;
                msgloop::track_mouse_leave(p.shown.window().hwnd());
                if m.wparam & msg::MK_LBUTTON == 0 {
                    p.press = None;
                    self.lift_drawer_row();
                    return Some(0);
                }
                let slop = p.scale.px(DRAG_SLOP);
                let far = |(px, py): (i32, i32)| (x - px).abs() >= slop || (y - py).abs() >= slop;
                if p.press.as_ref().is_some_and(|(from, _)| far(*from)) {
                    self.drawer.to_drag = p.press.take().map(|(_, files)| files);
                }
                Some(0)
            }
            msg::MOUSELEAVE => {
                let p = self.drawer.panel.as_mut()?;
                let window = p.shown.window().hwnd();
                // Drawn again in another size, it is reported as left with the mouse on it.
                if window.under_cursor() {
                    msgloop::track_mouse_leave(window);
                } else if let Some((_, files)) = p.press.take() {
                    // Flicked out of the panel before a move on it was seen.
                    self.drawer.to_drag = Some(files);
                } else if !self.drawer.dragging {
                    self.lift_drawer_row();
                    self.drawer_hover(self.drawer.bar, false);
                }
                Some(0)
            }
            msg::LBUTTONUP => {
                let pressed = self.drawer.panel.as_mut()?.press.take();
                match self.drawer_hit(msg::point(m.lparam))? {
                    (drawer_panel::REMOVE, i) => {
                        let f = self.drawer_file(i)?;
                        self.take_out_of_drawer(&[f]);
                    }
                    (drawer_panel::CLEAR, _) => {
                        let all = self.drawer.held.files.clone();
                        self.take_out_of_drawer(&all);
                    }
                    (drawer_panel::HIT, i) if pressed.is_some() => self.open_drawer_file(i),
                    _ => {}
                }
                self.lift_drawer_row();
                Some(0)
            }
            msg::MOUSEWHEEL => {
                let count = self.drawer.held.files.len();
                let p = self.drawer.panel.as_mut()?;
                let by = -(msg::wheel(m.wparam) / msg::WHEEL_DELTA) as isize;
                let to = drawer_panel::scrolled(p.first, by, count, DRAWER.rows);
                if std::mem::replace(&mut p.first, to) != to {
                    self.draw_drawer();
                    self.lift_drawer_row();
                }
                Some(0)
            }
            msg::KEYDOWN => self.drawer_key(m.wparam).map(|()| 0),
            msg::ACTIVATE => {
                let pinned = self.drawer.panel.as_ref().is_some_and(|p| p.pinned);
                if (m.wparam & 0xFFFF) == msg::WA_INACTIVE && pinned && !self.drawer.dragging {
                    self.close_drawer();
                }
                None
            }
            _ => None,
        }
    }

    /// The drag out is over: what was taken leaves the drawer, unless it came back.
    fn drawer_drag_done(&mut self, files: &[PathBuf], taken: std::io::Result<bool>) {
        self.drawer.dragging = false;
        let card = self.drawer.held_card.take();
        self.retire(card);
        // Dropped back on the drawer, the message saying so may still be waiting.
        let back = std::mem::take(&mut self.drawer.back) || !self.drawer.dropped.borrow().is_empty();
        self.drawer.dropped.borrow_mut().clear();
        self.close_drawer();
        match taken {
            Ok(true) if !back => self.take_out_of_drawer(files),
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "files not dragged out of the drawer"),
        }
        self.look_for_drawer_files();
    }
}

/// The panel's window procedure. A drag out starts here, after the state is let go.
fn drawer_proc(shared: &Weak<RefCell<Shared>>, m: Msg) -> Option<isize> {
    let rc = shared.upgrade()?;
    let (answer, files, card) = {
        let mut s = rc.try_borrow_mut().ok()?;
        let answer = s.on_drawer(m);
        let files = s.drawer.to_drag.take();
        s.drawer.dragging |= files.is_some();
        let card = files.as_ref().and_then(|f| s.hold_files(f));
        (answer, files, card)
    };
    if let Some(files) = files {
        tracing::info!(files = files.len(), "files dragged out of the drawer");
        let taken = kabuk_win::dragfiles::drag_out(&files, move |x, y| {
            if let Some(card) = card {
                move_held(card, x, y);
            }
        });
        tracing::info!(?taken, "drag out of the drawer over");
        rc.borrow_mut().drawer_drag_done(&files, taken);
    }
    answer
}
