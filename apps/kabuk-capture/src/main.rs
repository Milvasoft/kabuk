//! `kabuk-capture`: Kabuk's screenshots and screen recordings (PLAN M24, DECISIONS D113).
//! A program of its own, started by the shell for each capture: it costs nothing while
//! it is not used, and a fault in it leaves the shell alone.

#![windows_subsystem = "windows"]

mod app;
mod args;
mod editor;
mod env;
mod found;
mod keep;
mod last;
mod notice;
mod overlay;
mod paint;
mod player;
mod popup;
mod recorder;
mod rule;
mod screen;
mod scroll;
mod stage;
mod timeline;
mod toolbar;
mod typing;
mod ui;

use std::path::Path;

use kabuk_core::paths::Paths;
use kabuk_win::handle::Waitable;
use kabuk_win::msgloop::{run_until, Wake};
use kabuk_win::watch::DirWatch;

use crate::app::{App, News};
use crate::env::Env;

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let args = match args::parse(&raw) {
        Ok(a) => a,
        Err(e) => {
            kabuk_win::system::warning_box("Kabuk", &e);
            std::process::exit(2);
        }
    };
    let var = |k: &str| std::env::var(k).ok();
    let paths = Paths::resolve(var, args.config.clone(), args.state_dir.clone());
    if let Some(p) = &paths {
        kabuk_core::logging::init(&p.log_dir(), "kabuk-capture");
    }
    kabuk_win::system::com_init();
    kabuk_win::system::keep_mta();
    std::thread::spawn(keep::tidy);
    let config = paths
        .as_ref()
        .and_then(|p| kabuk_core::config::load_file(&p.config_file).ok())
        .map(|l| l.config)
        .unwrap_or_default();
    let mut passed = Vec::new();
    for (name, value) in [("--config", &args.config), ("--state-dir", &args.state_dir)] {
        if let Some(v) = value {
            passed.extend([name.to_string(), v.display().to_string()]);
        }
    }
    // The screen stands still from here on; the rest gets ready meanwhile.
    let still =
        matches!(args.task, args::Task::Capture { delay: 0, .. }).then(|| screen::Still::take(config.capture.hdr));
    let file = paths.as_ref().map(|p| p.config_file.clone());
    // Another look chosen meanwhile changes the windows that are open.
    let mut watch = file.as_deref().and_then(Path::parent).and_then(|dir| {
        DirWatch::new(dir)
            .map_err(|e| tracing::warn!(error = %e, "settings not watched"))
            .ok()
    });
    let started = Env::new(config, file, passed)
        .map_err(std::io::Error::other)
        .and_then(|env| App::start(env, paths.map(|p| p.state_dir), args.task, still));
    match started {
        Ok(app) => loop {
            let waits: Vec<&dyn Waitable> = watch.iter().map(|w| w as &dyn Waitable).collect();
            if !matches!(run_until(&waits, None), Wake::Signalled(_)) {
                break;
            }
            if let Some(Err(e)) = watch.as_ref().map(DirWatch::rearm) {
                tracing::warn!(error = %e, "settings no longer watched");
                watch = None;
            }
            app.borrow().post.send(News::Look);
        },
        Err(e) => {
            tracing::error!(error = %e, "capture not started");
            std::process::exit(1);
        }
    }
}
