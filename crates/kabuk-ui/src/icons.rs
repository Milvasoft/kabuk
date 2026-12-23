//! The icons of the design page, extracted to `assets/icons` by `tools/extract-icons.js`.

/// `(name, svg)` of every icon.
pub const ICONS: &[(&str, &str)] = &[
    ("access", include_str!("../../../assets/icons/access.svg")),
    ("align-bottom", include_str!("../../../assets/icons/align-bottom.svg")),
    ("align-center", include_str!("../../../assets/icons/align-center.svg")),
    ("align-left", include_str!("../../../assets/icons/align-left.svg")),
    ("align-middle", include_str!("../../../assets/icons/align-middle.svg")),
    ("align-right", include_str!("../../../assets/icons/align-right.svg")),
    ("align-top", include_str!("../../../assets/icons/align-top.svg")),
    ("app", include_str!("../../../assets/icons/app.svg")),
    ("arrow", include_str!("../../../assets/icons/arrow.svg")),
    ("batt", include_str!("../../../assets/icons/batt.svg")),
    ("bell", include_str!("../../../assets/icons/bell.svg")),
    ("blur", include_str!("../../../assets/icons/blur.svg")),
    ("bolt", include_str!("../../../assets/icons/bolt.svg")),
    ("bt", include_str!("../../../assets/icons/bt.svg")),
    ("cal", include_str!("../../../assets/icons/cal.svg")),
    ("calc", include_str!("../../../assets/icons/calc.svg")),
    ("cam", include_str!("../../../assets/icons/cam.svg")),
    ("cast", include_str!("../../../assets/icons/cast.svg")),
    ("chat", include_str!("../../../assets/icons/chat.svg")),
    ("check", include_str!("../../../assets/icons/check.svg")),
    ("clock", include_str!("../../../assets/icons/clock.svg")),
    ("cloud", include_str!("../../../assets/icons/cloud.svg")),
    ("copy", include_str!("../../../assets/icons/copy.svg")),
    ("cpu", include_str!("../../../assets/icons/cpu.svg")),
    ("crop", include_str!("../../../assets/icons/crop.svg")),
    ("cube", include_str!("../../../assets/icons/cube.svg")),
    ("down", include_str!("../../../assets/icons/down.svg")),
    ("drawer", include_str!("../../../assets/icons/drawer.svg")),
    ("emoji", include_str!("../../../assets/icons/emoji.svg")),
    ("eraser", include_str!("../../../assets/icons/eraser.svg")),
    ("eth", include_str!("../../../assets/icons/eth.svg")),
    ("file", include_str!("../../../assets/icons/file.svg")),
    ("fit", include_str!("../../../assets/icons/fit.svg")),
    ("folder", include_str!("../../../assets/icons/folder.svg")),
    ("gear", include_str!("../../../assets/icons/gear.svg")),
    ("gif", include_str!("../../../assets/icons/gif.svg")),
    ("globe", include_str!("../../../assets/icons/globe.svg")),
    ("hide", include_str!("../../../assets/icons/hide.svg")),
    ("hotspot", include_str!("../../../assets/icons/hotspot.svg")),
    ("image", include_str!("../../../assets/icons/image.svg")),
    ("leaf", include_str!("../../../assets/icons/leaf.svg")),
    ("left", include_str!("../../../assets/icons/left.svg")),
    ("letters", include_str!("../../../assets/icons/letters.svg")),
    ("line", include_str!("../../../assets/icons/line.svg")),
    ("loc", include_str!("../../../assets/icons/loc.svg")),
    ("lock", include_str!("../../../assets/icons/lock.svg")),
    ("marker", include_str!("../../../assets/icons/marker.svg")),
    ("mem", include_str!("../../../assets/icons/mem.svg")),
    ("mic", include_str!("../../../assets/icons/mic.svg")),
    ("mic-off", include_str!("../../../assets/icons/mic-off.svg")),
    ("minus", include_str!("../../../assets/icons/minus.svg")),
    ("moon", include_str!("../../../assets/icons/moon.svg")),
    ("more", include_str!("../../../assets/icons/more.svg")),
    ("music", include_str!("../../../assets/icons/music.svg")),
    ("next", include_str!("../../../assets/icons/next.svg")),
    ("open", include_str!("../../../assets/icons/open.svg")),
    ("oval", include_str!("../../../assets/icons/oval.svg")),
    ("pad", include_str!("../../../assets/icons/pad.svg")),
    ("pause", include_str!("../../../assets/icons/pause.svg")),
    ("pen", include_str!("../../../assets/icons/pen.svg")),
    ("picker", include_str!("../../../assets/icons/picker.svg")),
    ("pin", include_str!("../../../assets/icons/pin.svg")),
    ("plane", include_str!("../../../assets/icons/plane.svg")),
    ("play", include_str!("../../../assets/icons/play.svg")),
    ("plus", include_str!("../../../assets/icons/plus.svg")),
    ("pointer", include_str!("../../../assets/icons/pointer.svg")),
    ("power", include_str!("../../../assets/icons/power.svg")),
    ("prev", include_str!("../../../assets/icons/prev.svg")),
    ("print", include_str!("../../../assets/icons/print.svg")),
    ("qs", include_str!("../../../assets/icons/qs.svg")),
    ("rec", include_str!("../../../assets/icons/rec.svg")),
    ("redo", include_str!("../../../assets/icons/redo.svg")),
    ("right", include_str!("../../../assets/icons/right.svg")),
    ("ruler", include_str!("../../../assets/icons/ruler.svg")),
    ("save", include_str!("../../../assets/icons/save.svg")),
    ("scan-text", include_str!("../../../assets/icons/scan-text.svg")),
    ("screen-sun", include_str!("../../../assets/icons/screen-sun.svg")),
    ("scroll-shot", include_str!("../../../assets/icons/scroll-shot.svg")),
    ("search", include_str!("../../../assets/icons/search.svg")),
    ("shapes", include_str!("../../../assets/icons/shapes.svg")),
    ("share", include_str!("../../../assets/icons/share.svg")),
    ("shield", include_str!("../../../assets/icons/shield.svg")),
    ("shot-area", include_str!("../../../assets/icons/shot-area.svg")),
    ("shot-free", include_str!("../../../assets/icons/shot-free.svg")),
    ("shot-screen", include_str!("../../../assets/icons/shot-screen.svg")),
    ("shot-window", include_str!("../../../assets/icons/shot-window.svg")),
    ("sparkle", include_str!("../../../assets/icons/sparkle.svg")),
    ("square", include_str!("../../../assets/icons/square.svg")),
    ("stop", include_str!("../../../assets/icons/stop.svg")),
    ("sun", include_str!("../../../assets/icons/sun.svg")),
    ("table", include_str!("../../../assets/icons/table.svg")),
    ("temp", include_str!("../../../assets/icons/temp.svg")),
    ("term", include_str!("../../../assets/icons/term.svg")),
    ("tighten", include_str!("../../../assets/icons/tighten.svg")),
    ("tile", include_str!("../../../assets/icons/tile.svg")),
    ("trash", include_str!("../../../assets/icons/trash.svg")),
    ("trim", include_str!("../../../assets/icons/trim.svg")),
    ("turn", include_str!("../../../assets/icons/turn.svg")),
    ("turn-left", include_str!("../../../assets/icons/turn-left.svg")),
    ("undo", include_str!("../../../assets/icons/undo.svg")),
    ("vol", include_str!("../../../assets/icons/vol.svg")),
    ("vol-off", include_str!("../../../assets/icons/vol-off.svg")),
    ("wifi", include_str!("../../../assets/icons/wifi.svg")),
    ("wifi-1", include_str!("../../../assets/icons/wifi-1.svg")),
    ("wifi-2", include_str!("../../../assets/icons/wifi-2.svg")),
    ("wifi-off", include_str!("../../../assets/icons/wifi-off.svg")),
    ("x", include_str!("../../../assets/icons/x.svg")),
];

/// The SVG source of an icon.
pub fn source(name: &str) -> Option<&'static str> {
    ICONS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

#[cfg(test)]
mod tests {
    //! Edge cases: the table lists exactly the files in `assets/icons`; unknown names.
    use super::*;

    #[test]
    fn table_matches_the_assets_directory() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
        let mut files: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".svg").map(str::to_string))
            .collect();
        files.sort();
        let mut listed: Vec<String> = ICONS.iter().map(|(n, _)| n.to_string()).collect();
        listed.sort();
        assert_eq!(files, listed);
        assert!(source("cpu").is_some());
        assert!(source("nope").is_none());
    }
}
