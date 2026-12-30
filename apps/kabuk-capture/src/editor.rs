//! The screenshot's window: drawn on, cropped, turned, read, and given to others
//! (PLAN M24).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use kabuk_snip::code::{self, Code};
use kabuk_snip::hand::{Done, Hand, Pens, Tool, Touch};
use kabuk_snip::marks::{Drawing, Frame, Kind, Pt};
use kabuk_snip::picture::Picture;
use kabuk_snip::select::{Area, Grip, Selection};
use kabuk_snip::words::{private, Hide, Word};
use kabuk_theme::Color;
use kabuk_ui::geom::{Insets, Rect};
use kabuk_ui::node::{Node, Role};
use kabuk_ui::render::{system_fonts, Item};
use kabuk_win::handover;
use kabuk_win::msgloop::{self, msg, vk, Msg, Pointer};
use kabuk_win::shell::Monitor;

use crate::env::Env;
use crate::found::{rect, Found};
use crate::keep;
use crate::overlay::What;
use crate::paint::Canvas;
use crate::screen::{grip_pointer, handles};
use crate::stage::{Hit, Stage};
use crate::toolbar::{self, Act, Bar, Swatches};
use crate::typing::Typing;
use crate::ui::{divider, group, panel, words, Controls, Look, Placed};

pub const CLASS: &str = "Kabuk.Capture.Editor";

/// Sizes in DIPs: the gap between bars and edges, the window's least size, how near
/// counts as on a mark, how far a turning handle stands off, and a menu's width.
const GAP: f32 = 8.0;
const LEAST: (f32, f32) = (780.0, 520.0);
/// The height the bars take when they stand below each other.
const BARS: f32 = 290.0;
/// Which of the bars holds the tools.
const TOOLS: usize = 2;
const REACH: f32 = 6.0;
const ABOVE: f32 = 24.0;
const MENU: f32 = 250.0;
const MENU_ROW: f32 = 34.0;
const TEXT: f32 = 13.0;
const HINT: f32 = 15.0;
/// How many fonts are shown at once.
const FONTS: usize = 12;
/// The sizes a picture is shown at.
const ZOOMS: [f32; 13] = [0.1, 0.25, 0.33, 0.5, 0.67, 0.8, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0];
/// Pixels a notch of the wheel moves the picture, in DIPs.
const NOTCH: f32 = 90.0;
const STILL: Duration = Duration::from_millis(600);
const BLINK: Duration = Duration::from_millis(530);
/// How long after the last change the picture is copied again.
const COPY: Duration = Duration::from_millis(500);
const TIMER_STILL: usize = 1;
const TIMER_BLINK: usize = 2;
const TIMER_COPY: usize = 3;
/// How many codes get buttons.
const CODES: usize = 3;
/// How much of a code is shown, in characters.
const CODE_SHOWN: usize = 40;
const SHADE: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 0.5,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    New(What),
    OpenFile,
    Draw(Act),
    Crop,
    CropDone,
    Turn(u32),
    Read,
    CopyText,
    CopyTable,
    SelectAll,
    Redact,
    RedactPrivate,
    ShowPrivate,
    /// What a code is for, and its text.
    UseCode(usize),
    CopyCode(usize),
    Zoom(i32),
    Whole,
    Fit,
    Copy,
    Save,
    Share,
    Menu,
    Print,
    Folder,
    Paint,
    Bing,
    Copilot,
    Actions,
    Settings,
    Font(usize),
    SaveAndClose,
    Drop,
    Stay,
}

/// What the program is asked for.
#[derive(Clone, Debug)]
pub enum Want {
    Close,
    New(What),
    Pick,
    Open(PathBuf),
    Read(Picture),
    Settings,
    Say(&'static str),
    /// The player's: something made of its film, or another file shown in its place.
    Make(crate::player::Work),
    Show(PathBuf),
    /// Its film opened in Clipchamp.
    Give(PathBuf),
}

enum Mode {
    Draw,
    Crop(Selection),
    Read,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    More,
    /// The fonts, from this one on.
    Fonts(usize),
}

struct Doc {
    canvas: Canvas,
    drawing: Drawing,
    hand: Hand,
    typing: Option<Typing>,
    mode: Mode,
    /// In the picture as it is shown.
    found: Option<Found>,
    codes: Vec<(Area, String)>,
    /// Private text is to be covered once the text is read.
    cover: bool,
    file: Option<PathBuf>,
}

pub struct Editor {
    pub id: u32,
    pub stage: Stage<Do>,
    doc: Option<Doc>,
    bar: Bar,
    swatches: Swatches,
    /// `None`: as large as fits.
    zoom: Option<f32>,
    pan: (f32, f32),
    /// The picture is being moved: where the mouse and the picture were.
    panning: Option<((i32, i32), (f32, f32))>,
    menu: Option<Menu>,
    asking: bool,
    fonts: Vec<String>,
}

impl Editor {
    pub fn open(
        env: &Env,
        id: u32,
        monitor: &Monitor,
        picture: Option<(Rc<Picture>, Option<PathBuf>)>,
        handler: impl Fn(Msg) -> Option<isize> + 'static,
    ) -> std::io::Result<Editor> {
        let k = monitor.dpi as f32 / kabuk_ui::geom::Scale::BASE_DPI;
        let around = (4.0 * GAP * k, BARS * k);
        let want = picture.as_ref().map_or((0, 0), |(p, _)| {
            (
                p.w.saturating_add(around.0 as u32) as i32,
                p.h.saturating_add(around.1 as u32) as i32,
            )
        });
        let stage = Stage::open(env, CLASS, &env.tr("cap-title"), monitor, (want, LEAST), handler)?;
        let mut e = Editor {
            id,
            stage,
            doc: None,
            bar: Bar::default(),
            swatches: Swatches::new(env),
            zoom: None,
            pan: (0.0, 0.0),
            panning: None,
            menu: None,
            asking: false,
            fonts: Vec::new(),
        };
        if let Some((p, file)) = picture {
            e.load(env, p, file);
        }
        e.draw(env);
        e.stage.window.activate();
        Ok(e)
    }

    /// Shows another picture in this window.
    pub fn load(&mut self, env: &Env, p: Rc<Picture>, file: Option<PathBuf>) {
        self.doc = Some(Doc {
            drawing: Drawing::on(p.w, p.h),
            canvas: Canvas::new(env.gpu.clone(), p),
            hand: Hand::new(Tool::Pen, Pens::default()),
            typing: None,
            mode: Mode::Draw,
            found: None,
            codes: Vec::new(),
            cover: false,
            file,
        });
        (self.zoom, self.menu, self.asking) = (None, None, false);
        self.name(env);
        self.draw(env);
    }

