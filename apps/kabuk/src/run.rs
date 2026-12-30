//! Running the shell: single instance, state file, emergency hotkey and restore on
//! exit (M0), the bars (M1) and the window manager (M3) on top of this loop.

use std::sync::Arc;
#[cfg(feature = "integration")]
use std::time::Duration;
use std::time::Instant;

use kabuk_core::cli::Run;
use kabuk_core::config::{self, shortcut::EMERGENCY_CHORD, Config, LoadError};
use kabuk_core::instance::{exit, Instance};
use kabuk_core::paths::Paths;
use kabuk_core::state::{HiddenWindow, SharedStateFile, StateError, StateFile};
use kabuk_i18n::I18n;
use kabuk_win::handle::Waitable;
use kabuk_win::msgloop::{self, HotKey, MessageWindow, Wake, MSG_HOTKEY};
use kabuk_win::restore::{self, FileOutcome};
use kabuk_win::sync::{self, NamedEvent};
use kabuk_win::watch::DirWatch;
use kabuk_win::window::Hwnd;

use crate::bar::manager::BarManager;
use crate::wm::{self, Command, SharedState, WmHandle};

use crate::text;

/// Class of the shell's message window; its title is the instance id.
pub const WINDOW_CLASS: &str = "Kabuk.Shell";
const EMERGENCY_HOTKEY_ID: i32 = 1;
/// Exit code of a simulated crash (`--debug-crash-after-ms`).
#[cfg(feature = "integration")]
const DEBUG_CRASH_CODE: i32 = 99;
/// How many times, and how far apart, a starting shell looks again at an instance lock
/// held for a moment by someone looking at it.
const LOCK_TRIES: u32 = 10;
const LOCK_WAIT: std::time::Duration = std::time::Duration::from_millis(50);
/// How many times a starting shell looks again at an instance lock whose shell is no
/// longer recorded as running: a shell stopped and leaving, which Windows may take many
/// seconds to end (one minute of looks).
const LEAVING_TRIES: u32 = 1200;

