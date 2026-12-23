//! A colour as text, in the ways the colour picker copies it.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Hex,
    Rgb,
    Hsl,
}

/// `(red, green, blue)` as `format` writes it.
pub fn text((r, g, b): (u8, u8, u8), format: Format) -> String {
    match format {
        Format::Hex => format!("#{r:02X}{g:02X}{b:02X}"),
        Format::Rgb => format!("rgb({r}, {g}, {b})"),
        Format::Hsl => {
            let (h, s, l) = hsl((r, g, b));
            format!("hsl({h}, {s}%, {l}%)")
        }
    }
}

/// Hue in degrees, saturation and lightness in percent, rounded.
fn hsl((r, g, b): (u8, u8, u8)) -> (u32, u32, u32) {
    let [r, g, b] = [r, g, b].map(|v| f32::from(v) / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (span, light) = (hi - lo, (hi + lo) / 2.0);
    if span == 0.0 {
        return (0, 0, (light * 100.0).round() as u32);
    }
    let sat = span / (1.0 - (2.0 * light - 1.0).abs());
    let turn = if hi == r {
        ((g - b) / span).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    };
    (
        (turn * 60.0).round() as u32 % 360,
        (sat * 100.0).round() as u32,
        (light * 100.0).round() as u32,
    )
}

#[cfg(test)]
mod tests {
    //! Edge cases: black, white and grey have no hue; a hue that rounds up to 360 is 0.
    use super::*;

    #[test]
    fn colours_are_written_in_each_format() {
        let c = (255, 128, 0);
        assert_eq!(text(c, Format::Hex), "#FF8000");
        assert_eq!(text(c, Format::Rgb), "rgb(255, 128, 0)");
        assert_eq!(text(c, Format::Hsl), "hsl(30, 100%, 50%)");
    }

    #[test]
    fn hues_are_right_all_round() {
        for (c, want) in [
            ((0, 0, 0), "hsl(0, 0%, 0%)"),
            ((255, 255, 255), "hsl(0, 0%, 100%)"),
            ((0, 255, 0), "hsl(120, 100%, 50%)"),
            ((0, 0, 255), "hsl(240, 100%, 50%)"),
            ((255, 0, 1), "hsl(0, 100%, 50%)"),
        ] {
            assert_eq!(text(c, Format::Hsl), want);
        }
    }
}
