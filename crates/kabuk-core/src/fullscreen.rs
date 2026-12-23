//! Whether a monitor shows a full-screen program (a game, a video), so its bar steps
//! aside instead of drawing over it. Pure.

use crate::state::Rect;

fn intersects(a: &Rect, b: &Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

fn covers(a: &Rect, b: &Rect) -> bool {
    a.left <= b.left && a.top <= b.top && a.right >= b.right && a.bottom >= b.bottom
}

/// `windows` are the visible top-level windows front first (Kabuk's own and the desktop
/// left out). The front one on `monitor` (holding its centre there) decides: full screen
/// if it covers the whole monitor. A maximised window covers only the work area, so it does not count.
pub fn is_fullscreen(windows: impl IntoIterator<Item = Rect>, monitor: Rect) -> bool {
    is_fullscreen_front(windows.into_iter().map(|r| (r, false)), monitor)
}

/// As [`is_fullscreen`], with each window's rectangle and whether it is maximised: a
/// maximised window does not count, even where no taskbar or bar is reserved and it fills
/// the whole monitor with its borders hanging over the edges; one sized exactly to the
/// monitor, borders gone, does (Chrome's full screen keeps its window maximised). A
/// window is on the monitor that holds its centre, so one on the next monitor hanging its
/// borders over the edge does not hide what is in front here.
pub fn is_fullscreen_front(windows: impl IntoIterator<Item = (Rect, bool)>, monitor: Rect) -> bool {
    let windows: Vec<(Rect, bool)> = windows.into_iter().collect();
    front_on(windows.iter().map(|(r, _)| *r), monitor)
        .and_then(|i| windows.get(i))
        .is_some_and(|(w, maximized)| covers(w, &monitor) && (!*maximized || *w == monitor))
}

/// Which of `windows` (front first) is the front one on `monitor`, the one holding its
/// centre there: the window that decides whether the monitor is full screen.
pub fn front_on(windows: impl IntoIterator<Item = Rect>, monitor: Rect) -> Option<usize> {
    let on_monitor = |w: &Rect| {
        let (cx, cy) = (
            (i64::from(w.left) + i64::from(w.right)) / 2,
            (i64::from(w.top) + i64::from(w.bottom)) / 2,
        );
        i64::from(monitor.left) <= cx
            && cx < i64::from(monitor.right)
            && i64::from(monitor.top) <= cy
            && cy < i64::from(monitor.bottom)
    };
    windows.into_iter().position(|w| on_monitor(&w))
}

/// The monitors whose front window is full screen, each with that window's place in
/// `windows` (front first, as for [`is_fullscreen_front`]). Every monitor is looked at,
/// not only those with a bar (found on the user's machine: with the bar on the main
/// monitor only, a game on Monitor 2 was never seen, and nothing stepped aside for it;
/// D85).
pub fn full_screen_fronts<'a>(
    windows: &[(Rect, bool)],
    monitors: impl IntoIterator<Item = (&'a str, Rect)>,
) -> Vec<(String, usize)> {
    monitors
        .into_iter()
        .filter(|(_, r)| is_fullscreen_front(windows.iter().copied(), *r))
        .filter_map(|(d, r)| front_on(windows.iter().map(|(w, _)| *w), r).map(|i| (d.to_string(), i)))
        .collect()
}

/// A game holding its monitor in game mode (DECISIONS D87): the window that was full
/// screen in front there, and since when something else has been in front of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub device: String,
    pub game: u64,
    pub away_since: Option<std::time::Instant>,
}

/// The games holding monitors after a check (D87). Game mode belongs to the game's
/// window, not to whatever is in front at the moment: a monitor whose front window is
/// full screen now (`fronts`: device and window) is held by it; a monitor held before
/// stays held while its game still covers it (`still_covers`: alive, shown, not
/// minimised, the whole monitor), even with something else in front, until that has
/// lasted `leave_after` (the user went to another window). A game gone, minimised or out
/// of full screen lets its monitor go at once. Found by the user: a moment of anything
/// else in front of a game (a launcher, a notice, an overlay) ended game mode and began it
/// again, and the game stuttered while Kabuk brought everything back and took it away.
pub fn hold_games(
    held: &[Held],
    fronts: &[(String, u64)],
    still_covers: impl Fn(u64, &str) -> bool,
    now: std::time::Instant,
    leave_after: std::time::Duration,
) -> Vec<Held> {
    let mut out: Vec<Held> = fronts
        .iter()
        .map(|(device, game)| Held {
            device: device.clone(),
            game: *game,
            away_since: None,
        })
        .collect();
    for h in held {
        if out.iter().any(|o| o.device == h.device) || !still_covers(h.game, &h.device) {
            continue;
        }
        let away_since = h.away_since.unwrap_or(now);
        if now.saturating_duration_since(away_since) < leave_after {
            out.push(Held {
                away_since: Some(away_since),
                ..h.clone()
            });
        }
    }
    out
}