    fn name(&self, env: &Env) {
        let file = self.doc.as_ref().and_then(|d| d.file.as_deref());
        self.stage.window.set_title(&match file.and_then(Path::file_name) {
            Some(n) => format!("{} · {}", n.to_string_lossy(), env.tr("cap-title")),
            None => env.tr("cap-title"),
        });
    }

    /// Takes the look and the language in use.
    pub fn dress(&mut self, env: &Env) {
        self.stage.dress(env);
        self.name(env);
        self.draw(env);
    }

    pub fn is_empty(&self) -> bool {
        self.doc.is_none()
    }

    /// Whether closing now would lose something, and the user wants to be asked.
    pub fn would_lose(&self, env: &Env) -> bool {
        let lost = |d: &Doc| d.drawing.is_changed() || d.typing.is_some() || d.file.is_none();
        env.config.capture.ask_pictures && self.doc.as_ref().is_some_and(lost)
    }

    fn k(&self) -> f32 {
        self.stage.scale.0
    }

    /// The place the picture has: under the upper bars, above the lower one.
    fn view(&self) -> Rect {
        self.view_with(&self.stage.bars[..self.steady()])
    }

    fn view_with(&self, bars: &[Placed<Do>]) -> Rect {
        let gap = GAP * self.k();
        let w = self.stage.size.0 as f32;
        let (top, bottom) = self.strips(bars);
        let (top, bottom) = (top + gap, bottom - gap);
        Rect::new(gap, top, (w - 2.0 * gap).max(1.0), (bottom - top).max(1.0))
    }

    /// Where the strips that `bars` stand on end and begin.
    fn strips(&self, bars: &[Placed<Do>]) -> (f32, f32) {
        let gap = GAP * self.k();
        let h = self.stage.size.1 as f32;
        let middle = h / 2.0;
        let (mut top, mut bottom) = (0.0f32, h);
        for r in bars.iter().map(Placed::rect) {
            if r.y < middle {
                top = top.max(r.bottom() + gap);
            } else {
                bottom = bottom.min(r.y - gap);
            }
        }
        // Room for one row of options even while there are none: the picture stays put.
        if let Some(tools) = bars.get(TOOLS).map(Placed::rect) {
            top = top.max(tools.bottom() + gap / 2.0 + tools.h + gap);
        }
        (top.round(), bottom.round())
    }

    /// How many of the bars belong to the window; the rest lie over the picture.
    fn steady(&self) -> usize {
        self.stage.bars.len() - usize::from(self.menu.is_some()) - usize::from(self.asking)
    }

    /// How large the picture is shown and where its corner is.
    fn placed(&self) -> (f32, (f32, f32)) {
        self.placed_in(self.view())
    }

    fn placed_in(&self, v: Rect) -> (f32, (f32, f32)) {
        let Some(d) = &self.doc else { return (1.0, (v.x, v.y)) };
        let (w, h) = d.drawing.sheet().size();
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let z = self.zoom.unwrap_or_else(|| (v.w / w).min(v.h / h).min(1.0));
        let along = |from: f32, room: f32, len: f32, pan: f32| {
            let spare = room - len;
            from + if spare >= 0.0 {
                spare / 2.0
            } else {
                (spare / 2.0 + pan).clamp(spare, 0.0)
            }
        };
        (
            z,
            (
                along(v.x, v.w, w * z, self.pan.0).round(),
                along(v.y, v.h, h * z, self.pan.1).round(),
            ),
        )
    }

    /// A place of the window on the picture as it is shown.
    fn shown(&self, p: (i32, i32)) -> Pt {
        let (z, at) = self.placed();
        ((p.0 as f32 - at.0) / z, (p.1 as f32 - at.1) / z)
    }

    fn touch(&self) -> Touch {
        let k = self.k() / self.placed().0;
        Touch {
            reach: REACH * k,
            above: ABOVE * k,
            even: msgloop::shift_held(),
        }
    }

    fn zoom_by(&mut self, steps: i32) {
        let now = self.placed().0;
        let next = if steps > 0 {
            ZOOMS.iter().find(|z| **z > now * 1.01)
        } else {
            ZOOMS.iter().rev().find(|z| **z < now * 0.99)
        };
        if let Some(z) = next {
            let by = z / now;
            self.pan = (self.pan.0 * by, self.pan.1 * by);
            self.zoom = Some(*z);
        }
    }

