//! What the air does to light: the coefficients the renderer's
//! atmosphere is drawn with, worked out from published spectra when the
//! simulator is built (`sky/src/bin/atmosphere.rs`).
//!
//! The renderer carries light through the air at sixteen wavelengths,
//! `SAMPLE_WAVELENGTHS`, and turns it into the three channels of linear
//! sRGB, scaled so that luminance is in cd/m² and illuminance in lux,
//! with `fitted_weights`: per channel, what light at each wavelength
//! contributes, the sun's spectrum and the colour-matching functions
//! folded in, so that sunlight outside the atmosphere has exactly its
//! true colour and brightness. Three wavelengths and Bruneton's
//! conversion factors (Bruneton, "Precomputed Atmospheric Scattering:
//! a New Implementation", 2017), which this replaced, are good to a few
//! percent by day and far off at sunset, when light crosses forty times
//! as much air; `//sky:spectral_test` and the README, "Spectral
//! accuracy", say how far, and how close sixteen come.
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
//!   density with height is the day's: the U.S. Standard Atmosphere 1976
//!   as the weather shifts it (`sim::atmosphere`).
//! - **Ozone**: the absorption cross-sections of Serdyuchenko et al.,
//!   Atmos. Meas. Tech. 7, 625 (2014), at 293 K. A column of 300 Dobson
//!   units, the global mean, laid between 10 and 40 km in Bruneton's
//!   (2017) triangular profile, peaking at 25 km.
//! - **Aerosol** is weather, not a constant (`sim::atmosphere::Aerosol`):
//!   OPAC's types, joined to the air and the ozone in `medium`.
//!
//! What this leaves out is listed in the README, under World.

use serde::{Deserialize, Serialize};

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

/// The wavelengths the renderer carries light at, vacuum nm: sixteen,
/// evenly 20 nm apart across the visible. See `weights` for how light
/// at them is turned into colour, and `//sky:spectral_test` for how
/// close that comes to the whole spectrum.
pub const SAMPLES: usize = 16;
pub const SAMPLE_WAVELENGTHS: [f64; SAMPLES] = {
    let mut w = [0.0; SAMPLES];
    let mut i = 0;
    while i < SAMPLES {
        w[i] = 400.0 + 20.0 * i as f64;
        i += 1;
    }
    w
};

/// How much of the light at wavelength `lambda` (vacuum nm) is carried
/// by each of `samples` (increasing): light is taken as varying
/// linearly between neighbouring samples, and as constant beyond the
/// first and the last. The fractions add up to 1.
pub fn hat(samples: &[f64], lambda: f64) -> Vec<(usize, f64)> {
    let n = samples.len();
    if lambda <= samples[0] {
        return vec![(0, 1.0)];
    }
    if lambda >= samples[n - 1] {
        return vec![(n - 1, 1.0)];
    }
    let i = samples.partition_point(|&s| s <= lambda).clamp(1, n - 1);
    let f = (lambda - samples[i - 1]) / (samples[i] - samples[i - 1]);
    vec![(i - 1, 1.0 - f), (i, f)]
}

/// A vacuum wavelength for one in standard air, nm.
pub fn in_vacuum(air: f64) -> f64 {
    air * (1.0 + refractivity(air, CO2))
}

/// The colour of a spectrum of sunlight changed by `transfer`, a
/// function of vacuum wavelength: what reaches the eye per unit of the
/// sun's light outside the atmosphere, at each wavelength. Linear sRGB,
/// lx (or cd/m² for a transfer per steradian), by the colour-matching
/// functions at every nanometre they are given at.
pub fn colour_of(sun: &Spectrum, cmf: &ColourMatching, transfer: impl Fn(f64) -> f64) -> [f64; 3] {
    let mut rgb = [0.0; 3];
    for (w, xyz) in cmf.wavelengths.iter().zip(&cmf.xyz) {
        let bar = xyz_to_srgb(*xyz);
        let v = in_vacuum(*w);
        let e = sun.at(v) * transfer(v);
        for c in 0..3 {
            rgb[c] += LUMINOUS_EFFICACY * bar[c] * e;
        }
    }
    rgb
}

/// The weights that turn light at `samples` into colour: for each
/// channel of linear sRGB, what one unit of transfer at each sample
/// contributes, lx. The transfer between samples is taken as `hat`
/// does, so these are `colour_of` exactly for a transfer that is linear
/// between the samples. Their sum for a channel is the sun's
/// illuminance in that channel outside the atmosphere.
pub fn weights(samples: &[f64], sun: &Spectrum, cmf: &ColourMatching) -> [Vec<f64>; 3] {
    let mut w = [vec![0.0; samples.len()], vec![0.0; samples.len()], vec![0.0; samples.len()]];
    for (air, xyz) in cmf.wavelengths.iter().zip(&cmf.xyz) {
        let bar = xyz_to_srgb(*xyz);
        let v = in_vacuum(*air);
        let e = sun.at(v);
        for (i, f) in hat(samples, v) {
            for c in 0..3 {
                w[c][i] += LUMINOUS_EFFICACY * bar[c] * e * f;
            }
        }
    }
    w
}