/// Set when this shell asked for its own emergency stop (its hotkey, `kabuk msg restore`,
/// another shell taking the desk), not the watchdog or `kabuk --restore`.
static OWN_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Notes that this shell asks for its own emergency stop, before setting the event.
pub fn mark_own_stop() {
    OWN_STOP.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Whether the shell leaving with `code` restores the desktop itself. After an emergency
/// stop the watchdog (`watchdog_runs`) or `kabuk --restore` restores it once the shell is
/// gone, and gives the shell a second only: its own restore (two seconds with the
/// wallpaper and the cursors) kept it past that, to be ended from outside half way, and
/// Windows then took many seconds to let it go (found by the user: the setup's new Kabuk
/// found the old one still leaving). Only a shell that stopped itself with no watchdog
/// has nobody else to restore.
fn restores_itself(code: i32, watchdog_runs: impl FnOnce() -> bool) -> bool {
    code != exit::EMERGENCY || (OWN_STOP.load(std::sync::atomic::Ordering::SeqCst) && !watchdog_runs())
}

/// Looks again at a held instance lock (`lock`, then `acquire`, `wait` between looks)
/// until it is free: for a moment while a shell is recorded as running (`shell_alive`),
/// since the lock may be held for a moment by a restore or a check looking at it (found
/// by a test: a shell restarted by its watchdog took that for another shell and undid the
/// emergency stop meant for itself); for up to `LEAVING_TRIES` looks while none is, as a
/// shell that was stopped still holds it until Windows has ended it (found by the user:
/// the setup stopped the old Kabuk, whose leaving took many seconds, and the new one took
/// it for a running shell and left the desktop without a shell).
fn await_lock<L>(
    mut lock: std::io::Result<Option<L>>,
    mut acquire: impl FnMut() -> std::io::Result<Option<L>>,
    mut shell_alive: impl FnMut() -> bool,
    mut wait: impl FnMut(),
) -> std::io::Result<Option<L>> {
    let mut tries = 0;
    while matches!(lock, Ok(None)) && tries < LEAVING_TRIES && (tries < LOCK_TRIES || !shell_alive()) {
        wait();
        lock = acquire();
        tries += 1;
    }
    lock
}

pub fn main(options: Run) -> i32 {
    let Some(paths) = Paths::resolve(
        |k| std::env::var(k).ok(),
        options.common.config.clone(),
        options.common.state_dir.clone(),
    ) else {
        return exit::STARTUP_FAILED;
    };
    kabuk_win::system::settle_process();
    kabuk_core::logging::init(&paths.log_dir(), "kabuk");
    kabuk_core::logging::log_panics();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        restart = options.restart_count,
        took_over = options.took_over,
        state_dir = %paths.state_dir.display(),
        "starting"
    );
    let instance = Instance::for_state_dir(&paths.state_dir);

    // Never two shells on one desk (asked for by the user): one of another state
    // directory gives way, and so does this one's own when it is started again.
    kabuk_win::takeover::take_desk_from_others(&paths);
    let lock = sync::acquire_instance(&instance.shell_mutex());
    // Started while Kabuk ran (PLAN M19 U20): said once the bars are up.
    let mut took_over = options.took_over;
    if matches!(lock, Ok(None)) && kabuk_win::takeover::shell_running(&paths) {
        tracing::info!("another shell runs for this state directory; it gives way");
        kabuk_win::takeover::give_way(&paths);
        took_over = true;
    }
    let lock = await_lock(
        lock,
        || sync::acquire_instance(&instance.shell_mutex()),
        || kabuk_win::takeover::shell_running(&paths),
        || std::thread::sleep(LOCK_WAIT),
    );
    let lock = match lock {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            tracing::info!("another shell runs for this state directory");
            // The running one tells the user it runs already (PLAN M19 U20: this start
            // ended without a word).
            let told = crate::msg_cmd::tell_running(&paths, &[kabuk_core::ipc::STARTED_AGAIN.to_string()]);
            tracing::info!(told, "the running shell was told of this start");
            return exit::ALREADY_RUNNING;
        }
        Err(e) => {
            tracing::error!(error = %e, "single-instance mutex failed");
            return exit::STARTUP_FAILED;
        }
    };
    // This shell has the desk now; a shell starting later makes it give way.
    let _desk = kabuk_win::desk_owner::claim(&paths.state_dir)
        .map_err(|e| tracing::warn!(error = %e, "the desk not claimed"))
        .ok();
    let emergency = match NamedEvent::create_or_open(&instance.emergency_event()) {
        Ok(e) => e,
        Err(e) => {
            tracing::error!(error = %e, "emergency event failed");
            return exit::STARTUP_FAILED;
        }
    };
    if emergency.is_set() {
        tracing::info!("an emergency stop is in progress; not starting");
        return exit::EMERGENCY;
    }

    let config = load_config(&paths);
    let i18n = text::i18n_for(Some(&config));

    // Leftovers from a crash that no watchdog cleaned up.
    if let FileOutcome::Restored(report) = restore::restore_file(&paths.state_file()) {
        if report != restore::Report::default() {
            tracing::warn!(?report, "restored leftovers of a previous run");
        }
    }
    let state: SharedState = Arc::new(SharedStateFile::new(StateFile::fresh(&paths.state_file())));
    let result = state.update(|s| s.kabuk_pid = Some(std::process::id()));
    if let Err(e) = result {
        startup_failed(&i18n, &e);
        return exit::STARTUP_FAILED;
    }

    let handler_event = match NamedEvent::create_or_open(&instance.emergency_event()) {
        Ok(e) => e,
        Err(e) => {
            tracing::error!(error = %e, "emergency event failed");
            return exit::STARTUP_FAILED;
        }
    };
    let window = match MessageWindow::new(WINDOW_CLASS, instance.id(), move |m| {
        if m.id == MSG_HOTKEY && m.wparam == EMERGENCY_HOTKEY_ID as usize {
            tracing::warn!("emergency hotkey pressed");
            mark_own_stop();
            if let Err(e) = handler_event.set() {
                tracing::error!(error = %e, "could not signal the emergency stop");
            }
            return Some(0);
        }
        None
    }) {
        Ok(w) => w,
        Err(e) => {
            tracing::error!(error = %e, "message window failed");
            return exit::STARTUP_FAILED;
        }
    };
    let _hotkey = if options.no_hotkey {
        None
    } else {
        match HotKey::register(&window, EMERGENCY_HOTKEY_ID, EMERGENCY_CHORD) {
            Ok(h) => Some(h),
            Err(e) => {
                // Normal under the watchdog, which registers the hotkey first and handles
                // it; only a shell started on its own would be left without it.
                tracing::info!(error = %e, "emergency hotkey held already (the watchdog's when it started this shell)");
                None
            }
        }
    };

    #[cfg(feature = "integration")]
    debug_hide(&options, &mut wm::lock(&state));
    #[cfg(feature = "integration")]
    let deadline = options
        .debug
        .crash_after_ms
        .map(|ms| Instant::now() + Duration::from_millis(ms));
    #[cfg(not(feature = "integration"))]
    let deadline: Option<Instant> = None;
    // A restarted shell answers again, as one after a real hang would.
    #[cfg(feature = "integration")]
    let mut hang_at = options
        .debug
        .hang_after_ms
        .filter(|_| options.restart_count == 0)
        .map(|ms| Instant::now() + Duration::from_millis(ms));
    #[cfg(not(feature = "integration"))]
    let hang_at: Option<Instant> = None;

    let watch = config_watch(&paths);
    // Only a change of the file itself reloads, not one of its neighbours (the state
    // file sits in the same folder when tests or the user put them together).
    let read_config = || std::fs::read_to_string(&paths.config_file).ok();
    let mut seen = config::FileSeen::new(read_config());
    let started = Instant::now();
    let bars = if options.no_bar {
        None
    } else {
        match BarManager::new(
            config.clone(),
            paths.config_file.clone(),
            state.clone(),
            options.debug.app_mode_file.clone(),
            options.leave_explorer,
            options.manage_class.is_none() || options.debug.shortcuts,
            instance.id().to_string(),
        ) {
            Ok(m) => {
                if options.restart_count > 0 {
                    m.restarted();
                } else if took_over {
                    m.took_over();
                }
                Some(m)
            }
            Err(e) => {
                tracing::error!(error = %e, "bar unavailable");
                None
            }
        }
    };

    // After the bars, so the first layout already sees their reserved space.
    let manager = if options.no_wm {
        None
    } else {
        match WmHandle::start(wm::Options {
            config: config.clone(),
            config_file: paths.config_file.clone(),
            state: state.clone(),
            manage_class: options.manage_class.clone(),
            instance: instance.id().to_string(),
            shortcuts: options.manage_class.is_none() || options.debug.shortcuts,
        }) {
            Ok(w) => Some(w),
            Err(e) => {
                tracing::error!(error = %e, "window manager unavailable");
                None
            }
        }
    };
    // The bars meet the window manager late, after it published what it found (as a
    // slow start of its mouse hook let it once); their windows answer meanwhile.
    #[cfg(feature = "integration")]
    if let Some(ms) = options.debug.attach_wm_after_ms {
        let _ = msgloop::run_until(&[], Some(Duration::from_millis(ms)));
    }
    tracing::debug!(ms = started.elapsed().as_millis() as u64, "start: window manager up");
    if let (Some(b), Some(w)) = (&bars, &manager) {
        b.attach_wm(w.link());
        w.set_bar_window(b.control_window());
    }
    tracing::debug!(ms = started.elapsed().as_millis() as u64, "start: window manager met");
    // Last, so every command finds what it drives.
    let commands = crate::ipc::start(crate::ipc::Targets {
        wm: manager.as_ref().map(WmHandle::link),
        bar: bars.as_ref().and_then(BarManager::control_window),
        tray: bars.as_ref().and_then(BarManager::tray_list),
        drawer: bars.as_ref().and_then(BarManager::for_drawer),
        state: state.clone(),
        instance: instance.clone(),
        config_file: paths.config_file.clone(),
    })
    .map_err(|e| tracing::error!(error = %e, "command pipe unavailable"))
    .ok();
    tracing::debug!(ms = started.elapsed().as_millis() as u64, "start: commands open");

    let code = loop {
        let mut waits: Vec<&dyn Waitable> = vec![&emergency];
        if let Some(w) = &watch {
            waits.push(w);
        }
        let next = match (deadline, hang_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let timeout = next.map(|d| d.saturating_duration_since(Instant::now()));
        match msgloop::run_until(&waits, timeout) {
            Wake::Signalled(0) => {
                tracing::warn!("emergency stop");
                break exit::EMERGENCY;
            }
            Wake::Signalled(_) => {
                if let Some(w) = &watch {
                    if let Err(e) = w.rearm() {
                        tracing::error!(error = %e, "config watch lost");
                    }
                }
                if !seen.changed(read_config()) {
                    continue;
                }
                if let Some(b) = &bars {
                    b.config_file_changed();
                }
                if let Some(w) = &manager {
                    w.send(Command::ConfigChanged);
                }
            }
            Wake::Quit(_) => {
                tracing::info!("quit requested");
                break exit::OK;
            }
            Wake::Timeout => {
                // The hang's moment, when it comes before the crash's. The wait may end
                // a little early (whole milliseconds): then it goes on waiting.
                #[cfg(feature = "integration")]
                if let Some(at) = hang_at.filter(|at| deadline.is_none_or(|d| *at <= d)) {
                    if at <= Instant::now() {
                        hang_at = None;
                        if let Some(w) = &manager {
                            w.send(Command::DebugHang);
                        }
                    }
                    continue;
                }
                // Leave without restoring, exactly like a real crash.
                #[cfg(feature = "integration")]
                {
                    tracing::warn!("simulated crash");
                    std::process::exit(DEBUG_CRASH_CODE);
                }
                #[cfg(not(feature = "integration"))]
                break exit::OK;
            }
        }
    };
    // No more commands; then the window manager, so it does not react to the restore; the bars:
    // removing their AppBars gives the space back before work areas are restored.
    // Each step says how long it took: a stop that kept the shell for many seconds left
    // no trace of where (found by the user: the setup's new shell found the old one still
    // leaving).
    let stopping = Instant::now();
    let step = |what: &str, since: Instant| {
        tracing::info!(what, ms = since.elapsed().as_millis() as u64, "stopping");
        Instant::now()
    };
    drop(commands);
    let at = step("commands", stopping);
    drop(manager);
    let at = step("window manager", at);
    match bars {
        // Within the second an emergency stop gives (EMERGENCY_GRACE).
        Some(b) if code == exit::EMERGENCY => b.leave_now(),
        b => drop(b),
    }
    let at = step("bars", at);
    drop(window);
    drop(state);
    let at = if restores_itself(code, || {
        matches!(sync::acquire_instance(&instance.watchdog_mutex()), Ok(None))
    }) {
        restore::restore_file(&paths.state_file());
        step("restore", at)
    } else {
        at
    };
    if code == exit::EMERGENCY {
        restore::close_capture();
        step("screen capture", at);
    }
    drop(lock);
    tracing::info!(code, ms = stopping.elapsed().as_millis() as u64, "shell stopped");
    code
}

