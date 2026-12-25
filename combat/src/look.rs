//! What one aircraft sees of another: not through the ground, and not
//! through a cloud.

use clouds::field::{Setup, extinction};
use glam::DVec3;
use sim::geodesy;
use sim::Earth;

/// How far apart the line to another aircraft is looked at, m, and the
/// least and the most places on it.
const APART: f64 = 100.0;
const LEAST: f64 = 6.0;
const MOST: f64 = 40.0;

/// How far the ground may stand over the line at such a place and not
/// hide it, m: an aircraft low over rough ground is seen.
const ROUGH: f64 = 5.0;

/// The optical depth of cloud on the line that hides it: a twentieth of
/// the contrast is left (Koschmieder's threshold, as the visibility's).
const HIDDEN: f64 = 3.0;

/// Whether `to` is seen from `from`, ECEF, m. The clouds are those at
/// `utc`; None where they are not known. The marine layer hides nothing.
pub fn clear(earth: &Earth, utc: Option<f64>, from: DVec3, to: DVec3) -> bool {
    let far = from.distance(to);
    let places = (far / APART).clamp(LEAST, MOST).round();
    let on = |i: usize| geodesy::from_ecef(from.lerp(to, (i as f64 + 0.5) / places));
    let line = 0..places as usize;
    if line.clone().map(on).any(|g| (earth.ground)(g.lat, g.lon) > g.height + ROUGH) {
        return false;
    }
    let clouds = &earth.weather.clouds;
    let Some(utc) = utc.filter(|_| clouds.any()) else { return true };
    let height = |p: DVec3| {
        let g = geodesy::from_ecef(p);
        earth.altitude(g.lat, g.lon, g.height)
    };
    let ends = (height(from), height(to));
    let through = |base: f64, top: f64| ends.0.min(ends.1) < top && ends.0.max(ends.1) > base;
    if !clouds.layers().any(|l| through(l.base, l.top)) {
        return true;
    }
    // The sun's height moves the marine layer's base alone.
    let setup = Setup::new(clouds, earth.weather.wind, utc, from, 0.0);
    let depth: f64 = line
        .map(|i| {
            let share = (i as f64 + 0.5) / places;
            extinction(&setup, None, (to - from) * share, ends.0 + (ends.1 - ends.0) * share) * far / places
        })
        .sum();
    depth < HIDDEN
}
