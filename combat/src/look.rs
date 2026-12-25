//! What one aircraft sees of another: not through the ground, a building, a
//! cloud or hard rain, and in the dark only what is near or shows a light.
//!
//! An aircraft without lights is a dark shape before the sky. The eye finds
//! it where its contrast is over the threshold for its size and the sky's
//! luminance: Crumey, "Human contrast threshold and astronomical
//! visibility", MNRAS 442, 2600 (2014), from the tables of Blackwell (1946).
//! The haze takes from the contrast. A light is seen where it is brighter
//! than the threshold for a point.

use clouds::field::{Setup, extinction};
use clouds::rain;
use glam::DVec3;
use serde::{Deserialize, Serialize};
use sim::atmosphere::VISIBILITY_CONTRAST;
use sim::{Earth, geodesy, sight};

/// How far apart the line to another aircraft is looked at, m, and the
/// least and the most places on it.
const APART: f64 = 100.0;
const LEAST: f64 = 6.0;
const MOST: f64 = 40.0;

/// How far the ground may stand over the line at such a place and not
/// hide it, m: an aircraft low over rough ground is seen.
const ROUGH: f64 = 5.0;

/// The optical depth of cloud and rain on the line that hides it: a twentieth of
/// the contrast is left (Koschmieder's threshold, as the visibility's).
const HIDDEN: f64 = 3.0;

/// How much more contrast a pilot needs than the observers of the
/// laboratory, who knew where to look: Crumey's typical field factor.
const FIELD: f64 = 2.0;

/// Below this luminance the eye sees no better or worse, cd/m^2 (Crumey,
/// section 2.3).
const DARKEST: f64 = 1e-5;

/// The least light of a position light in the plane of flight, to the rear,
/// cd (14 CFR 23.1391, 25.1391).
const LAMP: f64 = 20.0;

/// The light there is to see by.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Light {
    /// The luminance of the sky, cd/m^2, and the sun's elevation, rad
    /// (`sky::day::sky_luminance`).
    pub sky: f64,
    pub sun: f64,
    /// The player's aircraft shows its lights.
    pub lit: bool,
}

impl Default for Light {
    /// A clear day's.
    fn default() -> Light {
        Light { sky: 5000.0, sun: 0.7, lit: false }
    }
}

/// The aircraft looked for: where it is, ECEF, its area as seen, m^2, and
/// whether it shows a light.
#[derive(Clone, Copy, Debug)]
pub struct Sought {
    pub pos: DVec3,
    pub area: f64,
    pub lit: bool,
}

/// The threshold of a point before a sky of `luminance`: contrast times
/// solid angle, sr; and that of the contrast of something large (Crumey,
/// equations 25, 28, 39 and 40).
fn thresholds(luminance: f64) -> (f64, f64) {
    let x = luminance.max(DARKEST).powf(-0.25);
    let bend = |a: f64, b: f64, c: f64| (a * x * x + b * x + c).max(0.0).sqrt();
    let point = bend(5.949e-8, -2.389e-7, 2.459e-7) + 4.120e-4 * x - 4.225e-4;
    let large = bend(9.606e-6, -4.112e-5, 5.019e-5) + 4.837e-3 * x - 4.884e-3;
    (point * point, large)
}

/// Whether something dark of `area` m^2, `far` m away, stands out from a sky
/// of `luminance`, or its light does; `depth` is the optical depth between.
fn stands_out(luminance: f64, area: f64, lit: bool, far: f64, depth: f64) -> bool {
    let (point, large) = thresholds(luminance);
    let kept = (-depth).exp();
    // Equation 41, with the exponent of low light, equation 44: by day, when
    // it is another, everything within the range of a pilot stands out.
    let contrast = ((point * far * far / area).powf(0.6) + large.powf(0.6)).powf(1.0 / 0.6);
    kept > FIELD * contrast || (lit && LAMP * kept / (far * far) > FIELD * luminance.max(DARKEST) * point)
}

/// The optical depth of the haze on a line `far` m long between two heights
/// above mean sea level.
fn haze(earth: &Earth, far: f64, ends: (f64, f64)) -> f64 {
    let aerosol = &earth.weather.aerosol;
    let (a, b) = (ends.0.max(0.0) / aerosol.scale_height, ends.1.max(0.0) / aerosol.scale_height);
    let share = if (a - b).abs() < 1e-3 { (-a).exp() } else { ((-a).exp() - (-b).exp()) / (b - a) };
    VISIBILITY_CONTRAST / aerosol.visibility * share * far
}

