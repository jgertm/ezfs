//! The sun's heating of the ground, and what it does to the air above.
//!
//! The ground passes the sun's heat to the air. The air rises, and mixes
//! up to a height that grows through the day; from the heat and that
//! height follows how hard the air is stirred: Deardorff's convective
//! velocity, w* = (g/T · Q · z_i)^(1/3) (Stull, "An Introduction to
//! Boundary Layer Meteorology", 1988, section 4.2).

use std::f64::consts::{PI, TAU};

use clouds::marine::{AIR_HEAT_CAPACITY, NOON_HEATING, WATER_HEATING};
use clouds::{Clouds, Kind};
use geodesy::Geodetic;

use crate::atmosphere::G0;
use crate::gusts::Scale;

/// Where the sun is from a place: the terms of the sine of its elevation,
/// `level + swing · cos(hour)`, and its hour angle, rad, 0 at noon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    level: f64,
    swing: f64,
    hour: f64,
}

impl Sun {
    /// The Astronomical Almanac's low-precision formulas (section C, "The
    /// position of the Sun"): to 0.01° from 1950 to 2050.
    pub fn at(utc: f64, lat: f64, lon: f64) -> Sun {
        // Days from noon on 1 January 2000.
        let n = (utc - 946_728_000.0) / 86_400.0;
        let anomaly = (357.528 + 0.985_600_3 * n).to_radians();
        let longitude = (280.460 + 0.985_647_4 * n + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin()).to_radians();
        let obliquity = (23.439 - 0.000_000_4 * n).to_radians();
        let ascension = (obliquity.cos() * longitude.sin()).atan2(longitude.cos());
        let declination = (obliquity.sin() * longitude.sin()).asin();
        let sidereal = (18.697_374_558 + 24.065_709_824_419_08 * n).rem_euclid(24.0) / 24.0 * TAU;
        Sun {
            level: lat.sin() * declination.sin(),
            swing: lat.cos() * declination.cos(),
            hour: (sidereal + lon - ascension + PI).rem_euclid(TAU) - PI,
        }
    }

    /// The sine of its elevation, without refraction.
    pub fn sine(&self) -> f64 {
        self.level + self.swing * self.hour.cos()
    }

    /// The sine of its elevation summed over the time since it rose, s;
    /// 0 while it is down.
    fn shone(&self) -> f64 {
        // Half the day's length, as an hour angle.
        let half = (-self.level / self.swing.max(1e-9)).clamp(-1.0, 1.0).acos();
        if self.hour.abs() >= half {
            return 0.0;
        }
        86_400.0 / TAU * (self.level * (self.hour + half) + self.swing * (self.hour.sin() + half.sin()))
    }
}

/// How the air warms with height above the layer it is mixed in, once
/// brought to one pressure, K/m: the standard atmosphere's 6.5 K/km
/// against the 9.8 K/km of dry air that rises.
const STABLE: f64 = 0.0033;
/// The least and the most the mixed layer is taken to be deep, m.
const DEPTH: (f64, f64) = (50.0, 3000.0);
/// In a calm the air is left as it is: from this wind up, m/s, the sun
/// stirs all it can.
const STIRRED: f64 = 2.0;
/// How hard the air is stirred at least under cumulus, m/s: what makes
/// the clouds, whatever the hour; a choice.
const CUMULUS: f64 = 1.0;

/// The air the sun stirs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Convection {
    /// The convective velocity w*, m/s.
    pub velocity: f64,
    /// How deep the mixed layer is, m above the ground.
    pub depth: f64,
}

impl Convection {
    /// At a place whose ground is `ground` m above the sea and `land`
    /// land, under `clouds`, in a wind of `wind` m/s.
    pub fn at(utc: f64, place: Geodetic, ground: f64, land: f64, clouds: &Clouds, wind: f64) -> Convection {
        let sun = Sun::at(utc, place.lat, place.lon);
        // The sunlight that is left under the clouds: Kasten and Czeplak,
        // "Solar and terrestrial radiation dependent on the amount and
        // type of cloud", Solar Energy 24, 177 (1980).
        let clear: f64 = clouds.layers().filter(|l| l.kind != Kind::Cirrus).map(|l| 1.0 - l.cover()).product();
        let light = 1.0 - 0.75 * (1.0 - clear).powf(3.4);
        let surface = land + (1.0 - land) * WATER_HEATING;
        // The heat, K m/s.
        let flux = NOON_HEATING / AIR_HEAT_CAPACITY * light * surface;
        // The layer that so much heat mixes, eating into the stable air
        // (Stull 1988, section 11.2.2); not through a cumulus's base, nor
        // the marine layer's inversion.
        let mixed = (2.0 * flux * sun.shone() / STABLE).sqrt();
        let cumulus = clouds.layers().filter(|l| l.kind == Kind::Cumulus && l.base > ground).map(|l| l.base - ground).reduce(f64::min);
        let lid = clouds.marine.map(|m| m.inversion - ground).filter(|&depth| depth > 0.0);
        let depth = cumulus.unwrap_or(mixed).min(lid.unwrap_or(f64::MAX)).clamp(DEPTH.0, DEPTH.1);
        let sunny = (G0 / 288.15 * flux * sun.sine().max(0.0) * depth).cbrt();
        let velocity = match cumulus {
            Some(_) => sunny.max(CUMULUS),
            None => sunny * (wind / STIRRED).min(1.0),
        };
        Convection { velocity, depth }
    }

