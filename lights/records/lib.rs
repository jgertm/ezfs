//! The serialized fixtures and positions shared by the survey, modeller and page.

use glam::DVec3;
use serde::{Deserialize, Serialize};

/// When a light flashes: every `period` seconds, each flash `duration`
/// long. A pure function of the time.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flash {
    pub period: f64,
    pub duration: f64,
}

impl Flash {
    /// From flashes a minute and how long each lasts, s.
    pub const fn per_minute(rate: f64, duration: f64) -> Flash {
        Flash { period: 60.0 / rate, duration }
    }
}

/// How the nacelle lights of a wind farm flash: `rate` times a minute.
///
/// FAA AC 70/7460-1L paragraph 13.5.3: the lights of a farm flash
/// together, within 0.05 s. A farm with `scattered` zero does that, at
/// the `phase` its lights share. A farm with a cycle does not: for
/// `scattered` seconds each light flashes on its own slow clock, its own
/// `phase` and its own period (`Farm::own_period`); then all are dark
/// for `dark` seconds; then all are lit together for `together` seconds,
/// one long flash; then all are dark for `rest` seconds; and again. The
/// cycle is the farm's data, not a rule.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Farm {
    pub rate: u8,
    pub scattered: f32,
    pub dark: f32,
    pub together: f32,
    pub rest: f32,
    /// Where the farm is in its cycle at the epoch, s.
    pub start: f32,
    /// The middle period of a light's own clock in the scattered part, s.
    pub period: f32,
    /// How far a light's own period is from `period` at the most, s.
    pub spread: f32,
}

impl Farm {
    /// A farm whose lights always flash together.
    pub const fn synchronised(rate: u8) -> Farm {
        Farm { rate, scattered: 0.0, dark: 0.0, together: 0.0, rest: 0.0, start: 0.0, period: 0.0, spread: 0.0 }
    }

    /// The length of its cycle, s: zero for a farm always together.
    pub fn cycle(&self) -> f64 {
        f64::from(self.scattered) + f64::from(self.dark) + f64::from(self.together) + f64::from(self.rest)
    }

    /// The period of the own clock of the light at `phase` (its noise,
    /// `phase`), s: from `period - spread` to `period + spread`, by a
    /// second hash of the stream `LIGHT_PHASE`.
    pub fn own_period(&self, phase: f32) -> f64 {
        let hash = noise::xxh32(noise::LIGHT_PHASE.key().0, &[phase.to_bits(), 1]);
        let share = (hash >> 8) as f64 / 16_777_216.0;
        f64::from(self.period) + f64::from(self.spread) * (2.0 * share - 1.0)
    }
}

/// Which way an aircraft's position light shows: 14 CFR 23.1387.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// Red, in dihedral angle L: dead ahead to 110 degrees left.
    Left,
    /// Green, in dihedral angle R: dead ahead to 110 degrees right.
    Right,
    /// White, in dihedral angle A: 70 degrees either side of dead aft.
    Aft,
}

/// A kind of light, as it is specified.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Fixture {
    /// L-861, an elevated runway edge light of a medium intensity
    /// system (MIRL): white all round, or yellow in the half its axis
    /// points into, where the runway's caution zone faces an
    /// instrument approach (FAA AC 150/5340-30J paragraph 2.3.1.1).
    RunwayEdge { yellow_ahead: bool },
    /// L-861E, a threshold and runway end light: green into the half
    /// its axis points into, the approach, and red into the other, the
    /// runway (AC 150/5340-30J paragraph 2.3.2.1).
    Threshold,
    /// L-861T, an elevated taxiway edge light: blue all round.
    TaxiwayEdge,
    /// L-852H in-pavement or L-860H elevated heliport perimeter light:
    /// green all round (FAA AC 150/5390-2D, paragraph 4.13 and
    /// appendix G).
    HeliportPerimeter,
    /// L-849 style E, a runway end identifier light: a white flash
    /// along its axis, which points 15 degrees outward from the runway
    /// and 10 degrees up (AC 150/5340-30J figure A-79).
    Reil,
    /// One box of a precision approach path indicator, L-880 or L-881:
    /// white above `aim` degrees of elevation and red below, along its
    /// axis, which points down the approach (AC 150/5345-28H).
    Papi { aim: f32 },
    /// L-801A, a medium intensity airport beacon: white and green
    /// beams turning (AC 150/5345-12F).
    Beacon,
    /// The preserved, single white airway beam at Mount Diablo. The page
    /// enables it on the December 7 memorial night only.
    MemorialAirway,
    /// Obstruction lights, AC 150/5345-43J: L-810 steady red, L-810
    /// flashing red, L-864 flashing red, L-865 flashing white, the
    /// dual L-864/L-865 (white by day and twilight, red at night), and
    /// L-856 high intensity flashing white.
    L810,
    L810Flashing,
    L864,
    /// L-864 on a wind turbine's nacelle, on its farm's controller.
    TurbineL864 { farm: Farm },
    L865,
    L864L865,
    L856,
    /// The dual high intensity system: L-856 white by day and twilight,
    /// L-864 red at night (AC 70/7460-1N).
    L856L864,
    /// A roadway luminaire: a full cutoff head on a pole, sending
    /// `lumens` down in a white of `kelvin`, and nothing above the
    /// level (`roadway`).
    Roadway { lumens: f32, kelvin: f32 },
    /// A mast's floodlights over an airport's apron, `lumens` of a white
    /// of `kelvin` with the roadway luminaire's profile: full cutoff, so
    /// that none dazzles a pilot. What it lights is worked out over the
    /// whole apron at once (`render::floodlight`).
    Floodlight { lumens: f32, kelvin: f32 },
    /// Measured IES zonal flux, combined over all azimuths: lumens in
    /// 0–30, 30–60, 60–80, 80–90, 90–100 and 100–180 degrees from nadir.
    ZonalRoadway { flux: [f32; 6], kelvin: f32 },
    /// A white DCB-24 marine beacon. Nominal range is in nautical miles
    /// at 10 NM meteorological visibility (IALA R0202).
    Dcb24 { range_nm: f32, flash: Flash },
    /// A fixed bridge's navigation light, 33 CFR 118.65: green all
    /// round under the middle of a channel's span, or red over the half
    /// its axis points into, at a pier or the channel's edge.
    Channel { green: bool },
    /// An aircraft's position light: 14 CFR 23.1387 to 23.1397.
    Position { side: Side },
    /// An aircraft's anticollision light, red or white, flashing `rate`
    /// times a minute: 23.1401.
    Anticollision { white: bool, rate: f32 },
    /// A landing or taxi light: a beam along its axis of `peak` cd,
    /// falling to half at `half` degrees off it.
    Beam { peak: f32, half: f32 },
}