/// When the held games must be looked at again: the first moment one of them, away
/// from the front, has been away `leave_after`.
pub fn next_hold_check(held: &[Held], leave_after: std::time::Duration) -> Option<std::time::Instant> {
    held.iter().filter_map(|h| h.away_since).map(|t| t + leave_after).min()
}

/// The monitors in game mode while `held` hold theirs: those, or every monitor when one
/// is held and the others do not stay normal.
pub fn held_devices<'a>(
    held: &[Held],
    monitors: impl IntoIterator<Item = &'a str>,
    other_monitors_normal: bool,
) -> Vec<String> {
    let any = !held.is_empty();
    monitors
        .into_iter()
        .filter(|d| held.iter().any(|h| h.device == *d) || (any && !other_monitors_normal))
        .map(str::to_string)
        .collect()
}

/// What browsers and the programs built on Chromium name their windows.
const BROWSER_CLASSES: [&str; 2] = ["Chrome_WidgetWin_1", "MozillaWindowClass"];
/// Video players and slide shows, by their program's file name.
const SHOWS: [&str; 14] = [
    "vlc.exe",
    "mpv.exe",
    "mpvnet.exe",
    "mpc-hc.exe",
    "mpc-hc64.exe",
    "mpc-be.exe",
    "mpc-be64.exe",
    "potplayer.exe",
    "potplayer64.exe",
    "potplayermini.exe",
    "potplayermini64.exe",
    "wmplayer.exe",
    "kodi.exe",
    "powerpnt.exe",
];
/// Packaged ones, by what their app id begins with: Media Player, Movies & TV, Photos,
/// Netflix, Prime Video.
const SHOW_APPS: [&str; 5] = [
    "Microsoft.ZuneMusic_",
    "Microsoft.ZuneVideo_",
    "Microsoft.Windows.Photos_",
    "4DF9E0F8.Netflix_",
    "AmazonVideo.PrimeVideo_",
];

/// Whether a full-screen window is something to watch (a video, a page, a slide show) and
/// not a game: a few of Kabuk's shortcuts stay its own over it (DECISIONS D114). One not
/// known is taken for a game, which must not wait for Kabuk on every key.
pub fn is_watched(class: &str, exe: &str, app_id: Option<&str>) -> bool {
    BROWSER_CLASSES.contains(&class)
        || SHOWS.iter().any(|s| s.eq_ignore_ascii_case(exe))
        || app_id.is_some_and(|id| SHOW_APPS.iter().any(|a| id.starts_with(a)))
}

/// Those of `devices` (the monitors in game mode) with something to watch and no game: by
/// the window that holds the monitor, or, for one that is only held along with the others,
/// by all that hold one.
pub fn watched_devices(devices: &[String], held: &[Held], watched: impl Fn(u64) -> bool) -> Vec<String> {
    let all = held.iter().all(|h| watched(h.game));
    devices
        .iter()
        .filter(|d| held.iter().find(|h| h.device == **d).map_or(all, |h| watched(h.game)))
        .cloned()
        .collect()
}

/// Monitor `device`'s rectangle now: the one Windows gives for it among `live` (device,
/// rectangle), else the one it had when its bar was made (`made`). A game in exclusive
/// full screen changes the resolution, and the bar keeps the old size until it is made
/// again (found on another computer: such a game was not seen as full screen; D72).
pub fn rect_now<'a>(device: &str, live: impl IntoIterator<Item = (&'a str, Rect)>, made: Rect) -> Rect {
    live.into_iter().find(|(d, _)| *d == device).map_or(made, |(_, r)| r)
}

