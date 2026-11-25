//! What the air does to light: the coefficients the renderer's
//! atmosphere is drawn with, worked out from published spectra when the
//! simulator is built (`sky/src/bin/atmosphere.rs`).
//!
//! The renderer carries light in three channels, the red, green and
//! blue of linear sRGB scaled so that luminance is in cd/m² and
//! illuminance in lux. Scattering and absorption are evaluated at one
//! wavelength for each channel, 680, 550 and 440 nm, and the sun's light
//! in each channel is the integral of its spectrum against that
//! channel's colour-matching function, so that sunlight outside the
//! atmosphere has exactly its true colour and brightness. Light the air
//! scatters is corrected by Bruneton's factors for a spectrum that falls
//! as λ^-3 across each channel. This is the method of Bruneton,
//! "Precomputed Atmospheric Scattering: a New Implementation" (2017,
//! https://ebruneton.github.io/precomputed_atmospheric_scattering/,
//! `ComputeSpectralRadianceToLuminanceFactors`), whose evaluation found
//! three wavelengths within a few percent of a full spectral rendering.
//!
//! Sources:
//!
//! - **Sunlight**: the TSIS-1 Hybrid Solar Reference Spectrum, version 2
//!   (Coddington et al., Geophysical Research Letters 48, e2020GL091709,
//!   2021; Earth and Space Science 10, e2022EA002637, 2023), at one
//!   astronomical unit.
//! - **Colour**: the CIE 1931 2° colour-matching functions (CIE 018:2019,
//!   doi:10.25039/CIE.DS.xvudnb9b), and the sRGB primaries of IEC
//!   61966-2-1:1999. 683 lm/W is the luminous efficacy at 540 THz (SI
//!   brochure, 9th ed., the definition of the candela).
//! - **Air**: Rayleigh scattering by the formulas of Bodhaine et al., "On
//!   Rayleigh Optical Depth Calculations", J. Atmos. Oceanic Technol.
//!   16, 1854 (1999): the refractive index of Peck and Reeder (1972) with
//!   their correction for CO₂, and the King factors of Bates (1984). Its
//!   density with height is the U.S. Standard Atmosphere 1976
//!   (`sim::atmosphere`).
//! - **Ozone**: the absorption cross-sections of Serdyuchenko et al.,
//!   Atmos. Meas. Tech. 7, 625 (2014), at 293 K. A column of 300 Dobson
//!   units, the global mean, laid between 10 and 40 km in Bruneton's
//!   (2017) triangular profile, peaking at 25 km.
//! - **Aerosol** is weather, not a constant: `Aerosol` is one clear day.
//!
//! What this leaves out is listed in the README, under World.

use serde::{Deserialize, Serialize};

/// The wavelengths the three channels are evaluated at, nm: Bruneton's
/// (2017) kLambdaR, kLambdaG and kLambdaB.
pub const WAVELENGTHS: [f64; 3] = [680.0, 550.0, 440.0];

/// The top of the atmosphere, m above sea level. Above 100 km the air is
/// a millionth of its density at sea level, and scatters nothing that
/// shows.
pub const TOP: f64 = 100_000.0;

/// How many heights the density profiles are given at, evenly from sea
/// level to `TOP`. Mirrored by DENSITY_SAMPLES in
/// render/shaders/atmosphere.wgsl.
pub const DENSITY_SAMPLES: usize = 64;

/// Molecules of air per cubic metre at 288.15 K and 1013.25 hPa:
/// Bodhaine et al. (1999), Ns = 2.546899e19 cm^-3.
pub const AIR_NUMBER_DENSITY: f64 = 2.546_899e25;

/// The CO₂ in the air, parts per volume: 420 ppm, the global mean of
/// 2023 (NOAA Global Monitoring Laboratory, globally averaged marine
/// surface annual mean, 419.3 ppm).
pub const CO2: f64 = 420e-6;

/// One Dobson unit, molecules per square metre: 2.6867e20 (the number of
/// molecules in a layer 10 µm thick at 273.15 K and 1013.25 hPa).
pub const DOBSON_UNIT: f64 = 2.6867e20;

/// The ozone column, Dobson units.
pub const OZONE_COLUMN: f64 = 300.0;

/// Lumens per watt at 540 THz.
pub const LUMINOUS_EFFICACY: f64 = 683.0;

/// From CIE XYZ to linear sRGB: IEC 61966-2-1:1999, rows.
const XYZ_TO_SRGB: [[f64; 3]; 3] = [
    [3.2406, -1.5372, -0.4986],
    [-0.9689, 1.8758, 0.0415],
    [0.0557, -0.2040, 1.0570],
];

