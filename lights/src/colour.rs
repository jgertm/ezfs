//! The colours lights are made in, as linear sRGB of luminance 1: a
//! light of intensity I candelas in colour c is I * c, whose luminance
//! Y = 0.2126 R + 0.7152 G + 0.0722 B is I (common.wgsl's units).
//!
//! Signal colours are given by their CIE 1931 chromaticity, a point
//! inside the region their standard allows; white light by its
//! correlated colour temperature, a point on the Planckian locus.
//!
//! Some signal colours lie outside sRGB's triangle: aviation green and
//! blue are more saturated than a display's primaries. Such a colour
//! is brought into the triangle by mixing it with white of the same
//! luminance (the D65 white of sRGB) until no channel is negative: its
//! hue and luminance are kept, its saturation is what a display can
//! show. That is a display's limit, not the light's, and the light
//! still has the luminance it should.

use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// A colour of light.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Colour {
    /// Aviation red, green, yellow and blue: 14 CFR 23.1397 for the
    /// red and green of an aircraft, and the boundaries of ICAO Annex
    /// 14, Volume I, Appendix 1, for the ground's, which FAA AC
    /// 150/5345-46F and SAE AS25050 follow.
    AviationRed,
    AviationGreen,
    AviationYellow,
    AviationBlue,
    /// White light of a correlated colour temperature, K: aviation
    /// white from an incandescent lamp (about 2,850 K), a xenon flash
    /// (about 6,000 K), an LED street light (3,000 K).
    White { kelvin: f32 },
}

/// The chromaticity, CIE 1931 x and y, of each signal colour: a point
/// well inside each standard's region.
///
/// - Red: 14 CFR 23.1397(a) asks y <= 0.335 and z <= 0.002; Annex 14
///   the same for the ground. x 0.700, y 0.299, z 0.001: a red filter
///   or LED near the spectrum locus.
/// - Green: 23.1397(b) asks x <= 0.440 - 0.320 y, x <= y - 0.170 and
///   y >= 0.390 - 0.170 x. (0.170, 0.600) meets all three with room;
///   it is out of sRGB's gamut and is shown as `in_gamut` says.
/// - Yellow: (0.560, 0.425), between the red and the white boundaries
///   of Annex 14's aviation yellow; the boundaries were not read
///   for this, so the point is a rule.
/// - Blue: Annex 14's region is bounded by y = 0.065 + 0.805 x,
///   y = 0.400 - x and x = 0.600 y + 0.133. (0.150, 0.150) is inside.
fn chromaticity(colour: Colour) -> [f64; 2] {
    match colour {
        Colour::AviationRed => [0.700, 0.299],
        Colour::AviationGreen => [0.170, 0.600],
        Colour::AviationYellow => [0.560, 0.425],
        Colour::AviationBlue => [0.150, 0.150],
        Colour::White { kelvin } => planckian(kelvin as f64),
    }
}

/// The Planckian locus at a temperature, K, from 1,667 to 25,000 K:
/// the cubic splines of Kim, Kim, Lee, Hyun and others, "Design of
/// advanced color temperature control system for HDTV applications",
/// Journal of the Korean Physical Society 41 (6), 865-871, 2002, which
/// are within 3e-4 in x and y of the locus itself.
pub fn planckian(kelvin: f64) -> [f64; 2] {
    let t = kelvin.clamp(1667.0, 25000.0);
    let (t1, t2, t3) = (1e3 / t, 1e6 / (t * t), 1e9 / (t * t * t));
    let x = if t <= 4000.0 {
        -0.2661239 * t3 - 0.2343589 * t2 + 0.8776956 * t1 + 0.179910
    } else {
        -3.0258469 * t3 + 2.1070379 * t2 + 0.2226347 * t1 + 0.240390
    };
    let y = if t <= 2222.0 {
        -1.1063814 * x * x * x - 1.34811020 * x * x + 2.18555832 * x - 0.20219683
    } else if t <= 4000.0 {
        -0.9549476 * x * x * x - 1.37418593 * x * x + 2.09137015 * x - 0.16748867
    } else {
        3.0817580 * x * x * x - 5.87338670 * x * x + 3.75112997 * x - 0.37001483
    };
    [x, y]
}

/// The luminance weights of linear sRGB (IEC 61966-2-1).
pub const LUMINANCE: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

/// CIE XYZ to linear sRGB, IEC 61966-2-1.
fn to_srgb(xyz: [f64; 3]) -> [f64; 3] {
    let [x, y, z] = xyz;
    [
        3.2404542 * x - 1.5371385 * y - 0.4985314 * z,
        -0.9692660 * x + 1.8760108 * y + 0.0415560 * z,
        0.0556434 * x - 0.2040259 * y + 1.0572252 * z,
    ]
}