/// Watches the configuration's folder (created if missing) for live reload.
fn config_watch(paths: &Paths) -> Option<DirWatch> {
    let dir = paths.config_file.parent()?;
    if let Err(e) = std::fs::create_dir_all(dir) {
        tracing::warn!(error = %e, "config folder unavailable; no live reload");
        return None;
    }
    DirWatch::new(dir)
        .map_err(|e| tracing::warn!(error = %e, "config folder not watched; no live reload"))
        .ok()
}

fn load_config(paths: &Paths) -> Config {
    match config::load_file(&paths.config_file) {
        Ok(loaded) => {
            for w in &loaded.warnings {
                tracing::warn!(file = %paths.config_file.display(), "{w}");
            }
            loaded.config
        }
        Err(LoadError::Invalid(errors)) => {
            for e in &errors {
                tracing::error!(file = %paths.config_file.display(), "{e}");
            }
            tracing::error!("configuration rejected; using defaults");
            Config::default()
        }
        Err(e) => {
            tracing::error!(error = %e, "configuration unreadable; using defaults");
            Config::default()
        }
    }
}

fn startup_failed(i18n: &I18n, e: &StateError) {
    tracing::error!(error = %e, "state file unwritable");
    let path = match e {
        StateError::Io { path, .. } | StateError::Corrupt { path, .. } => path.display().to_string(),
    };
    kabuk_win::system::warning_box(
        &i18n.tr("startup-failed-title"),
        &i18n.tr_args("startup-failed-state", &[("path", path.into())]),
    );
}

