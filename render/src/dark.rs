//! When the scene is drawn with one sample a pixel for what is thin as
//! well as for what is solid (`gpu::Daylight::Dark`): deep in the night,
//! where the edges of what is thin are dark against dark, and where a city's
//! lights make the frame longest.
//!
//! The change is one frame to the next, so it is made where it shows least,
//! after nautical twilight, and it is held: the sun must come back up by
//! `HOLD` before the scene has four samples again. A sun that goes along the
//! bound, as in the summer of high latitudes or from a fast aircraft
//! flying west, changes it at most once.

use crate::gpu::sunless;

/// The sun's depression at which nautical twilight ends, rad: below it
/// the horizon at sea is no longer seen (U.S. Naval Observatory, "Rise,
/// Set, and Twilight Definitions").
const DARK: f64 = 12.0 * std::f64::consts::PI / 180.0;

/// How far the sun must come back up for the dark to end, rad: at the
/// equator four minutes.
const HOLD: f64 = std::f64::consts::PI / 180.0;

/// How far the camera may go, m, and the clock run, s, from one frame to
/// the next for the dark to be held: beyond, the scene is another one, and
/// is drawn by its own sun alone.
const REACH: f64 = 2000.0;
const TIME: f64 = 2.0;

/// Where and when a frame was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub utc: f64,
    pub camera: glam::DVec3,
}

impl Seen {
    /// Whether a frame drawn as `now` goes on from this one.
    pub fn continues(&self, now: &Seen) -> bool {
        (now.camera - self.camera).length() <= REACH && (now.utc - self.utc).abs() <= TIME
    }
}

/// Whether the dark begins with the sun at `elevation`, rad, seen from
/// `altitude`, m, above a planet of `radius`, m. The night's shaders draw
/// it, so the sun is `HOLD` beyond where they may (`sunless`): from high
/// up, below 12 degrees.
pub fn begins(elevation: f64, altitude: f64, radius: f64) -> bool {
    elevation < -DARK && sunless(elevation + HOLD, altitude, radius)
}

/// Whether a frame is drawn in the dark: where it goes on from the one
/// before, as `was` says that was.
pub fn dark(was: Option<bool>, elevation: f64, altitude: f64, radius: f64) -> bool {
    begins(elevation, altitude, radius) || (was == Some(true) && elevation < HOLD - DARK && sunless(elevation, altitude, radius))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RADIUS: f64 = 6_371_000.0;

    /// How often the scene changes as the sun goes through `degrees`.
    fn changes(degrees: impl Iterator<Item = f64>, altitude: impl Fn(usize) -> f64) -> Vec<(f64, bool)> {
        let mut was = None;
        let mut out = Vec::new();
        for (n, degree) in degrees.enumerate() {
            let now = dark(was, degree.to_radians(), altitude(n), RADIUS);
            if was.is_some_and(|was| was != now) {
                out.push((degree, now));
            }
            was = Some(now);
        }
        out
    }

    #[test]
    fn a_night_begins_and_ends_once() {
        let night = (0..6000).map(|n| 10.0 - 50.0 * (f64::from(n) / 6000.0 * std::f64::consts::PI).sin());
        let seen = changes(night, |_| 300.0);
        assert_eq!(seen.iter().map(|c| c.1).collect::<Vec<_>>(), [true, false]);
        assert!((seen[0].0 + 12.0).abs() < 0.1 && (seen[1].0 + 11.0).abs() < 0.1, "{seen:?}");
    }

    /// The sun along the bound, half a degree up and down, and the aircraft
    /// climbing and sinking where the altitude sets the bound.
    #[test]
    fn it_does_not_go_back_and_forth() {
        let along = |middle: f64| (0..20_000).map(move |n| middle + 0.45 * (f64::from(n) / 300.0).sin());
        assert!(changes(along(-12.0), |_| 300.0).len() <= 1);
        for n in 0..80 {
            let elevation = -10.0 - f64::from(n) * 0.1;
            let seen = changes((0..20_000).map(|_| elevation), |n| 11_000.0 + 800.0 * (n as f64 / 500.0).sin());
            assert!(seen.len() <= 1, "{elevation}: {seen:?}");
        }
    }

    /// A scene drawn on its own is the same whatever was drawn before it.
    #[test]
    fn a_cut_is_drawn_by_its_own_sun() {
        let here = Seen { utc: 1.8e9, camera: glam::DVec3::new(RADIUS, 0.0, 0.0) };
        assert!(here.continues(&Seen { utc: here.utc + 0.1, camera: here.camera + glam::DVec3::Y * 100.0 }));
        assert!(!here.continues(&Seen { utc: here.utc + 60.0, ..here }));
        assert!(!here.continues(&Seen { camera: here.camera + glam::DVec3::Y * 50_000.0, ..here }));
        assert!(!dark(None, (-11.5_f64).to_radians(), 300.0, RADIUS));
        assert!(dark(Some(true), (-11.5_f64).to_radians(), 300.0, RADIUS));
    }

    /// The night's shaders, which leave out the sun, may draw it.
    #[test]
    fn the_dark_has_no_sun() {
        for altitude in [0.0, 3000.0, 12_000.0, 20_000.0] {
            for n in 0..400 {
                let elevation = -(f64::from(n) / 10.0).to_radians();
                assert!(!dark(Some(true), elevation, altitude, RADIUS) || sunless(elevation, altitude, RADIUS));
            }
        }
    }
}
