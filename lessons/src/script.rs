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
    /// A level circle, nearly the best that it can fly.
    Runs,
    /// A hard turn, and after `REVERSES` the same to the other side.
    Reverses,
    /// To and fro over one course, each time across the player's way.
    Weaves,
    /// Straight on until the player has passed, then round to the player, in
    /// an easier turn than its best.
    Meets,
    /// By its own mind, as in Air Combat.
    Fights,
    /// It comes in fast from behind, aims ahead of the player and shoots.
    Attacks,
}

impl Script {
    /// The turn the enemy makes: one that it holds without losing speed.
    pub fn turn(self, limits: &Limits) -> Turn {
        let speed = limits.sustained.speed.min(1.9 * limits.stall);
        let best = limits.sustained;
        let hard = (1.0 + 0.85 * (limits.sustained.load - 1.0)).min(3.2);
        if self == Script::Chased {
            return Turn { load: 1.0 + EASIER * (best.load - 1.0), ..best };
        }
        if self == Script::Runs {
            return Turn { load: (1.0 + 0.9 * (best.load - 1.0)).min(0.65 * limits.load), ..best };
        }
        if self == Script::Meets {
            return Turn { load: (1.0 + 0.6 * (best.load - 1.0)).min(0.65 * limits.load), ..best };
        }
        if self == Script::Weaves {
            return Turn { speed: 1.7 * limits.stall, load: hard };
        }
        if self == Script::Attacks {
            return Turn { speed: COMES * limits.corner, load: best.load };
        }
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

/// When an enemy that turns back does so, s.
const REVERSES: f64 = 1.5;

/// How much faster than the quickest turn the attacker comes in, what share
/// of the load that the player can pull it pulls, and how much of what its
/// sight is off it takes away in a second.
const COMES: f64 = 1.25;
const PULLS: f64 = 0.7;
const TRACKS: f64 = 2.0;

/// How good the enemy of the free fight is, 0 to 1 (`Enemy::skill`): enough
/// to shoot on the first pass. A worse one sees no chance to.
pub const SKILL: f64 = 0.35;

/// The attack is pressed from the first of these on, m, too fast to follow a
/// hard turn, and it shoots from the second on: 1,500 ft, where the source
/// has the defender break (P-821, section 1014), and 1,000 ft.
pub const COMMITS: (f64, f64) = (457.2, 304.8);

/// The least that it is faster than the player, m/s.
const CLOSES: f64 = 25.0;

/// The player so far off its nose, rad, has made it fly past.
pub const PAST: f64 = 1.1;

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
    if script == Script::Fights {
        return Role::Fight;
    }
    if script == Script::Attacks {
        return attack(limits, guns, &e.state, player, time);
    }
    let s = &e.state;
    let up = s.pos.normalize();
    let turn = script.turn(limits);
    // Far ahead of the player it waits, in a wide and slow turn.
    let far = Situation::of(player, s).range / turn.radius() - WAITS;
    let waits = far.clamp(0.0, 1.0);
    let right = match script {
        Script::Reverses => e.post.right != (time > REVERSES),
        // To its side of the course that it has made since its start.
        Script::Weaves => {
            let course = s.pos - e.post.at;
            let course = if course.length() > 50.0 { course } else { s.vel };
            let side = course.cross(up).dot(player.pos - s.pos).signum();
            turned(course, up, side * 0.6).cross(up).dot(s.vel) < 0.0
        }
        Script::Meets => s.vel.cross(up).dot(player.pos - s.pos) > 0.0,
        _ => e.post.right,
    };
    // It flies on straight before it meets the player, and when it has lost.
    let now = Situation::of(player, s);
    let straight = match script {
        Script::Weaves => now.off_tail < 0.7,
        Script::Meets => now.off_tail > 1.6 && now.crossing > 2.0,
        _ => false,
    };
    let load = turn.load - 0.6 * (turn.load - 1.0) * waits;
    let speed = turn.speed + (1.4 * limits.stall - turn.speed).min(0.0) * waits;
    let rate = if straight { 0.0 } else { Turn { speed: s.vel.length(), load }.rate() };
    let climb = (e.post.at.length() - s.pos.length()) * CLIMBS / s.vel.length();
    let way = turned(s.vel, up, if right { rate } else { -rate }) + up * climb.clamp(-0.2, 0.2);
    Role::Told { order: Order { way: way.normalize(), pull: limits.load, speed }, fires: false }
}

fn attack(limits: &Limits, guns: &Guns, s: &State, player: &State, time: f64) -> Role {
    let to = player.pos - s.pos;
    let far = to.length().max(1.0);
    let pull = PULLS * limits.load;
    let nose = s.att * DVec3::X;
    let turn = Script::Attacks.turn(limits);
    // It has flown past: straight on, slower.
    if nose.angle_between(to) > PAST {
        let up = s.pos.normalize();
        return Role::Told { order: Order { way: turned(s.vel, up, 0.0), pull, speed: limits.sustained.speed }, fires: false };
    }
    let moves = player.vel - s.vel;
    // Where the player will be when the rounds are there.
    let at = aims(guns, s, player) - s.pos;
    let off = at / far - nose;
    let round = (moves - to * (moves.dot(to) / (far * far))) / far;
    let way = (s.vel.normalize() + off * TRACKS + round).normalize();
    // Too fast to follow a hard turn, and faster than one who runs.
    let speed = turn.speed.max(player.vel.length() + CLOSES);
    let fires = far < COMMITS.1 && off.length() < SURE && time.rem_euclid(EACH) < BURST;
    Role::Told { order: Order { way, pull, speed }, fires }
}

/// Where an attacker must aim to hit the player.
pub fn aims(guns: &Guns, s: &State, player: &State) -> DVec3 {
    let to = player.pos - s.pos;
    player.pos + (player.vel - s.vel) * (to.length() / guns.round.muzzle_velocity)
}
