//! The gunsight's sum: where the rounds would be if they were fired now.

use glam::DVec3;
use sim::armament::Armament;
use sim::{Earth, State, geodesy};

/// Where the guns' rounds would pass, and when, for a target at a
/// distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    /// ECEF, m. For a target that moves, less its own way in `time`.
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
pub fn aim(armament: &Armament, earth: &Earth, state: &State, distance: f64) -> Aim {
    let guns = armament.muzzles.len() as f64;
    let muzzle = armament.muzzles.iter().sum::<DVec3>() / guns;
    let bore = (0..armament.muzzles.len()).map(|i| armament.bore(i)).sum::<DVec3>().normalize();
    let from = state.pos + state.att * muzzle;
    let g = geodesy::from_ecef(from);
    let air = earth.weather.air(earth.altitude(g.lat, g.lon, g.height));
    let wind = geodesy::local(from).frame * earth.weather.wind;
    let own = state.vel + state.att * state.omega.cross(muzzle);
    let (mut pos, mut vel, mut time) = (from, own + state.att * bore * armament.round.muzzle_velocity, 0.0);
    while pos.distance(state.pos) < distance && time < 4.0 {
        (pos, vel) = armament.round.fly(pos, vel, &air, wind, STEP);
        time += STEP;
    }
    // Back to the distance itself, along the last step.
    let over = (pos.distance(state.pos) - distance) / vel.length();
    Aim { at: pos - vel * over, time: time - over }
}
