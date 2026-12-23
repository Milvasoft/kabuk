//! QR codes in a picture.

use crate::picture::Picture;
use crate::select::Area;

/// The codes in `p`, where they stand and what they hold.
pub fn find(p: &Picture) -> Vec<(Area, String)> {
    let gray = |x: usize, y: usize| {
        let [b, g, r, _] = p.at(x as u32, y as u32);
        // The eye's own weights for the three (BT.601), in 256ths.
        ((u32::from(r) * 77 + u32::from(g) * 150 + u32::from(b) * 29) / 256) as u8
    };
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(p.w as usize, p.h as usize, gray);
    image
        .detect_grids()
        .into_iter()
        .filter_map(|g| {
            let corners = g.bounds.map(|c| (c.x, c.y));
            Some((Area::around(&corners)?.within(p.area())?, g.decode().ok()?.1))
        })
        .filter(|(_, text)| !text.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    //! Edge cases: no code, a code away from the corner, a picture smaller than a code.
    use super::*;

    const HOLDS: &str = "HTTPS://KABUK.APP";
    const SIDE: usize = 6;
    const EDGE: usize = 40;

    fn drawn() -> Picture {
        let code = qrcode::QrCode::new(HOLDS).unwrap();
        let (cells, width) = (code.to_colors(), code.width());
        let side = width * SIDE + 2 * EDGE;
        let dark = |x: usize, y: usize| {
            let at = |v: usize| v.checked_sub(EDGE).map(|v| v / SIDE);
            let cell = at(y).zip(at(x)).filter(|(y, x)| *y < width && *x < width);
            cell.is_some_and(|(y, x)| cells[y * width + x] == qrcode::Color::Dark)
        };
        let px = (0..side * side)
            .flat_map(|i| {
                if dark(i % side, i / side) {
                    [0, 0, 0, 255]
                } else {
                    [255; 4]
                }
            })
            .collect();
        Picture::new(side as u32, side as u32, px).unwrap()
    }

    #[test]
    fn a_code_is_read_where_it_stands() {
        let found = find(&drawn());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, HOLDS);
        assert!((found[0].0.x - EDGE as i32).abs() <= SIDE as i32, "{found:?}");
    }

    #[test]
    fn a_picture_without_one_has_none() {
        for side in [1u32, 5, 200] {
            let px = vec![200; (side * side * 4) as usize];
            assert!(find(&Picture::new(side, side, px).unwrap()).is_empty());
        }
    }
}
