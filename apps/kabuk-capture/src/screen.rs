//! The frozen screen (PLAN M24): each monitor's picture in a window over it, with the
//! capture bar, the area being chosen, and for a quick markup the drawing tools. What is
//! chosen goes to [`crate::app::App`].

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use kabuk_core::config::CaptureTool;
use kabuk_snip::color::Format;
use kabuk_snip::hand::{Done, Hand, Pens, Tool, Touch};
use kabuk_snip::marks::{Drawing, MarkId};
use kabuk_snip::picture::Picture;
use kabuk_snip::select::{Area, Grip};
use kabuk_snip::words::Word;
use kabuk_theme::Color;
use kabuk_ui::geom::{Insets, Point, Rect, Scale};
use kabuk_ui::node::{Node, Paint, Role};
use kabuk_ui::render::{Item, WindowSurface};
use kabuk_win::capture::{Device, Freeze, Source};
use kabuk_win::msgloop::{self, msg, vk, Msg, Pointer, PxRect, Window};
use kabuk_win::record::{microphones, Microphone};
use kabuk_win::shell::Monitor;
use kabuk_win::uia::Container;
use kabuk_win::window::Hwnd;

use crate::env::Env;
use crate::found::{rect, Found};
use crate::overlay::{Key, Overlay, Screen, Shape, Step, Taken, What, Win};
use crate::paint::Canvas;
use crate::toolbar::{self, Act, Bar, Swatches};
use crate::typing::Typing;
use crate::ui::{divider, group, panel, stacked, words, Controls, Look, Placed};

pub const CLASS: &str = kabuk_win::restore::CAPTURE_CLASS;
/// The screen around what is chosen, and before anything is.
pub const SHADE: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 0.45,
};
/// Sizes in DIPs: the bars' distance from the screen's edge and from the area, the
/// outline, the grips, the size's label, the magnifier and its distance from the mouse.
const FROM_EDGE: f32 = 16.0;
const FROM_AREA: f32 = 10.0;
const OUTLINE: f32 = 1.5;
const GRIP: f32 = 9.0;
const LABEL: f32 = 12.0;
const LABEL_PAD: (f32, f32) = (9.0, 5.0);
const LABEL_RADIUS: f32 = 8.0;
/// Between a bar and its tooltip.
const TIP_GAP: f32 = 6.0;
const LENS: f32 = 132.0;
const LENS_AWAY: f32 = 22.0;
/// Pixels across the magnifier: odd, so one is in the middle.
const LENS_PIXELS: i32 = 15;
/// How near counts as on a mark, and how far a turning handle stands off, in DIPs.
const MARK_REACH: f32 = 6.0;
const MARK_ABOVE: f32 = 24.0;
/// How long the mouse is still before a drawn line becomes neat.
const STILL: Duration = Duration::from_millis(600);
const TIMER_STILL: usize = 1;
const TIMER_BLINK: usize = 2;
const BLINK: Duration = Duration::from_millis(530);

/// What the overlay's own buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    What(What),
    Shape(Shape),
    Delay,
    Wait(u32),
    Marking,
    Scroll,
    More,
    Close,
    Format(Format),
    Draw(Act),
    /// Uses the settled area: captures it, or starts recording.
    Use,
    Copy,
    Save,
    Share,
    Edit,
    Microphone,
    /// The list of microphones, and one of it.
    Microphones,
    Hear(usize),
    Sound,
    PointerIn,
    Tighten,
    CopyText,
    CopyTable,
    JoinLines,
}

/// What the overlay asks the program to do.
#[derive(Clone, Debug)]
pub enum Ask {
    /// The overlay is over, nothing was taken.
    Close,
    /// Close it and open it again after so many seconds.
    Later(u32),
    /// A picture is taken; then, what is to be done with it.
    /// It was at this place of the desktop.
    Picture(Rc<Picture>, Then, Area),
    Record(Taken, Area),
    Scroll(Area),
    /// Text or a colour for the clipboard.
    Copied(String, Copied),
    /// The settled area's words are to be read.
    Read(Picture),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Notice,
    Copy,
    Save,
    Share,
    Edit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copied {
    Text,
    Color(kabuk_snip::marks::Color),
}

/// What a recording takes, as chosen on the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sounds {
    pub microphone: bool,
    pub system: bool,
    pub pointer: bool,
}

struct Shot {
    monitor: Monitor,
    area: Area,
    canvas: Canvas,
    window: Window,
    surface: RefCell<WindowSurface>,
}

/// The markup drawn before the capture, on the settled area's monitor.
struct Markup {
    hand: Hand,
    drawing: Drawing,
    bar: Bar,
    typing: Option<Typing>,
}

pub struct Frozen {
    pub model: Overlay,
    shots: Vec<Shot>,
    /// The bar's monitor.
    home: usize,
    bar: Option<Placed<Do>>,
    /// The settled area's own plate.
    second: Option<Placed<Do>>,
    hover: Option<(usize, u32)>,
    /// The bar pressed, until the button comes up.
    pressed: Option<(usize, u32)>,
    more: bool,
    delays: bool,
    /// The next area is scrolled through.
    scroll: bool,
    pub sounds: Sounds,
    /// Those plugged in, the one used, and whether they are listed.
    microphones: Vec<Microphone>,
    pub microphone: Option<String>,
    lists: bool,
    format: Format,
    markup: Option<Markup>,
    swatches: Swatches,
    found: Option<Found>,
    join: bool,
    tight: bool,
}

