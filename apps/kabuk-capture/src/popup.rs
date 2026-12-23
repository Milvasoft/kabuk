//! A small window that fits what is in it: the notice after a capture, the countdown,
//! the recording's bar. It does not take the keyboard when it appears, and no capture
//! shows it.

use kabuk_ui::geom::Scale;
use kabuk_ui::node::Node;
use kabuk_ui::render::WindowSurface;
use kabuk_win::msgloop::{self, msg, Msg, PxRect, Window};
use kabuk_win::shell::Monitor;
use kabuk_win::uia::Container;

use crate::env::Env;
use crate::ui::{Controls, Placed};

/// Where it stands: its size to its corner, in pixels of the desktop.
type Place = Box<dyn Fn((i32, i32)) -> (i32, i32)>;

const CLASS: &str = "Kabuk.Capture.Small";

pub struct Popup<A> {
    pub window: Window,
    surface: WindowSurface,
    placed: Option<Placed<A>>,
    hover: Option<u32>,
    pressed: Option<u32>,
    place: Place,
    rect: PxRect,
    scale: Scale,
    title: String,
    pub is_over: bool,
}

/// What a message did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out<A> {
    Nothing,
    /// It is to be drawn again.
    Redraw,
    Do(A),
}

impl<A: Clone + PartialEq> Popup<A> {
    pub fn open(
        env: &Env,
        title: String,
        monitor: &Monitor,
        place: impl Fn((i32, i32)) -> (i32, i32) + 'static,
        handler: impl Fn(Msg) -> Option<isize> + 'static,
    ) -> std::io::Result<Popup<A>> {
        let rect = PxRect {
            x: monitor.rect.left,
            y: monitor.rect.top,
            w: 1,
            h: 1,
        };
        let window = Window::input_surface(CLASS, &title, rect, handler)?;
        window.hide_from_captures();
        let surface = WindowSurface::new(&env.gpu, window.hwnd().0 as isize, 1, 1).map_err(std::io::Error::other)?;
        Ok(Popup {
            window,
            surface,
            placed: None,
            hover: None,
            pressed: None,
            place: Box::new(place),
            rect,
            scale: Scale::from_dpi(monitor.dpi),
            title,
            is_over: false,
        })
    }

    /// Draws what `build` makes, the window as large as that.
    pub fn draw(&mut self, env: &Env, build: impl FnOnce(&mut Controls<A>) -> Node) {
        let mut c = Controls::new(self.hover, env.text_scale);
        let node = build(&mut c);
        let placed = Placed::new(&env.gpu, c, &node, self.scale, |_| (0.0, 0.0));
        let r = placed.rect();
        let (w, h) = (r.w.ceil() as i32, r.h.ceil() as i32);
        let (x, y) = (self.place)((w, h));
        let rect = PxRect { x, y, w, h };
        if rect != self.rect {
            self.window.set_rect(rect);
            self.rect = rect;
        }
        let drawn = self
            .surface
            .resize(&env.gpu, w as u32, h as u32)
            .and_then(|()| self.surface.draw_board(&env.gpu, &[placed.item(&env.palette)]))
            .and_then(|()| env.gpu.commit());
        if let Err(e) = drawn {
            tracing::warn!(error = %e, "small window not drawn");
        }
        self.window
            .set_accessible(Container::Panel, &self.title, placed.parts());
        self.placed = Some(placed);
    }

    pub fn on(&mut self, m: Msg) -> Out<A> {
        let Some(placed) = &self.placed else {
            return Out::Nothing;
        };
        let at = placed.hit(msg::point(m.lparam));
        match m.id {
            msg::MOUSEMOVE => {
                let was = (self.is_over, self.hover);
                (self.is_over, self.hover) = (true, at);
                msgloop::track_mouse_leave(self.window.hwnd());
                if was == (true, at) {
                    Out::Nothing
                } else {
                    Out::Redraw
                }
            }
            msg::MOUSELEAVE => {
                (self.is_over, self.hover) = (false, None);
                Out::Redraw
            }
            msg::LBUTTONDOWN | msg::LBUTTONDBLCLK => {
                self.pressed = at;
                Out::Nothing
            }
            msg::LBUTTONUP => match self.pressed.take().filter(|p| Some(*p) == at) {
                Some(n) => placed.controls.action(n).cloned().map_or(Out::Nothing, Out::Do),
                None => Out::Nothing,
            },
            _ => Out::Nothing,
        }
    }
}
