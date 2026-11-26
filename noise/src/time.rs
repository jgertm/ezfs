//! When a value is: UTC in whole-numbered epochs.
//!
//! Time is the simulation's clock, `Flight::utc`: UTC in seconds since
//! 1970 as POSIX counts them (`sky::time`). Nothing here is carried from
//! one frame to the next. A field at a time is worked out from that time
//! alone, so it is the same after a pause, for a player who joined late,
//! and for one whose frames are twice as long.
//!
//! Epoch `n` of a period is the instant `n * period`. At any time two
//! epochs matter, the last and the next, and what is wanted is each
//! epoch's own value, mixed by `weight`:
//!
//! - **A field that changes slowly** is a different field at every epoch
//!   (`Key::epoch`), and one fades into the next.
//! - **A field that moves with the wind** is, for each epoch, the field
//!   as it was at that epoch's instant, carried by the wind for the time
//!   since: `advected`. It cannot simply be carried from 1970, because
//!   the wind is not the same everywhere and for ever, and places an
//!   hour apart downwind would be torn apart by the smallest difference.
//!   So each epoch carries its field only for a period either way, and
//!   fades out as the next fades in.
//!
//! `blended` does both. A field of lattice noise that only has to change
//! smoothly can take time as a lattice axis instead (`lattice::timed`),
//! which is the same idea without the dip described at `blended`.

use glam::DVec3;

use crate::stream::Key;

/// One of the two epochs that matter at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Epoch {
    /// Which: its instant is `index * period`. Give it to `Key::epoch`.
    pub index: i64,
    /// Seconds since its instant: negative before it, and always within
    /// a period of it.
    pub elapsed: f64,
    /// How much of the result is this epoch's, 0 to 1. The two weights
    /// sum to 1, and an epoch's is 0 with zero slope when it comes in
    /// and when it goes out.
    pub weight: f64,
}

/// The last epoch at or before `utc` and the next, for epochs `period`
/// seconds apart.
pub fn epochs(utc: f64, period: f64) -> [Epoch; 2] {
    let last = (utc / period).floor();
    let elapsed = utc - last * period;
    // Smoothstep of the way from the last to the next.
    let through = (elapsed / period).clamp(0.0, 1.0);
    let next = through * through * (3.0 - 2.0 * through);
    [
        Epoch { index: last as i64, elapsed, weight: 1.0 - next },
        Epoch { index: last as i64 + 1, elapsed: elapsed - period, weight: next },
    ]
}

/// `field(key of an epoch, seconds since that epoch)` for the two epochs
/// at `utc`, mixed by their weights: continuous in time, with a
/// continuous rate of change.
///
/// Halfway between two epochs the result is the mean of two unrelated
/// fields, so a field with zero mean is 0.71 times as strong there as at
/// an epoch. Where that would show, use `lattice::timed`, or divide by
/// the root of the sum of the squared weights.
pub fn blended(key: Key, utc: f64, period: f64, field: impl Fn(Key, f64) -> f64) -> f64 {
    epochs(utc, period).iter().map(|epoch| epoch.weight * field(key.epoch(epoch.index), epoch.elapsed)).sum()
}

/// Where the air now at `ecef` was `elapsed` seconds ago, in a wind of
/// `wind` m/s in ECEF axes: evaluate an epoch's field there, and the
/// field moves with the wind. The wind is taken as steady over the
/// time, and its path as straight, which over a period of minutes
/// leaves the earth's curve by centimetres.
pub fn advected(ecef: DVec3, wind: DVec3, elapsed: f64) -> DVec3 {
    ecef - wind * elapsed
}

#[cfg(test)]
mod tests {
    use super::{blended, epochs};
    use crate::lattice::{Point, volume};
    use crate::stream::TURBULENCE;
    use crate::{advected, value};
    use glam::DVec3;

    #[test]
    fn two_epochs_share_every_instant() {
        let period = 600.0;
        for step in -2000..2000 {
            let utc = 1.7e9 + step as f64 * 1.7;
            let [last, next] = epochs(utc, period);
            assert_eq!(next.index, last.index + 1);
            assert!((last.weight + next.weight - 1.0).abs() < 1e-12);
            assert!((0.0..period).contains(&last.elapsed) && (-period..=0.0).contains(&next.elapsed));
            assert!((last.index as f64 * period + last.elapsed - utc).abs() < 1e-6);
            assert!((next.index as f64 * period + next.elapsed - utc).abs() < 1e-6);
        }
        // Before 1970 too.
        assert_eq!(epochs(-1.0, 600.0)[0].index, -1);
        // At an epoch, it is all there is.
        assert_eq!(epochs(1200.0, 600.0)[0].weight, 1.0);
    }

    /// A field carried by the wind, at a place and a time.
    fn carried(ecef: DVec3, utc: f64) -> f64 {
        let wind = DVec3::new(3.0, -8.0, 5.0);
        blended(TURBULENCE.key(), utc, 60.0, |key, elapsed| {
            value(key, Point::new(volume(advected(ecef, wind, elapsed), 200.0)))
        })
    }

    #[test]
    fn a_blended_field_is_continuous_in_time() {
        let place = DVec3::new(-2.7e6, -4.3e6, 3.85e6);
        // Across forty epochs in steps of a millisecond: no step larger
        // than the field's steepest slope allows, where a field that
        // jumped at an epoch would step by a good part of its range.
        let (mut steepest, mut before) = (0.0f64, carried(place, 1.8e9));
        let (mut least, mut most) = (1.0f64, 0.0f64);
        for step in 1..=2_400_000 {
            let now = carried(place, 1.8e9 + step as f64 * 1e-3);
            steepest = steepest.max((now - before).abs());
            (least, most) = (least.min(now), most.max(now));
            before = now;
        }
        assert!(steepest < 5e-4, "a step of {steepest}");
        assert!(most - least > 0.3, "the field changes: {least} to {most}");
    }

    #[test]
    fn each_epochs_field_moves_with_the_wind() {
        let wind = DVec3::new(3.0, -8.0, 5.0);
        let place = DVec3::new(-2.7e6, -4.3e6, 3.85e6);
        let key = TURBULENCE.key().epoch(7);
        let at = |ecef: DVec3, elapsed: f64| value(key, Point::new(volume(advected(ecef, wind, elapsed), 200.0)));
        // Ten seconds on and ten seconds downwind, the same air.
        assert!((at(place, 12.0) - at(place + wind * 10.0, 22.0)).abs() < 1e-9);
        assert!((at(place, 12.0) - at(place, 22.0)).abs() > 1e-3);
    }
}