pub const FORMAT: u32 = 1;

/// A light on the earth.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Light {
    /// What it is, in words of the standard: `runway_edge`, `papi`,
    /// `obstruction`.
    pub what: String,
    /// Where it is, ECEF, m. If `ground` is set, this is the point of
    /// the ellipsoid under it and the light stands `mount` metres above
    /// the ground there as the page draws it: an airport's lights stand
    /// on the terrain, whose height the description does not hold.
    /// Otherwise it is the light itself, in WGS 84, and `mount` is how
    /// high above the ground it is where that is known, 0 where not.
    pub at: [f64; 3],
    pub ground: bool,
    pub mount: f32,
    /// Which way its axis points, degrees clockwise from true north;
    /// its axis is level.
    pub facing: f32,
    pub fixture: Fixture,
    /// How far through its cycle it is from others of its kind, 0 to 1:
    /// lights that flash together share it (`phase`).
    pub phase: f32,
}

/// The lights of a landmark or a region.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub format: u32,
    pub name: String,
    /// Notices that must go with anything made from this file.
    pub attribution: Vec<String>,
    /// Where each kind of light's place comes from, in words: what is
    /// measured and what is a rule.
    pub sources: Vec<String>,
    pub lights: Vec<Light>,
}

impl Set {
    pub fn from_json(json: &str) -> Result<Set, String> {
        let set: Set = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if set.format != FORMAT {
            return Err(format!("a set of lights of format {}, not {FORMAT}", set.format));
        }
        Ok(set)
    }
}

/// A light's own axes at a place on the earth: up the ellipsoid's
/// normal there, its axis level at `facing` degrees clockwise from
/// north, and left of that.
pub fn ground_axes(at: DVec3, facing: f64) -> [DVec3; 3] {
    let g = geodesy::from_ecef(at);
    let (sl, cl) = g.lat.sin_cos();
    let (so, co) = g.lon.sin_cos();
    let up = DVec3::new(cl * co, cl * so, sl);
    let east = DVec3::new(-so, co, 0.0);
    let north = up.cross(east);
    let (s, c) = facing.to_radians().sin_cos();
    let axis = north * c + east * s;
    [axis, up.cross(axis), up]
}

/// Where a light is in its cycle, 0 to 1, from where it is: the hash of
/// the 1 m cell of the `noise` lattice it is in, stream `LIGHT_PHASE`.
/// Lights that flash together (a runway end's REILs) take one place's.
pub fn phase(at: DVec3) -> f32 {
    let p = noise::Point::new(noise::volume(at, 1.0));
    let words = p.cell.map(|c| c as u32);
    let hash = noise::xxh32(noise::LIGHT_PHASE.key().0, &words);
    (hash >> 8) as f32 / 16_777_216.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_axes_point_where_they_face() {
        let at = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.46, -122.11, 0.0));
        let [axis, left, up] = ground_axes(at, 90.0);
        let east = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.46, -122.1099, 0.0)) - at;
        assert!(axis.dot(east.normalize()) > 0.9999);
        assert!(left.dot(up.cross(axis)) > 0.9999 && axis.dot(up).abs() < 1e-12);
    }

    #[test]
    fn phase_is_a_function_of_place() {
        let at = DVec3::new(-2_700_000.0, -4_290_000.0, 3_860_000.0);
        assert_eq!(phase(at), phase(at + DVec3::splat(0.1)));
        assert_ne!(phase(at), phase(at + DVec3::X * 3.0));
        assert!((0.0..1.0).contains(&phase(at)));
    }
}