    fn bars(&mut self, env: &Env) {
        let (scale, k) = (self.stage.scale, self.k());
        let gap = GAP * k;
        let width = self.stage.size.0 as f32;
        let mut bars: Vec<Placed<Do>> = Vec::new();
        let stage = &self.stage;
        let make = |bars: &Vec<Placed<Do>>| Controls::new(stage.hover(bars.len()), env.style);
        let icon = |c: &mut Controls<Do>, a: Do, icon: &'static str, tip: &str, on: bool| {
            let look = Look {
                icon: Some(icon),
                tip: env.tr(tip),
                on,
                ..Look::default()
            };
            c.button(a, look)
        };
        let mut c = make(&bars);
        let row = vec![
            icon(&mut c, Do::New(What::Picture), "plus", "cap-new", false),
            icon(&mut c, Do::New(What::Video), "cam", "cap-new-video", false),
            icon(&mut c, Do::OpenFile, "folder", "cap-open", false),
        ];
        bars.push(Placed::new(&env.gpu, c, &group(row), scale, |_| (gap, gap)));
        let mut c = make(&bars);
        let mut row = Vec::new();
        if self.doc.is_some() {
            row.push(icon(&mut c, Do::Copy, "copy", "cap-copy", false));
            row.push(icon(&mut c, Do::Save, "save", "cap-save-as", false));
            row.push(icon(&mut c, Do::Share, "share", "cap-share", false));
        }
        row.push(icon(
            &mut c,
            Do::Menu,
            "more",
            "cap-menu",
            self.menu == Some(Menu::More),
        ));
        bars.push(Placed::new(&env.gpu, c, &group(row), scale, |(w, _)| {
            (width - w - gap, gap)
        }));
        let Some(d) = &self.doc else {
            self.stage.strips = self.strips(&bars);
            self.stage.bars = bars;
            return self.over(env);
        };
        let first = bars[0].rect();
        let sides = first.w.max(bars[1].rect().w) + 2.0 * gap;
        let mut c = make(&bars);
        let reading = matches!(d.mode, Mode::Read);
        let mut row = vec![
            toolbar::tools(
                &mut c,
                env,
                Do::Draw,
                (&d.hand, &d.drawing),
                matches!(d.mode, Mode::Draw),
            ),
            divider(),
            icon(&mut c, Do::Crop, "crop", "cap-crop", matches!(d.mode, Mode::Crop(_))),
            icon(&mut c, Do::Turn(3), "turn-left", "cap-turn-left", false),
            icon(&mut c, Do::Turn(1), "turn", "cap-turn-right", false),
            divider(),
        ];
        row.push(icon(&mut c, Do::Read, "scan-text", "cap-scan", reading));
        let tools = Placed::new(&env.gpu, c, &group(row), scale, |(w, _)| {
            let y = if w + 2.0 * sides > width {
                first.bottom() + gap / 2.0
            } else {
                gap
            };
            ((width - w) / 2.0, y)
        });
        let below = tools.rect().bottom() + gap / 2.0;
        bars.push(tools);
        let mut c = make(&bars);
        let second = match &d.mode {
            Mode::Draw => {
                let shown = (&d.hand, &d.drawing, self.bar, &self.swatches);
                let options = toolbar::options(&mut c, env, Do::Draw, shown, width / scale.0 - 4.0 * GAP);
                options.or_else(|| {
                    let name = toolbar::name(env, &d.hand);
                    Some(words(&name, Role::Dim, TEXT * env.text_scale, 500).size(None, Some(MENU_ROW)))
                })
            }
            Mode::Crop(_) => {
                let text = env.tr("cap-crop-done");
                let look = Look {
                    icon: Some("check"),
                    text: Some(&text),
                    main: true,
                    ..Look::default()
                };
                let done = c.button(Do::CropDone, look);
                Some(group(vec![done, icon(&mut c, Do::Crop, "x", "cap-cancel", false)]))
            }
            Mode::Read => Some(read_row(env, &mut c, d)),
        };
        if let Some(node) = second {
            bars.push(Placed::new(&env.gpu, c, &node, scale, |(w, _)| {
                ((width - w) / 2.0, below)
            }));
        }
        let (w, h) = d.drawing.sheet().size();
        let bottom = self.stage.size.1 as f32 - gap;
        let at = bars.len();
        let hover = self.stage.hover(at);
        let zoom_bar = |z: f32| {
            let mut c = Controls::new(hover, env.style);
            let percent = format!("{:.0} %", z * 100.0);
            let whole = Look {
                text: Some(&percent),
                tip: env.tr("cap-whole"),
                ..Look::default()
            };
            let row = vec![
                words(&format!("{w} × {h}"), Role::Dim, TEXT * env.text_scale, 500)
                    .padding(Insets::symmetric(8.0, 0.0)),
                divider(),
                icon(&mut c, Do::Zoom(-1), "minus", "cap-zoom-out", false),
                c.button(Do::Whole, whole),
                icon(&mut c, Do::Zoom(1), "plus", "cap-zoom-in", false),
                icon(&mut c, Do::Fit, "fit", "cap-fit", self.zoom.is_none()),
            ];
            Placed::new(&env.gpu, c, &group(row), scale, |(w, h)| {
                ((width - w) / 2.0, bottom - h)
            })
        };
        // The zoom shown is the one the bars leave room for, this one among them.
        bars.push(zoom_bar(1.0));
        let z = self.placed_in(self.view_with(&bars)).0;
        bars[at] = zoom_bar(z);
        self.stage.strips = self.strips(&bars);
        self.stage.bars = bars;
        self.over(env);
    }

    /// The menu and the question, over everything else.
    fn over(&mut self, env: &Env) {
        let (scale, gap) = (self.stage.scale, GAP * self.k());
        let size = (self.stage.size.0 as f32, self.stage.size.1 as f32);
        if let Some(menu) = self.menu {
            let mut c = Controls::new(self.stage.hover(self.stage.bars.len()), env.style);
            let rows: Vec<Node> = match menu {
                Menu::More => {
                    let has = self.doc.is_some();
                    let file = self.doc.as_ref().is_some_and(|d| d.file.is_some());
                    let all = [
                        (Do::Print, "print", "cap-print", has),
                        (Do::Folder, "folder", "cap-folder", file),
                        (
                            Do::Paint,
                            "pen",
                            "cap-paint",
                            has && handover::program(keep::PAINT).is_some(),
                        ),
                        (Do::Bing, "search", "cap-bing", has),
                        (
                            Do::Copilot,
                            "sparkle",
                            "cap-copilot",
                            has && handover::opens(keep::COPILOT),
                        ),
                        (
                            Do::Actions,
                            "pointer",
                            "cap-click-to-do",
                            has && handover::opens(keep::CLICK_TO_DO),
                        ),
                        (Do::Settings, "gear", "cap-settings", true),
                    ];
                    all.into_iter()
                        .filter(|(.., shown)| *shown)
                        .map(|(a, icon, text, _)| {
                            let text = env.tr(text);
                            let look = Look {
                                icon: Some(icon),
                                text: Some(&text),
                                ..Look::default()
                            };
                            c.button(a, look).size(Some(MENU), Some(MENU_ROW))
                        })
                        .collect()
                }
                Menu::Fonts(from) => {
                    let now = self.doc.as_ref().map(|d| d.hand.pens.lettering.font.clone());
                    let shown = self.fonts.iter().enumerate().skip(from).take(FONTS);
                    shown
                        .map(|(i, f)| {
                            let look = Look {
                                text: Some(f),
                                on: Some(f) == now.as_ref(),
                                ..Look::default()
                            };
                            c.button(Do::Font(i), look).size(Some(MENU), Some(MENU_ROW))
                        })
                        .collect()
                }
            };
            let top = self.stage.bars[1].rect().bottom() + gap;
            let under = self.stage.bars.get(3).map_or(top, |b| b.rect().bottom() + gap);
            let node = panel(&env.style, Node::column(rows));
            let p = Placed::new(&env.gpu, c, &node, scale, |(w, _)| match menu {
                Menu::More => (size.0 - w - gap, top),
                Menu::Fonts(_) => ((size.0 - w) / 2.0, under),
            });
            self.stage.bars.push(p);
        }
        if self.asking {
            let mut c = Controls::new(self.stage.hover(self.stage.bars.len()), env.style);
            let one = |c: &mut Controls<Do>, a: Do, key: &str, main: bool| {
                let text = env.tr(key);
                let look = Look {
                    text: Some(&text),
                    main,
                    ..Look::default()
                };
                c.button(a, look)
            };
            let row = vec![
                one(&mut c, Do::SaveAndClose, "cap-ask-save", true),
                one(&mut c, Do::Drop, "cap-ask-drop", false),
                one(&mut c, Do::Stay, "cap-cancel", false),
            ];
            let node = panel(
                &env.style,
                Node::column(vec![
                    words(&env.tr("cap-ask"), Role::Fg, HINT * env.text_scale, 600),
                    group(row),
                ])
                .gap(14.0)
                .padding(Insets::all(14.0)),
            );
            let p = Placed::new(&env.gpu, c, &node, scale, |(w, h)| {
                ((size.0 - w) / 2.0, (size.1 - h) / 2.0)
            });
            self.stage.bars.push(p);
        }
    }