pub fn area_of(r: kabuk_core::state::Rect) -> Area {
    Area::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// The windows that can be captured, front to back: `(window, frame)`.
fn windows() -> Vec<Win> {
    let own = std::process::id();
    kabuk_win::window::front_windows(own)
        .into_iter()
        .map(|(h, r, _)| Win {
            id: h.0,
            area: area_of(h.frame_rect().unwrap_or(r)),
        })
        .filter(|w| w.area.w > 0 && w.area.h > 0)
        .collect()
}

/// The screen being frozen: what is on it, before our own windows are.
pub struct Still {
    mouse: (i32, i32),
    windows: Vec<Win>,
    monitors: Freeze,
}

impl Still {
    pub fn take(hdr: bool) -> Still {
        Still {
            monitors: Freeze::start(hdr),
            mouse: msgloop::mouse_at(),
            windows: windows(),
        }
    }
}

impl Frozen {
    /// Shows the frozen monitors' pictures over them. `handler` gets each window's
    /// messages with the monitor's index.
    pub fn open<H: Fn(Msg) -> Option<isize> + 'static>(
        env: &Env,
        still: Still,
        (what, shape): (What, Shape),
        handler: impl Fn(usize) -> H,
    ) -> std::io::Result<Frozen> {
        let c = &env.config.capture;
        let (at, windows) = (still.mouse, still.windows);
        let mut shots = Vec::new();
        for (i, (monitor, picture)) in still.monitors.pictures().into_iter().enumerate() {
            let area = Area {
                w: picture.w as i32,
                h: picture.h as i32,
                ..area_of(monitor.rect)
            };
            let r = PxRect {
                x: area.x,
                y: area.y,
                w: area.w,
                h: area.h,
            };
            let window = Window::input_surface(CLASS, &env.tr("cap-title"), r, handler(i))?;
            let surface = WindowSurface::new(&env.gpu, window.hwnd().0 as isize, area.w as u32, area.h as u32)
                .map_err(std::io::Error::other)?;
            shots.push(Shot {
                monitor,
                area,
                canvas: Canvas::new(env.gpu.clone(), Rc::new(picture)),
                window,
                surface: RefCell::new(surface),
            });
        }
        if shots.is_empty() {
            return Err(std::io::Error::other("no monitor could be captured"));
        }
        let screens = shots
            .iter()
            .map(|s| Screen {
                area: s.area,
                scale: s.monitor.dpi as f32 / Scale::BASE_DPI,
            })
            .collect();
        let model = Overlay::new(what, shape, screens, windows, at);
        let mut frozen = Frozen {
            home: model.screen_at(at),
            model,
            shots,
            bar: None,
            second: None,
            hover: None,
            pressed: None,
            more: false,
            delays: false,
            scroll: false,
            sounds: Sounds {
                microphone: c.microphone,
                system: c.system_sound,
                pointer: c.pointer,
            },
            microphones: Vec::new(),
            microphone: None,
            lists: false,
            format: Format::Hex,
            markup: None,
            swatches: Swatches::new(env),
            found: None,
            join: c.join_lines,
            tight: false,
        };
        frozen.draw(env);
        for s in &frozen.shots {
            s.window.show();
        }
        // Windows may keep the keyboard with the window in front (found with a Windows
        // Security question open: Esc did not reach the capture).
        let home = &frozen.shots[frozen.home].window;
        if !home.activate() && !home.hwnd().focus() {
            tracing::warn!("the capture did not get the keyboard");
        }
        Ok(frozen)
    }

    /// The area a recording used last, chosen again as it was.
    pub fn offer(&mut self, env: &Env, area: Area) {
        let i = self.model.screen_at((area.x + area.w / 2, area.y + area.h / 2));
        if self.model.what() == What::Video && self.model.shape() == Shape::Rectangle {
            self.model.settle(i, area);
            self.microphones = microphones();
            self.draw(env);
        }
    }

    /// Whether what is taken keeps itself out of captures: it would come out black.
    pub fn is_protected(&self, area: Area) -> bool {
        // Front first: the first window that covers the middle is the one seen there.
        let middle = (area.x + area.w / 2, area.y + area.h / 2);
        self.model
            .windows
            .iter()
            .find(|w| w.area.holds(middle))
            .is_some_and(|w| kabuk_win::capture::is_protected(Hwnd(w.id)))
    }

    pub fn hide(&self) {
        self.shots.iter().for_each(|s| s.window.hide());
    }

    pub fn hwnds(&self) -> impl Iterator<Item = Hwnd> + '_ {
        self.shots.iter().map(|s| s.window.hwnd())
    }

    fn scale(&self, i: usize) -> Scale {
        Scale::from_dpi(self.shots[i].monitor.dpi)
    }

    /// The capture bar.
    fn bar(&self, env: &Env) -> Placed<Do> {
        let hover = self.hover.filter(|h| h.0 == 0).map(|h| h.1);
        let mut c = Controls::new(hover, env.style);
        let what = self.model.what();
        let button = |c: &mut Controls<Do>, a: Do, icon, tip: &str, on| {
            let look = Look {
                icon: Some(icon),
                tip: env.tr(tip),
                on,
                ..Look::default()
            };
            c.button(a, look)
        };
        let mut row = vec![
            button(
                &mut c,
                Do::What(What::Picture),
                "image",
                "cap-picture",
                what == What::Picture,
            ),
            button(&mut c, Do::What(What::Video), "cam", "cap-video", what == What::Video),
        ];
        let shapes = self.model.shapes();
        if !shapes.is_empty() {
            row.push(divider());
        }
        for s in shapes {
            let (icon, tip) = match s {
                Shape::Rectangle => ("shot-area", "cap-rectangle"),
                Shape::Window => ("shot-window", "cap-window"),
                Shape::Screen => ("shot-screen", "cap-screen"),
                Shape::All => ("fit", "cap-all"),
                Shape::Free => ("shot-free", "cap-free"),
            };
            row.push(button(&mut c, Do::Shape(s), icon, tip, s == self.model.shape()));
        }
        row.push(divider());
        if what == What::Picture {
            row.push(button(
                &mut c,
                Do::Marking,
                "pen",
                "cap-marking",
                self.model.is_marking(),
            ));
        }
        row.push(button(&mut c, Do::Delay, "clock", "cap-delay", self.delays));
        for s in kabuk_core::config::CAPTURE_DELAYS
            .into_iter()
            .filter(|s| self.delays && *s > 0)
        {
            let text = env.tr_args("cap-seconds", &[("n", s.into())]);
            let look = Look {
                text: Some(&text),
                ..Look::default()
            };
            row.push(c.button(Do::Wait(s), look));
        }
        let pinned = &env.config.capture.pinned;
        for (tool, a, icon, tip, on) in [
            (
                CaptureTool::ExtractText,
                Do::What(What::Text),
                "scan-text",
                "cap-text",
                what == What::Text,
            ),
            (
                CaptureTool::PickColor,
                Do::What(What::Color),
                "picker",
                "cap-color",
                what == What::Color,
            ),
            (
                CaptureTool::Scroll,
                Do::Scroll,
                "scroll-shot",
                "cap-scroll",
                self.scroll,
            ),
        ] {
            if self.more || on || pinned.contains(&tool) {
                row.push(button(&mut c, a, icon, tip, on));
            }
        }
        if pinned.len() < 3 {
            row.push(button(&mut c, Do::More, "more", "cap-more", self.more));
        }
        if what == What::Color {
            row.push(divider());
            for f in [Format::Hex, Format::Rgb, Format::Hsl] {
                let text = match f {
                    Format::Hex => "HEX",
                    Format::Rgb => "RGB",
                    Format::Hsl => "HSL",
                };
                let look = Look {
                    text: Some(text),
                    on: f == self.format,
                    ..Look::default()
                };
                row.push(c.button(Do::Format(f), look));
            }
        }
        row.push(divider());
        row.push(button(&mut c, Do::Close, "x", "cap-close", false));
        // What the button under the mouse does, or what to do now.
        let tip = hover.and_then(|h| c.tip(h)).map(str::to_string).unwrap_or_else(|| {
            env.tr(match (what, self.model.shape()) {
                (What::Color, _) => "cap-hint-color",
                (_, Shape::Rectangle) => "cap-hint-rectangle",
                (_, Shape::Window) => "cap-hint-window",
                (_, Shape::Screen | Shape::All) => "cap-hint-screen",
                (_, Shape::Free) => "cap-hint-free",
            })
        });
        let tip = words(&tip, Role::Dim, LABEL * env.text_scale, 500);
        let node = panel(&env.style, stacked(vec![group(row), tip]));
        let scale = self.scale(self.home);
        let shot = &self.shots[self.home];
        // Under a bar of Kabuk's at the top, not over it.
        let top = (shot.monitor.work_area.top - shot.monitor.rect.top) as f32;
        Placed::new(&env.gpu, c, &node, scale, |(w, _)| {
            ((shot.area.w as f32 - w) / 2.0, top + FROM_EDGE * scale.0)
        })
    }

    /// The plate at the settled area: what can be done with it, and below that what the
    /// tool in hand draws with or the microphones.
    fn second(&self, env: &Env) -> Option<Placed<Do>> {
        let (screen, area) = self.model.area().filter(|_| self.model.is_settled())?;
        let hover = self.hover.filter(|h| h.0 == 1).map(|h| h.1);
        let mut c = Controls::new(hover, env.style);
        let icon = |icon, tip: &str, on| Look {
            icon: Some(icon),
            tip: env.tr(tip),
            on,
            ..Look::default()
        };
        let mut row = Vec::new();
        let main = |key: &str, icon| (env.tr(key), icon);
        let (text, main_icon) = match self.model.what() {
            What::Video => main("cap-start", "rec"),
            What::Text => main("cap-copy-text", "copy"),
            _ => main("cap-take", "check"),
        };
        match self.model.what() {
            What::Video => {
                let s = self.sounds;
                let mic = if s.microphone { "mic" } else { "mic-off" };
                let sound = if s.system { "vol" } else { "vol-off" };
                row.push(c.button(Do::Microphone, icon(mic, "cap-microphone", s.microphone)));
                if self.microphones.len() > 1 {
                    row.push(c.button(Do::Microphones, icon("down", "cap-microphones", self.lists)));
                }
                row.push(c.button(Do::Sound, icon(sound, "cap-sound", s.system)));
                row.push(c.button(Do::PointerIn, icon("pointer", "cap-pointer", s.pointer)));
            }
            What::Text => {
                row.push(c.button(Do::JoinLines, icon("letters", "cap-join-lines", self.join)));
                row.push(c.button(Do::CopyTable, icon("table", "cap-copy-table", false)));
            }
            _ => {
                if let Some(m) = &self.markup {
                    row.push(toolbar::tools(&mut c, env, Do::Draw, (&m.hand, &m.drawing), true));
                    row.push(divider());
                }
                row.push(c.button(Do::Tighten, icon("tighten", "cap-tighten", false)));
                row.push(c.button(Do::Copy, icon("copy", "cap-copy", false)));
                row.push(c.button(Do::Save, icon("save", "cap-save-as", false)));
                row.push(c.button(Do::Share, icon("share", "cap-share", false)));
                row.push(c.button(Do::Edit, icon("open", "cap-edit", false)));
            }
        }
        row.push(divider());
        row.push(c.button(
            Do::Use,
            Look {
                icon: Some(main_icon),
                text: Some(&text),
                main: true,
                ..Look::default()
            },
        ));
        let scale = self.scale(screen);
        let shot = self.shots[screen].area;
        let local = Rect::new(
            (area.x - shot.x) as f32,
            (area.y - shot.y) as f32,
            area.w as f32,
            area.h as f32,
        );
        let gap = FROM_AREA * scale.0;
        let row = group(row);
        let more = if self.lists && self.model.what() == What::Video {
            let used = |m: &Microphone| match &self.microphone {
                Some(id) => *id == m.id,
                None => m.is_default,
            };
            let rows = self.microphones.iter().enumerate().map(|(n, m)| {
                let look = Look {
                    icon: used(m).then_some("check"),
                    text: Some(&m.name),
                    on: used(m),
                    ..Look::default()
                };
                c.button(Do::Hear(n), look)
            });
            Some(Node::column(rows.collect()))
        } else {
            // No wider than the row above, so the buttons stay where they are from tool to tool.
            let width = crate::ui::width(&env.gpu, &row);
            self.markup.as_ref().and_then(|m| {
                let shown = (&m.hand, &m.drawing, m.bar, &self.swatches);
                toolbar::options(&mut c, env, Do::Draw, shown, width)
            })
        };
        let work = self.shots[screen].monitor.work_area;
        let whole = self.shots[screen].monitor.rect;
        let lowest = (work.bottom - whole.top) as f32 - gap;
        let below = local.bottom() + gap;
        let mut rows: Vec<Node> = std::iter::once(row).chain(more).collect();
        let tall = kabuk_ui::node::layout(
            &panel(&env.style, stacked(rows.clone())),
            Point::default(),
            &env.gpu.text,
        )
        .size
        .h;
        // No room below the area: the plate stands at the screen's bottom, its first row
        // lowest, so that row stays put when the other grows.
        let y = below.min(lowest - tall * scale.0);
        if y < below {
            rows.reverse();
        }
        let node = panel(&env.style, stacked(rows));
        Some(Placed::new(&env.gpu, c, &node, scale, |(w, _)| {
            let x = (local.x + (local.w - w) / 2.0).clamp(gap, (shot.w as f32 - w - gap).max(gap));
            (x, y)
        }))
    }

    /// Draws every monitor.
    pub fn draw(&mut self, env: &Env) {
        self.bar = (!self.model.is_held() && !(self.model.is_settled() && self.model.what() != What::Text))
            .then(|| self.bar(env));
        self.second = self.second(env);
        for i in 0..self.shots.len() {
            let items = self.items(env, i);
            let drawn = self.shots[i].surface.borrow_mut().draw_board(&env.gpu, &items);
            if let Err(e) = drawn {
                tracing::warn!(error = %e, "capture overlay not drawn");
            }
            let mut parts = Vec::new();
            if i == self.home {
                parts.extend(self.bar.iter().flat_map(Placed::parts));
            }
            if self.model.area().is_some_and(|a| a.0 == i) {
                parts.extend(self.second.iter().flat_map(Placed::parts));
            }
            self.shots[i]
                .window
                .set_accessible(Container::Panel, &env.tr("cap-title"), parts);
        }
        let _ = env.gpu.commit();
    }

    /// What monitor `i` shows, in its own pixels.
    fn items<'a>(&'a self, env: &'a Env, i: usize) -> Vec<Item<'a>> {
        let shot = &self.shots[i];
        let (w, h) = (shot.area.w as f32, shot.area.h as f32);
        let k = self.scale(i).0;
        let here = |a: Area| {
            a.within(shot.area).map(|a| Area {
                x: a.x - shot.area.x,
                y: a.y - shot.area.y,
                ..a
            })
        };
        let whole = Drawing::on(shot.area.w as u32, shot.area.h as u32);
        let markup = self
            .markup
            .as_ref()
            .filter(|_| self.model.area().is_some_and(|a| a.0 == i));
        let mut items = match markup {
            Some(m) => {
                let typing = m.typing.as_ref().map(|t| t.id);
                shot.canvas
                    .items(m.drawing.sheet(), &m.hand.shown(&m.drawing), false, typing)
            }
            None => shot.canvas.items(whole.sheet(), &[], false, None),
        };
        if let Some(m) = markup {
            if let Some(t) = &m.typing {
                items.extend(t.items(&env.gpu, &m.drawing, env.palette.get(Role::Accent), k));
            }
            items.extend(handles(&m.hand, &m.drawing, 1.0, k, env.palette.get(Role::Accent)));
        }
        let shade = |r: Rect| Item::Fill {
            rect: r,
            color: SHADE,
            radius: 0.0,
        };
        let accent = env.palette.get(Role::Accent);
        let lit: Vec<Area> = self.model.lit().into_iter().filter_map(here).collect();
        if self.model.what() != What::Color {
            match lit.first() {
                Some(a) => items.extend(around(Rect::new(0.0, 0.0, w, h), rect(*a), SHADE)),
                None => items.push(shade(Rect::new(0.0, 0.0, w, h))),
            }
        }
        if let (Some(f), Some((_, a))) = (&self.found, self.model.area().filter(|a| a.0 == i)) {
            items.push(Item::Moved {
                to: ((a.x - shot.area.x) as f32, (a.y - shot.area.y) as f32),
                by: 1.0,
                items: f.items(accent),
            });
        }
        for a in &lit {
            let line = (OUTLINE * k).round().max(1.0);
            let r = rect(*a);
            items.push(Item::Outline {
                rect: Rect::new(r.x - line, r.y - line, r.w + 2.0 * line, r.h + 2.0 * line),
                color: accent,
                width: line,
                radius: 0.0,
                dashed: false,
            });
        }
        if let Some((_, a)) = self.model.area().filter(|a| a.0 == i) {
            let local = rect(here(a).unwrap_or_default());
            if self.model.is_settled() {
                items.extend(grips(
                    rect(Area {
                        x: a.x - shot.area.x,
                        y: a.y - shot.area.y,
                        ..a
                    }),
                    k,
                    accent,
                ));
            }
            items.extend(label(
                env,
                &format!("{} × {}", a.w, a.h),
                |(tw, th)| {
                    let gap = 6.0 * k;
                    let y = local.y - th - gap;
                    (
                        local.x.min(w - tw - gap).max(gap),
                        if y < gap { local.y + gap } else { y },
                    )
                },
                k,
            ));
        }
        if let Some(points) = self.model.free_line() {
            let line: Vec<(f32, f32)> = points
                .iter()
                .map(|p| ((p.0 - shot.area.x) as f32, (p.1 - shot.area.y) as f32))
                .collect();
            items.push(Item::Path {
                points: line.into(),
                color: accent,
                width: (2.0 * k).round(),
            });
        }
        if self.model.what() == What::Color && self.model.screen_at(self.model.at) == i {
            items.extend(self.lens(env, i));
        }
        if i == self.home {
            items.extend(self.bar.iter().map(|b| b.item(&env.palette)));
        }
        if self.model.area().is_some_and(|a| a.0 == i) {
            items.extend(self.second.iter().map(|b| b.item(&env.palette)));
            if let (Some(b), Some((1, n))) = (&self.second, self.hover) {
                items.extend(tip(env, b, n, (w, h)));
            }
        }
        items
    }

    fn color_at(&self, p: (i32, i32)) -> (u8, u8, u8) {
        let s = &self.shots[self.model.screen_at(p)];
        let pic = s.canvas.picture();
        let x = (p.0 - s.area.x).clamp(0, pic.w as i32 - 1) as u32;
        let y = (p.1 - s.area.y).clamp(0, pic.h as i32 - 1) as u32;
        let [b, g, r, _] = pic.at(x, y);
        (r, g, b)
    }

    /// The magnifier beside the mouse, the colour in its middle written below.
    fn lens<'a>(&'a self, env: &'a Env, i: usize) -> Vec<Item<'a>> {
        let shot = &self.shots[i];
        let k = self.scale(i).0;
        let at = (self.model.at.0 - shot.area.x, self.model.at.1 - shot.area.y);
        let cell = (LENS * k / LENS_PIXELS as f32).round();
        let side = cell * LENS_PIXELS as f32;
        let away = LENS_AWAY * k;
        let fit = |v: f32, max: f32| {
            if v + away + side * 1.4 > max {
                v - away - side
            } else {
                v + away
            }
        };
        let to = Rect::new(
            fit(at.0 as f32, shot.area.w as f32),
            fit(at.1 as f32, shot.area.h as f32),
            side,
            side,
        );
        let half = LENS_PIXELS / 2;
        let whole = Drawing::on(shot.area.w as u32, shot.area.h as u32);
        let seen = Item::Moved {
            to: (to.x - (at.0 - half) as f32 * cell, to.y - (at.1 - half) as f32 * cell),
            by: cell,
            items: shot.canvas.items(whole.sheet(), &[], false, None),
        };
        let line = k.round().max(1.0);
        let mid = Rect::new(to.x + half as f32 * cell, to.y + half as f32 * cell, cell, cell);
        let color = self.color_at(self.model.at);
        let mut items = vec![
            Item::Fill {
                rect: to,
                color: Color::BLACK,
                radius: 0.0,
            },
            Item::Clip {
                rect: to,
                items: vec![seen],
            },
            Item::Outline {
                rect: mid,
                color: Color::BLACK,
                width: line,
                radius: 0.0,
                dashed: false,
            },
            Item::Outline {
                rect: Rect::new(mid.x - line, mid.y - line, mid.w + 2.0 * line, mid.h + 2.0 * line),
                color: Color::WHITE,
                width: line,
                radius: 0.0,
                dashed: false,
            },
            Item::Outline {
                rect: to,
                color: env.palette.get(Role::Accent),
                width: 2.0 * line,
                radius: 0.0,
                dashed: false,
            },
        ];
        items.extend(label(
            env,
            &kabuk_snip::color::text(color, self.format),
            |_| (to.x, to.bottom() + 6.0 * k),
            k,
        ));
        items
    }

    /// The bar and the control at `p` of monitor `i`.
    fn control(&self, i: usize, p: (i32, i32)) -> Option<(usize, Option<u32>)> {
        let second = self.second.iter().map(|b| (1, b));
        let on = self.model.area().is_some_and(|a| a.0 == i);
        second
            .filter(|_| on)
            .chain(self.bar.iter().map(|b| (0, b)).filter(|_| i == self.home))
            .find(|(_, b)| b.holds(p))
            .map(|(n, b)| (n, b.hit(p)))
    }

    fn action(&self, (bar, n): (usize, u32)) -> Option<Do> {
        let placed = match bar {
            0 => self.bar.as_ref(),
            _ => self.second.as_ref(),
        };
        placed?.controls.action(n).copied()
    }

    fn touch(&self, i: usize) -> Touch {
        let k = self.scale(i).0;
        Touch {
            reach: MARK_REACH * k,
            above: MARK_ABOVE * k,
            even: msgloop::shift_held(),
        }
    }

    /// Whether the mouse at `p` (desktop) draws instead of changing the area.
    fn draws_at(&self, p: (i32, i32)) -> bool {
        let Some(m) = &self.markup else { return false };
        let Some((screen, area)) = self.model.area() else {
            return false;
        };
        if m.hand.is_busy() {
            return true;
        }
        let s = self.shots[screen].area;
        let local = ((p.0 - s.x) as f32, (p.1 - s.y) as f32);
        let on_edge = self.model.grip(p).is_some_and(|g| g != Grip::WHOLE);
        if m.hand.tool() == Tool::Pick {
            return m.hand.under(&m.drawing, local, self.touch(screen)).is_some();
        }
        area.holds(p) && !on_edge
    }

    pub fn on(&mut self, env: &Env, i: usize, m: Msg) -> (Option<isize>, Option<Ask>) {
        let Some(shot) = self.shots.get(i) else {
            return (None, None);
        };
        let origin = shot.area;
        let p = msg::point(m.lparam);
        let desk = (p.0 + origin.x, p.1 + origin.y);
        let mut ask = None;
        match m.id {
            msg::SETCURSOR => {
                let p = msgloop::mouse_at();
                msgloop::show_pointer(self.pointer(i, p));
                return (Some(1), None);
            }
            msg::MOUSEMOVE => {
                if let Some(markup) = self.markup.as_mut().filter(|m| m.hand.is_busy()) {
                    let t = Touch {
                        reach: MARK_REACH * Scale::from_dpi(shot.monitor.dpi).0,
                        above: MARK_ABOVE * Scale::from_dpi(shot.monitor.dpi).0,
                        even: msgloop::shift_held(),
                    };
                    markup.hand.drag(&mut markup.drawing, (p.0 as f32, p.1 as f32), t);
                    if markup.hand.is_drawing() {
                        shot.window.set_timer(TIMER_STILL, STILL);
                    }
                    self.draw(env);
                    return (Some(0), None);
                }
                if self.drag_words(desk) {
                    self.draw(env);
                    return (Some(0), None);
                }
                let control = if self.model.is_held() { None } else { self.control(i, p) };
                let hover = control.and_then(|(bar, n)| Some((bar, n?)));
                let step = if control.is_some() {
                    Step::Nothing
                } else {
                    self.model.moved(desk)
                };
                if hover != self.hover || step == Step::Redraw {
                    self.hover = hover;
                    self.draw(env);
                }
            }
            msg::LBUTTONDOWN | msg::LBUTTONDBLCLK => {
                shot.window.capture_mouse(true);
                if let Some((bar, n)) = self.control(i, p) {
                    self.pressed = n.map(|n| (bar, n));
                } else if self.press_word(desk) {
                    self.draw(env);
                } else if self.draws_at(desk) {
                    self.finish_typing(&env.gpu);
                    let t = self.touch(i);
                    if let Some(m) = &mut self.markup {
                        m.hand.press(&mut m.drawing, (p.0 as f32, p.1 as f32), t);
                    }
                    self.draw(env);
                } else {
                    self.finish_typing(&env.gpu);
                    let step = self.model.press(desk);
                    ask = self.step(env, step);
                }
            }
            msg::LBUTTONUP => {
                shot.window.capture_mouse(false);
                shot.window.kill_timer(TIMER_STILL);
                if let Some(pressed) = self.pressed.take() {
                    let same = self
                        .control(i, p)
                        .is_some_and(|(b, n)| Some((b, n)) == Some((pressed.0, Some(pressed.1))));
                    if let Some(a) = self.action(pressed).filter(|_| same) {
                        ask = self.act(env, a);
                    }
                } else if let Some(f) = self.found.as_mut().filter(|f| f.is_held()) {
                    f.release();
                    self.draw(env);
                } else if self.markup.as_ref().is_some_and(|m| m.hand.is_busy()) {
                    self.let_go(env, i);
                } else if self.control(i, p).is_none() {
                    let step = self.model.release(desk, msgloop::ctrl_held());
                    ask = self.step(env, step);
                }
            }
            msg::RBUTTONUP => {
                let step = self.model.key(Key::Escape, false, false);
                ask = self.step(env, step);
            }
            msg::MOUSEWHEEL => {
                if let Some(r) = self.markup.as_mut().and_then(|m| m.hand.ruler.as_mut()) {
                    r.turn += (msg::wheel(m.wparam) / msg::WHEEL_DELTA) as f32;
                    self.draw(env);
                }
            }
            msg::TIMER => match m.wparam {
                TIMER_STILL => {
                    shot.window.kill_timer(TIMER_STILL);
                    if self.markup.as_mut().is_some_and(|m| m.hand.hold_still()) {
                        self.draw(env);
                    }
                }
                TIMER_BLINK => {
                    if let Some(t) = self.markup.as_mut().and_then(|m| m.typing.as_mut()) {
                        t.blink();
                        self.draw(env);
                    } else {
                        shot.window.kill_timer(TIMER_BLINK);
                    }
                }
                _ => return (None, None),
            },
            msg::CHAR => {
                if let Some(t) = self.markup.as_mut().and_then(|m| m.typing.as_mut()) {
                    t.char(m.wparam as u32);
                    self.draw(env);
                }
            }
            msg::KEYDOWN | msg::SYSKEYDOWN => {
                let (taken, asked) = self.key(env, m.wparam);
                if !taken {
                    return (None, None);
                }
                ask = asked;
            }
            // Another window took the keyboard (Alt+Tab, a full-screen program).
            msg::ACTIVATE if m.wparam & 0xFFFF == msg::WA_INACTIVE => {
                let to = Hwnd(m.lparam as u64);
                if !self.hwnds().any(|h| h == to) {
                    ask = Some(Ask::Close);
                }
            }
            msg::DISPLAYCHANGE | msg::CLOSE => ask = Some(Ask::Close),
            _ => return (None, None),
        }
        (Some(0), ask)
    }

    fn pointer(&self, i: usize, p: (i32, i32)) -> Pointer {
        let s = self.shots[i].area;
        if self.control(i, (p.0 - s.x, p.1 - s.y)).is_some() {
            return Pointer::Arrow;
        }
        if self.draws_at(p) {
            let m = self.markup.as_ref();
            let local = ((p.0 - s.x) as f32, (p.1 - s.y) as f32);
            return match m.and_then(|m| m.hand.under(&m.drawing, local, self.touch(i))) {
                Some(_) => Pointer::Move,
                None if m.is_some_and(|m| m.hand.tool() == Tool::Text) => Pointer::Text,
                None => Pointer::Cross,
            };
        }
        if self.found.is_some() && self.on_word(p) {
            return Pointer::Text;
        }
        match self.model.grip(p) {
            Some(g) => grip_pointer(g),
            None if matches!(self.model.shape(), Shape::Window | Shape::Screen | Shape::All)
                && self.model.what() != What::Color =>
            {
                Pointer::Arrow
            }
            None => Pointer::Cross,
        }
    }

    /// The mouse let go of a mark.
    fn let_go(&mut self, env: &Env, i: usize) {
        let Some(m) = &mut self.markup else { return };
        let done = m.hand.release(&mut m.drawing);
        if let Some(mark) = m.hand.picked().and_then(|id| m.drawing.mark(id)).cloned() {
            toolbar::match_pens(&mut m.hand.pens, &mark);
        }
        if let Done::Type(id) = done {
            self.type_into(i, id);
        }
        self.draw(env);
    }

    fn type_into(&mut self, i: usize, id: MarkId) {
        if let Some(m) = &mut self.markup {
            m.typing = Typing::of(&m.drawing, id);
            self.shots[i].window.set_timer(TIMER_BLINK, BLINK);
        }
    }

    fn finish_typing(&mut self, gpu: &kabuk_ui::render::Gpu) {
        if let Some(m) = &mut self.markup {
            if let Some(t) = m.typing.take() {
                t.finish(gpu, &mut m.drawing, &mut m.hand);
            }
        }
    }

    fn step(&mut self, env: &Env, step: Step) -> Option<Ask> {
        match step {
            Step::Nothing => None,
            Step::Redraw => {
                if !self.model.is_settled() {
                    self.found = None;
                    if !self.model.is_held() {
                        self.markup = None;
                    }
                }
                self.draw(env);
                None
            }
            Step::Cancel => Some(Ask::Close),
            Step::Settled => {
                if self.model.what() == What::Video && self.microphones.is_empty() {
                    self.microphones = microphones();
                }
                self.settled(env)
            }
            Step::Take(t) => self.take(env, t, Then::Notice),
        }
    }

    fn settled(&mut self, env: &Env) -> Option<Ask> {
        let (screen, area) = self.model.area()?;
        let shot = &self.shots[screen];
        let mut ask = None;
        if self.model.is_marking() && self.markup.is_none() {
            let mut pens = Pens::default();
            pens.lettering.size *= self.scale(screen).0;
            self.markup = Some(Markup {
                hand: Hand::new(Tool::Pen, pens),
                drawing: Drawing::on(shot.area.w as u32, shot.area.h as u32),
                bar: Bar::default(),
                typing: None,
            });
        }
        if self.model.what() == What::Text {
            self.found = None;
            let local = Area {
                x: area.x - shot.area.x,
                y: area.y - shot.area.y,
                ..area
            };
            ask = shot.canvas.picture().cut(local).map(Ask::Read);
        }
        if msgloop::ctrl_held() && self.model.what() == What::Picture {
            self.tighten();
        }
        self.draw(env);
        ask
    }

    /// The words of the settled area were read. With "copy by itself" they are copied.
    pub fn read(&mut self, env: &Env, words: Vec<Word>) -> Option<Ask> {
        if self.model.what() != What::Text || !self.model.is_settled() {
            return None;
        }
        let some = !words.is_empty();
        self.found = Some(Found::new(words));
        if some && env.config.capture.copy_text {
            return self.act(env, Do::Use);
        }
        self.draw(env);
        None
    }

    /// `p` of the desktop in the settled area's pixels.
    fn in_area(&self, p: (i32, i32)) -> Option<(i32, i32)> {
        let (_, a) = self.model.area()?;
        Some((p.0 - a.x, p.1 - a.y))
    }

    fn on_word(&self, p: (i32, i32)) -> bool {
        let at = self.in_area(p);
        self.found.as_ref().zip(at).is_some_and(|(f, at)| f.holds(at))
    }

    fn press_word(&mut self, p: (i32, i32)) -> bool {
        let at = self.in_area(p);
        self.found.as_mut().zip(at).is_some_and(|(f, at)| f.press(at))
    }

    fn drag_words(&mut self, p: (i32, i32)) -> bool {
        let at = self.in_area(p);
        self.found.as_mut().zip(at).is_some_and(|(f, at)| f.drag(at))
    }

    /// Tightens the settled area to what is in it.
    fn tighten(&mut self) {
        let Some((screen, area)) = self.model.area() else {
            return;
        };
        let shot = &self.shots[screen];
        let local = Area {
            x: area.x - shot.area.x,
            y: area.y - shot.area.y,
            ..area
        };
        let t = tight(shot.canvas.picture(), local);
        self.model.settle(
            screen,
            Area {
                x: t.x + shot.area.x,
                y: t.y + shot.area.y,
                ..t
            },
        );
    }

    fn act(&mut self, env: &Env, a: Do) -> Option<Ask> {
        match a {
            Do::What(w) => {
                self.scroll = false;
                self.model.set_what(w);
                (self.markup, self.found) = (None, None);
            }
            Do::Shape(s) => {
                self.model.set_shape(s);
                (self.markup, self.found) = (None, None);
                if s == Shape::All {
                    return self.take(env, Taken::All, Then::Notice);
                }
            }
            Do::Marking => {
                self.model.set_marking(!self.model.is_marking());
                self.markup = None;
            }
            Do::Delay => self.delays ^= true,
            Do::Microphones => self.lists ^= true,
            Do::Hear(n) => {
                self.microphone = self.microphones.get(n).map(|m| m.id.clone());
                (self.sounds.microphone, self.lists) = (true, false);
            }
            Do::Wait(seconds) => return Some(Ask::Later(seconds)),
            Do::More => self.more ^= true,
            Do::Close => return Some(Ask::Close),
            Do::Format(f) => self.format = f,
            Do::Draw(act) => self.draw_act(env, act),
            Do::Tighten => self.tighten(),
            Do::Microphone => self.sounds.microphone ^= true,
            Do::Sound => self.sounds.system ^= true,
            Do::PointerIn => self.sounds.pointer ^= true,
            Do::JoinLines => self.join ^= true,
            Do::Scroll => {
                self.scroll ^= true;
                self.model.set_what(What::Picture);
                (self.markup, self.found) = (None, None);
            }
            Do::CopyText | Do::CopyTable => {
                return self
                    .found
                    .as_ref()?
                    .text(a == Do::CopyTable, self.join)
                    .map(|t| Ask::Copied(t, Copied::Text));
            }
            Do::Use => {
                self.finish_typing(&env.gpu);
                if self.model.what() == What::Text {
                    return self
                        .found
                        .as_ref()?
                        .text(false, self.join)
                        .map(|t| Ask::Copied(t, Copied::Text));
                }
                let t = self.model.taken()?;
                return self.take(env, t, Then::Notice);
            }
            Do::Copy | Do::Save | Do::Share | Do::Edit => {
                self.finish_typing(&env.gpu);
                let then = match a {
                    Do::Copy => Then::Copy,
                    Do::Save => Then::Save,
                    Do::Share => Then::Share,
                    _ => Then::Edit,
                };
                let t = self.model.taken()?;
                return self.take(env, t, then);
            }
        }
        self.hover = None;
        self.draw(env);
        None
    }

    fn draw_act(&mut self, env: &Env, act: Act) {
        // Letters are restyled while they are typed; anything else ends the typing.
        let ends = matches!(act, Act::Tool(_) | Act::Undo | Act::Redo | Act::Delete | Act::EraseAll);
        if ends {
            self.finish_typing(&env.gpu);
        }
        let Some((screen, area)) = self.model.area() else {
            return;
        };
        let (shot, k) = (self.shots[screen].area, self.scale(screen).0);
        let Some(m) = &mut self.markup else { return };
        match act {
            Act::Ruler => {
                let mid = (
                    (area.x - shot.x + area.w / 2) as f32,
                    (area.y - shot.y + area.h / 2) as f32,
                );
                m.hand.ruler = match m.hand.ruler {
                    Some(_) => None,
                    None => Some(crate::rule::new(mid, k)),
                };
            }
            // The list of fonts needs a window of its own: here, the next of a few.
            Act::Fonts => {
                let now = FONTS.iter().position(|f| *f == m.hand.pens.lettering.font);
                let next = FONTS[now.map_or(0, |i| (i + 1) % FONTS.len())];
                toolbar::set_font(next, &mut m.hand, &mut m.drawing);
            }
            act => toolbar::apply(act, &mut m.hand, &mut m.drawing, &mut m.bar),
        }
    }

    /// Where `t` is on the desktop.
    fn desk_area(&self, t: &Taken) -> Area {
        match t {
            Taken::Area { area, .. } => *area,
            Taken::Window(w) => w.area,
            Taken::Screen(i) => self.shots[*i].area,
            Taken::All => {
                let corners: Vec<(i32, i32)> = self
                    .shots
                    .iter()
                    .flat_map(|s| [(s.area.x, s.area.y), (s.area.right(), s.area.bottom())])
                    .collect();
                Area::around(&corners).unwrap_or_default()
            }
            Taken::Free { points, .. } => Area::around(points).unwrap_or_default(),
            Taken::Color(p) => Area::new(p.0, p.1, 1, 1),
        }
    }

    /// Something was chosen: its picture is made from the frozen screen.
    fn take(&mut self, env: &Env, t: Taken, then: Then) -> Option<Ask> {
        self.tight = matches!(t, Taken::Area { tight: true, .. });
        if let Taken::Color(p) = t {
            let text = kabuk_snip::color::text(self.color_at(p), self.format);
            let (r, g, b) = self.color_at(p);
            let seen = kabuk_snip::marks::Color { r, g, b, a: u8::MAX };
            return Some(Ask::Copied(text, Copied::Color(seen)));
        }
        if self.scroll {
            return Some(Ask::Scroll(self.desk_area(&t)));
        }
        if self.model.what() == What::Video {
            let area = self.desk_area(&t);
            return Some(Ask::Record(t, area));
        }
        let picture = self.picture(&t)?;
        let area = self.desk_area(&t);
        Some(Ask::Picture(
            Rc::new(crate::keep::with_border(&env.config.capture, picture)),
            then,
            area,
        ))
    }

    fn picture(&self, t: &Taken) -> Option<Picture> {
        let cut = |i: usize, area: Area| {
            let s = &self.shots[i];
            let local = Area {
                x: area.x - s.area.x,
                y: area.y - s.area.y,
                ..area
            };
            match &self.markup {
                Some(m) => {
                    let mut sheet = m.drawing.sheet().clone();
                    sheet.crop = local.within(sheet.crop)?;
                    s.canvas.finished(&sheet)
                }
                None => s.canvas.picture().cut(local.within(s.canvas.picture().area())?),
            }
        };
        match t {
            Taken::Area {
                screen,
                area,
                tight: fit,
            } => {
                let s = self.shots[*screen].area;
                let local = Area {
                    x: area.x - s.x,
                    y: area.y - s.y,
                    ..*area
                };
                let local = if *fit && self.markup.is_none() {
                    tight(self.shots[*screen].canvas.picture(), local)
                } else {
                    local
                };
                cut(
                    *screen,
                    Area {
                        x: local.x + s.x,
                        y: local.y + s.y,
                        ..local
                    },
                )
            }
            Taken::Window(w) => {
                let i = self.model.screen_at((w.area.x + w.area.w / 2, w.area.y + w.area.h / 2));
                // Whole and in front, it is what the frozen screen shows; else it is
                // captured by itself.
                let whole = w.area.within(self.shots[i].area) == Some(w.area);
                let front = self
                    .model
                    .windows
                    .iter()
                    .take_while(|o| o.id != w.id)
                    .all(|o| o.area.within(w.area).is_none());
                if self.markup.is_some() || (whole && front) {
                    return cut(i, w.area);
                }
                Device::new()
                    .and_then(|d| d.still(Source::Window(Hwnd(w.id)), false, false))
                    .map_err(|e| tracing::warn!(error = %e, "window not captured by itself"))
                    .ok()
                    .or_else(|| cut(i, w.area))
            }
            Taken::Screen(i) => cut(*i, self.shots[*i].area),
            Taken::All => {
                let whole = self.desk_area(t);
                let mut px = vec![0u8; (whole.w * whole.h) as usize * 4];
                for s in &self.shots {
                    let p = s.canvas.picture();
                    for y in 0..p.h {
                        let at = (((s.area.y - whole.y) + y as i32) * whole.w + s.area.x - whole.x) as usize * 4;
                        px[at..at + p.w as usize * 4].copy_from_slice(p.row(y));
                    }
                }
                Picture::new(whole.w as u32, whole.h as u32, px)
            }
            Taken::Free { screen, points } => {
                let area = Area::around(points)?.within(self.shots[*screen].area)?;
                let outline: Vec<(i32, i32)> = points.iter().map(|p| (p.0 - area.x, p.1 - area.y)).collect();
                Some(cut(*screen, area)?.masked(&outline))
            }
            Taken::Color(_) => None,
        }
    }

    /// A key; whether it was one of the overlay's, and what it asks for.
    fn key(&mut self, env: &Env, key: usize) -> (bool, Option<Ask>) {
        let (shift, ctrl, alt) = (msgloop::shift_held(), msgloop::ctrl_held(), msgloop::alt_held());
        if let Some(t) = self.markup.as_mut().and_then(|m| m.typing.as_mut()) {
            if key == vk::ESCAPE {
                self.finish_typing(&env.gpu);
                self.draw(env);
                return (true, None);
            }
            let taken = t.key(key, shift, ctrl);
            if taken {
                self.draw(env);
            }
            return (taken, None);
        }
        let letter = |c| key == vk::letter(c);
        let act = match () {
            () if alt && letter('m') => {
                let step = self.model.key(Key::NextShape, false, false);
                return (true, self.step(env, step));
            }
            () if alt && letter('d') => Some(Do::Delay),
            () if ctrl && letter('e') => Some(Do::Marking),
            () if ctrl && letter('c') && self.model.is_settled() => match self.model.what() {
                What::Text => Some(Do::CopyText),
                _ => Some(Do::Copy),
            },
            () if ctrl && letter('s') && self.model.is_settled() => Some(Do::Save),
            () if ctrl && letter('z') && self.markup.is_some() => Some(Do::Draw(Act::Undo)),
            () if ctrl && letter('y') && self.markup.is_some() => Some(Do::Draw(Act::Redo)),
            () if key == vk::DELETE && self.markup.is_some() => Some(Do::Draw(Act::Delete)),
            () if ctrl && letter('a') && self.found.is_some() => {
                self.found.iter_mut().for_each(Found::select_all);
                self.draw(env);
                return (true, None);
            }
            () => None,
        };
        if let Some(a) = act {
            return (true, self.act(env, a));
        }
        let k = match key {
            vk::ESCAPE => Key::Escape,
            vk::RETURN | vk::SPACE if self.model.is_settled() => return (true, self.act(env, Do::Use)),
            vk::RETURN | vk::SPACE => Key::Enter,
            vk::LEFT => Key::Arrow(-1, 0),
            vk::RIGHT => Key::Arrow(1, 0),
            vk::UP => Key::Arrow(0, -1),
            vk::DOWN => Key::Arrow(0, 1),
            _ => return (false, None),
        };
        let step = self.model.key(k, shift, ctrl);
        if matches!(k, Key::Arrow(..)) && !self.model.is_settled() {
            msgloop::move_mouse(self.model.at);
        }
        (true, self.step(env, step))
    }
}