/// The weights, fitted: a quadrature for the spectra that sunlight
/// through the air has, rather than for any spectrum.
///
/// Light the atmosphere passes on is sunlight times sums of
/// exp(-τ(λ)), where the optical depth τ is the air's, the ozone's and
/// the aerosol's columns times their spectra, and once scattered times
/// the λ^-4 of Rayleigh scattering. Those transfers are convex in λ,
/// and a straight line between samples, which `weights` takes, lies
/// above them: by a percent of the light, in twilight. Here the weights
/// are instead those that make the colour of each such transfer, from
/// its values at the samples, come closest to its colour over the whole
/// spectrum: least squares over a family of them, each counted relative
/// to its own luminance, pulled gently towards `weights`, with the
/// colour of the sun's light itself exact. `//sky:spectral_test` holds
/// the result to the whole spectrum on skies that are not in the
/// family.
pub fn fitted_weights(samples: &[f64], sun: &Spectrum, cmf: &ColourMatching, ozone: &Spectrum) -> [Vec<f64>; 3] {
    let n = samples.len();
    let hats = weights(samples, sun, cmf);
    let rayleigh = |w: f64| rayleigh_scattering(w) / rayleigh_scattering(550.0);
    let o600 = ozone_absorption(ozone, 600.0);
    let o3 = |w: f64| ozone_absorption(ozone, w) / o600;
    // The family: Rayleigh optical depths at 550 nm up to 8 (the air
    // straight up is 0.1, along the horizon 3.7), ozone at 600 nm up to
    // 1.5 (straight up 0.04, through the layer edge on 40 times that),
    // aerosol up to 5 with Ångström exponents of 0 and 1.4, each once
    // as it comes and once scattered by air.
    let mut family: Vec<Box<dyn Fn(f64) -> f64>> = Vec::new();
    for &a in &[0.0, 0.05, 0.1, 0.2, 0.4, 0.7, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0] {
        for &o in &[0.0, 0.03, 0.1, 0.3, 0.6, 1.0, 1.5] {
            for &(m, alpha) in &[(0.0, 0.0), (0.5, 0.0), (2.0, 0.0), (5.0, 0.0), (0.5, 1.4), (2.0, 1.4), (5.0, 1.4)] {
                for &p in &[0.0, 4.0] {
                    family.push(Box::new(move |w: f64| {
                        (-a * rayleigh(w) - o * o3(w) - m * (w / 550.0f64).powf(-alpha)).exp() * (w / 550.0f64).powf(-p)
                    }));
                }
            }
        }
    }
    let mut out = [vec![0.0; n], vec![0.0; n], vec![0.0; n]];
    let luminance = |rgb: [f64; 3]| 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    // Normal equations, (AᵀA + k I) w = Aᵀb + k w_hat, with the sun's own
    // colour (a transfer of 1) a row weighted heavily.
    let mut ata = vec![vec![0.0; n]; n];
    let mut atb = [vec![0.0; n], vec![0.0; n], vec![0.0; n]];
    let mut add = |row: &[f64], b: [f64; 3], weight: f64| {
        for i in 0..n {
            for j in 0..n {
                ata[i][j] += weight * row[i] * row[j];
            }
            for c in 0..3 {
                atb[c][i] += weight * row[i] * b[c];
            }
        }
    };
    for f in &family {
        let b = colour_of(sun, cmf, f);
        let y = luminance(b).max(1e-30);
        let row: Vec<f64> = samples.iter().map(|&w| f(w)).collect();
        add(&row, b, 1.0 / (y * y));
    }
    let sun_rgb = colour_of(sun, cmf, |_| 1.0);
    add(&vec![1.0; n], sun_rgb, 1e6 / luminance(sun_rgb).powi(2));
    // The pull towards the hats, small beside the family's rows.
    let k = 1e-6 * (0..n).map(|i| ata[i][i]).sum::<f64>() / n as f64;
    for c in 0..3 {
        let mut m = ata.clone();
        let mut b = atb[c].clone();
        for i in 0..n {
            m[i][i] += k;
            b[i] += k * hats[c][i];
        }
        out[c] = solve(m, b);
    }
    out
}

