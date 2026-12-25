//! What the tests of the enemies share: the aircraft, ground made up, and
//! an aircraft put where it is wanted.

use combat::enemy::Enemy;
use glam::{DMat3, DQuat, DVec3};
use sim::geodesy::{self, Geodetic};
use sim::{Aircraft, State};

pub const FRAME: usize = 4;

pub fn aircraft(id: &str) -> Aircraft {
    let path = format!("assets/aircraft/{id}/flight.json");
    let ac = Aircraft::from_json(&std::fs::read_to_string(&path).expect(&path)).expect("the flight model");
    let guns = ac.description.armaments.iter().position(|a| a.guns.is_some());
    ac.armed(guns)
}

/// Mountains `relief` high on ground at `base`, m, in ridges 5 km apart
/// with slopes to 45 degrees.
pub fn mountains(base: f64, relief: f64) -> impl Fn(f64, f64) -> f64 {
    let key = noise::TURBULENCE.key();
    move |lat, lon| {
        let at = geodesy::to_ecef(Geodetic { lat, lon, height: 0.0 });
        let n = noise::fractal(noise::gradient, key, noise::Point::new(noise::volume(at, 5000.0)), 4, 0.45);
        base + relief * (0.4 + 1.3 * n).clamp(0.0, 1.0)
    }
}

/// An aircraft at `pos` that flies at `speed` to `to`.
pub fn pointed(pos: DVec3, to: DVec3, speed: f64) -> State {
    let ahead = (to - pos).normalize();
    let right = ahead.cross(pos.normalize()).normalize();
    let att = DQuat::from_mat3(&DMat3::from_cols(ahead, right, ahead.cross(right)));
    State { pos, att, vel: ahead * speed, ..State::at(geodesy::from_ecef(pos), 0.0, speed) }
}

/// One that is `back` m behind an enemy, its guns on it.
pub fn behind(e: &Enemy, back: f64) -> State {
    pointed(e.state.pos - e.state.vel.normalize() * back, e.state.pos, e.state.vel.length())
}