/// The fonts offered on the screen; the editor has them all.
const FONTS: [&str; 6] = ["Segoe UI", "Arial", "Calibri", "Consolas", "Georgia", "Comic Sans MS"];
/// How much of its surroundings a tightened area keeps, in pixels.
const TIGHT_MARGIN: i32 = 0;

fn tight(p: &Picture, local: Area) -> Area {
    kabuk_snip::tighten::tighten(p, local, TIGHT_MARGIN)
}

pub fn grip_pointer(g: Grip) -> Pointer {
    match (g.x, g.y) {
        (0, 0) => Pointer::Move,
        (0, _) => Pointer::UpDown,
        (_, 0) => Pointer::Sideways,
        (x, y) if x == y => Pointer::Falling,
        _ => Pointer::Rising,
    }
}

/// `whole` but for `hole`, in `color`.
pub fn around(whole: Rect, hole: Rect, color: Color) -> Vec<Item<'static>> {
    let right = (whole.right() - hole.right()).max(0.0);
    [
        Rect::new(whole.x, whole.y, whole.w, hole.y - whole.y),
        Rect::new(whole.x, hole.bottom(), whole.w, whole.bottom() - hole.bottom()),
        Rect::new(whole.x, hole.y, hole.x - whole.x, hole.h),
        Rect::new(hole.right(), hole.y, right, hole.h),
    ]
    .into_iter()
    .filter(|r| r.w > 0.0 && r.h > 0.0)
    .map(|rect| Item::Fill {
        rect,
        color,
        radius: 0.0,
    })
    .collect()
}

