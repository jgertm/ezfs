//! The stars: the Yale Bright Star Catalogue, 5th revised edition
//! (Hoffleit and Warren, 1991; CDS catalogue V/50), every star to about
//! visual magnitude 6.5, which is what the eye sees on a dark night.
//!
//! The build reads the catalogue and writes `assets/sky/stars.bin`
//! (`sky/src/bin/stars.rs`), which the page loads:
//!
//! ```text
//! "STARS001"                    8 bytes
//! count                         u32
//! count stars, each 9 f32:
//!   x, y, z                     unit vector at epoch J2000.0, in the
//!                               mean equator and equinox of J2000.0
//!   dx, dy, dz                  its change per Julian year: the
//!                               proper motion
//!   r, g, b                     illuminance outside the atmosphere, lx,
//!                               as linear sRGB
//! ```
//!
//! Little-endian. A star's colour is that of a black body at the
//! temperature its B-V index gives by Ballesteros's formula
//! ("New insights into black bodies", EPL 97, 34008, 2012), scaled so
//! that its luminance is the illuminance of its V magnitude: V is near
//! enough the eye's photopic band for this.

use glam::{DVec3, Vec3};

use crate::frames::unit;

pub const MAGIC: &[u8; 8] = b"STARS001";

/// A star as the renderer takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Star {
    pub direction: Vec3,
    pub motion: Vec3,
    pub illuminance: Vec3,
}

impl Star {
    /// Its direction at `years` Julian years after J2000.0.
    pub fn at(&self, years: f32) -> Vec3 {
        (self.direction + self.motion * years).normalize()
    }
}

/// A star of the catalogue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub hr: u32,
    /// J2000.0, rad.
    pub ra: f64,
    pub dec: f64,
    /// Proper motion, rad per year: in right ascension times the cosine
    /// of the declination, and in declination.
    pub pm_ra: f64,
    pub pm_dec: f64,
    pub v: f64,
    pub b_v: Option<f64>,
}

/// Reads the catalogue's fixed-width lines (its ReadMe gives the
/// columns). Entries without a position, which are objects since
/// removed from the catalogue, are left out.
pub fn read_catalogue(text: &str) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = format!("{line:<197}");
        // 1-based, inclusive.
        let field = |from: usize, to: usize| line.get(from - 1..to).unwrap_or("").trim();
        let number = |from, to| field(from, to).parse::<f64>();
        if field(76, 77).is_empty() {
            continue;
        }
        let at = |e: std::num::ParseFloatError| format!("line {}: {e}", n + 1);
        let ra_hours = number(76, 77).map_err(at)? + number(78, 79).map_err(at)? / 60.0 + number(80, 83).map_err(at)? / 3600.0;
        let dec_degrees = number(85, 86).map_err(at)? + number(87, 88).map_err(at)? / 60.0 + number(89, 90).map_err(at)? / 3600.0;
        let sign = if field(84, 84) == "-" { -1.0 } else { 1.0 };
        let arcsec = crate::frames::ARCSECOND;
        entries.push(Entry {
            hr: field(1, 4).parse().map_err(|e| format!("line {}: {e}", n + 1))?,
            ra: (ra_hours * 15.0).to_radians(),
            dec: (sign * dec_degrees).to_radians(),
            pm_ra: number(149, 154).unwrap_or(0.0) * arcsec,
            pm_dec: number(155, 160).unwrap_or(0.0) * arcsec,
            v: number(103, 107).map_err(at)?,
            b_v: number(110, 114).ok(),
        });
    }
    Ok(entries)
}

/// The temperature of a black body of the colour B-V, K: Ballesteros
/// (2012).
pub fn temperature(b_v: f64) -> f64 {
    4600.0 * (1.0 / (0.92 * b_v + 1.7) + 1.0 / (0.92 * b_v + 0.62))
}

/// The direction of a catalogue entry and its change per year.
pub fn direction(entry: &Entry) -> (DVec3, DVec3) {
    let p = unit(entry.ra, entry.dec);
    // East along the equator and north along the meridian.
    let east = DVec3::new(-entry.ra.sin(), entry.ra.cos(), 0.0);
    let north = p.cross(east);
    (p, east * entry.pm_ra + north * entry.pm_dec)
}