    pub fn draw(&mut self, env: &Env) {
        self.bars(env);
        let items = self.items(env);
        self.stage.show(env, &items);
    }

    fn items<'a>(&'a self, env: &'a Env) -> Vec<Item<'a>> {
        let (w, h) = (self.stage.size.0 as f32, self.stage.size.1 as f32);
        let k = self.k();
        let accent = env.palette.get(Role::Accent);
        let mut items = self.stage.ground(env);
        let (z, at) = self.placed();
        if let Some(d) = &self.doc {
            let sheet = d.drawing.sheet();
            let marks = d.hand.shown(&d.drawing);
            let mut seen = d.canvas.items(sheet, &marks, z < 1.0, d.typing.as_ref().map(|t| t.id));
            if let Some(t) = &d.typing {
                seen.extend(Canvas::placed(sheet, t.items(&env.gpu, &d.drawing, accent, k / z)));
            }
            if let Mode::Read = d.mode {
                seen.extend(d.found.iter().flat_map(|f| f.items(accent)));
                seen.extend(d.codes.iter().map(|(a, _)| Item::Outline {
                    rect: rect(*a),
                    color: accent,
                    width: 2.0 * k / z,
                    radius: 0.0,
                    dashed: false,
                }));
            }
            let view = self.view();
            let mut over = vec![Item::Moved {
                to: at,
                by: z,
                items: seen,
            }];
            match &d.mode {
                Mode::Draw => over.push(Item::Moved {
                    to: at,
                    by: 1.0,
                    items: handles(&d.hand, &d.drawing, z, k, accent),
                }),
                Mode::Crop(s) => {
                    let (sw, sh) = sheet.size();
                    let whole = Rect::new(at.0, at.1, sw as f32 * z, sh as f32 * z);
                    let a = s.area().unwrap_or_default();
                    let a = Rect::new(
                        at.0 + a.x as f32 * z,
                        at.1 + a.y as f32 * z,
                        a.w as f32 * z,
                        a.h as f32 * z,
                    );
                    over.extend(crate::screen::around(whole, a, SHADE));
                    over.push(Item::Outline {
                        rect: a,
                        color: accent,
                        width: 2.0 * k,
                        radius: 0.0,
                        dashed: false,
                    });
                    over.extend(crate::screen::grips(a, k, accent));
                }
                Mode::Read => {}
            }
            items.push(Item::Clip {
                rect: view,
                items: over,
            });
        } else {
            items.extend(crate::screen::label(
                env,
                &env.tr("cap-empty"),
                |(tw, th)| ((w - tw) / 2.0, (h - th) / 2.0),
                k,
            ));
        }
        let tips = self.menu.is_none() && !self.asking;
        items.extend(self.stage.over(env, self.asking, tips));
        items
    }

    /// The text of the picture was read.
    pub fn read(&mut self, env: &Env, found: Vec<Word>, codes: Vec<(Area, String)>) {
        if let Some(d) = &mut self.doc {
            d.found = Some(Found::new(found));
            d.codes = codes;
            if std::mem::take(&mut d.cover) {
                cover_private(env, d);
                self.changed(env);
            }
        }
        self.draw(env);
    }

    /// The picture with everything on it, as it goes out.
    fn finished(&self) -> Option<Picture> {
        let d = self.doc.as_ref()?;
        d.canvas.finished(d.drawing.sheet())
    }

    /// The picture as a file others can open: its own while nothing is drawn on it.
    fn as_file(&self, env: &Env) -> Option<PathBuf> {
        let d = self.doc.as_ref()?;
        match &d.file {
            Some(f) if !d.drawing.is_changed() => Some(f.clone()),
            _ => keep::temporary(env, &self.finished()?),
        }
    }

    fn changed(&mut self, env: &Env) {
        if keep::copies_changes(&env.config.capture) {
            self.stage.window.set_timer(TIMER_COPY, COPY);
        }
    }

    fn finish_typing(&mut self, env: &Env) {
        if let Some(d) = &mut self.doc {
            if let Some(t) = d.typing.take() {
                t.finish(&env.gpu, &mut d.drawing, &mut d.hand);
                self.stage.window.kill_timer(TIMER_BLINK);
                self.changed(env);
            }
        }
    }

    pub fn on(&mut self, env: &Env, m: Msg) -> (Option<isize>, Option<Want>) {
        let p = msg::point(m.lparam);
        let mut want = None;
        match self.stage.on(env, m) {
            Hit::Not => {}
            Hit::Held => return (Some(0), None),
            Hit::Redraw => {
                self.draw(env);
                return (Some(0), None);
            }
            Hit::Do(a) => {
                let want = self.act(env, a);
                return (Some(0), want);
            }
        }
        match m.id {
            msg::SETCURSOR => {
                // The low word of lparam: 1 is the window's inside.
                if m.lparam & 0xFFFF != 1 {
                    return (None, None);
                }
                let pointer = self.pointer();
                msgloop::show_pointer(pointer);
                return (Some(1), None);
            }
            msg::MOUSEMOVE => {
                if let Some((from, pan)) = self.panning {
                    self.pan = (pan.0 + (p.0 - from.0) as f32, pan.1 + (p.1 - from.1) as f32);
                    self.draw(env);
                } else if self.drag(p) {
                    self.draw(env);
                }
            }
            msg::LBUTTONDOWN | msg::LBUTTONDBLCLK => {
                self.stage.window.capture_mouse(true);
                if self.asking {
                    return (Some(0), None);
                }
                if self.menu.take().is_none() && !self.stage.on_strip(p) {
                    self.press(env, p);
                }
                self.draw(env);
            }
            msg::MBUTTONDOWN => {
                self.stage.window.capture_mouse(true);
                self.panning = Some((p, self.pan));
            }
            msg::MBUTTONUP => {
                self.stage.window.capture_mouse(false);
                self.panning = None;
            }
            msg::LBUTTONUP => {
                self.stage.window.capture_mouse(false);
                self.stage.window.kill_timer(TIMER_STILL);
                self.panning = None;
                self.let_go(env);
                self.draw(env);
            }
            msg::MOUSEWHEEL | msg::MOUSEHWHEEL => {
                let notches = msg::wheel(m.wparam) as f32 / msg::WHEEL_DELTA as f32;
                self.wheel(notches, m.id == msg::MOUSEHWHEEL);
                self.draw(env);
            }
            msg::TIMER => self.timer(env, m.wparam),
            msg::CHAR => {
                if let Some(t) = self.doc.as_mut().and_then(|d| d.typing.as_mut()) {
                    t.char(m.wparam as u32);
                    self.draw(env);
                }
            }
            msg::KEYDOWN | msg::SYSKEYDOWN => {
                let (taken, w) = self.key(env, m.wparam);
                if !taken {
                    return (None, None);
                }
                want = w;
            }
            msg::DROPFILES => want = handover::dropped(m).map(Want::Open),
            msg::COPYDATA => {
                want = handover::sent_file(m).map(Want::Open);
                return (Some(isize::from(want.is_some())), want);
            }
            msg::CLOSE => want = self.close(env),
            _ => return (None, None),
        }
        (Some(0), want)
    }