/// The eight handles of a chosen area.
pub fn grips(a: Rect, k: f32, accent: Color) -> Vec<Item<'static>> {
    let side = GRIP * k;
    let at = |v: f32, len: f32, g: i8| v + len / 2.0 * (1.0 + f32::from(g)) - side / 2.0;
    Grip::EDGES
        .map(|g| Item::Oval {
            rect: Rect::new(at(a.x, a.w, g.x), at(a.y, a.h, g.y), side, side),
            fill: Some(Color::WHITE),
            line: Some((accent, (OUTLINE * k).max(1.0))),
        })
        .into()
}

/// The picked mark's outline and handles, and the ruler. `zoom` is the picture's size on
/// the screen and `k` the monitor's scale; places are the picture's as shown.
pub fn handles(hand: &Hand, d: &Drawing, zoom: f32, k: f32, accent: Color) -> Vec<Item<'static>> {
    let mut items = Vec::new();
    let sheet = d.sheet();
    let shown = |p: (f32, f32)| {
        let p = sheet.to_shown(p);
        (p.0 * zoom, p.1 * zoom)
    };
    if let Some(r) = hand.ruler {
        items.extend(crate::rule::items(r, &shown));
    }
    let picked = hand.picked();
    let marks = hand.shown(d);
    let Some(m) = marks.iter().find(|m| Some(m.id) == picked) else {
        return items;
    };
    let line = (OUTLINE * k).max(1.0);
    if let Some(f) = m.frame() {
        let mut corners: Vec<(f32, f32)> = [(-1, -1), (1, -1), (1, 1), (-1, 1), (-1, -1)]
            .map(|(x, y)| shown(f.at(Grip { x, y })))
            .to_vec();
        let handles = m.handles(MARK_ABOVE * k / zoom);
        if handles.len() == 2 {
            corners.clear();
        }
        items.push(Item::Path {
            points: corners.into(),
            color: accent,
            width: line,
        });
        let side = GRIP * k;
        for (_, p) in handles {
            let (x, y) = shown(p);
            items.push(Item::Oval {
                rect: Rect::new(x - side / 2.0, y - side / 2.0, side, side),
                fill: Some(Color::WHITE),
                line: Some((accent, line)),
            });
        }
    }
    items
}