    /// The turbulence `height` m above the ground: of the vertical, as
    /// aircraft measured it over the sea in winter (Lenschow, Wyngaard and
    /// Pennell, "Mean-Field and Second-Moment Budgets in a Baroclinic,
    /// Convective Boundary Layer", Journal of the Atmospheric Sciences 37,
    /// 1313, 1980); of the horizontal, 0.35 w*² at every height, as Caughey
    /// and Palmer found it (Quarterly Journal of the Royal Meteorological
    /// Society 105, 811, 1979; quoted so in table 2 of "Turbulent velocity
    /// statistics in convective boundary layers", arXiv 2611.14805). Its
    /// eddies are theirs too: the vertical's spectrum peaks at a wave 1.5
    /// depths long, and near the ground at 5.9 heights.
    pub fn scale(&self, height: f64) -> Scale {
        // The layer's top ends it: the vertical's law comes to nothing a
        // quarter above it.
        const TOP: f64 = 1.25;
        let z = height.max(0.0) / self.depth.max(1.0);
        if z >= TOP {
            return Scale::default();
        }
        let ends = ((TOP - z) / (TOP - 1.0)).min(1.0);
        Scale {
            level: 0.35f64.sqrt() * self.velocity * ends,
            level_length: 0.33 * self.depth,
            vertical: 1.8f64.sqrt() * self.velocity * z.cbrt() * (1.0 - z / TOP),
            vertical_length: (1.3 * height).clamp(3.0, 0.33 * self.depth.max(10.0)),
        }
    }
}

/// The most of the air that rises in thermals: about what Lenschow and
/// Stephens found (0.6 π r₂/z_i of a plane, Allen's equations 12 and 20).
pub const UPDRAFTS: f64 = 0.13;
/// How strong a cumulus's column is where its thermal is at its strongest,
/// and how much that is of its mean: a flat top with sloping sides, as
/// Allen's thermals of middle size have.
const CORE: f64 = 0.4;
const PEAK: f64 = 1.75;

/// How fast the air rises at `z` of the way from the ground to the top of
/// the cumulus, where the sun stirs it at `stirring` m/s, the column's
/// strength is `strength` and thermals take up `share` of the air. The
/// mean over a thermal is w* z^(1/3) (1 - 1.1 z) (Allen, "Updraft Model
/// for Development of Autonomous Soaring Uninhabited Air Vehicles", AIAA
/// 2006-1510, equation 11, from Lenschow and Stephens), here with the
/// clouds as part of the layer. The air between sinks by as much
/// (equation 21).
pub fn updraft(stirring: f64, z: f64, strength: f64, share: f64) -> f64 {
    let mean = stirring * z.clamp(0.0, 1.0).cbrt() * (1.0 - 1.1 * z).max(0.0);
    let t = (strength / CORE).clamp(0.0, 1.0);
    mean * (PEAK * t * t * (3.0 - 2.0 * t) - share) / (1.0 - share)
}

