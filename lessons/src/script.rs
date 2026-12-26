//! What the enemy does in a lesson: one manoeuvre, which it fits to where
//! the player is, so that a slow player and a quick one meet the same
//! situation. It flies it with the controls that any enemy has
//! (`combat::enemy`).

use combat::enemy::{Enemy, Order, Role};
use glam::{DQuat, DVec3};
use sim::State;

use crate::limits::{Limits, Turn};
use crate::situation::Situation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    /// A wide level circle.
    Gentle,
    /// A level circle that the player must work to stay behind.
    Turns,
}

impl Script {
    /// The turn the enemy makes: one that it holds without losing speed.
    pub fn turn(self, limits: &Limits) -> Turn {
        let speed = limits.sustained.speed.min(1.9 * limits.stall);
        let hard = (1.0 + 0.85 * (limits.sustained.load - 1.0)).min(3.2);
        Turn {
            speed,
            load: match self {
                Script::Gentle => 1.0 + 0.4 * (hard - 1.0),
                Script::Turns => hard,
            },
        }
    }
}

/// How the enemy's height is held: so much of what is off in a second.
const CLIMBS: f64 = 0.25;

/// From how many radii of its turn off it waits for the player.
const WAITS: f64 = 3.0;

/// A way along the level, turned to the right by an angle.
fn turned(way: DVec3, up: DVec3, right: f64) -> DVec3 {
    DQuat::from_axis_angle(up, -right) * (way - up * way.dot(up)).normalize_or(way)
}

/// What the enemy is told this instant. It holds the height of its post.
pub fn role(script: Script, limits: &Limits, e: &Enemy, player: &State) -> Role {
    let s = &e.state;
    let up = s.pos.normalize();
    let turn = script.turn(limits);
    // Far ahead of the player it waits, in a wide and slow turn.
    let far = Situation::of(player, s).range / turn.radius() - WAITS;
    let waits = far.clamp(0.0, 1.0);
    let load = turn.load - 0.6 * (turn.load - 1.0) * waits;
    let speed = turn.speed + (1.4 * limits.stall - turn.speed).min(0.0) * waits;
    let rate = Turn { speed: s.vel.length(), load }.rate();
    let climb = (e.post.at.length() - s.pos.length()) * CLIMBS / s.vel.length();
    let way = turned(s.vel, up, if e.post.right { rate } else { -rate }) + up * climb.clamp(-0.2, 0.2);
    Role::Told { order: Order { way: way.normalize(), pull: limits.load, speed }, fires: false }
}