/// A few words on a small plate of the look's, as the bar's tooltips are; `place` puts its
/// size somewhere.
pub fn label<'a>(env: &'a Env, text: &str, place: impl FnOnce((f32, f32)) -> (f32, f32), k: f32) -> Vec<Item<'a>> {
    let node = words(text, Role::Fg, LABEL * env.text_scale, 500)
        .padding(Insets::symmetric(LABEL_PAD.0, LABEL_PAD.1))
        .paint(Paint {
            fill: env.style.plate.fill,
            border: Some((Role::SurfaceLine, 1.0)),
            radius: env.style.plate.radius.min(LABEL_RADIUS),
        });
    let layout = kabuk_ui::node::layout(&node, Point::default(), &env.gpu.text);
    let at = place((layout.size.w * k, layout.size.h * k));
    vec![Item::Nodes {
        layout: Cow::Owned(layout),
        palette: &env.palette,
        scale: Scale(k),
        at: (at.0.round(), at.1.round()),
    }]
}

/// What control `n` of `bar` does, when that is not written on it: beside the bar, level
/// with the control, below it when the window (`w` × `h` pixels) has room there.
pub fn tip<'a, A: Clone + PartialEq>(env: &'a Env, bar: &Placed<A>, n: u32, (w, h): (f32, f32)) -> Vec<Item<'a>> {
    let (Some(text), Some(on)) = (bar.controls.tip(n), bar.control_rect(n)) else {
        return Vec::new();
    };
    let (k, r) = (bar.scale.0, bar.rect());
    let gap = TIP_GAP * k;
    let place = |(tw, th): (f32, f32)| {
        let x = (on.x + (on.w - tw) / 2.0).clamp(gap, (w - tw - gap).max(gap));
        let below = r.bottom() + gap;
        let y = if below + th + gap > h { r.y - gap - th } else { below };
        (x, y)
    };
    label(env, text, place, k)
}
