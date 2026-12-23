//! An HDR monitor's colours as an ordinary picture's: what stands at the white of
//! ordinary programs becomes white, brighter light is rounded off instead of cut.

use crate::picture::{Picture, BPP};

/// From here up (of white = 1) light is rounded off towards white.
pub const SHOULDER: f32 = 0.9;
/// Steps of the table from linear light to sRGB.
const STEPS: usize = 4096;

/// `w` × `h` pixels of linear light (red, green, blue, alpha as half floats, 1.0 = 80
/// nits), where ordinary white stands at `white` × 80 nits, as BGRA.
pub fn to_picture(w: u32, h: u32, light: &[[u16; 4]], white: f32) -> Option<Picture> {
    let table: Vec<u8> = (0..=STEPS).map(|i| encoded(i as f32 / STEPS as f32)).collect();
    let white = white.max(f32::MIN_POSITIVE);
    let mut px = Vec::with_capacity(light.len() * BPP);
    for p in light {
        let [r, g, b] = [p[0], p[1], p[2]].map(|v| half(v) / white);
        // Rounded off by the brightest channel, so the hue stays.
        let top = r.max(g).max(b);
        let by = if top > SHOULDER { rounded(top) / top } else { 1.0 };
        let out = |v: f32| table[((v * by).clamp(0.0, 1.0) * STEPS as f32).round() as usize];
        px.extend([out(b), out(g), out(r), u8::MAX]);
    }
    Picture::new(w, h, px)
}

/// Straight up to the shoulder, then ever closer to 1.
fn rounded(v: f32) -> f32 {
    let room = 1.0 - SHOULDER;
    SHOULDER + room * (1.0 - (-(v - SHOULDER) / room).exp())
}

fn encoded(v: f32) -> u8 {
    let s = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

/// A half float's value; infinities and NaN (never light) are 0.
fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let (exp, frac) = (i32::from(bits >> 10 & 0x1f), f32::from(bits & 0x3ff));
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        31 => 0.0,
        _ => sign * (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: black, ordinary white at any level, light far above it, colours
    //! outside sRGB (negative), values that are no light.
    use super::*;

    const ONE: u16 = 0x3c00;
    const TWO: u16 = 0x4000;
    const HALF: u16 = 0x3800;

    fn one(p: [u16; 4], white: f32) -> [u8; 4] {
        to_picture(1, 1, &[p], white).unwrap().at(0, 0)
    }

    #[test]
    fn half_floats_are_read() {
        for (bits, v) in [
            (0, 0.0),
            (ONE, 1.0),
            (TWO, 2.0),
            (HALF, 0.5),
            (0xc000, -2.0),
            (0x7c00, 0.0),
            (1, 2f32.powi(-24)),
        ] {
            assert_eq!(half(bits), v, "{bits:x}");
        }
    }

    #[test]
    fn ordinary_colours_come_out_as_they_are_elsewhere() {
        assert_eq!(one([0, 0, 0, ONE], 1.0), [0, 0, 0, 255]);
        assert_eq!(one([HALF, HALF, HALF, ONE], 1.0), [188, 188, 188, 255]);
        assert_eq!(one([ONE, ONE, ONE, ONE], 2.0), one([HALF, HALF, HALF, ONE], 1.0));
        assert!(one([ONE, ONE, ONE, ONE], 1.0)[0] >= 248);
    }

    #[test]
    fn brighter_light_keeps_its_hue_and_never_wraps() {
        let p = one([0x4900, 0x4500, 0, ONE], 1.0);
        assert!(p[2] == 255 && p[1] < 200 && p[0] == 0, "{p:?}");
        assert_eq!(one([0xc000, HALF, 0x7e00, ONE], 1.0), [0, 188, 0, 255]);
        assert!(to_picture(2, 2, &[[0; 4]], 1.0).is_none());
    }
}
