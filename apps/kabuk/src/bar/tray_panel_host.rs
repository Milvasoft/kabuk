//! The tray's overflow panel on the bar thread (DECISIONS D26): opened from the bar's
//! overflow button, it shows the tray icons that do not fit on the bar; their clicks reach
//! the programs as on the bar. It closes when it loses the keyboard (a click elsewhere)
//! and on Esc. After a click on one of its icons it stays while that program shows its
//! menu or its windows, and closes once another program, the desktop or a taskbar comes
//! to the front, or the bar is clicked (asked for by the user: it closed as the menu
//! opened, and as the program opened). The keyboard moves over its icons as in every popup, by rows and
//! columns ([`crate::bar::popup_keys::step_grid`]), Enter or Space clicks the one
//! selected and the menu key or Shift+F10 right-clicks it (PLAN M19 U10): its program
//! gets the same messages as from the mouse.

use kabuk_core::tray::Click;
use kabuk_ui::geom::{Point, Scale};
use kabuk_ui::node::Layout;
use kabuk_ui::render::WindowSurface;
use kabuk_win::msgloop::{self, msg, vk, Msg, PxRect, Window};

use super::motion_host::Shown;
use super::tooltip::{self, TIP};
use super::view::hit;
use super::Shared;
use crate::bar::popup_keys::{self, Step};
use crate::bar::tray_panel;

const PANEL_CLASS: &str = "Kabuk.TrayPanel";
/// Integration tests open (`wparam` 1) the panel without taking the keyboard, or close
/// it (0).
pub const MSG_TEST_TRAY_PANEL: u32 = msg::APP + 26;
/// Integration tests click (`lparam` 0 left, 1 right) the panel icon owned by window
/// `wparam`, as a click on the panel would.
pub const MSG_TEST_TRAY_PANEL_CLICK: u32 = msg::APP + 27;
/// Integration tests: window `wparam` came to the front, as Windows' foreground event
/// tells the bar (a test cannot put another program's window in front).
pub const MSG_TEST_FOREGROUND: u32 = msg::APP + 52;

pub(super) struct TrayPanel {
    shown: Shown,
    layout: Layout,
    scale: Scale,
    bar: usize,
    /// The process of the icon clicked last: its menu or windows in front keep the panel;
    /// anything else in front closes it.
    held_for: Option<u32>,
    /// The icon the keyboard is on.
    selected: Option<u32>,
}

/// Whether the panel held for process `owner` stays with the window of process `fg_pid`
/// in front: the program's own menus and windows keep it; another program, or the
/// desktop and the taskbars (Explorer's, though Explorer may own the icon), close it.
fn keeps_panel(owner: u32, fg_pid: Option<u32>, fg_shell: bool) -> bool {
    fg_pid == Some(owner) && !fg_shell
}

impl Shared {
    /// The tray icons beyond `bar.tray_shown`: (index among all shown icons, picture).
    fn hidden_tray(&self) -> Vec<(usize, u64)> {
        let shown = usize::try_from(self.config().bar.tray_shown).unwrap_or(usize::MAX);
        self.tray
            .visible()
            .enumerate()
            .skip(shown)
            .map(|(i, icon)| (i, icon.icon))
            .collect()
    }

    pub(super) fn toggle_tray_panel(&mut self, bar: usize) {
        if self.tray_panel.is_some() {
            self.close_tray_panel();
        } else {
            self.open_tray_panel(bar, true);
        }
    }

    pub(super) fn close_tray_panel(&mut self) {
        if self.tray_panel.take().is_some() {
            tracing::debug!("tray panel closed");
        }
    }

