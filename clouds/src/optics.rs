//! How much light cloud takes out: its extinction coefficient, from the
//! water it holds.
//!
//! Droplets are far larger than the wavelength of light, so cloud is
//! grey, and a volume of them of liquid water content W (kg/m³) and
//! effective radius r_e takes out light at
//!
//!     σ = 3 W / (2 ρ_w r_e)
//!
//! per metre (Stephens, "Radiation profiles in extended water clouds.
//! II: Parameterization schemes", J. Atmos. Sci. 35, 2123, 1978,
//! equation 10, for an extinction efficiency of 2). The water grows with
//! height above the cloud's base as rising air cools and condenses it:
//! at a rate a little under the adiabatic one, taken here as 1 g/m³ per
//! km, which gives the marine stratus of Iacobellis and Cayan (2013,
//! paragraph 25) its 0.3 g/m³ at the top of its 300 m. Their droplets of
//! 10 µm, OPAC's (Hess, Koepke and Schult 1998) for marine stratus, are
//! taken for every water cloud.
//!
//! Cirrus is ice, and too thin and varied for its water to be worth
//! following: it is given the mean optical depth Sassen and Comstock
//! measured over Utah, 0.75 at visible wavelengths over a mean depth of
//! 1.8 km ("A Midlatitude Cirrus Cloud Climatology from the Facility for
//! Atmospheric Remote Sensing. Part III: Radiative Properties", J. Atmos.
//! Sci. 58, 2113, 2001), evenly through its depth.

use crate::Kind;

/// The density of liquid water, kg/m³.
pub const WATER_DENSITY: f64 = 1000.0;

/// The effective radius of the droplets of a water cloud, m.
pub const EFFECTIVE_RADIUS: f64 = 10e-6;

/// How fast the water in a cloud grows with height above its base,
/// kg/m³ per m: 1 g/m³ per km.
pub const WATER_GRADIENT: f64 = 1e-6;

/// The most water a cloud holds, kg/m³: 1 g/m³, the liquid water of a
/// large fair-weather cumulus a kilometre above its base, beyond which a
/// cumulus here does not grow.
pub const MAX_WATER: f64 = 1e-3;

/// Cirrus: its mean optical depth and the depth it is spread over, m.
pub const CIRRUS_OPTICAL_DEPTH: f64 = 0.75;
pub const CIRRUS_DEPTH: f64 = 1800.0;

/// The extinction coefficient of cloud wholly filling the air `above`
/// metres over the base of a layer of `kind`, per m.
pub fn extinction(kind: Kind, above: f64) -> f64 {
    match kind {
        Kind::Cirrus => CIRRUS_OPTICAL_DEPTH / CIRRUS_DEPTH,
        _ => {
            let water = (WATER_GRADIENT * above.max(0.0)).min(MAX_WATER);
            1.5 * water / (WATER_DENSITY * EFFECTIVE_RADIUS)
        }
    }
}

/// The optical depth straight through a layer of `kind` `depth` metres
/// deep, were it all cloud.
pub fn optical_depth(kind: Kind, depth: f64) -> f64 {
    match kind {
        Kind::Cirrus => CIRRUS_OPTICAL_DEPTH * depth / CIRRUS_DEPTH,
        _ => {
            // The water grows linearly to its cap, then stays.
            let k = 1.5 / (WATER_DENSITY * EFFECTIVE_RADIUS);
            let full = MAX_WATER / WATER_GRADIENT;
            let rising = depth.min(full);
            k * (0.5 * WATER_GRADIENT * rising * rising + MAX_WATER * (depth - rising).max(0.0))
        }
    }
}

/// The meteorological optical range in air of extinction `sigma` per m:
/// the distance over which it takes out 95% of a beam (WMO-No. 8), m.
pub fn visibility(sigma: f64) -> f64 {
    sim_contrast() / sigma.max(1e-12)
}

/// The extinction, per m, of air with a visibility of `range` m.
pub fn extinction_of(range: f64) -> f64 {
    sim_contrast() / range
}

/// -ln 0.05, the contrast the visibility is reckoned at: as
/// `sim::atmosphere::VISIBILITY_CONTRAST`.
fn sim_contrast() -> f64 {
    2.995_732_273_553_991
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marine_stratus_is_as_published() {
        // 0.3 g/m³ of 10 µm droplets at the top of 300 m of stratus:
        // 0.045 per metre, which leaves 67 m of visibility, and an
        // optical depth of 6.75 for the whole deck.
        assert!((extinction(Kind::Stratus, 300.0) - 0.045).abs() < 1e-12);
        assert!((visibility(0.045) - 66.57).abs() < 0.01);
        assert!((optical_depth(Kind::Stratus, 300.0) - 6.75).abs() < 1e-9);
        // The integral of the extinction.
        let steps = 10_000;
        let sum: f64 = (0..steps).map(|i| extinction(Kind::Cumulus, (i as f64 + 0.5) * 0.3)).sum::<f64>() * 0.3;
        assert!((sum - optical_depth(Kind::Cumulus, 3000.0)).abs() < 1e-6 * sum, "{sum}");
        assert!((optical_depth(Kind::Cirrus, CIRRUS_DEPTH) - 0.75).abs() < 1e-12);
    }
}