/// A chromaticity as linear sRGB of luminance 1, brought into the
/// gamut by mixing with white of the same luminance (the module's
/// notes).
pub fn in_gamut(xy: [f64; 2]) -> Vec3 {
    let [x, y] = xy;
    let rgb = to_srgb([x / y, 1.0, (1.0 - x - y) / y]);
    // White of luminance 1 is (1, 1, 1). The least mix t of it that
    // leaves no channel negative: rgb + t (1 - rgb) >= 0.
    let t = rgb.iter().filter(|&&c| c < 0.0).map(|&c| -c / (1.0 - c)).fold(0.0, f64::max);
    let mixed = rgb.map(|c| c + t * (1.0 - c));
    Vec3::new(mixed[0] as f32, mixed[1] as f32, mixed[2] as f32)
}

impl Colour {
    /// As linear sRGB of luminance 1.
    pub fn rgb(self) -> Vec3 {
        // Lights ask for these many times a frame.
        static OFTEN: LazyLock<[(Colour, Vec3); 6]> = LazyLock::new(|| {
            [Colour::AviationRed, Colour::AviationGreen, Colour::AviationYellow, Colour::AviationBlue, INCANDESCENT, XENON].map(|colour| (colour, in_gamut(chromaticity(colour))))
        });
        OFTEN.iter().find(|(colour, _)| *colour == self).map_or_else(|| in_gamut(chromaticity(self)), |(_, rgb)| *rgb)
    }

    /// CIE 1931 chromaticity.
    pub fn xy(self) -> [f64; 2] {
        chromaticity(self)
    }
}

/// The white of an incandescent lamp behind clear glass, as aviation
/// white from the ground's fixtures is: CIE illuminant A's temperature.
pub const INCANDESCENT: Colour = Colour::White { kelvin: 2856.0 };

/// The white of a xenon flash tube, about 6,000 K: "an unfiltered xenon
/// gas discharge lamp (approximately 4,000-8,000 degrees Kelvin)", FAA
/// AC 150/5345-51B, paragraph 3.5.
pub const XENON: Colour = Colour::White { kelvin: 6000.0 };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_have_luminance_one() {
        for c in [Colour::AviationRed, Colour::AviationGreen, Colour::AviationYellow, Colour::AviationBlue, INCANDESCENT, XENON] {
            let rgb = c.rgb();
            assert!((rgb.dot(LUMINANCE) - 1.0).abs() < 1e-3, "{c:?}: {rgb}");
            assert!(rgb.min_element() >= -1e-6, "{c:?}: {rgb}");
        }
    }

    /// 14 CFR 23.1397: the red and green are in their regions.
    #[test]
    fn aviation_red_and_green_are_in_their_regions() {
        let [x, y] = Colour::AviationRed.xy();
        assert!(y <= 0.335 && 1.0 - x - y <= 0.002);
        let [x, y] = Colour::AviationGreen.xy();
        assert!(x <= 0.440 - 0.320 * y && x <= y - 0.170 && y >= 0.390 - 0.170 * x);
        let [x, y] = Colour::AviationBlue.xy();
        assert!(y <= 0.065 + 0.805 * x && y <= 0.400 - x && x <= 0.600 * y + 0.133);
    }

    /// The locus against CIE's own chromaticities of illuminant A
    /// (2856 K: 0.44757, 0.40745) and of a 6500 K black body (0.3135,
    /// 0.3237).
    #[test]
    fn planckian_locus_is_the_cie_s() {
        let [x, y] = planckian(2856.0);
        assert!((x - 0.44757).abs() < 5e-4 && (y - 0.40745).abs() < 5e-4, "{x} {y}");
        let [x, y] = planckian(6500.0);
        assert!((x - 0.3135).abs() < 5e-4 && (y - 0.3237).abs() < 5e-4, "{x} {y}");
    }

    /// Red is mostly red, green mostly green, an incandescent white warm.
    #[test]
    fn colours_look_like_their_names() {
        let r = Colour::AviationRed.rgb();
        assert!(r.x > 5.0 * r.y && r.x > 5.0 * r.z);
        let g = Colour::AviationGreen.rgb();
        assert!(g.y > g.x && g.y > g.z);
        let b = Colour::AviationBlue.rgb();
        assert!(b.z > b.x && b.z > b.y);
        let w = INCANDESCENT.rgb();
        assert!(w.x > w.y && w.y > w.z);
    }
}