    /// Closes, or asks first.
    fn close(&mut self, env: &Env) -> Option<Want> {
        if !self.would_lose(env) {
            return Some(Want::Close);
        }
        self.asking = true;
        self.draw(env);
        None
    }

    fn timer(&mut self, env: &Env, id: usize) {
        let window = &self.stage.window;
        match id {
            TIMER_STILL => {
                window.kill_timer(TIMER_STILL);
                if self.doc.as_mut().is_some_and(|d| d.hand.hold_still()) {
                    self.draw(env);
                }
            }
            TIMER_BLINK => {
                if let Some(t) = self.doc.as_mut().and_then(|d| d.typing.as_mut()) {
                    t.blink();
                    self.draw(env);
                }
            }
            TIMER_COPY => {
                window.kill_timer(TIMER_COPY);
                if let Some(p) = self.finished() {
                    keep::copy(&p, None);
                }
            }
            _ => {}
        }
    }

    fn pointer(&self) -> Pointer {
        let m = msgloop::mouse_at();
        let p = self.stage.window.from_screen(m);
        if self.stage.holds(p) || self.stage.on_strip(p) || self.asking || self.menu.is_some() {
            return Pointer::Arrow;
        }
        let Some(d) = &self.doc else { return Pointer::Arrow };
        let at = self.shown(p);
        let near = (at.0.floor() as i32, at.1.floor() as i32);
        match &d.mode {
            Mode::Crop(s) => {
                let reach = self.touch().reach as i32 + 1;
                let grip = s.area().and_then(|a| Grip::under(a, near, reach));
                grip.map_or(Pointer::Cross, grip_pointer)
            }
            Mode::Read if d.found.as_ref().is_some_and(|f| f.holds(near)) => Pointer::Text,
            Mode::Read => Pointer::Arrow,
            Mode::Draw => {
                let on = d.drawing.sheet().to_picture(at);
                match d.hand.under(&d.drawing, on, self.touch()) {
                    Some(_) => Pointer::Move,
                    None if d.hand.tool() == Tool::Text => Pointer::Text,
                    None if d.hand.tool() == Tool::Pick => Pointer::Arrow,
                    None => Pointer::Cross,
                }
            }
        }
    }

    fn press(&mut self, env: &Env, p: (i32, i32)) {
        let (at, touch) = (self.shown(p), self.touch());
        let near = (at.0.floor() as i32, at.1.floor() as i32);
        let pan = self.pan;
        let Some(d) = &mut self.doc else { return };
        match &mut d.mode {
            Mode::Crop(s) => {
                s.press(near, touch.reach as i32 + 1);
                return;
            }
            Mode::Read => {
                if let Some(f) = &mut d.found {
                    f.press(near);
                }
                return;
            }
            Mode::Draw => {}
        }
        let on = d.drawing.sheet().to_picture(at);
        if let Some(t) = &mut d.typing {
            let inside = d.drawing.mark(t.id).is_some_and(|m| m.holds(on, 0.0));
            if inside {
                t.place(&env.gpu, &d.drawing, on, touch.even);
                return;
            }
            self.finish_typing(env);
        }
        let Some(d) = &mut self.doc else { return };
        let empty = d.hand.tool() == Tool::Pick && d.hand.under(&d.drawing, on, touch).is_none();
        d.hand.press(&mut d.drawing, on, touch);
        if empty {
            // Beside every mark the picture itself is moved.
            self.panning = Some((p, pan));
        }
    }

    fn drag(&mut self, p: (i32, i32)) -> bool {
        let (at, touch) = (self.shown(p), self.touch());
        let near = (at.0.floor() as i32, at.1.floor() as i32);
        let Some(d) = &mut self.doc else { return false };
        match &mut d.mode {
            Mode::Crop(s) => {
                let held = s.is_held();
                if held {
                    s.drag(near);
                }
                held
            }
            Mode::Read => d.found.as_mut().is_some_and(|f| f.drag(near)),
            Mode::Draw => {
                if !d.hand.is_busy() {
                    return false;
                }
                let on = d.drawing.sheet().to_picture(at);
                d.hand.drag(&mut d.drawing, on, touch);
                if d.hand.is_drawing() {
                    self.stage.window.set_timer(TIMER_STILL, STILL);
                }
                true
            }
        }
    }

    fn let_go(&mut self, env: &Env) {
        let Some(d) = &mut self.doc else { return };
        match &mut d.mode {
            Mode::Crop(s) => {
                s.release();
            }
            Mode::Read => {
                if let Some(f) = &mut d.found {
                    f.release();
                }
            }
            Mode::Draw => {
                let done = d.hand.release(&mut d.drawing);
                if let Some(m) = d.hand.picked().and_then(|id| d.drawing.mark(id)).cloned() {
                    toolbar::match_pens(&mut d.hand.pens, &m);
                }
                match done {
                    Done::Nothing => {}
                    Done::Drawn => self.changed(env),
                    Done::Type(id) => {
                        d.typing = Typing::of(&d.drawing, id);
                        self.stage.window.set_timer(TIMER_BLINK, BLINK);
                    }
                }
            }
        }
    }