/// Records a window in the state file, then hides it. If recording fails the window
/// stays visible (CONTRIBUTING.md safety rule 3).
#[cfg_attr(not(feature = "integration"), allow(dead_code))]
pub fn hide_tracked(state: &mut StateFile, hwnd: Hwnd) -> Result<(), StateError> {
    let Some(pid) = hwnd.pid() else {
        return Ok(());
    };
    state.add_hidden(HiddenWindow {
        hwnd: hwnd.0,
        pid,
        class: hwnd.class_name(),
        title: hwnd.title(),
    })?;
    hwnd.hide_async();
    Ok(())
}

/// `--debug-hide-title`: hide the test windows with that title, once (not after a restart).
#[cfg(feature = "integration")]
fn debug_hide(options: &Run, state: &mut StateFile) {
    let (Some(title), 0) = (&options.debug.hide_title, options.restart_count) else {
        return;
    };
    let class = options.manage_class.as_deref().unwrap_or("KabukTestWindow");
    for hwnd in kabuk_win::window::windows_of_class(class) {
        if hwnd.title() == *title {
            match hide_tracked(state, hwnd) {
                Ok(()) => tracing::info!(hwnd = hwnd.0, "debug: hid test window"),
                Err(e) => tracing::error!(error = %e, "debug: could not record window; left visible"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lock held for `held` looks, then free.
    fn freed_after(held: u32) -> impl FnMut() -> std::io::Result<Option<()>> {
        let mut looks = 0;
        move || {
            looks += 1;
            Ok((looks > held).then_some(()))
        }
    }

    #[test]
    fn a_shell_still_leaving_is_waited_for() {
        // Found by the user: the setup stopped 1.0.29, whose leaving took many seconds
        // after its pid was cleared, and 1.0.30 took its lock for a running shell and left.
        let mut waits = 0;
        let lock = await_lock(Ok(None), freed_after(LOCK_TRIES * 20), || false, || waits += 1);
        assert!(matches!(lock, Ok(Some(()))));
        assert_eq!(waits, LOCK_TRIES * 20 + 1);
    }

    #[test]
    fn a_running_shell_is_waited_for_only_a_moment() {
        let mut waits = 0;
        let lock = await_lock(Ok(None), freed_after(u32::MAX), || true, || waits += 1);
        assert!(matches!(lock, Ok(None)));
        assert_eq!(waits, LOCK_TRIES);
    }

    #[test]
    fn a_leaving_shell_is_not_waited_for_forever() {
        let mut waits = 0;
        let lock = await_lock(Ok(None), freed_after(u32::MAX), || false, || waits += 1);
        assert!(matches!(lock, Ok(None)));
        assert_eq!(waits, LEAVING_TRIES);
    }

    #[test]
    fn only_a_shell_that_stopped_itself_alone_restores_after_an_emergency() {
        // One test: the flag is the process's own.
        assert!(restores_itself(exit::OK, || panic!("not asked")));
        assert!(!restores_itself(exit::EMERGENCY, || false), "asked by --restore");
        mark_own_stop();
        assert!(restores_itself(exit::EMERGENCY, || false), "its own hotkey, alone");
        assert!(!restores_itself(exit::EMERGENCY, || true), "the watchdog restores");
        OWN_STOP.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn a_free_lock_is_taken_at_once() {
        let mut waits = 0;
        let lock = await_lock(Ok(Some(())), freed_after(u32::MAX), || true, || waits += 1);
        assert!(matches!(lock, Ok(Some(()))));
        assert_eq!(waits, 0);
    }
}
