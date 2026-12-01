//! From MODIS's bands to the renderer's colours.
//!
//! The renderer lights surfaces whose reflectance is given in the three
//! channels of linear sRGB (README, Rendering): a surface's colour there
//! is the sRGB of the light it reflects, relative to that of a perfect
//! white reflector, under D65, the white sRGB is defined for. The Blue
//! Marble's reflectances are of three narrow bands of MODIS (Barnes,
//! Pagano and Salomonson, "Prelaunch characteristics of the Moderate
//! Resolution Imaging Spectroradiometer (MODIS) on EOS-AM1", IEEE TGRS
//! 36(4), 1998, Table I): band 3, 459 to 479 nm; band 4, 545 to 565 nm;
//! band 1, 620 to 670 nm. Not sRGB's primaries: each samples the
//! spectrum in a slot 20 to 50 nm wide.
//!
//! So the spectrum is made from the three: each band's reflectance at
//! the band's centre (469, 555, 645 nm), straight lines between, and
//! level beyond the outer two, as natural surfaces' reflectances are
//! smooth over the visible. That spectrum under D65 through the CIE
//! 1931 2-degree colour-matching functions gives XYZ, and IEC
//! 61966-2-1's matrix gives linear sRGB. All of it is linear in the
//! three reflectances: a 3x3 matrix, worked out once from the CIE's
//! tables (pinned in //third_party/sky_data). Then its rows are scaled
//! so that a grey surface, the same in every band, comes out the same
//! grey in every channel: the tables' D65 differs from sRGB's rounded
//! white point by under 0.1%.
//!
//! Above 700 nm vegetation reflects strongly (the "red edge"), which
//! level extrapolation of band 1 does not see; the colour-matching
//! functions have under 0.5% of their weight there, so it hardly
//! matters to the colour.

/// The centres of MODIS bands 1, 4 and 3, nm: red, green, blue.
pub const BAND_CENTRES: [f64; 3] = [645.0, 555.0, 469.0];

/// IEC 61966-2-1:1999, XYZ (D65, Y of white 1) to linear sRGB.
const XYZ_TO_SRGB: [[f64; 3]; 3] = [[3.2406, -1.5372, -0.4986], [-0.9689, 1.8758, 0.0415], [0.0557, -0.2040, 1.0570]];

/// A table of values by whole nanometres, from a CIE CSV: wavelength,
/// then one or more columns.
pub fn read_csv(text: &str) -> Result<Vec<(u32, Vec<f64>)>, String> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let mut fields = line.split(',').map(str::trim);
            let nm: f64 = fields.next().unwrap().parse().map_err(|e| format!("{line}: {e}"))?;
            let values = fields.map(|f| if f == "NaN" { Ok(0.0) } else { f.parse::<f64>().map_err(|e| format!("{line}: {e}")) }).collect::<Result<Vec<_>, _>>()?;
            Ok((nm.round() as u32, values))
        })
        .collect()
}

/// The reflectance at a wavelength of the spectrum made from the three
/// bands' (red, green, blue, as `BAND_CENTRES`).
pub fn spectrum(bands: [f64; 3], nm: f64) -> f64 {
    let [r, g, b] = bands;
    let [cr, cg, cb] = BAND_CENTRES;
    if nm <= cb {
        b
    } else if nm <= cg {
        b + (g - b) * (nm - cb) / (cg - cb)
    } else if nm <= cr {
        g + (r - g) * (nm - cg) / (cr - cg)
    } else {
        r
    }
}

/// Linear sRGB of the light a spectrum reflects under D65, relative to a
/// perfect white reflector's Y, from the CIE's tables: `cmf` the 1931
/// colour-matching functions (x̄, ȳ, z̄), `d65` the illuminant, both at
/// 1 nm.
pub fn srgb_of(reflectance: impl Fn(f64) -> f64, cmf: &[(u32, Vec<f64>)], d65: &[(u32, Vec<f64>)]) -> [f64; 3] {
    let light: std::collections::HashMap<u32, f64> = d65.iter().map(|(nm, v)| (*nm, v[0])).collect();
    let (mut xyz, mut white) = ([0.0; 3], 0.0);
    for (nm, bar) in cmf {
        let Some(&e) = light.get(nm) else { continue };
        let rho = reflectance(*nm as f64);
        for c in 0..3 {
            xyz[c] += rho * e * bar[c];
        }
        white += e * bar[1];
    }
    let xyz = xyz.map(|v| v / white);
    XYZ_TO_SRGB.map(|row| row[0] * xyz[0] + row[1] * xyz[1] + row[2] * xyz[2])
}

/// The matrix from the three bands' reflectances (red, green, blue) to
/// linear sRGB reflectance, rows scaled so that grey stays grey.
pub fn band_matrix(cmf: &[(u32, Vec<f64>)], d65: &[(u32, Vec<f64>)]) -> [[f64; 3]; 3] {
    let columns: Vec<[f64; 3]> = (0..3)
        .map(|k| {
            let mut unit = [0.0; 3];
            unit[k] = 1.0;
            srgb_of(|nm| spectrum(unit, nm), cmf, d65)
        })
        .collect();
    std::array::from_fn(|row| {
        let sum: f64 = (0..3).map(|k| columns[k][row]).sum();
        std::array::from_fn(|k| columns[k][row] / sum)
    })
}

/// The sRGB transfer function's inverse (IEC 61966-2-1), a byte to
/// linear.
pub fn from_srgb_byte(byte: u8) -> f32 {
    let v = byte as f32 / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// Linear to a byte through the sRGB transfer function, rounded.
pub fn to_srgb_byte(linear: f32) -> u8 {
    let l = linear.clamp(0.0, 1.0);
    let v = if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_transfer_goes_there_and_back() {
        for b in 0..=255u8 {
            assert_eq!(to_srgb_byte(from_srgb_byte(b)), b);
        }
    }

    #[test]
    fn the_spectrum_meets_the_bands() {
        let bands = [0.3, 0.1, 0.05];
        for (k, nm) in BAND_CENTRES.iter().enumerate() {
            assert!((spectrum(bands, *nm) - bands[k]).abs() < 1e-12);
        }
        assert_eq!(spectrum(bands, 400.0), 0.05);
        assert_eq!(spectrum(bands, 720.0), 0.3);
    }
}