    fn wheel(&mut self, notches: f32, sideways: bool) {
        if let Some(Menu::Fonts(from)) = self.menu {
            let most = self.fonts.len().saturating_sub(FONTS) as i32;
            let to = (from as i32 - (notches * 3.0) as i32).clamp(0, most);
            self.menu = Some(Menu::Fonts(to as usize));
            return;
        }
        if let Some(r) = self.doc.as_mut().and_then(|d| d.hand.ruler.as_mut()) {
            r.turn += notches;
            return;
        }
        if msgloop::ctrl_held() {
            return self.zoom_by(notches.signum() as i32);
        }
        let by = notches * NOTCH * self.k();
        // From where the picture is, not from where a longer pan would put it.
        let (z, at) = self.placed();
        let v = self.view();
        if let Some(d) = &self.doc {
            let (w, h) = d.drawing.sheet().size();
            self.pan = (
                at.0 - v.x - (v.w - w as f32 * z) / 2.0,
                at.1 - v.y - (v.h - h as f32 * z) / 2.0,
            );
        }
        if sideways {
            self.pan.0 -= by;
        } else if msgloop::shift_held() {
            self.pan.0 += by;
        } else {
            self.pan.1 += by;
        }
    }

    fn key(&mut self, env: &Env, key: usize) -> (bool, Option<Want>) {
        let (shift, ctrl, alt) = (msgloop::shift_held(), msgloop::ctrl_held(), msgloop::alt_held());
        let letter = |c| key == vk::letter(c);
        if let Some(d) = &mut self.doc {
            if let Some(t) = &mut d.typing {
                let style = [('b', Act::Bold), ('i', Act::Italic), ('u', Act::Underline)];
                let style = style.into_iter().find(|(c, _)| ctrl && letter(*c));
                if key == vk::ESCAPE {
                    self.finish_typing(env);
                } else if let Some((_, a)) = style {
                    return (true, self.act(env, Do::Draw(a)));
                } else if !t.key(key, shift, ctrl) {
                    return (false, None);
                }
                self.draw(env);
                return (true, None);
            }
        }
        if !ctrl && !alt {
            match self.stage.key(key, shift) {
                Hit::Do(a) => return (true, self.act(env, a)),
                Hit::Redraw => {
                    self.draw(env);
                    return (true, None);
                }
                Hit::Held => return (true, None),
                Hit::Not => {}
            }
        }
        let reading = self.doc.as_ref().is_some_and(|d| matches!(d.mode, Mode::Read));
        let act = match () {
            () if ctrl && letter('n') || alt && letter('n') => Do::New(What::Picture),
            () if ctrl && letter('r') => Do::New(What::Video),
            () if ctrl && letter('o') => Do::OpenFile,
            () if ctrl && letter('w') && self.doc.is_none() => return (true, self.close(env)),
            () if self.doc.is_none() => return (false, None),
            // As in Snipping Tool; Alt+F4 closes.
            () if ctrl && letter('w') => Do::Draw(Act::Tool(Tool::Pick)),
            () if ctrl && letter('s') => Do::Save,
            () if ctrl && letter('c') && reading => Do::CopyText,
            () if ctrl && letter('a') && reading => Do::SelectAll,
            () if ctrl && letter('c') => Do::Copy,
            () if ctrl && letter('p') => Do::Print,
            () if ctrl && shift && letter('z') => Do::Draw(Act::Redo),
            () if ctrl && letter('z') => Do::Draw(Act::Undo),
            () if ctrl && letter('y') => Do::Draw(Act::Redo),
            () if ctrl && letter('u') => Do::Draw(Act::Tool(Tool::Blur)),
            () if ctrl && letter('t') => Do::Read,
            () if ctrl && matches!(key, vk::ADD | vk::PLUS) => Do::Zoom(1),
            () if ctrl && matches!(key, vk::SUBTRACT | vk::MINUS) => Do::Zoom(-1),
            () if ctrl && vk::digit(key) == Some(0) => Do::Fit,
            () if ctrl && vk::digit(key) == Some(1) => Do::Whole,
            () if key == vk::RETURN => match self.doc.as_ref().map(|d| &d.mode) {
                Some(Mode::Crop(_)) => Do::CropDone,
                _ => return (self.type_picked(env), None),
            },
            () if key == vk::ESCAPE => {
                self.escape();
                self.draw(env);
                return (true, None);
            }
            () => {
                let step = f32::max(1.0, 1.0 / self.placed().0);
                let Some(d) = &mut self.doc else { return (false, None) };
                let used = match &mut d.mode {
                    Mode::Crop(s) => match arrow(key) {
                        Some((x, y)) => {
                            s.nudge((x, y), shift);
                            true
                        }
                        None => false,
                    },
                    Mode::Draw => {
                        let used = toolbar::key(key, (shift, ctrl, alt), step, &mut d.hand, &mut d.drawing);
                        if used {
                            self.changed(env);
                        }
                        used
                    }
                    Mode::Read => false,
                };
                if used {
                    self.draw(env);
                }
                return (used, None);
            }
        };
        (true, self.act(env, act))
    }

    /// Enter on a picked text: it is typed into again.
    fn type_picked(&mut self, env: &Env) -> bool {
        let Some(d) = &mut self.doc else { return false };
        d.typing = d.hand.picked().and_then(|id| Typing::of(&d.drawing, id));
        if d.typing.is_none() {
            return false;
        }
        self.stage.window.set_timer(TIMER_BLINK, BLINK);
        self.draw(env);
        true
    }

    fn escape(&mut self) {
        if self.asking {
            self.asking = false;
        } else if self.menu.take().is_none() {
            if let Some(d) = &mut self.doc {
                match d.mode {
                    Mode::Draw => d.hand.pick(None),
                    _ => d.mode = Mode::Draw,
                }
            }
        }
    }

    fn act(&mut self, env: &Env, a: Do) -> Option<Want> {
        let typing_goes_on = matches!(
            a,
            Do::Draw(
                Act::Color(_)
                    | Act::Without
                    | Act::Second(_)
                    | Act::Size(_)
                    | Act::Bold
                    | Act::Italic
                    | Act::Underline
                    | Act::Across(_)
                    | Act::Down(_)
                    | Act::Fonts
            ) | Do::Font(_)
                | Do::Zoom(_)
                | Do::Whole
                | Do::Fit
        );
        if !typing_goes_on {
            self.finish_typing(env);
        }
        let menu = self.menu.take();
        let want = self.do_it(env, a, menu);
        self.draw(env);
        want
    }