/// Linear sRGB of a CIE XYZ colour.
pub fn xyz_to_srgb(xyz: [f64; 3]) -> [f64; 3] {
    XYZ_TO_SRGB.map(|row| row[0] * xyz[0] + row[1] * xyz[1] + row[2] * xyz[2])
}

/// Aerosol: the particles of a clear day. Weather will vary it; until
/// there is weather it is this one day everywhere.
#[derive(Clone, Copy, Debug)]
pub struct Aerosol {
    /// Optical depth of the whole column at 550 nm.
    pub optical_depth: f64,
    /// Ångström exponent: extinction goes as λ^-α.
    pub angstrom: f64,
    /// Scale height, m: density goes as exp(-h / H) above sea level.
    pub scale_height: f64,
    /// Single-scattering albedo: the fraction of extinction that is
    /// scattering.
    pub albedo: f64,
    /// Asymmetry of the phase function.
    pub g: f64,
}

/// A clear day. The optical depth of 0.1 at 550 nm is a choice, not a
/// published constant: a clear day over land, where the mean is higher.
/// The Ångström exponent of 1.3 is Ångström's own typical value
/// (Geografiska Annaler 11, 1929).
/// The scale height of 1.2 km, the single-scattering albedo of 0.9 and
/// the asymmetry of 0.8 are Bruneton's (2017). Visibility comes to about
/// 40 km.
pub const CLEAR_DAY: Aerosol = Aerosol {
    optical_depth: 0.1,
    angstrom: 1.3,
    scale_height: 1200.0,
    albedo: 0.9,
    g: 0.8,
};

/// A spectrum sampled at wavelengths in increasing order, nm.
#[derive(Clone, Debug)]
pub struct Spectrum {
    pub wavelengths: Vec<f64>,
    pub values: Vec<f64>,
}

impl Spectrum {
    /// Linear interpolation, 0 outside.
    pub fn at(&self, wavelength: f64) -> f64 {
        let w = &self.wavelengths;
        if w.is_empty() || wavelength < w[0] || wavelength > w[w.len() - 1] {
            return 0.0;
        }
        let i = w.partition_point(|&x| x <= wavelength).clamp(1, w.len() - 1);
        let f = (wavelength - w[i - 1]) / (w[i] - w[i - 1]);
        self.values[i - 1] + f * (self.values[i] - self.values[i - 1])
    }

    /// The mean over a band `width` nm wide centred on `wavelength`.
    pub fn mean(&self, wavelength: f64, width: f64) -> f64 {
        let n = 50;
        (0..n).map(|i| self.at(wavelength - width / 2.0 + width * (i as f64 + 0.5) / n as f64)).sum::<f64>() / n as f64
    }
}

/// The CIE colour-matching functions at whole nanometres, in air.
#[derive(Clone, Debug)]
pub struct ColourMatching {
    pub wavelengths: Vec<f64>,
    pub xyz: Vec<[f64; 3]>,
}

/// Reads the CIE's CSV: `λ,x̄,ȳ,z̄` per line, no header.
pub fn read_cie(text: &str) -> Result<ColourMatching, String> {
    let mut cmf = ColourMatching { wavelengths: Vec::new(), xyz: Vec::new() };
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let fields: Result<Vec<f64>, _> = line.trim().split(',').map(|f| f.trim().parse::<f64>()).collect();
        match fields.map_err(|e| format!("line {}: {e}", n + 1))?.as_slice() {
            [w, x, y, z] => {
                cmf.wavelengths.push(*w);
                cmf.xyz.push([*x, *y, *z]);
            }
            _ => return Err(format!("line {}: expected four numbers", n + 1)),
        }
    }
    Ok(cmf)
}

/// Reads LISIRD's CSV of the TSIS-1 HSRS: a header, then wavelength
/// (nm, vacuum), irradiance (W m^-2 nm^-1), uncertainty, bandwidth.
pub fn read_tsis(text: &str) -> Result<Spectrum, String> {
    let mut s = Spectrum { wavelengths: Vec::new(), values: Vec::new() };
    for (n, line) in text.lines().enumerate().skip(1).filter(|(_, l)| !l.trim().is_empty()) {
        let mut fields = line.split(',').map(|f| f.trim().parse::<f64>());
        let (Some(Ok(w)), Some(Ok(e))) = (fields.next(), fields.next()) else {
            return Err(format!("line {}: expected wavelength and irradiance", n + 1));
        };
        s.wavelengths.push(w);
        s.values.push(e);
    }
    Ok(s)
}

