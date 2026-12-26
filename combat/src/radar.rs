//! What the radar tells of a target: where it is from the aircraft, which
//! way it goes, and whether it is higher or lower.

use glam::{DQuat, DVec3};
use sim::geodesy;

/// Something as the radar shows it to an aircraft: how far ahead and to
/// the right it is, m, the way it goes in those axes, a unit's length or
/// zero, and how far above the aircraft it is, m.
#[derive(Clone, Copy, Debug)]
pub struct Blip {
    pub at: [f64; 2],
    pub way: [f64; 2],
    pub above: f64,
}

/// `pos` and `vel` as an aircraft at `own` that points along `att` has
/// them on its radar, ECEF.
pub fn blip(own: DVec3, att: DQuat, pos: DVec3, vel: DVec3) -> Blip {
    let here = geodesy::local(own);
    let nose = here.frame.conjugate() * (att * DVec3::X);
    let (sin, cos) = nose.y.atan2(nose.x).sin_cos();
    let turned = |v: DVec3| {
        let v = here.frame.conjugate() * v;
        [v.x * cos + v.y * sin, v.y * cos - v.x * sin]
    };
    let [up, side] = turned(vel);
    let l = up.hypot(side).max(1.0);
    let above = geodesy::from_ecef(pos).height - geodesy::from_ecef(own).height;
    Blip { at: turned(pos - own), way: [up / l, side / l], above }
}

/// From how far above or below the radar says so, and from how far twice,
/// m: 300 and 2000 ft, choices.
const LEVEL: f64 = 91.44;
const STEEP: f64 = 609.6;

/// How many chevrons a height over the aircraft gets, below it negative.
pub fn chevrons(above: f64) -> i32 {
    let n = i32::from(above.abs() > LEVEL) + i32::from(above.abs() > STEEP);
    if above < 0.0 { -n } else { n }
}
