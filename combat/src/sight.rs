//! The gunsight's sum: where the rounds would be if they were fired now,
//! and how far a target that moves is led.

use glam::DVec3;
use sim::armament::Guns;
use sim::{Earth, State, geodesy};

/// Where the guns' rounds would pass, and when, for a target at a
/// distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    /// ECEF, m.
    pub at: DVec3,
    /// s.
    pub time: f64,
}

/// The step the sum flies a round by, s.
const STEP: f64 = 0.01;

/// Where the middle of the guns' rounds, fired now, is `distance` from
/// the aircraft: with their drop, their drag, the wind and the
/// aircraft's own speed. Laid over a target at that distance that stands
/// still, the rounds hit it.
pub fn aim(guns: &Guns, earth: &Earth, state: &State, distance: f64) -> Aim {
    let muzzle = guns.muzzles.iter().sum::<DVec3>() / guns.muzzles.len() as f64;
    let bore = (0..guns.muzzles.len()).map(|i| guns.bore(i)).sum::<DVec3>().normalize();
    let from = state.pos + state.att * muzzle;
    let g = geodesy::from_ecef(from);
    let air = earth.weather.air(earth.altitude(g.lat, g.lon, g.height));
    let wind = earth.wind_near(&state.around, state.time, from);
    let own = state.vel + state.att * state.omega.cross(muzzle);
    let (mut pos, mut vel, mut time) = (from, own + state.att * bore * guns.round.muzzle_velocity, 0.0);
    while pos.distance(state.pos) < distance && time < 4.0 {
        (pos, vel) = guns.round.fly(pos, vel, &air, wind, STEP);
        time += STEP;
    }
    // Back to the distance itself, along the last step.
    let over = (pos.distance(state.pos) - distance) / vel.length();
    Aim { at: pos - vel * over, time: time - over }
}

/// The same for a target that is at `after(time)` in `time` s, less its
/// own way until the rounds are there: laid over the target where it is
/// now, the rounds meet it.
pub fn lead(guns: &Guns, earth: &Earth, state: &State, after: impl Fn(f64) -> DVec3) -> Aim {
    let first = aim(guns, earth, state, after(0.0).distance(state.pos));
    let there = aim(guns, earth, state, after(first.time).distance(state.pos));
    Aim { at: there.at - (after(there.time) - after(0.0)), ..there }
}