/// Reads the Serdyuchenko-Gorshelev table: header lines that do not
/// start with a number, then wavelength (nm, vacuum) and the
/// cross-section (cm²) at 293 K and colder.
pub fn read_ozone(text: &str) -> Result<Spectrum, String> {
    let mut s = Spectrum { wavelengths: Vec::new(), values: Vec::new() };
    for line in text.lines() {
        let mut fields = line.split_whitespace().map(str::parse::<f64>);
        if let (Some(Ok(w)), Some(Ok(sigma))) = (fields.next(), fields.next()) {
            s.wavelengths.push(w);
            s.values.push(sigma);
        }
    }
    if s.wavelengths.len() < 1000 {
        return Err("too few rows of ozone cross-sections".into());
    }
    Ok(s)
}

/// (n - 1) of standard air (288.15 K, 1013.25 hPa) with `co2` parts per
/// volume of CO₂, at a vacuum wavelength in nm: Bodhaine et al. (1999),
/// equations 18 and 19 (Peck and Reeder, 1972).
pub fn refractivity(wavelength: f64, co2: f64) -> f64 {
    let inv2 = 1.0 / (wavelength / 1000.0).powi(2);
    let n300 = (8060.51 + 2_480_990.0 / (132.274 - inv2) + 17_455.7 / (39.329_57 - inv2)) * 1e-8;
    n300 * (1.0 + 0.54 * (co2 - 0.0003))
}

/// The King factor of air: Bodhaine et al. (1999), equations 5, 6 and
/// 23, from Bates (1984).
pub fn king_factor(wavelength: f64, co2: f64) -> f64 {
    let inv2 = 1.0 / (wavelength / 1000.0).powi(2);
    let n2 = 1.034 + 3.17e-4 * inv2;
    let o2 = 1.096 + 1.385e-3 * inv2 + 1.448e-4 * inv2 * inv2;
    let c = co2 * 100.0;
    (78.084 * n2 + 20.946 * o2 + 0.934 * 1.00 + c * 1.15) / (78.084 + 20.946 + 0.934 + c)
}

/// The Rayleigh scattering cross-section of a molecule of air, m²:
/// Bodhaine et al. (1999), equation 22.
pub fn rayleigh_cross_section(wavelength: f64, co2: f64) -> f64 {
    let n = 1.0 + refractivity(wavelength, co2);
    let lambda = wavelength * 1e-9;
    let pi3 = std::f64::consts::PI.powi(3);
    24.0 * pi3 * (n * n - 1.0).powi(2) / (lambda.powi(4) * AIR_NUMBER_DENSITY.powi(2) * (n * n + 2.0).powi(2))
        * king_factor(wavelength, co2)
}

/// A wavelength in standard air for one in vacuum, nm.
pub fn in_air(vacuum: f64) -> f64 {
    vacuum / (1.0 + refractivity(vacuum, CO2))
}

/// The atmosphere as the renderer takes it. Coefficients are per metre
/// at a density of 1, for the channels of `WAVELENGTHS`. The file the
/// build writes, `assets/sky/atmosphere.json`, is this as JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Atmosphere {
    pub rayleigh_scattering: [f64; 3],
    pub mie_scattering: [f64; 3],
    pub mie_extinction: [f64; 3],
    pub mie_g: f64,
    pub ozone_absorption: [f64; 3],
    /// Bruneton's factors for light the air scatters, over those for
    /// sunlight.
    pub scattered: [f64; 3],
    /// The sun's illuminance at one astronomical unit outside the
    /// atmosphere, lx, as linear sRGB.
    pub sun_illuminance: [f64; 3],
    /// m above sea level.
    pub top: f64,
    /// Density of air, aerosol and ozone relative to that the
    /// coefficients are for, at `DENSITY_SAMPLES` heights evenly from 0
    /// to `top`.
    pub density: Vec<[f64; 3]>,
}

/// The density of the ozone layer relative to its peak: Bruneton's
/// (2017) profile, rising from 10 km to a peak at 25 km and falling to
/// nothing at 40 km.
fn ozone_profile(height: f64) -> f64 {
    (1.0 - (height - 25_000.0).abs() / 15_000.0).max(0.0)
}