/// The parts of `area` that `cut` leaves: up to four rectangles.
fn subtract(area: Rect, cut: &Rect) -> Vec<Rect> {
    if !intersects(&area, cut) {
        return vec![area];
    }
    let mut out = Vec::new();
    if cut.top > area.top {
        out.push(Rect {
            bottom: cut.top,
            ..area
        });
    }
    if cut.bottom < area.bottom {
        out.push(Rect {
            top: cut.bottom,
            ..area
        });
    }
    let (top, bottom) = (area.top.max(cut.top), area.bottom.min(cut.bottom));
    if cut.left > area.left {
        out.push(Rect {
            top,
            bottom,
            right: cut.left,
            ..area
        });
    }
    if cut.right < area.right {
        out.push(Rect {
            top,
            bottom,
            left: cut.right,
            ..area
        });
    }
    out
}

/// True when `windows` together leave nothing of `area` to see: the animated wallpaper
/// there can stop (SPEC §8.21).
pub fn hides(windows: impl IntoIterator<Item = Rect>, area: Rect) -> bool {
    let mut left = vec![area];
    for w in windows {
        left = left.into_iter().flat_map(|r| subtract(r, &w)).collect();
        if left.is_empty() {
            return true;
        }
    }
    left.is_empty()
}

#[cfg(test)]
mod tests {
    //! Edge cases: a full-screen window in front, behind a normal one, on the other
    //! monitor, larger than the monitor (borders off-screen), a maximised window, no
    //! windows, Monitor 2 at negative x; covering: one window over all, two halves, a gap
    //! left between them, none.
    use super::*;

    const M1: Rect = Rect {
        left: 0,
        top: 0,
        right: 2560,
        bottom: 1440,
    };
    const M2: Rect = Rect {
        left: -2560,
        top: 0,
        right: 0,
        bottom: 1440,
    };
    const NORMAL: Rect = Rect {
        left: 100,
        top: 100,
        right: 900,
        bottom: 700,
    };
    const MAXIMISED: Rect = Rect {
        left: 0,
        top: 65,
        right: 2560,
        bottom: 1440,
    };

    #[test]
    fn the_front_window_on_the_monitor_decides() {
        assert!(is_fullscreen([M1], M1));
        assert!(!is_fullscreen([NORMAL, M1], M1), "a normal window in front");
        assert!(is_fullscreen([M1, NORMAL], M1));
        assert!(!is_fullscreen([MAXIMISED], M1));
        assert!(!is_fullscreen([], M1));
        // Borders hanging off the screen still cover it.
        let larger = Rect {
            left: -8,
            top: -8,
            right: 2568,
            bottom: 1448,
        };
        assert!(is_fullscreen([larger], M1));
        // The deciding window is the front one whose centre is on the monitor (the log
        // names it).
        let on_m2 = Rect {
            left: -2000,
            right: -1000,
            ..NORMAL
        };
        assert_eq!(front_on([on_m2, M1, NORMAL], M1), Some(1));
        assert_eq!(front_on([on_m2], M1), None);
    }

    /// Found by the full integration run: on a monitor with no taskbar or bar reserved
    /// (Kabuk starting, Windows' taskbar hidden), a maximised window fills the whole
    /// monitor and was taken for a full-screen program; the bar stepped aside for it.
    /// Found by the user watching a video: Chrome's full screen keeps its window maximised,
    /// sized exactly to the monitor without the borders a maximised window hangs over it,
    /// and the bar stayed over the video.
    #[test]
    fn a_maximised_window_exactly_the_monitor_is_full_screen() {
        assert!(is_fullscreen_front([(M1, true)], M1));
        assert!(is_fullscreen_front([(M2, true)], M2));
        assert!(!is_fullscreen_front([(MAXIMISED, true)], M1));
    }

    #[test]
    fn a_maximised_window_never_counts_even_where_it_fills_the_monitor() {
        let filling = Rect {
            left: -9,
            top: -9,
            right: 2569,
            bottom: 1449,
        };
        assert!(!is_fullscreen_front([(filling, true)], M1));
        assert!(is_fullscreen_front([(filling, false)], M1));
        // The front one decides: a maximised window in front of a full-screen one.
        assert!(!is_fullscreen_front([(filling, true), (M1, false)], M1));
        assert!(is_fullscreen_front([(M1, false), (filling, true)], M1));
    }