/// The turbulence inside a cumulus cloud `above` m over its base, m/s:
/// about 1 at the base, and 0.7 more a kilometre up, as aircraft measured
/// it ("The Microstructure of Cumulus Cloud. Part III. The Nature of the
/// Updraft", Journal of the Atmospheric Sciences 27, 682, 1970).
pub fn in_cumulus(above: f64) -> f64 {
    1.0 + 0.7e-3 * above.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clouds::{Layer, MAX_LAYERS, Marine};

    /// 2026-04-20 at an hour UTC; Palo Alto's noon is 20:08.
    fn at(hour: f64) -> f64 {
        1_776_643_200.0 + hour * 3600.0
    }

    /// Near the ground σ_u² = u*² (12 + 0.5 z_i/|L|)^(2/3) (Panofsky,
    /// Tennekes, Lenschow and Wyngaard, Boundary-Layer Meteorology 11, 355,
    /// 1977). Where the sun's heat rules, z_i/|L| = 0.4 w*³/u*³ is large.
    #[test]
    fn its_horizontal_gusts_are_those_near_the_ground_too() {
        let (friction, velocity) = (0.05f64, 2.0f64);
        let law = friction * friction * (12.0 + 0.5 * 0.4 * (velocity / friction).powi(3)).powf(2.0 / 3.0);
        let got = Convection { velocity, depth: 1000.0 }.scale(10.0).level.powi(2);
        assert!((got / law - 1.0).abs() < 0.05, "{got} against {law}");
    }

    fn place() -> Geodetic {
        Geodetic::from_degrees(37.46, -122.11, 0.0)
    }

    fn cumulus(base: f64) -> Clouds {
        let mut layers = [None; MAX_LAYERS];
        layers[0] = Some(Layer { kind: Kind::Cumulus, oktas: 3, base, top: base + 1500.0 });
        Clouds { layers, marine: None }
    }

    fn clear(hour: f64, land: f64, wind: f64) -> Convection {
        Convection::at(at(hour), place(), 0.0, land, &Clouds::CLEAR, wind)
    }

    #[test]
    fn the_air_is_smooth_at_dawn_and_rough_after_noon() {
        // The sun rises at 13:30.
        let (night, dawn, noon, afternoon) = (clear(9.0, 1.0, 3.0), clear(14.0, 1.0, 3.0), clear(20.1, 1.0, 3.0), clear(23.0, 1.0, 3.0));
        assert_eq!(night.velocity, 0.0);
        assert!(dawn.velocity < 0.5 && dawn.depth < 200.0, "{dawn:?}");
        // Deardorff's w* of a fair day is 1 to 2 m/s, a layer of a
        // kilometre or two (Stull 1988, section 1.6 and table 4-1).
        assert!((1.0..2.0).contains(&noon.velocity) && (700.0..1500.0).contains(&noon.depth), "{noon:?}");
        assert!(afternoon.depth > noon.depth && afternoon.velocity < noon.velocity + 0.1, "{afternoon:?}");
        assert_eq!(clear(20.1, 1.0, 0.0).velocity, 0.0);
        assert!(clear(20.1, 0.0, 3.0).velocity < 0.5 * noon.velocity);
    }

    #[test]
    fn clouds_set_how_high_it_goes() {
        let under = Convection::at(at(20.1), place(), 200.0, 1.0, &cumulus(1200.0), 0.0);
        assert!((under.depth - 1000.0).abs() < 1e-9 && under.velocity > 1.2, "{under:?}");
        assert_eq!(Convection::at(at(9.0), place(), 200.0, 1.0, &cumulus(1200.0), 0.0).velocity, CUMULUS);
        let marine = Clouds { marine: Some(Marine::SUMMER), ..Clouds::CLEAR };
        assert_eq!(Convection::at(at(20.1), place(), 0.0, 1.0, &marine, 3.0).depth, 427.0);
        // Above the inversion the lid is under the ground.
        assert!(Convection::at(at(20.1), place(), 600.0, 1.0, &marine, 3.0).depth > 700.0);
    }

    #[test]
    fn it_works_at_the_poles_and_the_equator() {
        for lat in [-90.0, -70.0, 0.0, 70.0, 90.0] {
            for month in 0..12 {
                let c = Convection::at(at(20.0) + month as f64 * 30.4 * 86_400.0, Geodetic::from_degrees(lat, 30.0, 0.0), 0.0, 1.0, &Clouds::CLEAR, 5.0);
                assert!(c.velocity.is_finite() && c.velocity < 2.5 && (DEPTH.0..=DEPTH.1).contains(&c.depth), "{lat}: {c:?}");
            }
        }
    }

    #[test]
    fn it_is_strongest_a_third_of_the_way_up() {
        let c = Convection { velocity: 2.0, depth: 1000.0 };
        let vertical = |z: f64| c.scale(z).vertical / c.velocity;
        // Lenschow et al.'s figure 4: σ_w²/w*² of 0.42 at a third.
        assert!((vertical(330.0).powi(2) - 0.46).abs() < 0.05, "{}", vertical(330.0).powi(2));
        assert!(vertical(330.0) > vertical(50.0) && vertical(330.0) > vertical(900.0));
        assert_eq!(c.scale(1300.0), Scale::default());
    }
}