    pub(super) fn open_tray_panel(&mut self, bar: usize, activate: bool) {
        self.hide_tooltip();
        self.close_drawer();
        self.close_app_menu();
        self.close_power_menu();
        self.close_volume_panel();
        self.close_quick_panel();
        self.close_calendar_panel();
        self.close_privacy_panel();
        self.close_keyboard_panel();
        self.close_network_panel();
        let weak = self.me.clone();
        // Drawn again while open: it does not enter again, and keeps the program it is held for.
        let mut held_for = None;
        let mut selected = None;
        // Open already: drawn again in place (`Ok`), else a new window (`Err`).
        let held = match self.tray_panel.take() {
            Some(p) => {
                held_for = p.held_for;
                selected = p.selected;
                Ok(p.shown)
            }
            None => match Window::input_surface(PANEL_CLASS, "", PxRect::default(), move |m| {
                let rc = weak.upgrade()?;
                let mut s = rc.try_borrow_mut().ok()?;
                s.on_tray_panel(m)
            }) {
                Ok(w) => Err(w),
                Err(e) => {
                    tracing::warn!(error = %e, "tray panel window failed");
                    return;
                }
            },
        };
        let Some(b) = self.bars.get(bar) else { return };
        let scale = b.scale;
        let images: Vec<u64> = self.hidden_tray().into_iter().map(|(_, k)| k).collect();
        let Some(layout) = self.tray_panel_layout(&images, selected) else {
            return;
        };
        let size = (
            (layout.size.w * scale.0).ceil() as i32,
            (layout.size.h * scale.0).ceil() as i32,
        );
        let button = self.hit_rect(bar, hit::TRAY_MORE, 0).unwrap_or(b.rect);
        let rect = tooltip::place(
            b.edge,
            b.rect,
            button,
            size,
            scale.px(TIP.gap),
            super::px_rect(b.monitor.rect),
        );
        let shown = match held {
            Ok(mut shown) => {
                shown.redraw(&self.gpu, rect, &layout, &self.look.palette, scale);
                shown
            }
            Err(window) => {
                window.set_rect(rect);
                let mut surface = WindowSurface::new(&self.gpu, window.hwnd().0 as isize, rect.w as u32, rect.h as u32)
                    .map_err(|e| tracing::warn!(error = %e, "tray panel surface failed"))
                    .ok();
                if let Some(s) = surface.as_mut() {
                    if let Err(e) = s.render(&self.gpu, &layout, &self.look.palette, scale, (0.0, 0.0), None) {
                        tracing::warn!(error = %e, "tray panel not drawn");
                    }
                }
                {
                    let level = self.motion_level();
                    Shown::enter(&self.gpu, surface, window, (TIP.entrance, scale), level).cascade(
                        &self.gpu,
                        &layout,
                        &self.look.palette,
                        level,
                    )
                }
            }
        };
        self.tell_tray_panel(&shown, (&layout, scale), selected);
        let _ = self.gpu.commit();
        if activate {
            shown.window().activate();
        } else {
            shown.window().show();
        }
        tracing::info!(icons = images.len(), "tray panel opened");
        self.tray_panel = Some(TrayPanel {
            shown,
            layout,
            scale,
            bar,
            held_for,
            selected,
        });
    }

    /// Tells screen readers its icons, each by its program's tip (D97).
    fn tell_tray_panel(&self, shown: &Shown, drawn: (&Layout, Scale), selected: Option<u32>) {
        let hidden = self.hidden_tray();
        let tip = |v: u32, _: &str| {
            let (at, _) = *hidden.get(usize::try_from(v).ok()?)?;
            let tip = self.tray.visible().nth(at)?.tip.clone();
            Some(if tip.trim().is_empty() {
                self.i18n.tr("mod-tray")
            } else {
                tip
            })
        };
        super::access_host::tell_panel(shown, &self.i18n.tr("mod-tray"), drawn, tray_panel::HIT, selected, tip);
    }

    /// The panel of icons `images` laid out with icon `selected` drawn selected; `None`
    /// without icons.
    fn tray_panel_layout(&self, images: &[u64], selected: Option<u32>) -> Option<Layout> {
        let node = tray_panel::view(images, self.look.style.tray_icon, self.look.style.tray_gap, &TIP)?;
        let node = popup_keys::marked(node, tray_panel::HIT, selected, &TIP);
        Some(kabuk_ui::node::layout(&node, Point::default(), &self.gpu.text))
    }

    /// A key on the panel: the selection moves over the icons, Enter or Space clicks one
    /// as the mouse does, at its middle.
    fn tray_panel_key(&mut self, key: popup_keys::Key) {
        let Some(p) = self.tray_panel.as_ref() else { return };
        let entries = popup_keys::entries(&p.layout, tray_panel::HIT);
        match popup_keys::step_grid(&entries, tray_panel::COLUMNS, p.selected, key) {
            Step::Select(i) => {
                let images: Vec<u64> = self.hidden_tray().into_iter().map(|(_, k)| k).collect();
                let Some(layout) = self.tray_panel_layout(&images, Some(i)) else {
                    return;
                };
                let Some(p) = self.tray_panel.as_mut() else { return };
                p.shown.repaint(&self.gpu, &layout, &self.look.palette, p.scale);
                let _ = self.gpu.commit();
                let Some(p) = self.tray_panel.as_ref() else { return };
                self.tell_tray_panel(&p.shown, (&layout, p.scale), Some(i));
                let Some(p) = self.tray_panel.as_mut() else { return };
                p.layout = layout;
                p.selected = Some(i);
                let owner = self
                    .hidden_tray()
                    .get(usize::try_from(i).unwrap_or(usize::MAX))
                    .and_then(|(at, _)| self.tray.visible().nth(*at))
                    .map(|icon| icon.hwnd);
                tracing::debug!(icon = i, owner, "tray panel icon selected");
            }
            Step::Activate(i) => self.tray_panel_press(i, Click::Left),
            Step::Same | Step::Adjust(..) => {}
        }
    }

