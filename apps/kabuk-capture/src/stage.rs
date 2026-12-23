//! An ordinary window of the program (the editor, the player): its surface, the bars on
//! it, and the mouse and the keyboard on those.

use std::cell::RefCell;

use kabuk_ui::geom::Scale;
use kabuk_ui::render::{Item, WindowSurface};
use kabuk_win::msgloop::{self, msg, vk, Msg, PxRect, Window};
use kabuk_win::shell::Monitor;
use kabuk_win::uia::Container;

use crate::env::Env;
use crate::ui::Placed;

/// How much of the work area a window takes at most.
const MOST: f32 = 0.92;

pub struct Stage<A> {
    pub window: Window,
    surface: RefCell<WindowSurface>,
    pub bars: Vec<Placed<A>>,
    /// The bar and its control under the mouse, or reached with Tab.
    hover: Option<(usize, u32)>,
    by_keys: bool,
    pressed: Option<(usize, u32)>,
    pub size: (i32, i32),
    pub scale: Scale,
}

/// What a message was to the bars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit<A> {
    /// Nothing: it is the window's own.
    Not,
    /// Theirs, and nothing changed.
    Held,
    Redraw,
    Do(A),
}

impl<A: Clone + PartialEq> Stage<A> {
    /// A window in the middle of `monitor` whose inside is `want` pixels, smaller when
    /// that does not fit and never smaller than `least` DIPs.
    pub fn open(
        env: &Env,
        class: &str,
        title: &str,
        monitor: &Monitor,
        (want, least): ((i32, i32), (f32, f32)),
        handler: impl Fn(Msg) -> Option<isize> + 'static,
    ) -> std::io::Result<Stage<A>> {
        let scale = Scale::from_dpi(monitor.dpi);
        let work = monitor.work_area;
        let fit = |want: i32, least: f32, room: i32| {
            let most = (room as f32 * MOST) as i32;
            want.max((least * scale.0) as i32).min(most)
        };
        let w = fit(want.0, least.0, work.right - work.left);
        let h = fit(want.1, least.1, work.bottom - work.top);
        let rect = PxRect {
            x: (work.left + work.right - w) / 2,
            y: (work.top + work.bottom - h) / 2,
            w,
            h,
        };
        let window = Window::app_window(class, title, rect, env.dark, handler)?;
        let size = window.client_size();
        let surface = WindowSurface::new(
            &env.gpu,
            window.hwnd().0 as isize,
            size.0.max(1) as u32,
            size.1.max(1) as u32,
        )
        .map_err(std::io::Error::other)?;
        kabuk_win::handover::take_drops(window.hwnd());
        Ok(Stage {
            window,
            surface: RefCell::new(surface),
            bars: Vec::new(),
            hover: None,
            by_keys: false,
            pressed: None,
            size,
            scale,
        })
    }

    pub fn hover(&self, bar: usize) -> Option<u32> {
        self.hover.filter(|h| h.0 == bar).map(|h| h.1)
    }

    pub fn holds(&self, p: (i32, i32)) -> bool {
        self.bars.iter().any(|b| b.holds(p))
    }

    /// The tip of the control under the mouse.
    pub fn tip(&self) -> Option<String> {
        let (bar, n) = self.hover?;
        self.bars.get(bar)?.controls.tip(n).map(str::to_string)
    }

    fn control(&self, p: (i32, i32)) -> Option<(usize, u32)> {
        let (i, b) = self.bars.iter().enumerate().rev().find(|(_, b)| b.holds(p))?;
        Some((i, b.hit(p)?))
    }

    /// Asks the bars first.
    pub fn on(&mut self, env: &Env, m: Msg) -> Hit<A> {
        let p = msg::point(m.lparam);
        match m.id {
            msg::SIZE => {
                self.size = self.window.client_size();
                let (w, h) = (self.size.0.max(1) as u32, self.size.1.max(1) as u32);
                if let Err(e) = self.surface.borrow_mut().resize(&env.gpu, w, h) {
                    tracing::warn!(error = %e, "window not resized");
                }
                Hit::Redraw
            }
            msg::DPICHANGED => {
                self.scale = Scale::from_dpi((m.wparam & 0xFFFF) as u32);
                Hit::Redraw
            }
            msg::MOUSEMOVE => {
                msgloop::track_mouse_leave(self.window.hwnd());
                let now = self.control(p);
                if now != self.hover && !(self.by_keys && now.is_none()) {
                    (self.hover, self.by_keys) = (now, false);
                    return Hit::Redraw;
                }
                if self.holds(p) {
                    Hit::Held
                } else {
                    Hit::Not
                }
            }
            msg::MOUSELEAVE if self.hover.is_some() => {
                self.hover = None;
                Hit::Redraw
            }
            msg::LBUTTONDOWN | msg::LBUTTONDBLCLK if self.holds(p) => {
                self.pressed = self.control(p);
                Hit::Held
            }
            msg::LBUTTONUP => match self.pressed.take() {
                Some(was) if self.control(p) == Some(was) => self.action(was),
                Some(_) => Hit::Held,
                None => Hit::Not,
            },
            _ => Hit::Not,
        }
    }

    fn action(&self, (bar, n): (usize, u32)) -> Hit<A> {
        let a = self.bars.get(bar).and_then(|b| b.controls.action(n));
        a.cloned().map_or(Hit::Held, Hit::Do)
    }

    /// Tab goes through the controls; Enter and Space press the one reached.
    pub fn key(&mut self, key: usize, shift: bool) -> Hit<A> {
        match (key, self.hover.filter(|_| self.by_keys)) {
            (vk::TAB, _) => {
                self.hover = next(&self.bars, self.hover, shift);
                self.by_keys = true;
                Hit::Redraw
            }
            (vk::RETURN | vk::SPACE, Some(at)) => self.action(at),
            (vk::ESCAPE, Some(_)) => {
                (self.hover, self.by_keys) = (None, false);
                Hit::Redraw
            }
            _ => Hit::Not,
        }
    }

    pub fn show(&self, env: &Env, items: &[Item]) {
        let drawn = self.surface.borrow_mut().draw_board(&env.gpu, items);
        if let Err(e) = drawn.and_then(|()| env.gpu.commit()) {
            tracing::warn!(error = %e, "window not drawn");
        }
        let parts = self.bars.iter().flat_map(Placed::parts).collect();
        self.window
            .set_accessible(Container::Panel, &env.tr("cap-title"), parts);
    }
}

/// The control after `at`, or before it, round and round.
pub fn next<A: Clone + PartialEq>(bars: &[Placed<A>], at: Option<(usize, u32)>, back: bool) -> Option<(usize, u32)> {
    let all: Vec<(usize, u32)> = bars
        .iter()
        .enumerate()
        .flat_map(|(i, b)| (0..b.controls.len()).map(move |n| (i, n)))
        .collect();
    let i = at.and_then(|at| all.iter().position(|a| *a == at));
    let i = match (i, back) {
        (Some(i), false) => (i + 1) % all.len(),
        (Some(i), true) => (i + all.len() - 1) % all.len(),
        (None, false) => 0,
        (None, true) => all.len().checked_sub(1)?,
    };
    all.get(i).copied()
}