/// Solves m x = b by Gaussian elimination with partial pivoting.
fn solve(mut m: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| m[i][col].abs().total_cmp(&m[j][col].abs())).unwrap();
        m.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..n {
            let f = m[row][col] / m[col][col];
            for k in col..n {
                m[row][k] -= f * m[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let s: f64 = (row + 1..n).map(|k| m[row][k] * x[k]).sum();
        x[row] = (b[row] - s) / m[row][row];
    }
    x
}

/// The air and the ozone at the renderer's wavelengths, worked out from
/// the published spectra by the build: `assets/sky/atmosphere.json` is
/// this as JSON. The aerosol is weather, and joins them in `medium`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Atmosphere {
    /// `SAMPLE_WAVELENGTHS`, vacuum nm.
    pub wavelengths: Vec<f64>,
    /// The ozone's absorption at the peak of its layer, per metre.
    pub ozone_absorption: Vec<f64>,
    /// `weights`: per channel of linear sRGB, per wavelength.
    pub weights: [Vec<f64>; 3],
    /// The sun's illuminance at one astronomical unit outside the
    /// atmosphere, lx, as linear sRGB: the sums of the weights.
    pub sun_illuminance: [f64; 3],
    /// m above sea level.
    pub top: f64,
}

/// The density of the ozone layer relative to its peak: Bruneton's
/// (2017) profile, rising from 10 km to a peak at 25 km and falling to
/// nothing at 40 km.
pub fn ozone_profile(height: f64) -> f64 {
    (1.0 - (height - 25_000.0).abs() / 15_000.0).max(0.0)
}

/// The peak number density of ozone, per m³, that puts `OZONE_COLUMN`
/// in the triangle of `ozone_profile`, 15 km to each side.
pub const OZONE_PEAK: f64 = OZONE_COLUMN * DOBSON_UNIT / 15_000.0;

/// The ozone's absorption at its peak, per metre, at a vacuum
/// wavelength. The cross-section is averaged over 1 nm, the spectrum's
/// own resolution being finer.
pub fn ozone_absorption(ozone: &Spectrum, wavelength: f64) -> f64 {
    ozone.mean(wavelength, 1.0) * 1e-4 * OZONE_PEAK
}

/// The Rayleigh scattering of air at the standard sea-level density,
/// per metre, at a vacuum wavelength.
pub fn rayleigh_scattering(wavelength: f64) -> f64 {
    rayleigh_cross_section(wavelength, CO2) * AIR_NUMBER_DENSITY
}

/// Works out the atmosphere at the renderer's wavelengths from the
/// spectra.
pub fn atmosphere(sun: &Spectrum, cmf: &ColourMatching, ozone: &Spectrum) -> Atmosphere {
    let weights = fitted_weights(&SAMPLE_WAVELENGTHS, sun, cmf, ozone);
    let sun_illuminance = std::array::from_fn(|c| weights[c].iter().sum());
    Atmosphere {
        wavelengths: SAMPLE_WAVELENGTHS.to_vec(),
        ozone_absorption: SAMPLE_WAVELENGTHS.iter().map(|&w| ozone_absorption(ozone, w)).collect(),
        weights,
        sun_illuminance,
        top: TOP,
    }
}

/// The aerosol's extinction relative to that at 550 nm, at a vacuum
/// wavelength: OPAC's two Ångström exponents, the short one below
/// 500 nm and the long one above, carried on beyond their ranges.
pub fn aerosol_spectrum(optics: &sim::atmosphere::AerosolOptics, wavelength: f64) -> f64 {
    if wavelength >= 500.0 {
        (wavelength / 550.0).powf(-optics.angstrom_long)
    } else {
        (500.0f64 / 550.0).powf(-optics.angstrom_long) * (wavelength / 500.0).powf(-optics.angstrom_short)
    }
}

/// The air's density relative to the standard at sea level, which the
/// Rayleigh coefficients are for, at a height above sea level in the
/// weather: number density goes with mass density.
pub fn air_density(weather: &Weather, height: f64) -> f64 {
    weather.air(height).density / sim::atmosphere::SEA_LEVEL_DENSITY
}

/// The aerosol's extinction at sea level at 550 nm, per metre: what the
/// visibility leaves once the air's own share, at 550 nm, is taken out.
/// No less than nothing: a visibility longer than clean air allows
/// (about 250 km) is clean air.
pub fn aerosol_extinction(weather: &Weather) -> f64 {
    let total = sim::atmosphere::VISIBILITY_CONTRAST / weather.aerosol.visibility.max(1.0);
    (total - rayleigh_scattering(550.0) * air_density(weather, 0.0)).max(0.0)
}

/// The aerosol's optical depth at 550 nm straight up from sea level.
pub fn aerosol_optical_depth(weather: &Weather) -> f64 {
    aerosol_extinction(weather) * weather.aerosol.scale_height
}

