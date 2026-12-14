//! Screen readers on the bar thread (DECISIONS D97): after each drawing, a bar, the
//! launcher or a popup hands its window the parts a screen reader names, from
//! [`crate::bar::access`] with what the bar knows of each module.

use kabuk_ui::geom::{Point, Scale};
use kabuk_ui::node::Layout;
use kabuk_win::uia::{Container, Part};

use super::view::{hit, BarData};
use super::Shared;
use crate::bar::access::{self, Said};

impl Shared {
    /// The parts of a bar showing `data`, drawn as `layout` at `origin`.
    pub(super) fn bar_parts(&self, layout: &Layout, origin: Point, scale: Scale, data: &BarData) -> Vec<Part> {
        let mut parts = access::bar_parts(layout, origin, scale, |d| {
            let said = self.module_said(d.hit.module, d.hit.value, data);
            access::bar_name(&self.i18n, (d.hit.module, d.hit.value), &d.text, said)
        });
        // The part the keyboard is on (Win+B; PLAN M19 U10) holds it for screen readers.
        let on = data
            .keyboard_on
            .map(|(module, value)| kabuk_win::uia::part_id(module, value));
        for p in &mut parts {
            p.focused = Some(p.id) == on;
        }
        parts
    }

    /// Figure `which` of the bar's system figures, written as the bar writes it.
    fn figure(&self, which: u32, data: &BarData) -> Option<String> {
        let i18n = &self.i18n;
        match which {
            hit::STAT_CPU => data
                .cpu
                .map(|c| i18n.tr_args("bar-percent", &[("value", c.to_string().into())])),
            hit::STAT_RAM => data
                .ram_gb
                .map(|r| i18n.tr_args("bar-ram", &[("value", i18n.decimal(r, 2).into())])),
            hit::STAT_GPU => data
                .gpu_c
                .map(|g| i18n.tr_args("bar-temp", &[("value", g.to_string().into())])),
            hit::STAT_NET => data
                .net_mbs
                .map(|n| i18n.tr_args("bar-net-rate", &[("value", i18n.decimal(n, 2).into())])),
            _ => None,
        }
    }

    /// What the bar knows of module `module` (`value`) besides the words it draws.
    fn module_said(&self, module: &str, value: u32, data: &BarData) -> Said {
        let i = usize::try_from(value).unwrap_or(usize::MAX);
        let own = match module {
            hit::VOLUME => data.volume.as_ref().map(|v| {
                self.i18n
                    .tr_args("bar-percent", &[("value", v.percent.to_string().into())])
            }),
            hit::STATS => self.figure(value, data),
            hit::APP => self.apps.list.get(i).map(|a| self.app_name(a)),
            hit::DRAWER => (data.drawer.count > 0).then(|| data.drawer.count.to_string()),
            hit::TRAY => self.tray.visible().nth(i).map(|icon| icon.tip.clone()),
            hit::LAYOUT => Some(
                self.i18n
                    .tr(if data.floating_layout { "t-float-on" } else { "t-tiled" }),
            ),
            // The language's whole name once its panel listed them, else its short code
            // (the tooltip asks Windows for every language: not on each drawing).
            hit::KEYBOARD => self
                .input_langs
                .as_ref()
                .and_then(|all| all.get(kabuk_win::input_lang::in_front(all)?))
                .map(|l| l.name.clone())
                .or_else(|| data.keyboard.clone()),
            _ => None,
        };
        // A figure's tooltip repeats its label; the keyboard's asks Windows for every
        // language (not on each drawing).
        let tip = if module == hit::KEYBOARD || module == hit::STATS {
            None
        } else {
            self.module_tip(module, value)
        };
        Said { tip, own }
    }
}

/// Tells screen readers what popup `shown` shows: a `container` named `name` holding the
/// regions of `module` of `layout` (drawn at `scale`) as `role`s, each named by `name_of`
/// (its value and its words; `None` leaves it out), the one valued `selected` holding
/// the keyboard.
pub(super) fn tell_popup(
    shown: &super::motion_host::Shown,
    (container, name): (Container, &str),
    (layout, scale): (&Layout, Scale),
    (module, role): (&str, kabuk_win::uia::Role),
    selected: Option<u32>,
    name_of: impl Fn(u32, &str) -> Option<String>,
) {
    let parts = access::popup_parts(layout, scale, (module, role), selected, name_of);
    shown.window().set_accessible(container, name, parts);
}

/// Tells screen readers notice `words` (PLAN M19 U17): its window holds them to read,
/// and they are said aloud at once, as Windows' own notifications are.
pub(super) fn tell_notice(shown: &super::motion_host::Shown, name: &str, words: &str) {
    let size = shown
        .surface()
        .map(kabuk_ui::render::WindowSurface::size)
        .unwrap_or_default();
    shown
        .window()
        .set_accessible(Container::Panel, name, vec![access::notice_part(words, size)]);
    shown.window().announce(words);
}

/// [`tell_popup`] for a menu named `name`: its entries of `module` are menu items named
/// by their words.
pub(super) fn tell_menu(
    shown: &super::motion_host::Shown,
    name: &str,
    drawn: (&Layout, Scale),
    module: &str,
    selected: Option<u32>,
) {
    tell_popup(
        shown,
        (Container::Menu, name),
        drawn,
        (module, kabuk_win::uia::Role::MenuItem),
        selected,
        access::words,
    );
}

/// [`tell_panel`] for a panel with levels (the volume's, the quick settings'): `level`
/// gives the percent drawn on the level valued `v` (a slider a key moves a wheel notch's
/// step, PLAN M19 U17), `None` for the other entries.
pub(super) fn tell_levels(
    shown: &super::motion_host::Shown,
    name: &str,
    (layout, scale): (&Layout, Scale),
    module: &str,
    selected: Option<u32>,
    (name_of, level): (impl Fn(u32, &str) -> Option<String>, impl Fn(u32) -> Option<u32>),
) {
    let parts = access::popup_levels(
        layout,
        scale,
        (module, kabuk_win::uia::Role::Button),
        selected,
        name_of,
        |v| level(v).map(|p| access::level_range(p, super::VOLUME_STEP)),
    );
    shown.window().set_accessible(Container::Panel, name, parts);
}

/// The level a screen reader's SetValue `m` asks of `module`'s level in `layout` (its
/// value there, and the percent), when `m` is one ([`kabuk_win::uia::set_value_message`]).
pub(super) fn level_asked(m: kabuk_win::msgloop::Msg, layout: &Layout, module: &str) -> Option<(u32, u32)> {
    if m.id != kabuk_win::uia::set_value_message() {
        return None;
    }
    let v = access::region_of(layout, module, m.wparam as u64)?;
    Some((v, u32::try_from(m.lparam).ok()?))
}

/// [`tell_popup`] for a panel named `name`: its entries of `module` are buttons named by
/// `name_of`.
pub(super) fn tell_panel(
    shown: &super::motion_host::Shown,
    name: &str,
    drawn: (&Layout, Scale),
    module: &str,
    selected: Option<u32>,
    name_of: impl Fn(u32, &str) -> Option<String>,
) {
    tell_popup(
        shown,
        (Container::Panel, name),
        drawn,
        (module, kabuk_win::uia::Role::Button),
        selected,
        name_of,
    );
}