/// Whether an aircraft is seen from `from`, ECEF, m. The clouds are those at
/// `utc`; None where they are not known.
pub fn sees(earth: &Earth, utc: Option<f64>, light: &Light, from: DVec3, sought: &Sought) -> bool {
    let to = sought.pos;
    let far = from.distance(to).max(1.0);
    let height = |p: DVec3| {
        let g = geodesy::from_ecef(p);
        earth.altitude(g.lat, g.lon, g.height)
    };
    let ends = (height(from), height(to));
    let hazy = haze(earth, far, ends);
    let shows = |depth: f64| stands_out(light.sky, sought.area, sought.lit, far, hazy + depth);
    if !shows(0.0) {
        return false;
    }
    let places = (far / APART).clamp(LEAST, MOST).round();
    let on = |i: usize| geodesy::from_ecef(from.lerp(to, (i as f64 + 0.5) / places));
    let line = 0..places as usize;
    if line.clone().map(on).any(|g| (earth.ground)(g.lat, g.lon) > g.height + ROUGH) {
        return false;
    }
    if sight::room(earth.stands, to, from) < from.distance(to) {
        return false;
    }
    let clouds = &earth.weather.clouds;
    let Some(utc) = utc.filter(|_| clouds.any()) else { return true };
    let through = |base: f64, top: f64| ends.0.min(ends.1) < top && ends.0.max(ends.1) > base;
    let marine = earth.marine.filter(|_| clouds.marine.is_some_and(|m| through(f64::NEG_INFINITY, m.inversion)));
    // The rain of a layer is under it too.
    let wet = clouds.layers().any(|l| rain::may(l) && through(f64::NEG_INFINITY, l.top));
    if marine.is_none() && !wet && !clouds.layers().any(|l| through(l.base, l.top)) {
        return true;
    }
    let setup = Setup::new(clouds, earth.weather.wind, utc, from, light.sun);
    let mut depth = 0.0;
    for i in line {
        let share = (i as f64 + 0.5) / places;
        let (offset, height) = ((to - from) * share, ends.0 + (ends.1 - ends.0) * share);
        let falls = if wet { rain::extinction(rain::rate(&setup, offset, height)) } else { 0.0 };
        depth += (extinction(&setup, marine, offset, height) + falls) * far / places;
        if depth >= HIDDEN {
            return false;
        }
    }
    shows(depth)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far a pilot sees a Corsair, m: 29.2 m^2 of wing.
    fn range(luminance: f64, lit: bool) -> f64 {
        (1..4000).map(|n| f64::from(n) * 10.0).take_while(|&far| stands_out(luminance, 14.6, lit, far, 0.0)).last().unwrap_or(0.0)
    }

    /// The model is Crumey's own two-branched form at both ends (equations 23
    /// to 27 and 35 to 38).
    #[test]
    fn the_thresholds_are_the_papers() {
        for (luminance, r, k) in [(1e-4f64, (6.505e-4, -8.461e-4), (7.633e-3, -7.174e-3)), (1e-3, (6.505e-4, -8.461e-4), (7.633e-3, -7.174e-3)), (1000.0, (1.772e-4, 7.167e-5), (0.0, 2.720e-3))] {
            let x = luminance.powf(-0.25);
            let (point, large) = thresholds(luminance);
            let (p, l) = ((r.0 * x + r.1).powi(2), k.0 * x + k.1);
            assert!((point / p - 1.0).abs() < 0.1 && (large / l - 1.0).abs() < 0.1, "{luminance}: {point:e} {p:e}, {large:e} {l:e}");
        }
    }

    #[test]
    fn the_dark_hides_what_shows_no_light() {
        let (night, moon, day) = (range(1.6e-4, false), range(0.013, false), range(5000.0, false));
        println!("a Corsair is seen {night} m off on a night without a moon, {moon} m under a full one, {day} m by day");
        assert!((200.0..700.0).contains(&night) && (1200.0..3000.0).contains(&moon) && day > 6500.0);
        assert!(range(1.6e-4, true) > 6500.0);
    }
}
