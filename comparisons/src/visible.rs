//! Whether a person can see the difference of two pictures (README.md,
//! "What a person can see").
//!
//! The mean of a picture cannot tell: a small object that vanishes moves
//! it less than a rounding error in each pixel does. So the largest change
//! counts, of one pixel and of a small square.

/// The largest change of the colour of one pixel that is not visible,
/// ΔE*ab: a just noticeable difference in CIELAB. M. Mahy, L. Van Eycken
/// and A. Oosterlinck, "Evaluation of uniform color spaces developed after
/// the adoption of CIELAB and CIELUV", Color Research & Application 19(2),
/// 1994, 105-121, is the source that is cited for this value.
const PIXEL: f64 = 2.3;

/// The same for the mean of a square of `SIDE` pixels. The eye sees a
/// fainter change if it is wide, and the reader can blink between the two
/// pictures. No published value is for that, so this comes from the 8-bit
/// step: a step of one or more channels, the same way in all pixels, is
/// 1.2 at most, and 0.9 or less for 99 % of the colours of sRGB.
const WIDE: f64 = 1.0;
const SIDE: usize = 16;

/// The largest changes between two pictures, ΔE*ab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub pixel: f64,
    pub wide: f64,
}

impl Change {
    pub fn visible(self) -> bool {
        self.pixel > PIXEL || self.wide > WIDE
    }
}

/// The light of each level of a channel, 0 to 1: IEC 61966-2-1 (sRGB).
fn light() -> [f64; 256] {
    std::array::from_fn(|level| {
        let c = level as f64 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    })
}

/// The colour in CIELAB, CIE 15:2004, with the white of sRGB, D65. The
/// matrix is that of IEC 61966-2-1, its rows over the white.
fn lab(light: &[f64; 256], rgb: [u8; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(|c| light[c as usize]);
    let [x, y, z] = [[0.4124, 0.3576, 0.1805], [0.2126, 0.7152, 0.0722], [0.0193, 0.1192, 0.9505]].map(|row| {
        let t = (row[0] * r + row[1] * g + row[2] * b) / (row[0] + row[1] + row[2]);
        if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 }
    });
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

fn length(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// The largest changes between two pictures of one size, rows of `width`.
pub fn change(a: &[[u8; 3]], b: &[[u8; 3]], width: usize) -> Change {
    let light = light();
    let columns = width.div_ceil(SIDE);
    let mut pixel: f64 = 0.0;
    let mut squares = vec![[0.0; 3]; columns * (a.len() / width).div_ceil(SIDE)];
    for (n, (p, q)) in a.iter().zip(b).enumerate().filter(|(_, (p, q))| p != q) {
        let (from, to) = (lab(&light, *p), lab(&light, *q));
        let moved = std::array::from_fn(|i| to[i] - from[i]);
        pixel = pixel.max(length(moved));
        let square = &mut squares[n / width / SIDE * columns + n % width / SIDE];
        *square = std::array::from_fn(|i| square[i] + moved[i]);
    }
    // A square that the edge cuts counts as a full one: it is less wide.
    let wide = squares.into_iter().map(length).fold(0.0, f64::max) / (SIDE * SIDE) as f64;
    Change { pixel, wide }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The CIELAB of the primaries of sRGB, D65, as colour libraries give it.
    #[test]
    fn the_primaries_have_their_known_colours() {
        for (rgb, known) in [([255, 0, 0], [53.24, 80.09, 67.20]), ([0, 255, 0], [87.73, -86.18, 83.18]), ([0, 0, 255], [32.30, 79.19, -107.86]), ([255; 3], [100.0, 0.0, 0.0])] {
            let ours = lab(&light(), rgb);
            assert!(ours.iter().zip(known).all(|(a, b)| (a - b).abs() < 0.05), "{rgb:?}: {ours:?}");
        }
    }

    #[test]
    fn a_wide_change_is_seen_before_that_of_a_pixel() {
        let grey = vec![[90; 3]; 64 * 64];
        let to = |level: u8, side: usize| -> Vec<[u8; 3]> { (0..64 * 64).map(|n| if n % 64 < side && n / 64 < side { [level; 3] } else { [90; 3] }).collect() };
        // One step, in all pixels.
        assert!(!change(&grey, &to(91, 64), 64).visible());
        // Four steps are 1.6: too faint for a point, but not for a square.
        assert!(!change(&grey, &to(94, 4), 64).visible());
        assert!(change(&grey, &to(94, 64), 64).visible());
        // A strong change of one pixel.
        assert!(change(&grey, &to(110, 1), 64).visible());
    }
}
