//! What moves around the drawer on the bar thread (DECISIONS D112): the files flying into
//! their rows after a drop, drawn each frame in one window over the way, and the card of
//! the files being dragged out, which follows the mouse. The mouse goes through both.

use std::path::{Path, PathBuf};
use std::time::Instant;

use kabuk_ui::geom::{Point, Scale};
use kabuk_ui::motion::Level;
use kabuk_ui::node::Node;
use kabuk_ui::render::WindowSurface;
use kabuk_win::msgloop::{PxRect, Window};
use kabuk_win::ticker::FrameTicker;
use kabuk_win::window::Hwnd;

use super::drawer_host::{source_of, MSG_FLY_FRAME};
use super::motion_host::Shown;
use super::tooltip::TIP;
use super::Shared;
use crate::bar::drawer_motion::{self, Flight, FLIGHT};
use crate::bar::drawer_panel::{self, Item, DRAWER};

const FLY_CLASS: &str = "Kabuk.DrawerFlight";
const HELD_CLASS: &str = "Kabuk.DrawerHeld";

/// The files of a drop on their way into their rows.
pub(super) struct Flying {
    /// The surface goes before its window.
    surface: WindowSurface,
    _window: Window,
    _ticker: FrameTicker,
    ways: Vec<(PathBuf, Flight)>,
    /// The window's top left corner (screen pixels).
    origin: (i32, i32),
    scale: Scale,
    since: Instant,
}

impl Flying {
    /// How long ago the last file that landed did (seconds).
    pub(super) fn landed(&self) -> Option<f32> {
        let t = self.since.elapsed().as_secs_f32();
        self.ways
            .iter()
            .map(|(_, w)| t - w.lands(&FLIGHT))
            .filter(|since| *since >= 0.0)
            .reduce(f32::min)
    }
}

fn click_through(class: &str, rect: PxRect) -> std::io::Result<Window> {
    let w = Window::shell_surface(class, "", rect, |_| None)?;
    w.pass_input();
    Ok(w)
}

impl Shared {
    fn drawer_item(&self, file: &Path) -> Item {
        Item {
            name: drawer_panel::name_of(file),
            picture: self.drawer.pictures.loaded.get(&source_of(file)).copied(),
            ..Item::default()
        }
    }

    /// `files`, just put first in the open drawer, fly there from the mouse. Without full
    /// animations they are simply there.
    pub(super) fn fly_into_drawer(&mut self, files: &[PathBuf]) {
        self.drawer.flying = None;
        if self.motion_level() == Level::Full {
            self.start_flight(files);
        }
        if self.drawer.flying.is_none() && !std::mem::take(&mut self.drawer.arriving).is_empty() {
            self.draw_drawer();
        }
    }

    fn start_flight(&mut self, files: &[PathBuf]) {
        let (Some(mouse), Some((monitor, scale))) = (kabuk_win::input::cursor_pos(), self.drawer_monitor()) else {
            return;
        };
        let spots: Vec<(PathBuf, (i32, i32))> = files
            .iter()
            .take(FLIGHT.most)
            .filter_map(|f| Some((f.clone(), self.drawer_picture_at(f)?)))
            .collect();
        if spots.is_empty() {
            return;
        }
        // Room for the hop, the sway and the bounce around every end.
        let room = scale.px(FLIGHT.carried + FLIGHT.hop);
        let ends = || spots.iter().map(|(_, at)| *at).chain([mouse]);
        let left = ends().map(|p| p.0).min().unwrap_or(mouse.0) - room;
        let top = ends().map(|p| p.1).min().unwrap_or(mouse.1) - room;
        let right = ends().map(|p| p.0).max().unwrap_or(mouse.0) + room;
        let bottom = ends().map(|p| p.1).max().unwrap_or(mouse.1) + room;
        let rect = PxRect {
            x: left,
            y: top,
            w: right - left,
            h: bottom - top,
        };
        let inside = |(x, y): (i32, i32)| Point {
            x: scale.dips(x - left),
            y: scale.dips(y - top),
        };
        let edge = scale.dips(monitor.y - top);
        let ways = spots
            .iter()
            .enumerate()
            .map(|(i, (f, at))| (f.clone(), Flight::new(inside(mouse), inside(*at), edge, i, &FLIGHT)))
            .collect();
        let Some(control) = self.control.as_ref().map(Window::hwnd) else {
            return;
        };
        let made = click_through(FLY_CLASS, rect).and_then(|w| {
            let s = WindowSurface::new(&self.gpu, w.hwnd().0 as isize, rect.w as u32, rect.h as u32)
                .map_err(std::io::Error::other)?;
            Ok((s, w, FrameTicker::start(control, MSG_FLY_FRAME)?))
        });
        match made {
            Ok((surface, window, ticker)) => {
                window.show();
                self.drawer.flying = Some(Flying {
                    surface,
                    _window: window,
                    _ticker: ticker,
                    ways,
                    origin: (left, top),
                    scale,
                    since: Instant::now(),
                });
                tracing::info!(files = spots.len(), "files fly into the drawer");
                self.draw_flying();
            }
            Err(e) => tracing::warn!(error = %e, "files not seen flying into the drawer"),
        }
    }