    /// Found by the full integration run: a window maximised on Monitor 2 hangs its
    /// invisible borders a few pixels into Monitor 1 and, being in front, hid the game
    /// behind it on Monitor 1, so game mode never came.
    #[test]
    fn a_window_on_the_next_monitor_does_not_hide_a_full_screen_one() {
        let maximised_on_m2 = Rect {
            left: -2569,
            top: 56,
            right: 9,
            bottom: 1449,
        };
        assert!(is_fullscreen_front([(maximised_on_m2, true), (M1, false)], M1));
        let normal_hanging_over = Rect {
            left: -1000,
            top: 100,
            right: 4,
            bottom: 900,
        };
        assert!(is_fullscreen_front([(normal_hanging_over, false), (M1, false)], M1));
        // A window really in front on Monitor 1 still decides.
        let half_on_m1 = Rect {
            left: -500,
            top: 100,
            right: 800,
            bottom: 900,
        };
        assert!(!is_fullscreen_front([(half_on_m1, false), (M1, false)], M1));
    }

    #[test]
    fn each_monitor_is_judged_alone() {
        // Full screen on Monitor 1, a normal window on Monitor 2.
        let on_m2 = Rect {
            left: -2000,
            top: 100,
            right: -1000,
            bottom: 900,
        };
        let windows = [M1, on_m2];
        assert!(is_fullscreen(windows, M1));
        assert!(!is_fullscreen(windows, M2));
        assert!(!is_fullscreen([on_m2, M2], M2));
        assert!(is_fullscreen([M2], M2));
    }

    #[test]
    fn windows_together_hide_an_area_or_leave_a_gap() {
        let area = Rect {
            left: 0,
            top: 40,
            right: 2560,
            bottom: 1440,
        };
        let r = |left, top, right, bottom| Rect {
            left,
            top,
            right,
            bottom,
        };
        assert!(hides([r(-10, 0, 2600, 1500)], area));
        assert!(hides([r(0, 40, 1280, 1440), r(1280, 40, 2560, 1440)], area));
        assert!(
            !hides([r(0, 40, 1270, 1440), r(1290, 40, 2560, 1440)], area),
            "a 20 px gap"
        );
        assert!(!hides([r(0, 40, 2560, 1430)], area), "the bottom row shows");
        assert!(!hides([], area));
        // Overlapping windows, in any order.
        assert!(hides(
            [r(1000, 0, 2560, 1440), r(0, 40, 1500, 900), r(0, 800, 1200, 1440)],
            area
        ));
    }

    /// D85: a game on any monitor is seen; the others follow when they do not stay normal.
    #[test]
    fn every_monitor_is_looked_at_for_game_mode() {
        let game = |r: Rect| vec![(r, false)];
        let both = [("M1", M1), ("M2", M2)];
        let devices = |windows: &[(Rect, bool)], other_monitors_normal: bool| {
            let held: Vec<Held> = full_screen_fronts(windows, both)
                .into_iter()
                .map(|(device, i)| Held {
                    device,
                    game: i as u64,
                    away_since: None,
                })
                .collect();
            held_devices(&held, both.map(|(d, _)| d), other_monitors_normal)
        };
        // A game on Monitor 2 is seen, though it may have no bar.
        assert_eq!(devices(&game(M2), true), vec!["M2".to_string()]);
        assert_eq!(devices(&game(M1), true), vec!["M1".to_string()]);
        // The others follow when they do not stay normal.
        assert_eq!(devices(&game(M2), false), vec!["M1".to_string(), "M2".to_string()]);
        // Nothing full screen: none.
        assert!(devices(&[(NORMAL, false)], false).is_empty());
        assert!(devices(&[], true).is_empty());
    }

    /// D87: a moment of something else in front keeps the game's hold; a while of it, or
    /// the game minimised, closed or out of full screen, lets the monitor go.
    #[test]
    fn a_game_keeps_its_monitor_through_a_moment_of_something_else_in_front() {
        use std::time::{Duration, Instant};
        const GAME: u64 = 7;
        let leave = Duration::from_secs(3);
        let t0 = Instant::now();
        let covers = |_: u64, _: &str| true;
        let gone = |_: u64, _: &str| false;
        let fronts = vec![("M1".to_string(), GAME)];
        // Full screen in front: held, not away.
        let held = hold_games(&[], &fronts, covers, t0, leave);
        assert_eq!(
            held,
            vec![Held {
                device: "M1".into(),
                game: GAME,
                away_since: None
            }]
        );
        assert_eq!(next_hold_check(&held, leave), None);
        // Something else in front: still held, away since now, looked at again later.
        let t1 = t0 + Duration::from_secs(10);
        let away = hold_games(&held, &[], covers, t1, leave);
        assert_eq!(away.len(), 1);
        assert_eq!(away[0].away_since, Some(t1));
        assert_eq!(next_hold_check(&away, leave), Some(t1 + leave));
        // Still away a moment later: the first moment is kept.
        let t2 = t1 + Duration::from_secs(1);
        let still = hold_games(&away, &[], covers, t2, leave);
        assert_eq!(still[0].away_since, Some(t1));
        // The game back in front: no longer away.
        let back = hold_games(&still, &fronts, covers, t2, leave);
        assert_eq!(back[0].away_since, None);
        // Away for `leave`: let go.
        assert!(hold_games(&away, &[], covers, t1 + leave, leave).is_empty());
        // The game minimised, closed or out of full screen: let go at once.
        assert!(hold_games(&held, &[], gone, t1, leave).is_empty());
        // Another game in front on the monitor takes the hold.
        let other = hold_games(&away, &[("M1".to_string(), 9)], covers, t2, leave);
        assert_eq!(other.len(), 1);
        assert_eq!((other[0].game, other[0].away_since), (9, None));
    }

