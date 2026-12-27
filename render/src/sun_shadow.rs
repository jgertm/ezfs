//! Which rows of the table of the terrain's and the clouds' shadows
//! (`Target::SunShadow`, sun_shadow.wgsl) a frame makes again.
//!
//! In a clear sky only the sun moves, by 0.004 degrees a second. So each
//! frame makes one band of rows and the others stand for a few frames.
//! Clouds have the whole table made in each frame: the wind carries their
//! shadows, and a band that lags is seen to jump at a low sun. So do a new
//! heightfield, another weather and a jump of the clock.

use glam::Vec3;

/// The bands, of as many rows each, made in turn.
pub const BANDS: u32 = 8;

/// How far the sun may turn, degrees, between when any band was made and
/// now: some times what it turns while all the bands take their turn at
/// 10 frames a second. A faster clock makes the whole table in each frame.
pub const TURN: f64 = 0.01;

/// The table as it stands: towards the sun, a unit vector, as each band
/// was made, and the band that is next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Made {
    suns: [Vec3; BANDS as usize],
    next: u32,
}

/// The band that the frame makes, all of them for none, with the sun
/// towards `sun`, and the table as it then stands.
pub fn turn(made: Option<Made>, sun: Vec3) -> (Option<u32>, Made) {
    let near = |was: &Vec3| was.as_dvec3().distance(sun.as_dvec3()) <= TURN.to_radians();
    match made.filter(|made| made.suns.iter().all(near)) {
        Some(mut made) => {
            let band = made.next;
            made.suns[band as usize] = sun;
            made.next = (band + 1) % BANDS;
            (Some(band), made)
        }
        None => (None, Made { suns: [sun; BANDS as usize], next: 0 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sun after `seconds` at `degrees` a second.
    fn sun(seconds: f64, degrees: f64) -> Vec3 {
        let turned = (seconds * degrees).to_radians();
        glam::DVec3::new(turned.cos(), turned.sin(), 0.0).as_vec3()
    }

    /// The bands of 40 frames at `rate` frames a second.
    fn flown(rate: f64, degrees: f64) -> Vec<Option<u32>> {
        let mut made = None;
        (0..40).map(|frame| {
            let (band, now) = turn(made, sun(frame as f64 / rate, degrees));
            made = Some(now);
            band
        }).collect()
    }

    #[test]
    fn a_flight_makes_each_band_in_turn_and_a_fast_clock_the_whole_table() {
        let in_turn: Vec<Option<u32>> = std::iter::once(None).chain((0..39).map(|frame| Some(frame % BANDS))).collect();
        for rate in [10.0, 30.0, 60.0, 90.0] {
            assert_eq!(flown(rate, 360.0 / 86400.0), in_turn, "{rate} frames a second");
        }
        assert!(flown(60.0, 1.0).iter().all(Option::is_none));
    }
}
