//! What saved captures are called: the kind and the time, as Windows names them.

/// A local time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

/// `<prefix> 2026-12-22 234105.png`, with ` (2)`, ` (3)` … when `taken` says a file of
/// that name is there.
pub fn file(prefix: &str, t: Stamp, extension: &str, taken: impl Fn(&str) -> bool) -> String {
    let stem = format!(
        "{prefix} {:04}-{:02}-{:02} {:02}{:02}{:02}",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    );
    let first = format!("{stem}.{extension}");
    if !taken(&first) {
        return first;
    }
    (2u32..)
        .map(|n| format!("{stem} ({n}).{extension}"))
        .find(|n| !taken(n))
        .unwrap_or(first)
}

#[cfg(test)]
mod tests {
    //! Edge cases: single digits, several captures in one second.
    use super::*;

    #[test]
    fn a_capture_never_takes_anothers_name() {
        let t = Stamp {
            year: 2026,
            month: 1,
            day: 2,
            hour: 3,
            minute: 4,
            second: 5,
        };
        assert_eq!(
            file("Screenshot", t, "png", |_| false),
            "Screenshot 2026-01-02 030405.png"
        );
        let there = [
            "Screenshot 2026-01-02 030405.png",
            "Screenshot 2026-01-02 030405 (2).png",
        ];
        assert_eq!(
            file("Screenshot", t, "png", |n| there.contains(&n)),
            "Screenshot 2026-01-02 030405 (3).png"
        );
    }
}
