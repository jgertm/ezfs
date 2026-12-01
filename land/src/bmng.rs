//! NASA's Blue Marble Next Generation: what its bytes mean.
//!
//! R. Stöckli, E. Vermote, N. Saleous, R. Simmon and D. Herring (2005),
//! "The Blue Marble Next Generation - A true color earth dataset including
//! seasonal dynamics from MODIS", NASA Earth Observatory. Its images are
//! MODIS land surface reflectance (MOD09A1, 2004: corrected for gases,
//! molecules and aerosol, "the reflectance that would be measured coming
//! off the land surface if there were no atmosphere", section 2.1), bands
//! 1, 4 and 3 as red, green and blue, made into monthly means of a Fourier
//! series fitted to the year (section 2.2), and then "contrast enhanced
//! [...] by use of a cubic spline function" through four knots (section
//! 2.5, Table 1): reflectance 0, 25%, 75% and 100% to 0, 179, 240 and 255.
//!
//! Which cubic is not said. The paper gives three reflectances that pin
//! its low end, where land is: the deep ocean was set to 0.2%, 0.55% and
//! 2% in bands 1, 4 and 3 (section 2.4), and its pixels are (2, 5, 20) in
//! every month's image. Of the cubics through the four knots, the one
//! cubic through all four (which is what a "not-a-knot" spline, MATLAB's
//! and SciPy's default, is with four knots) gives 2.09, 5.71 and 20.35,
//! and the bytes are those truncated; a natural spline gives 1.65, 4.53
//! and 16.46, a monotone (Fritsch-Carlson) one 1.83, 5.04 and 18.39, which
//! neither rounding nor truncation makes (2, 5, 20). `//land:bmng_test`
//! checks it against the pinned images.

/// The knots of the paper's Table 1: reflectance, byte.
pub const KNOTS: [(f64, f64); 4] = [(0.0, 0.0), (0.25, 179.0), (0.75, 240.0), (1.0, 255.0)];

/// The byte value, before truncation, of a reflectance: the cubic
/// through the four knots, in Lagrange's form.
pub fn encode(reflectance: f64) -> f64 {
    (0..4)
        .map(|i| {
            let (xi, yi) = KNOTS[i];
            (0..4).filter(|&j| j != i).fold(yi, |p, j| p * (reflectance - KNOTS[j].0) / (xi - KNOTS[j].0))
        })
        .sum()
}

/// The reflectance a byte stands for: the middle of the reflectances
/// that truncate to it, so the cubic is solved for the byte plus a half.
/// The cubic is not monotonic just above 240 (a dip of under a byte
/// between reflectances of 0.6 and 0.8, snow and ice): there the first
/// reflectance that reaches the value is taken.
pub fn decode(byte: u8) -> f64 {
    let target = byte as f64 + 0.5;
    if target >= 255.0 {
        return 1.0;
    }
    // The first crossing: step up until the cubic reaches the target,
    // then halve the step between.
    let steps = 4096;
    let mut lo = 0.0;
    for k in 1..=steps {
        let r = k as f64 / steps as f64;
        if encode(r) >= target {
            let mut hi = r;
            for _ in 0..40 {
                let mid = 0.5 * (lo + hi);
                if encode(mid) >= target {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            return 0.5 * (lo + hi);
        }
        lo = r;
    }
    1.0
}

/// `decode` for every byte.
pub fn table() -> [f32; 256] {
    std::array::from_fn(|b| decode(b as u8) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_knots_are_met() {
        for (r, b) in KNOTS {
            assert!((encode(r) - b).abs() < 1e-9, "{r} {b}");
        }
    }

    #[test]
    fn the_deep_ocean_is_what_the_paper_set_it_to() {
        // Section 2.4: bands 1, 4 and 3 at 0.2%, 0.55% and 2%; the
        // images have (2, 5, 20) there.
        for (reflectance, byte) in [(0.002, 2u8), (0.0055, 5), (0.02, 20)] {
            assert_eq!(encode(reflectance).floor() as u8, byte);
            let back = decode(byte);
            assert!(encode(back).floor() as u8 == byte, "{byte}: {back}");
            assert!((back - reflectance).abs() < 0.001, "{byte}: {back} against {reflectance}");
        }
    }

    #[test]
    fn decoding_rises_with_the_byte() {
        let t = table();
        assert!(t.windows(2).all(|w| w[1] > w[0]));
        assert!(t[0] > 0.0 && t[0] < 0.001);
        assert_eq!(t[255], 1.0);
    }
}