/// Works out the atmosphere from the spectra.
pub fn atmosphere(sun: &Spectrum, cmf: &ColourMatching, ozone: &Spectrum, aerosol: Aerosol) -> Atmosphere {
    // The colour-matching functions are tabulated in air, the spectra in
    // vacuum: each is read at the vacuum wavelength of the CMF's.
    let vacuum = |air: f64| air * (1.0 + refractivity(air, CO2));
    // Bruneton's conversion factors, for a spectrum shaped like the sun's
    // times (λ / λc)^power within each channel.
    let factors = |power: f64| -> [f64; 3] {
        let mut k = [0.0; 3];
        for (w, xyz) in cmf.wavelengths.iter().zip(&cmf.xyz) {
            let bar = xyz_to_srgb(*xyz);
            let s = sun.at(vacuum(*w));
            for c in 0..3 {
                k[c] += bar[c] * s / sun.at(WAVELENGTHS[c]) * (w / WAVELENGTHS[c]).powf(power);
            }
        }
        k.map(|k| k * LUMINOUS_EFFICACY)
    };
    let sunlight = factors(0.0);
    let sky = factors(-3.0);
    let sun_illuminance = std::array::from_fn(|c| sunlight[c] * sun.at(WAVELENGTHS[c]));
    let scattered = std::array::from_fn(|c| sky[c] / sunlight[c]);

    let rayleigh_scattering = WAVELENGTHS.map(|w| rayleigh_cross_section(w, CO2) * AIR_NUMBER_DENSITY);
    let mie_extinction = WAVELENGTHS.map(|w| aerosol.optical_depth / aerosol.scale_height * (w / 550.0).powf(-aerosol.angstrom));
    let mie_scattering = mie_extinction.map(|e| e * aerosol.albedo);
    // Peak number density so that the triangle, 15 km to each side,
    // holds the column. The cross-section is averaged over 1 nm, the
    // spectrum's own resolution being finer.
    let ozone_peak = OZONE_COLUMN * DOBSON_UNIT / 15_000.0;
    let ozone_absorption = WAVELENGTHS.map(|w| ozone.mean(w, 1.0) * 1e-4 * ozone_peak);

    let sea_level = sim::atmosphere::density(0.0);
    // Air relative to standard sea level, where the number density is
    // AIR_NUMBER_DENSITY.
    let air_at_standard = sim::atmosphere::SEA_LEVEL_PRESSURE / (sim::atmosphere::GAS_CONSTANT * 288.15);
    debug_assert!((sea_level - air_at_standard).abs() < 1e-9);
    let density = (0..DENSITY_SAMPLES)
        .map(|i| {
            let h = TOP * i as f64 / (DENSITY_SAMPLES - 1) as f64;
            [sim::atmosphere::density(h) / sea_level, (-h / aerosol.scale_height).exp(), ozone_profile(h)]
        })
        .collect();
    Atmosphere {
        rayleigh_scattering,
        mie_scattering,
        mie_extinction,
        mie_g: aerosol.g,
        ozone_absorption,
        scattered,
        sun_illuminance,
        top: TOP,
        density,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bodhaine et al. (1999), table 3, for 360 ppm of CO₂: the
    /// cross-section at 550 nm is 4.5105e-27 cm² and the King factor
    /// 1.04882.
    #[test]
    fn rayleigh_scattering_is_bodhaine_s() {
        let sigma = rayleigh_cross_section(550.0, 360e-6) * 1e4;
        assert!((sigma / 4.5105e-27 - 1.0).abs() < 2e-4, "{sigma}");
        assert!((king_factor(550.0, 360e-6) - 1.04882).abs() < 1e-5);
    }

    /// Through the standard atmosphere, the Rayleigh optical depth at
    /// 550 nm comes to Bodhaine's 0.09707 for 1013.25 hPa at 45° N, to
    /// within what the different gravity makes.
    #[test]
    fn the_air_s_optical_depth_is_bodhaine_s() {
        let beta = rayleigh_cross_section(550.0, 360e-6) * AIR_NUMBER_DENSITY;
        let sea_level = sim::atmosphere::density(0.0);
        let n = 20_000;
        let depth: f64 = (0..n)
            .map(|i| {
                let h = TOP * (i as f64 + 0.5) / n as f64;
                beta * sim::atmosphere::density(h) / sea_level * TOP / n as f64
            })
            .sum();
        assert!((depth / 0.09707 - 1.0).abs() < 0.005, "{depth}");
    }

    #[test]
    fn spectra_are_interpolated() {
        let s = Spectrum { wavelengths: vec![500.0, 510.0], values: vec![1.0, 3.0] };
        assert_eq!(s.at(505.0), 2.0);
        assert_eq!(s.at(499.0), 0.0);
        assert!((s.mean(505.0, 2.0) - 2.0).abs() < 1e-12);
    }
}