use sim::atmosphere::Weather;

/// Everything the air holds that light meets, at some wavelengths, in
/// some weather: coefficients per metre at a density of 1, and the
/// densities with height. What the renderer draws with, at
/// `SAMPLE_WAVELENGTHS`, and what `crate::scattering` integrates at
/// any.
#[derive(Clone, Debug, PartialEq)]
pub struct Medium {
    pub wavelengths: Vec<f64>,
    pub rayleigh_scattering: Vec<f64>,
    pub mie_scattering: Vec<f64>,
    pub mie_extinction: Vec<f64>,
    pub ozone_absorption: Vec<f64>,
    /// The asymmetry of the aerosol's phase function.
    pub mie_g: f64,
    /// m above sea level.
    pub top: f64,
    pub weather: Weather,
}

impl Medium {
    /// The densities of air, aerosol and ozone at a height above sea
    /// level, relative to those the coefficients are for.
    pub fn density(&self, height: f64) -> [f64; 3] {
        let h = height.max(0.0);
        [air_density(&self.weather, h), (-h / self.weather.aerosol.scale_height).exp(), ozone_profile(h)]
    }

    /// The densities at `DENSITY_SAMPLES` heights evenly from sea level
    /// to the top, as the renderer takes them.
    pub fn density_samples(&self) -> Vec<[f64; 3]> {
        (0..DENSITY_SAMPLES).map(|i| self.density(self.top * i as f64 / (DENSITY_SAMPLES - 1) as f64)).collect()
    }
}

/// The medium at `wavelengths` (vacuum nm), with the ozone's absorption
/// at its peak given at each, in `weather`.
pub fn medium(wavelengths: &[f64], ozone_absorption: &[f64], weather: &Weather) -> Medium {
    let optics = weather.aerosol.kind.optics();
    let extinction = aerosol_extinction(weather);
    let mie_extinction: Vec<f64> = wavelengths.iter().map(|&w| extinction * aerosol_spectrum(&optics, w)).collect();
    Medium {
        wavelengths: wavelengths.to_vec(),
        rayleigh_scattering: wavelengths.iter().map(|&w| rayleigh_scattering(w)).collect(),
        mie_scattering: mie_extinction.iter().map(|e| e * optics.albedo).collect(),
        mie_extinction,
        ozone_absorption: ozone_absorption.to_vec(),
        mie_g: optics.g,
        top: TOP,
        weather: *weather,
    }
}

/// The ozone's absorption at its peak at a wavelength between the
/// renderer's samples, as they carry it: linearly between them.
pub fn ozone_absorption_at(a: &Atmosphere, wavelength: f64) -> f64 {
    hat(&a.wavelengths, wavelength).iter().map(|&(i, f)| a.ozone_absorption[i] * f).sum()
}

impl Atmosphere {
    /// The medium at the renderer's wavelengths in `weather`.
    pub fn medium(&self, weather: &Weather) -> Medium {
        medium(&self.wavelengths, &self.ozone_absorption, weather)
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

    /// The visibility is reckoned as OPAC reckons its own: at each
    /// type's visibility, the haze's extinction at 550 nm comes to
    /// OPAC's σe for it (Hess, Koepke and Schult 1998, Table 3, km^-1),
    /// to within the rounding of the visibilities to whole kilometres.
    #[test]
    fn visibility_is_opac_s() {
        use sim::atmosphere::{Aerosol, AerosolKind, Weather};
        let sigma = [0.026, 0.075, 0.175, 0.353, 0.145, 0.090, 0.115, 0.043, 0.023, 0.011];
        for (kind, sigma) in AerosolKind::ALL.into_iter().zip(sigma) {
            let visibility = kind.optics().visibility;
            let weather = Weather { aerosol: Aerosol { visibility, scale_height: 1000.0, kind }, ..Weather::STANDARD };
            let got = aerosol_extinction(&weather) * 1000.0;
            // A whole kilometre of rounding, in extinction.
            let rounding = 3.0 / (visibility / 1000.0 - 0.5) - 3.0 / (visibility / 1000.0 + 0.5);
            assert!((got - sigma).abs() < rounding.max(0.002), "{kind:?}: {got:.4} against {sigma}");
        }
        // The clear day: 0.1 at 550 nm.
        assert!((aerosol_optical_depth(&Weather::STANDARD) - 0.1).abs() < 0.003);
    }

    #[test]
    fn spectra_are_interpolated() {
        let s = Spectrum { wavelengths: vec![500.0, 510.0], values: vec![1.0, 3.0] };
        assert_eq!(s.at(505.0), 2.0);
        assert_eq!(s.at(499.0), 0.0);
        assert!((s.mean(505.0, 2.0) - 2.0).abs() < 1e-12);
    }
}