    #[test]
    fn the_held_monitors_and_the_others_follow_as_set() {
        let held = vec![Held {
            device: "M2".into(),
            game: 1,
            away_since: None,
        }];
        assert_eq!(held_devices(&held, ["M1", "M2"], true), vec!["M2".to_string()]);
        assert_eq!(
            held_devices(&held, ["M1", "M2"], false),
            vec!["M1".to_string(), "M2".to_string()]
        );
        assert!(held_devices(&[], ["M1", "M2"], false).is_empty());
        // A monitor no longer there is not in game mode.
        assert!(held_devices(&held, ["M1"], true).is_empty());
        // The full-screen fronts name their windows.
        let windows = [(NORMAL, false), (M2, false)];
        assert_eq!(
            full_screen_fronts(&windows, [("M1", M1), ("M2", M2)]),
            vec![("M2".to_string(), 1)]
        );
    }

    /// D72: a game at 1920 x 1080 on a 2560 x 1440 monitor covers it as Windows gives it
    /// now, not as the bar was made; a monitor Windows no longer lists keeps its old size.
    #[test]
    fn a_monitors_rectangle_is_the_one_windows_gives_now() {
        let made = Rect {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        };
        let now = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let live = [("\\\\.\\DISPLAY2", M1), ("\\\\.\\DISPLAY1", now)];
        assert_eq!(rect_now("\\\\.\\DISPLAY1", live, made), now);
        assert_eq!(rect_now("\\\\.\\DISPLAY3", live, made), made);
        // The game at its own resolution is full screen on the monitor as it is now.
        assert!(is_fullscreen([now], rect_now("\\\\.\\DISPLAY1", live, made)));
        assert!(!is_fullscreen([now], made));
    }

    /// Found by the user: over a video in the browser the capture shortcut opened Windows'
    /// Snipping Tool. A game stays a game, one Kabuk does not know too.
    #[test]
    fn a_video_is_watched_and_a_game_is_not() {
        assert!(is_watched("Chrome_WidgetWin_1", "chrome.exe", None));
        assert!(is_watched("MozillaWindowClass", "firefox.exe", None));
        assert!(is_watched("Qt5QWindowIcon", "VLC.exe", None));
        assert!(is_watched("screenClass", "POWERPNT.EXE", None));
        let app = |id| is_watched("ApplicationFrameWindow", "ApplicationFrameHost.exe", id);
        assert!(app(Some("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic")));
        assert!(!app(Some("Microsoft.MinecraftUWP_8wekyb3d8bbwe!App")));
        assert!(!app(None));
        assert!(!is_watched("RiotWindowClass", "League of Legends.exe", None));
        assert!(!is_watched("UnityWndClass", "Game.exe", None));
        assert!(!is_watched("", "", None));
    }

    #[test]
    fn a_monitor_with_a_game_is_not_a_watched_one() {
        const VIDEO: u64 = 1;
        const GAME: u64 = 2;
        let holds = |device: &str, game| Held {
            device: device.into(),
            game,
            away_since: None,
        };
        let both = ["M1".to_string(), "M2".to_string()];
        let watched = |held: &[Held]| watched_devices(&both, held, |w| w == VIDEO);
        assert_eq!(watched(&[holds("M1", VIDEO), holds("M2", GAME)]), ["M1"]);
        // Held along with the other one.
        assert_eq!(watched(&[holds("M1", VIDEO)]), both);
        assert!(watched(&[holds("M1", GAME)]).is_empty());
        assert!(watched_devices(&[], &[], |_| true).is_empty());
    }
}
