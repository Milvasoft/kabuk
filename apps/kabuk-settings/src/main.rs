//! `kabuk-settings.exe`: the settings screen of the design page in a WebView2 window
//! (DECISIONS D3). It runs only while open; every change goes to `kabuk.toml`, which the
//! running shell applies live.

#![windows_subsystem = "windows"]

mod bridge;
mod create;
mod gallery;
mod plugins_page;
mod resources;

use kabuk_core::instance::Instance;
use kabuk_core::paths::Paths;
use kabuk_core::state::Rect;

/// The window's size before the user resizes it (the design's 1200 × 740 screen).
const SIZE: (i32, i32) = (1200, 740);

/// The introduction's page (DECISIONS D116), and the most of the monitor its window takes.
const INTRODUCTION: &str = "welcome";
const MOST_OF_MONITOR: f32 = 0.92;

/// The introduction's window: in the middle of `area`, [`SIZE`] at `dpi`, smaller where the
/// monitor is.
fn introduction_place(area: Rect, dpi: u32) -> Rect {
    let fit = |dips: i32, room: i32| {
        let wanted = dips as f32 * dpi as f32 / 96.0;
        wanted.min(room as f32 * MOST_OF_MONITOR).round() as i32
    };
    let (room_w, room_h) = (area.right - area.left, area.bottom - area.top);
    let (w, h) = (fit(SIZE.0, room_w), fit(SIZE.1, room_h));
    let (left, top) = (area.left + (room_w - w) / 2, area.top + (room_h - h) / 2);
    Rect {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

/// `--config <file>` and `--state-dir <dir>`, as kabuk.exe passes its own.
fn arg(name: &str) -> Option<std::path::PathBuf> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from)
}

fn main() {
    let Some(paths) = Paths::resolve(|k| std::env::var(k).ok(), arg("--config"), arg("--state-dir")) else {
        std::process::exit(kabuk_core::instance::exit::STARTUP_FAILED);
    };
    // One settings window per Kabuk instance: a second start brings the first to the front.
    let class = kabuk_win::window::settings_class(Instance::for_state_dir(&paths.state_dir).id());
    // `--module <page>`: the page to open at, as the capture program asks for its own.
    let page = arg("--module")
        .and_then(|p| p.to_str().map(str::to_owned))
        .filter(|p| kabuk_win::webview::is_page_name(p));
    if let Some(open) = kabuk_win::window::windows_of_class(&class).first() {
        if let Some(p) = &page {
            kabuk_win::webview::ask_page(*open, p);
        }
        open.focus();
        return;
    }
    kabuk_win::system::settle_process();
    kabuk_core::logging::init(&paths.log_dir(), "settings");
    kabuk_win::system::com_init();
    let poster = kabuk_win::webview::Poster::default();
    let outbox = {
        let p = poster.clone();
        std::sync::Arc::new(move |text: String| p.post(text))
    };
    let bridge = bridge::Bridge {
        config_file: paths.config_file.clone(),
        state_dir: paths.state_dir.clone(),
        instance: Instance::for_state_dir(&paths.state_dir),
        outbox,
        creator: create::Creator::default(),
        capture: std::sync::Mutex::new(None),
        test_input: false,
        pending_import: std::sync::Mutex::new(None),
        plugins: Default::default(),
    };
    let i18n = kabuk_win::system::i18n(Some(&bridge.state_config()));
    let data = paths.state_dir.join("webview");
    let window = kabuk_win::webview::open(
        &class,
        &i18n.tr("set-brand"),
        SIZE,
        &data,
        resources::get,
        move |m| bridge.handle(m),
        &poster,
    );
    let window = match window {
        Ok(w) => w,
        Err(e) => {
            tracing::error!(error = %e, "settings window unavailable");
            std::process::exit(kabuk_core::instance::exit::STARTUP_FAILED);
        }
    };
    if page.as_deref() == Some(INTRODUCTION) {
        // Not a tile among the windows already open: it cannot be resized, so it floats.
        window.hwnd().set_resizable(false);
        if let Some(m) = kabuk_win::shell::monitors().first() {
            window.hwnd().place_frame_async(introduction_place(m.work_area, m.dpi));
        }
    }
    let start = page.map_or("index.html".to_owned(), |p| format!("index.html#{p}"));
    if let Err(e) = window.navigate(&start) {
        tracing::error!(error = %e, "settings page not loaded");
    }
    std::process::exit(window.run());
}

#[cfg(test)]
mod tests {
    //! Edge cases: a scaled monitor, one left of the main one, one smaller than the window.
    use super::*;

    #[test]
    fn the_introduction_is_in_the_middle_at_the_monitors_scale() {
        let area = |left, top, right, bottom| Rect {
            left,
            top,
            right,
            bottom,
        };
        assert_eq!(
            introduction_place(area(0, 63, 2560, 1440), 144),
            area(380, 196, 2180, 1306)
        );
        assert_eq!(
            introduction_place(area(-1920, 40, 0, 1080), 96),
            area(-1560, 190, -360, 930)
        );
        let small = introduction_place(area(0, 0, 1000, 600), 96);
        assert_eq!(small, area(40, 24, 960, 576));
    }
}