/// Writes the stars file.
pub fn encode(stars: &[Star]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend((stars.len() as u32).to_le_bytes());
    for s in stars {
        for v in [s.direction, s.motion, s.illuminance] {
            for x in v.to_array() {
                out.extend(x.to_le_bytes());
            }
        }
    }
    out
}

/// Reads the stars file.
pub fn decode(bytes: &[u8]) -> Result<Vec<Star>, String> {
    let rest = bytes.strip_prefix(MAGIC.as_slice()).ok_or("not a stars file")?;
    let count = u32::from_le_bytes(rest.get(..4).ok_or("truncated")?.try_into().expect("four bytes")) as usize;
    let body = &rest[4..];
    if body.len() != count * 36 {
        return Err(format!("{count} stars need {} bytes, there are {}", count * 36, body.len()));
    }
    let f = |i: usize| f32::from_le_bytes(body[4 * i..4 * i + 4].try_into().expect("four bytes"));
    Ok((0..count)
        .map(|s| {
            let v = |k: usize| Vec3::new(f(9 * s + 3 * k), f(9 * s + 3 * k + 1), f(9 * s + 3 * k + 2));
            Star {
                direction: v(0),
                motion: v(1),
                illuminance: v(2),
            }
        })
        .collect())
}


/// The colour of a black body at `temperature` (K) as linear sRGB with a
/// luminance of 1: Planck's law against the colour-matching functions.
pub fn black_body(temperature: f64, cmf: &crate::atmosphere::ColourMatching) -> [f64; 3] {
    // Second radiation constant, m K (CODATA 2018: h c / k).
    const C2: f64 = 1.438_776_877e-2;
    let mut xyz = [0.0; 3];
    for (w, bar) in cmf.wavelengths.iter().zip(&cmf.xyz) {
        let lambda = w * 1e-9;
        let radiance = 1.0 / (lambda.powi(5) * ((C2 / (lambda * temperature)).exp() - 1.0));
        for c in 0..3 {
            xyz[c] += bar[c] * radiance;
        }
    }
    let rgb = crate::atmosphere::xyz_to_srgb(xyz);
    rgb.map(|c| c / xyz[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of the catalogue (CDS V/50), as published.
    const SIRIUS: &str = "2491  9Alp CMaBD-16 1591  48915151881 257I   5423           064044.6-163444064508.9-164258227.22-08.88-1.46   0.00 -0.05 -0.03   A1Vm               -0.553-1.205";
    const POLARIS: &str = " 424  1Alp UMiBD+88    8   8890   308 907    1477  Alp UMi  012233.7+884626023148.7+891551123.28 26.46 2.02  +0.60 +0.38 +0.31   F7:Ib-II          v+0.038-0.015";

    #[test]
    fn the_catalogue_is_read() {
        let stars = read_catalogue(&format!("{SIRIUS}\n{POLARIS}\n")).unwrap();
        let sirius = stars[0];
        assert_eq!(sirius.hr, 2491);
        assert!((sirius.ra.to_degrees() - (6.0 + 45.0 / 60.0 + 8.9 / 3600.0) * 15.0).abs() < 1e-9);
        assert!((sirius.dec.to_degrees() + 16.0 + 42.0 / 60.0 + 58.0 / 3600.0).abs() < 1e-9);
        assert_eq!((sirius.v, sirius.b_v), (-1.46, Some(0.0)));
        assert!((sirius.pm_dec / crate::frames::ARCSECOND + 1.205).abs() < 1e-9);
        assert!((stars[1].dec.to_degrees() - 89.264_166).abs() < 1e-5);
    }

    #[test]
    fn colours_are_temperatures() {
        // The sun's B-V of 0.65 is about its 5,800 K.
        assert!((temperature(0.65) - 5800.0).abs() < 100.0, "{}", temperature(0.65));
        assert!(temperature(0.0) > 9000.0);
    }

    #[test]
    fn the_file_goes_there_and_back() {
        let star = Star {
            direction: Vec3::X,
            motion: Vec3::new(0.0, 1e-6, 0.0),
            illuminance: Vec3::new(1e-6, 2e-6, 3e-6),
        };
        assert_eq!(decode(&encode(&[star, star])).unwrap(), vec![star, star]);
        assert!(decode(b"STARS001\x01\x00\x00\x00").is_err());
    }
}