    /// A frame of the flight: drawn, or over once every file rests in its row.
    pub(super) fn fly_frame(&mut self) {
        let Some(f) = &self.drawer.flying else { return };
        f._ticker.taken();
        let t = f.since.elapsed().as_secs_f32();
        if !self.drawer_open() || f.ways.iter().all(|(_, w)| t >= w.rests(&FLIGHT)) {
            // The rows draw their pictures first, so none is missing for a frame.
            let done = self.drawer.flying.take();
            self.drawer.arriving.clear();
            self.draw_drawer();
            drop(done);
        } else {
            self.draw_flying();
        }
        self.render_all(false);
    }

    fn draw_flying(&mut self) {
        let Some(mut f) = self.drawer.flying.take() else { return };
        let t = f.since.elapsed().as_secs_f32();
        let (w, h) = f.surface.size();
        let mut pictures = vec![Node::spacer(f.scale.0.recip() * w as f32, f.scale.0.recip() * h as f32)];
        // A layer's children are centred: their offsets are from its middle.
        let middle = (w as f32 / f.scale.0 / 2.0, h as f32 / f.scale.0 / 2.0);
        for (file, way) in f.ways.iter().rev() {
            // The row it lands in may have moved meanwhile (a first line came).
            let mut way = *way;
            if let Some((x, y)) = self.drawer_picture_at(file) {
                way.to = Point {
                    x: f.scale.dips(x - f.origin.0),
                    y: f.scale.dips(y - f.origin.1),
                };
            }
            // One that rests waits for the others in its place.
            let t = t.min(way.rests(&FLIGHT) - f32::EPSILON * 8.0);
            if let Some(s) = way.spot(t, DRAWER.picture, &FLIGHT) {
                pictures.push(
                    drawer_motion::picture(&self.drawer_item(file), s.size)
                        .turned(s.turn)
                        .offset(s.at.x - middle.0, s.at.y - middle.1),
                );
            }
        }
        let layout = kabuk_ui::node::layout(&Node::layer(pictures), Point::default(), &self.gpu.text);
        if let Err(e) = f
            .surface
            .render(&self.gpu, &layout, &self.look.palette, f.scale, (0.0, 0.0), None)
        {
            tracing::warn!(error = %e, "flying files not drawn");
        }
        self.drawer.flying = Some(f);
        let _ = self.gpu.commit();
    }

    /// The card of `files` under the mouse while they are dragged out; its window, to
    /// move with [`move_held`].
    pub(super) fn hold_files(&mut self, files: &[PathBuf]) -> Option<(Hwnd, Scale)> {
        let (_, scale) = self.drawer_monitor()?;
        let node = drawer_motion::held(
            &self.drawer_item(files.first()?),
            files.len(),
            self.look.style.text_scale,
            &TIP,
            &DRAWER,
        );
        let layout = kabuk_ui::node::layout(&node, Point::default(), &self.gpu.text);
        let (x, y) = drawer_motion::held_at(kabuk_win::input::cursor_pos()?, scale);
        let rect = PxRect {
            x,
            y,
            w: (layout.size.w * scale.0).ceil().max(1.0) as i32,
            h: (layout.size.h * scale.0).ceil().max(1.0) as i32,
        };
        let window = click_through(HELD_CLASS, rect)
            .map_err(|e| tracing::warn!(error = %e, "the dragged files not shown"))
            .ok()?;
        let mut surface = WindowSurface::new(&self.gpu, window.hwnd().0 as isize, rect.w as u32, rect.h as u32)
            .map_err(|e| tracing::warn!(error = %e, "the dragged files not shown"))
            .ok()?;
        if let Err(e) = surface.render(&self.gpu, &layout, &self.look.palette, scale, (0.0, 0.0), None) {
            tracing::warn!(error = %e, "the dragged files not drawn");
        }
        let hwnd = window.hwnd();
        let shown = Shown::enter(
            &self.gpu,
            Some(surface),
            window,
            (TIP.entrance, scale),
            self.motion_level(),
        );
        let _ = self.gpu.commit();
        shown.window().show();
        self.drawer.held_card = Some(shown);
        Some((hwnd, scale))
    }
}

/// The held card follows the mouse at (x, y).
pub(super) fn move_held((card, scale): (Hwnd, Scale), x: i32, y: i32) {
    let (x, y) = drawer_motion::held_at((x, y), scale);
    kabuk_win::msgloop::move_topmost(card, x, y);
}