    /// Icon `i` of the panel clicked from the keyboard (`click`: Enter's left click, the
    /// menu key's right one), at its middle, as the mouse would.
    fn tray_panel_press(&mut self, i: u32, click: Click) {
        let Some(p) = self.tray_panel.as_ref() else { return };
        let Some((cell, _)) = p
            .layout
            .hits
            .iter()
            .find(|(_, h)| h.module == tray_panel::HIT && h.value == i)
        else {
            return;
        };
        let (x, y) = (p.scale.px(cell.x + cell.w / 2.0), p.scale.px(cell.y + cell.h / 2.0));
        let origin = kabuk_win::window::Hwnd(p.shown.window().hwnd().0).window_rect();
        let (sx, sy) = origin.map_or((x, y), |r| (r.left + x, r.top + y));
        tracing::info!(icon = i, ?click, "tray panel icon pressed from the keyboard");
        self.panel_click(usize::try_from(i).unwrap_or(usize::MAX), click, sx, sy);
    }

    /// The tray changed while the panel is open: draw it again (or close it, empty).
    pub(super) fn refresh_tray_panel(&mut self) {
        let Some(bar) = self.tray_panel.as_ref().map(|p| p.bar) else {
            return;
        };
        if self.hidden_tray().is_empty() {
            self.close_tray_panel();
        } else {
            self.open_tray_panel(bar, false);
        }
    }

    /// Clicks icon `i` of the panel (by its place in the panel) at screen point (x, y).
    fn panel_click(&mut self, i: usize, click: Click, x: i32, y: i32) {
        let Some(&(index, _)) = self.hidden_tray().get(i) else {
            return;
        };
        // The program's menu or window opens over the panel, which stays.
        let owner = self
            .tray
            .visible()
            .nth(index)
            .and_then(|icon| kabuk_win::window::Hwnd(icon.hwnd).pid());
        if let Some(p) = self.tray_panel.as_mut() {
            p.held_for = owner;
        }
        tracing::debug!(owner, ?click, "tray panel kept for the program");
        self.tray_click(index, click, x, y);
    }

    /// Another window came to the front: after a click on one of its icons the panel
    /// stays for that program, and closes for anything else (`keeps_panel`).
    pub(super) fn tray_panel_foreground(&mut self, fg: Option<kabuk_win::window::Hwnd>) {
        let Some(owner) = self.tray_panel.as_ref().and_then(|p| p.held_for) else {
            return;
        };
        if !keeps_panel(owner, fg.and_then(|h| h.pid()), fg.is_some_and(|h| h.is_shell())) {
            self.close_tray_panel();
        }
    }

    pub(super) fn on_tray_panel(&mut self, m: Msg) -> Option<isize> {
        let click = match m.id {
            msg::LBUTTONUP => Click::Left,
            msg::RBUTTONUP => Click::Right,
            msg::LBUTTONDBLCLK => Click::Double,
            msg::KEYDOWN if m.wparam == vk::ESCAPE => {
                self.close_tray_panel();
                return Some(0);
            }
            msg::KEYDOWN => {
                let key = popup_keys::Key::of(m.wparam, msgloop::shift_held(), false)?;
                self.tray_panel_key(key);
                return Some(0);
            }
            // The menu key or Shift+F10: the selected icon's menu, as a right click.
            msg::CONTEXTMENU if msg::by_keyboard(m.lparam) => {
                if let Some(i) = self.tray_panel.as_ref().and_then(|p| p.selected) {
                    self.tray_panel_press(i, Click::Right);
                }
                return Some(0);
            }
            msg::ACTIVATE => {
                // Held for a clicked icon's program, the foreground decides instead.
                let held = self.tray_panel.as_ref().is_some_and(|p| p.held_for.is_some());
                if (m.wparam & 0xFFFF) == msg::WA_INACTIVE && !held {
                    self.close_tray_panel();
                }
                return None;
            }
            _ => return None,
        };
        let p = self.tray_panel.as_ref()?;
        let (x, y) = msg::point(m.lparam);
        let at = Point {
            x: p.scale.dips(x),
            y: p.scale.dips(y),
        };
        let i = p.layout.hit_test(at).filter(|h| h.module == tray_panel::HIT)?.value as usize;
        let origin = kabuk_win::window::Hwnd(p.shown.window().hwnd().0).window_rect();
        let (sx, sy) = origin.map_or((x, y), |r| (r.left + x, r.top + y));
        self.panel_click(i, click, sx, sy);
        Some(0)
    }

    /// Integration tests: the panel icon owned by `owner`.
    #[cfg(feature = "integration")]
    pub(super) fn test_panel_click(&mut self, owner: u64, click: Click) {
        let hidden = self.hidden_tray();
        let found = hidden
            .iter()
            .position(|(index, _)| self.tray.visible().nth(*index).is_some_and(|icon| icon.hwnd == owner));
        if let Some(i) = found {
            self.panel_click(i, click, 0, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::keeps_panel;

    /// Asked for by the user: after a click on a panel icon, left or right, the panel
    /// stays until a click elsewhere.
    #[test]
    fn the_panel_stays_for_its_program_and_closes_for_anything_else() {
        // The program's own menu or window in front.
        assert!(keeps_panel(42, Some(42), false));
        // Another program, or nothing, in front.
        assert!(!keeps_panel(42, Some(7), false));
        assert!(!keeps_panel(42, None, false));
        // The desktop clicked, though Explorer owns the icon (Bluetooth, eject).
        assert!(!keeps_panel(42, Some(42), true));
    }
}
