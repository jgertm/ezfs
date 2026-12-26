//! What the enemy does in a lesson: one manoeuvre, which it fits to where
//! the player is, so that a slow player and a quick one meet the same
//! situation. It flies it with the controls that any enemy has
//! (`combat::enemy`).

use combat::enemy::{Enemy, Order, Role};
use glam::{DQuat, DVec3};
use sim::State;
use sim::armament::Guns;

use crate::limits::{Limits, Turn};
use crate::situation::Situation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    /// A wide level circle.
    Gentle,
    /// A level circle that the player must work to stay behind.
    Turns,
    /// A level circle at the speed of the best turn, but easier.
    Chased,
    /// It comes in fast from behind, aims ahead of the player and shoots.
    Attacks,
}

impl Script {
    /// The turn the enemy makes: one that it holds without losing speed.
    pub fn turn(self, limits: &Limits) -> Turn {
        let speed = limits.sustained.speed.min(1.9 * limits.stall);
        let best = limits.sustained;
        if self == Script::Chased {
            return Turn { load: 1.0 + EASIER * (best.load - 1.0), ..best };
        }
        if self == Script::Attacks {
            return Turn { speed: COMES * limits.corner, load: best.load };
        }
        let hard = (1.0 + 0.85 * (limits.sustained.load - 1.0)).min(3.2);
        Turn {
            speed,
            load: match self {
                Script::Gentle => 1.0 + 0.4 * (hard - 1.0),
                _ => hard,
            },
        }
    }
}

/// How much of the best turn the chased enemy flies.
const EASIER: f64 = 0.4;

/// How much faster than the quickest turn the attacker comes in, what share
/// of the load that the player can pull it pulls, and how much of what its
/// sight is off it takes away in a second.
const COMES: f64 = 1.25;
const PULLS: f64 = 0.7;
const TRACKS: f64 = 2.0;

/// How near it comes, m, and how much faster than the player it is there for
/// each metre that it is farther, 1/s.
const NEAR: f64 = 120.0;
const SLOWS: f64 = 0.15;

/// It shoots this near to its aim, rad, for so long, s, in each so long.
const SURE: f64 = 0.05;
const BURST: f64 = 0.6;
const EACH: f64 = 1.5;

/// How the enemy's height is held: so much of what is off in a second.
const CLIMBS: f64 = 0.25;

/// From how many radii of its turn off it waits for the player.
const WAITS: f64 = 3.0;

/// A way along the level, turned to the right by an angle.
fn turned(way: DVec3, up: DVec3, right: f64) -> DVec3 {
    DQuat::from_axis_angle(up, -right) * (way - up * way.dot(up)).normalize_or(way)
}

/// What the enemy is told this instant. It holds the height of its post.
pub fn role(script: Script, limits: &Limits, guns: &Guns, e: &Enemy, player: &State, time: f64) -> Role {
    if script == Script::Attacks {
        return attack(limits, guns, &e.state, player, time);
    }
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

fn attack(limits: &Limits, guns: &Guns, s: &State, player: &State, time: f64) -> Role {
    let to = player.pos - s.pos;
    let far = to.length().max(1.0);
    let moves = player.vel - s.vel;
    // Where the player will be when the rounds are there.
    let at = to + moves * (far / guns.round.muzzle_velocity);
    let off = at / far - s.att * DVec3::X;
    let round = (moves - to * (moves.dot(to) / (far * far))) / far;
    let way = (s.vel.normalize() + off * TRACKS + round).normalize();
    // Not past one who flies on: as fast as the player, once it is there.
    let speed = Script::Attacks.turn(limits).speed.min(player.vel.length() + SLOWS * (far - NEAR).max(0.0));
    let fires = far < guns.range && off.length() < SURE && time.rem_euclid(EACH) < BURST;
    Role::Told { order: Order { way, pull: PULLS * limits.load, speed }, fires }
}