    fn do_it(&mut self, env: &Env, a: Do, menu: Option<Menu>) -> Option<Want> {
        match a {
            Do::New(what) => return Some(Want::New(what)),
            Do::OpenFile => return Some(Want::Pick),
            Do::Settings => return Some(Want::Settings),
            Do::Menu => self.menu = (menu != Some(Menu::More)).then_some(Menu::More),
            Do::Zoom(by) => self.zoom_by(by),
            Do::Whole => (self.zoom, self.pan) = (Some(1.0), (0.0, 0.0)),
            Do::Fit => (self.zoom, self.pan) = (None, (0.0, 0.0)),
            Do::Stay => self.asking = false,
            Do::Drop => return Some(Want::Close),
            Do::SaveAndClose => {
                self.asking = false;
                return match self.save(env) {
                    Some(true) => Some(Want::Close),
                    Some(false) => Some(Want::Say("cap-not-saved")),
                    None => None,
                };
            }
            Do::Save => {
                if self.save(env) == Some(false) {
                    return Some(Want::Say("cap-not-saved"));
                }
            }
            Do::Copy => {
                let done = self.finished().is_some_and(|p| keep::copy(&p, None));
                return Some(Want::Say(if done { "cap-done-copied" } else { "cap-not-copied" }));
            }
            Do::Share => {
                let file = self.as_file(env)?;
                let title = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if let Err(e) = handover::share(self.stage.window.hwnd(), &file, &title) {
                    tracing::warn!(error = %e, "share sheet not shown");
                    return Some(Want::Say("cap-not-shared"));
                }
            }
            Do::Print | Do::Paint | Do::Bing | Do::Copilot | Do::Actions | Do::Folder => {
                let file = self.as_file(env)?;
                let done = match a {
                    Do::Print => handover::print(&file),
                    Do::Folder => kabuk_win::shellitems::show_in_folder(&file),
                    Do::Paint => kabuk_win::shellitems::open_with(keep::PAINT, &file.to_string_lossy()),
                    Do::Bing => keep::search_bing(env, &self.finished()?),
                    _ => {
                        // Both take the picture from the clipboard.
                        keep::copy(&self.finished()?, None);
                        let scheme = if a == Do::Copilot {
                            keep::COPILOT
                        } else {
                            keep::CLICK_TO_DO
                        };
                        kabuk_win::shellitems::open(&format!("{scheme}:"))
                    }
                };
                if let Err(e) = done {
                    tracing::warn!(error = %e, what = ?a, "picture not handed over");
                    return Some(Want::Say("cap-not-opened"));
                }
            }
            Do::Draw(Act::Fonts) => {
                if self.fonts.is_empty() {
                    self.fonts = system_fonts();
                }
                let now = self.doc.as_ref().map(|d| d.hand.pens.lettering.font.clone())?;
                let at = self.fonts.iter().position(|f| *f == now).unwrap_or(0);
                let from = at.min(self.fonts.len().saturating_sub(FONTS));
                self.menu = (!matches!(menu, Some(Menu::Fonts(_)))).then_some(Menu::Fonts(from));
            }
            Do::Font(i) => {
                let font = self.fonts.get(i)?.clone();
                let d = self.doc.as_mut()?;
                toolbar::set_font(&font, &mut d.hand, &mut d.drawing);
                self.changed(env);
            }
            Do::Draw(act) => {
                let middle = {
                    let v = self.view();
                    let at = self.shown(((v.x + v.w / 2.0) as i32, (v.y + v.h / 2.0) as i32));
                    self.doc.as_ref()?.drawing.sheet().to_picture(at)
                };
                let k = self.k() / self.placed().0;
                let d = self.doc.as_mut()?;
                d.mode = Mode::Draw;
                if act == Act::Ruler {
                    d.hand.ruler = match d.hand.ruler {
                        Some(_) => None,
                        None => Some(crate::rule::new(middle, k)),
                    };
                    return None;
                }
                let before = d.drawing.sheet().clone();
                toolbar::apply(act, &mut d.hand, &mut d.drawing, &mut self.bar);
                if *d.drawing.sheet() != before {
                    self.forget_words(&before);
                    self.changed(env);
                }
            }
            Do::Crop => {
                let d = self.doc.as_mut()?;
                let (w, h) = d.drawing.sheet().size();
                let whole = Area::new(0, 0, w, h);
                d.mode = match d.mode {
                    Mode::Crop(_) => Mode::Draw,
                    _ => Mode::Crop(Selection::with(whole, whole)),
                };
                d.hand.pick(None);
            }
            Do::CropDone | Do::Turn(_) => {
                let d = self.doc.as_mut()?;
                let before = d.drawing.sheet().clone();
                if let Do::Turn(q) = a {
                    d.drawing.turn(q);
                } else if let Mode::Crop(s) = &d.mode {
                    if let Some(area) = s.area() {
                        d.drawing.crop(area);
                    }
                }
                d.mode = Mode::Draw;
                (self.zoom, self.pan) = (None, (0.0, 0.0));
                self.forget_words(&before);
                self.changed(env);
            }
            Do::Read => {
                let d = self.doc.as_mut()?;
                if matches!(d.mode, Mode::Read) {
                    d.mode = Mode::Draw;
                    return None;
                }
                d.mode = Mode::Read;
                d.hand.pick(None);
                return self.words_wanted();
            }
            Do::SelectAll => self.doc.as_mut()?.found.as_mut()?.select_all(),
            Do::CopyText | Do::CopyTable => {
                let found = self.doc.as_ref()?.found.as_ref()?;
                let text = found.text(a == Do::CopyTable, env.config.capture.join_lines)?;
                return Some(said(&text));
            }
            Do::Redact => {
                let d = self.doc.as_mut()?;
                let picked = d.found.as_ref()?.picked();
                cover(d, &[picked], false);
                self.changed(env);
            }
            Do::RedactPrivate => {
                let d = self.doc.as_mut()?;
                if d.found.is_none() {
                    d.cover = true;
                    return self.words_wanted();
                }
                cover_private(env, d);
                self.changed(env);
            }
            Do::ShowPrivate => {
                let d = self.doc.as_mut()?;
                d.drawing
                    .remove_where(|m| matches!(m.kind, Kind::Redact { quick: true, .. }));
                self.changed(env);
            }
            Do::CopyCode(i) => {
                let text = &self.doc.as_ref()?.codes.get(i)?.1;
                return Some(match code::read(text) {
                    Code::Link(t) | Code::Email(t) | Code::Phone(t) | Code::Text(t) => said(&t),
                });
            }
            Do::UseCode(i) => {
                let target = match code::read(&self.doc.as_ref()?.codes.get(i)?.1) {
                    Code::Link(t) => t,
                    Code::Email(t) => format!("mailto:{t}"),
                    Code::Phone(t) => format!("tel:{t}"),
                    Code::Text(_) => return None,
                };
                if let Err(e) = kabuk_win::shellitems::open(&target) {
                    tracing::warn!(error = %e, "code not opened");
                    return Some(Want::Say("cap-not-opened"));
                }
            }
        }
        None
    }

    /// Words found belong to the crop and the turn they were read in.
    fn forget_words(&mut self, before: &kabuk_snip::marks::Sheet) {
        if let Some(d) = &mut self.doc {
            let now = d.drawing.sheet();
            if (now.crop, now.quarters) != (before.crop, before.quarters) {
                (d.found, d.codes) = (None, Vec::new());
            }
        }
    }

