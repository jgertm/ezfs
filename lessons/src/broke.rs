//! The break turn as the player flew it: how far off the attacker was, how
//! hard and to which side the player turned.

use serde::{Deserialize, Serialize};
use sim::State;

use crate::coach::Range;
use crate::guide;
use crate::limits::Limits;
use crate::script::COMMITS;
use crate::situation::Situation;

/// A turn at more than this load, g, for this long, s, is a break.
const TURNS: f64 = 1.5;
const MEANT: f64 = 0.3;

/// A break is too early from farther than this share of the first of
/// `COMMITS`, and none has come in time at this share of the second.
const EARLY: f64 = 1.2;
const LATE: f64 = 0.6;

/// So far round to the wrong side is a mistake, rad. An attacker nearer to
/// right behind than `BEHIND`, rad, has no side.
const ROUND: f64 = 0.35;
const BEHIND: f64 = 0.12;

/// How long an attacker takes at most to fly past a good break, s.
const PASSES: f64 = 14.0;

/// The share of the load that the wing gives which is hard enough.
pub const HARD: f64 = 0.7;

/// The load is smoothed over so long, s.
const SMOOTHS: f64 = 0.3;

/// The player turns back until the attacker is so far off the nose, rad,
/// and then follows it.
const AHEAD: f64 = 1.2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Broke {
    /// How far off the attacker was, m, and how long ago, s.
    pub from: Option<f64>,
    pub ago: f64,
    /// How long the player has pulled, s, and the load now, g.
    pulls: f64,
    pub load: f64,
    /// The side to turn to, right 1 and left -1: toward the attacker, and
    /// after it has flown past, back.
    pub side: f64,
    /// How far round to that side, rad.
    round: f64,
    /// What the wing gives now; the most load, and what it gave there, g.
    pub gives: f64,
    pub pulled: f64,
    pub limit: f64,
    /// The attacker is ahead of the player again.
    pub ahead: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slip {
    Early,
    Late,
    Wrong,
    Followed,
}

/// The load that the wing gives at a speed, up to that of a hard turn, g.
fn gives(limits: &Limits, speed: f64) -> f64 {
    limits.load.min((speed / limits.stall).powi(2)).max(1.0)
}

/// To which side of the player's way a direction goes.
fn side(player: &State, way: glam::DVec3) -> f64 {
    if player.vel.cross(player.pos.normalize()).dot(way) < 0.0 { -1.0 } else { 1.0 }
}

impl Broke {
    /// Before the attacker has flown past.
    pub fn after(self, s: &Situation, enemy: &State, player: &State, limits: &Limits, dt: f64) -> Broke {
        let load = self.load + (player.load_factor - self.load) * (dt / SMOOTHS).min(1.0);
        let pulls = if player.load_factor > TURNS { self.pulls + dt } else { 0.0 };
        let turns = guide::turns(player);
        let toward = if std::f64::consts::PI - s.off_nose > BEHIND || self.side == 0.0 { side(player, enemy.pos - player.pos) } else { self.side };
        let gives = gives(limits, s.speed);
        let next = Broke { load, pulls, side: toward, gives, ..self };
        match self.from {
            None if pulls < MEANT => next,
            // One right behind has no side: the player's own is good.
            None if std::f64::consts::PI - s.off_nose < BEHIND => Broke { from: Some(s.range), side: turns.signum(), pulled: load, limit: gives, ..next },
            None => Broke { from: Some(s.range), pulled: load, limit: gives, ..next },
            Some(_) => {
                let (pulled, limit) = if load > self.pulled { (load, gives) } else { (self.pulled, self.limit) };
                Broke { side: self.side, ago: self.ago + dt, round: self.round + turns * self.side * dt, pulled, limit, ..next }
            }
        }
    }

    /// The moment that it has flown past.
    pub fn passed(self, enemy: &State, player: &State) -> Broke {
        Broke { side: side(player, enemy.vel), ..self }
    }

    /// While the player turns back: once it has been ahead, to where it is.
    pub fn back(self, s: &Situation, enemy: &State, player: &State) -> Broke {
        let ahead = self.ahead || s.off_nose < AHEAD;
        Broke { ahead, side: if ahead { side(player, enemy.pos - player.pos) } else { self.side }, ..self }
    }

    /// Turned away from it.
    pub fn wrong(&self) -> bool {
        self.round < -ROUND
    }

    /// What is wrong, before the attacker has flown past.
    pub fn slip(&self, s: &Situation) -> Option<Slip> {
        match self.from {
            None => (s.range < LATE * COMMITS.1).then_some(Slip::Late),
            Some(from) if from > EARLY * COMMITS.0 => Some(Slip::Early),
            Some(_) if self.wrong() => Some(Slip::Wrong),
            Some(_) => (self.ago > PASSES).then_some(Slip::Followed),
        }
    }

    /// For the panel: how far off the attacker is, or was at the break, m;
    /// and the load, g: little until the attacker is near enough, then
    /// nearly all that the wing gives. `now`: near enough.
    pub fn seen(&self, range: f64, now: bool) -> [Range; 2] {
        let load = if now || self.from.is_some() { Range { now: self.load, low: HARD * self.gives, high: self.gives.max(1.1) } } else { Range { now: self.load, low: 0.0, high: TURNS } };
        [Range { now: self.from.unwrap_or(range), low: COMMITS.1, high: COMMITS.0 }, load]
    }
}