    /// The picture to be read, unless it was already.
    pub fn words_wanted(&self) -> Option<Want> {
        let d = self.doc.as_ref().filter(|d| d.found.is_none())?;
        let mut bare = d.drawing.sheet().clone();
        bare.marks.clear();
        d.canvas.finished(&bare).map(Want::Read)
    }

    /// Saves where the user says; `None` when they changed their mind.
    fn save(&mut self, env: &Env) -> Option<bool> {
        let p = self.finished()?;
        let file = match keep::save_as(env, &p)? {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!(error = %e, "picture not saved");
                return Some(false);
            }
        };
        if let Some(d) = &mut self.doc {
            d.drawing.keep();
            d.file = Some(file);
        }
        self.name(env);
        Some(true)
    }
}

/// `text` on the clipboard, and what is said about it.
fn said(text: &str) -> Want {
    match kabuk_win::clipboard::set_text(text) {
        Ok(()) => Want::Say("cap-done-text"),
        Err(e) => {
            tracing::warn!(error = %e, "text not copied");
            Want::Say("cap-not-copied")
        }
    }
}

fn arrow(key: usize) -> Option<(i32, i32)> {
    Some(match key {
        vk::LEFT => (-1, 0),
        vk::RIGHT => (1, 0),
        vk::UP => (0, -1),
        vk::DOWN => (0, 1),
        _ => return None,
    })
}

/// Covers each group of found words, one box for each of its lines.
fn cover(d: &mut Doc, groups: &[Vec<usize>], quick: bool) {
    let Some(f) = &d.found else { return };
    let sheet = d.drawing.sheet();
    let mut kinds = Vec::new();
    for words in groups {
        let mut lines: Vec<(usize, Area)> = Vec::new();
        for w in words.iter().filter_map(|i| f.words.get(*i)) {
            match lines.last_mut() {
                Some((line, a)) if *line == w.line => {
                    let corners = [(a.x, a.y), (a.right(), a.bottom())];
                    let more = [(w.area.x, w.area.y), (w.area.right(), w.area.bottom())];
                    *a = joined(&[corners, more].concat());
                }
                _ => lines.push((w.line, w.area)),
            }
        }
        kinds.extend(lines.into_iter().map(|(_, a)| {
            let to = |x: i32, y: i32| sheet.to_picture((x as f32, y as f32));
            let (a, b) = (to(a.x, a.y), to(a.right(), a.bottom()));
            let least = |x: f32, y: f32| (x.min(y), x.max(y));
            let ((x0, x1), (y0, y1)) = (least(a.0, b.0), least(a.1, b.1));
            Kind::Redact {
                frame: Frame::new(x0, y0, x1 - x0, y1 - y0),
                quick,
            }
        }));
    }
    if !kinds.is_empty() {
        d.drawing.add_all(kinds);
    }
}

/// The rectangle from the first to the last of `corners`.
fn joined(corners: &[(i32, i32)]) -> Area {
    let x = corners.iter().map(|c| c.0);
    let y = corners.iter().map(|c| c.1);
    let (l, t) = (x.clone().min().unwrap_or(0), y.clone().min().unwrap_or(0));
    Area::new(l, t, x.max().unwrap_or(0) - l, y.max().unwrap_or(0) - t)
}

fn cover_private(env: &Env, d: &mut Doc) {
    let c = &env.config.capture;
    let hide = Hide {
        emails: c.hide_emails,
        phones: c.hide_phones,
    };
    let Some(f) = &d.found else { return };
    let groups: Vec<Vec<usize>> = private(&f.words, hide)
        .into_iter()
        .map(|(_, range)| range.collect())
        .collect();
    d.drawing
        .remove_where(|m| matches!(m.kind, Kind::Redact { quick: true, .. }));
    cover(d, &groups, true);
}

fn read_row(env: &Env, c: &mut Controls<Do>, d: &Doc) -> Node {
    let mut row = Vec::new();
    let mut one = |c: &mut Controls<Do>, a: Do, icon: &'static str, key: &str| {
        let text = env.tr(key);
        let look = Look {
            icon: Some(icon),
            text: Some(&text),
            ..Look::default()
        };
        row.push(c.button(a, look));
    };
    match &d.found {
        None => return words(&env.tr("cap-reading"), Role::Dim, TEXT * env.text_scale, 500).padding(Insets::all(8.0)),
        Some(f) if !f.words.is_empty() => {
            let some = !f.picked().is_empty();
            one(
                c,
                Do::CopyText,
                "copy",
                if some { "cap-copy-picked" } else { "cap-copy-all" },
            );
            one(c, Do::CopyTable, "table", "cap-copy-table");
            if some {
                one(c, Do::Redact, "hide", "cap-redact");
            }
            one(c, Do::RedactPrivate, "shield", "cap-redact-private");
        }
        Some(_) if d.codes.is_empty() => {
            return words(&env.tr("cap-no-text"), Role::Dim, TEXT * env.text_scale, 500).padding(Insets::all(8.0));
        }
        Some(_) => {}
    }
    let hidden = |m: &kabuk_snip::marks::Mark| matches!(m.kind, Kind::Redact { quick: true, .. });
    if d.drawing.sheet().marks.iter().any(hidden) {
        one(c, Do::ShowPrivate, "undo", "cap-show-private");
    }
    let mut column = Vec::new();
    if !row.is_empty() {
        column.push(group(row));
    }
    for (i, (_, text)) in d.codes.iter().enumerate().take(CODES) {
        let (does, shown) = match code::read(text) {
            Code::Link(t) => (Some("cap-code-open"), t),
            Code::Email(t) => (Some("cap-code-mail"), t),
            Code::Phone(t) => (Some("cap-code-call"), t),
            Code::Text(t) => (None, t),
        };
        let mut short: String = shown.chars().take(CODE_SHOWN).collect();
        if short.len() < shown.len() {
            short.push('…');
        }
        let mut row = vec![words(&short, Role::Fg, TEXT * env.text_scale, 500).padding(Insets::symmetric(8.0, 0.0))];
        for (a, icon, key) in [
            (Do::UseCode(i), "open", does),
            (Do::CopyCode(i), "copy", Some("cap-code-copy")),
        ] {
            let Some(key) = key else { continue };
            let text = env.tr(key);
            let look = Look {
                icon: Some(icon),
                text: Some(&text),
                ..Look::default()
            };
            row.push(c.button(a, look));
        }
        column.push(group(row));
    }
    Node::column(column).gap(4.0)
}
