//! The coach: how the player's height, airspeed and nose stand against the
//! ranges that suit the situation, the one thing to do better now, and what
//! cost the most in a repetition. The middle of each range is where the
//! mark leads (`guide::goal`); its width is what the test's good pilots
//! need (`tests/flown.rs`).

use glam::DVec3;
use serde::{Deserialize, Serialize};
use sim::atmosphere::G0;
use sim::{Controls, State};

use crate::guide::{Goal, RISES, SLOWS};
use crate::limits::Limits;
use crate::plan::Guide;

/// How far each may be off, at the least: the height, as a share of the
/// radius of the enemy's turn and of the range; the speed, as a share of the
/// enemy's; and the nose, rad, with as much more as this is at the range, m.
const HEIGHT: f64 = 0.06;
const SPEED: f64 = 0.1;
const NOSE: f64 = 0.22;
const WIDE: f64 = 25.0;

/// The most that the speed to come nearer at is over the enemy's.
const NEARER: f64 = 1.2;

/// In a dip under the enemy: how far below it to be, in radii of its turn;
/// how fast, as shares of its speed; and how far behind it the nose may be,
/// rad, for one as fast, and for one so slow that it cannot turn after it.
const DIPS: (f64, f64) = (0.55, 0.07);
const WINS: (f64, f64) = (0.85, 1.2);
const TRAILS: (f64, f64) = (0.5, 0.9);

/// The share of the height of a high yo-yo or a barrel roll that is enough.
const ENOUGH: f64 = 0.25;

/// How near to the enemy the way down ends, in the distances to be behind it.
const NEAR: f64 = 2.5;

/// How much farther the nose may be off on the way up there, rad.
const UPWARD: f64 = 1.0;

/// One that is back in its range so soon, s, needs no word.
const SOON: f64 = 4.0;

/// How long what is wanted changes the words after, s; how long words stay
/// at least; how much more another thing must matter; and how often the
/// number in them changes, s.
const MEANT: f64 = 0.5;
const STAYS: f64 = 2.5;
const MORE: f64 = 1.4;
const COUNTS: f64 = 1.0;

/// How long the rates are smoothed over, s.
const SMOOTHS: f64 = 0.5;

/// A throttle nearer to its stops than this is on them; the stick is all
/// the way back from here, and so is the wing with this much of its lift.
const STOP: f64 = 0.1;
const BACK: f64 = 0.9;
const LIFTS: f64 = 0.8;

/// From this bank on, rad, a wing holds little weight. The words change
/// only so far beyond it.
const STEEP: f64 = 1.05;
const FURTHER: f64 = 0.25;

/// A time out of the range that is not worth a word at the end, s.
const SPARED: f64 = 3.0;

/// The most that one thing off counts for, in widths of its range.
const MOST: f64 = 6.0;

/// All three are good from this much of their ranges.
const INSIDE: f64 = 0.85;

/// The least that is worth a word, in the same.
const LEAST: f64 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    /// Over the enemy, m.
    Height,
    /// True, m/s.
    Speed,
    /// Ahead of the enemy, to where it turns, rad; behind it is less than 0.
    Nose,
}

pub const PARTS: [Part; 3] = [Part::Height, Part::Speed, Part::Nose];

/// A value and the range where it is to be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Range {
    pub now: f64,
    pub low: f64,
    pub high: f64,
}

impl Range {
    fn about(now: f64, middle: f64, under: f64, over: f64) -> Range {
        Range { now, low: middle - under, high: middle + over }
    }

    /// How far it is over the range, or under it (less than 0).
    pub fn off(&self) -> f64 {
        (self.now - self.high).max(0.0) + (self.now - self.low).min(0.0)
    }

    /// Its place on a scale with the range from -1 to 1.
    pub fn place(&self) -> f64 {
        (2.0 * self.now - self.low - self.high) / (self.high - self.low).max(1e-9)
    }
}

/// The three, as `PARTS`.
pub type Seen = [Range; 3];

/// The player as the frame left it: what flies, the hands, and whether the
/// wing stalls (`sim::Telemetry`).
#[derive(Clone, Copy, Debug)]
pub struct Flown<'a> {
    pub state: &'a State,
    pub controls: &'a Controls,
    pub stalled: bool,
}

/// What to do. Each has its section in lessons.md.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Advice {
    /// All three are in their ranges.
    Good,
    /// Not yet, but the player does what brings them there.
    Keep,
    ThrottleBack,
    /// Too fast and too low: height for speed.
    Climb,
    FullThrottle,
    /// Too slow at full throttle: the turn takes the speed.
    EaseForSpeed,
    LessBank,
    NoseUp,
    NoseDown,
    TurnHarder,
    /// The nose too far ahead of the enemy.
    EaseTheTurn,
}

impl Advice {
    pub fn part(self) -> Option<Part> {
        match self {
            Advice::Good | Advice::Keep => None,
            Advice::ThrottleBack | Advice::Climb | Advice::FullThrottle | Advice::EaseForSpeed => Some(Part::Speed),
            Advice::LessBank | Advice::NoseUp | Advice::NoseDown => Some(Part::Height),
            Advice::TurnHarder | Advice::EaseTheTurn => Some(Part::Nose),
        }
    }
}

/// How long one was over its range or under it, s, how far on average, and
/// how much it mattered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Off {
    pub time: f64,
    sum: f64,
    weight: f64,
}

impl Off {
    pub fn mean(&self) -> f64 {
        self.sum / self.time.max(1e-9)
    }
}

/// What a repetition cost: the part that mattered most, and how; none if
/// all three were good.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cost(pub Option<(Part, Off)>);

#[cfg(test)]
impl Cost {
    pub fn of(part: Part, sum: f64) -> Cost {
        Cost(Some((part, Off { time: 1.0, sum, weight: 1.0 })))
    }
}

/// The coach through a repetition.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Coach {
    pub seen: Option<Seen>,
    /// How fast each changes, 1/s of its unit.
    rates: [f64; 3],
    pub advice: Option<Advice>,
    /// How far off its part is, as last said.
    pub by: f64,
    /// How long the words have stood, how long others have been meant, and
    /// how long since the number was new, s.
    stood: f64,
    meant: f64,
    counted: f64,
    /// Under and over, for each of the three.
    lost: [[Off; 2]; 3],
}

/// How far ahead of the enemy a way points on the level, rad, to where the
/// enemy turns.
fn bearing(player: &State, enemy: &State, rate: f64, way: DVec3) -> f64 {
    let up = player.pos.normalize();
    let flat = |v: DVec3| v - up * v.dot(up);
    let to = flat(enemy.pos - player.pos).normalize_or_zero();
    let way = flat(way);
    way.dot(to.cross(up) * rate.signum()).atan2(way.dot(to))
}

/// The three against their ranges. `back`: how far behind the enemy the
/// place to be is, m; `radius`: of the enemy's turn, m.
fn seen(guide: Guide, goal: Goal, (enemy, rate): (&State, f64), player: &State, back: f64, radius: f64) -> Seen {
    let up = player.pos.normalize();
    let range = enemy.pos.distance(player.pos).max(1.0);
    let (speed, theirs) = (player.vel.length(), enemy.vel.length());
    // A share of the height that the speed too much is worth may be taken,
    // and as much given for speed that is missing.
    let spare = RISES * (speed * speed - theirs * theirs) / (2.0 * G0);
    let level = HEIGHT * (radius + range);
    let height = Range::about((player.pos - enemy.pos).dot(up), (goal.at - enemy.pos).dot(up), level + (-spare).max(0.0), level + spare.max(0.0));
    // As fast as can still be lost before the place to be.
    let wanted = goal.speed.min(NEARER * theirs);
    let room = theirs + (2.0 * SLOWS * (range - back).max(0.0)).sqrt();
    let speed = Range { now: speed, low: wanted - SPEED * theirs, high: wanted.max(room) + SPEED * theirs };
    // The way flown is to go to the mark; the nose is a little off it.
    let nose = bearing(player, enemy, rate, player.att * DVec3::X);
    let leads = nose - bearing(player, enemy, rate, player.vel);
    let wide = NOSE + WIDE / range;
    let nose = Range::about(nose, bearing(player, enemy, rate, goal.at - player.pos) + leads, wide, wide);
    if guide == Guide::Low {
        let height = Range { low: -DIPS.0 * radius, high: -DIPS.1 * radius, ..height };
        let trails = if speed.now < theirs { TRAILS.1 } else { TRAILS.0 };
        return [height, Range { low: WINS.0 * theirs, high: WINS.1 * theirs, ..speed }, Range { low: nose.low.min(-trails), ..nose }];
    }
    // On the way up, high enough is less than as high as it leads, and the
    // nose need not be on the level's way. On the way down, as high as the
    // enemy is good, and near it, so is the nose behind it.
    let (height, nose) = match guide {
        Guide::High | Guide::Over => (Range { low: height.low.min(ENOUGH * (goal.at - enemy.pos).dot(up)), ..height }, Range { low: nose.low - UPWARD, high: nose.high + UPWARD, ..nose }),
        Guide::Down => (Range { low: height.low.min(-level), ..height }, Range { low: nose.low - if range < NEAR * back { TRAILS.0 } else { 0.0 }, ..nose }),
        _ => (height, nose),
    };
    // It climbs back to it with what the dip has won.
    let speed = if guide == Guide::Trail { Range { low: speed.low.min(WINS.0 * theirs), ..speed } } else { speed };
    [height, speed, nose]
}

/// How far each is off, in widths that matter as much for each.
fn matters(seen: &Seen, theirs: f64, level: f64) -> [f64; 3] {
    let per = [level, SPEED * theirs, NOSE];
    std::array::from_fn(|i| (seen[i].off() / per[i]).clamp(-MOST, MOST))
}

/// What the player could do about one that is off, if it does not do it.
/// `rate`: how fast the enemy turns, rad/s; `said`: what the coach says.
fn missing(part: Part, over: bool, me: &Flown, limits: &Limits, rate: f64, said: Option<Advice>) -> Option<Advice> {
    let up = me.state.pos.normalize();
    let speed = me.state.vel.length();
    let hard = me.controls.pitch > BACK || me.state.load_factor > LIFTS * limits.load.min((speed / limits.stall).powi(2));
    // The turn on the level that this load gives.
    let turns = G0 * (me.state.load_factor.powi(2) - 1.0).max(0.0).sqrt() / speed.max(1.0);
    let steep = match said {
        Some(Advice::LessBank) => STEEP - FURTHER,
        Some(Advice::NoseUp) => STEEP + FURTHER,
        _ => STEEP,
    };
    let bank = (me.state.att * DVec3::NEG_Z).angle_between(up);
    match (part, over) {
        (Part::Speed, true) => (me.controls.throttle > STOP).then_some(Advice::ThrottleBack),
        (Part::Speed, false) if me.controls.throttle < 1.0 - STOP => Some(Advice::FullThrottle),
        (Part::Speed, false) => hard.then_some(Advice::EaseForSpeed),
        (Part::Height, true) => Some(Advice::NoseDown),
        (Part::Height, false) => Some(if bank > steep { Advice::LessBank } else { Advice::NoseUp }),
        (Part::Nose, true) => Some(Advice::EaseTheTurn),
        (Part::Nose, false) => (!hard && turns < rate.abs()).then_some(Advice::TurnHarder),
    }
}

impl Coach {
    /// The coach a frame of `dt` s later.
    pub fn after(self, (guide, goal): (Guide, Goal), (enemy, rate): (&State, f64), me: &Flown, limits: &Limits, (back, radius): (f64, f64), dt: f64) -> Coach {
        let seen = seen(guide, goal, (enemy, rate), me.state, back, radius);
        let theirs = enemy.vel.length().max(1.0);
        let level = HEIGHT * (radius + enemy.pos.distance(me.state.pos));
        let matter = matters(&seen, theirs, level);
        let share = (dt / SMOOTHS).min(1.0);
        let rates = std::array::from_fn(|i| match self.seen {
            Some(was) if dt > 0.0 => self.rates[i] + ((seen[i].off() - was[i].off()) / dt - self.rates[i]) * share,
            _ => self.rates[i],
        });
        // What is off, does not come back by itself, and has a remedy that
        // the player does not use.
        let wants = |i: usize| {
            let off = seen[i].off();
            let returns = off * rates[i] < 0.0 && off.abs() < SOON * rates[i].abs();
            if matter[i].abs() < LEAST || returns { None } else { missing(PARTS[i], off > 0.0, me, limits, rate, self.advice) }
        };
        // One that is too fast cannot turn as tight: the speed comes first.
        // Speed and height are worth each other: too fast and too low is one
        // thing to do, and so is too slow and too high.
        let fast = seen[Part::Speed as usize].off() > 0.0 && matter[Part::Speed as usize] > LEAST;
        let (low, high) = (seen[Part::Height as usize].off() < 0.0, seen[Part::Height as usize].off() > 0.0);
        let wants = |i: usize| match wants(i) {
            Some(Advice::TurnHarder) if fast => None,
            Some(Advice::ThrottleBack) if low => Some(Advice::Climb),
            Some(Advice::EaseForSpeed) if high => None,
            a => a,
        };
        // Only what the player could do better is a cost.
        let mut lost = self.lost;
        for i in (0..3).filter(|&i| wants(i).is_some()) {
            let off = seen[i].off();
            let o = &mut lost[i][usize::from(off > 0.0)];
            *o = Off { time: o.time + dt, sum: o.sum + off.abs() * dt, weight: o.weight + matter[i].abs() * dt };
        }
        let best = (0..3).filter_map(|i| Some((wants(i)?, matter[i].abs()))).max_by(|a, b| a.1.total_cmp(&b.1));
        // All three good comes with a little to spare, and goes at once when one
        // is out. Nothing is said of one that is out too little to matter.
        let within = |most: f64| seen.iter().all(|r| r.place().abs() <= most);
        let was_good = self.advice == Some(Advice::Good);
        let calm = if within(if was_good { 1.0 } else { INSIDE }) {
            Some(Advice::Good)
        } else {
            matter.iter().any(|m| m.abs() >= LEAST).then_some(Advice::Keep)
        };
        // Another thing must matter more than what is said, while that is so.
        let now = self.advice.and_then(|a| {
            let i = PARTS.iter().position(|&p| Some(p) == a.part())?;
            Some((wants(i)?, matter[i].abs()))
        });
        let meant = match (now, best) {
            (Some((still, now)), Some((_, best))) if best < MORE * now => Some(still),
            (_, Some((advice, _))) => Some(advice),
            (_, None) => calm,
        };
        let by = |a: Advice| a.part().map_or(0.0, |p| seen[p as usize].off().abs());
        let next = Coach { seen: Some(seen), rates, lost, ..self };
        match self.advice {
            Some(a) if Some(a) == meant || (self.stood < STAYS || self.meant < MEANT) && !was_good => {
                let meant = if Some(a) == meant { 0.0 } else { self.meant + dt };
                let stood = self.stood + dt;
                // The number stays that of the last time it was off.
                let new = self.counted >= COUNTS && by(a) > 0.0;
                Coach { stood, meant, by: if new { by(a) } else { self.by }, counted: if new { 0.0 } else { self.counted + dt }, ..next }
            }
            None if meant.is_none() || self.meant < MEANT => Coach { meant: if meant.is_none() { 0.0 } else { self.meant + dt }, ..next },
            _ => Coach { advice: meant, by: meant.map_or(0.0, by), stood: 0.0, meant: 0.0, counted: 0.0, ..next },
        }
    }

    /// What mattered most so far: less than 0 on average where it was under
    /// its range.
    pub fn cost(&self) -> Cost {
        let all = (0..3).flat_map(|i| [(-1.0, i, self.lost[i][0]), (1.0, i, self.lost[i][1])]);
        let most = all.filter(|(.., o)| o.time > SPARED).max_by(|a, b| a.2.weight.total_cmp(&b.2.weight));
        Cost(most.map(|(sign, i, o)| (PARTS[i], Off { sum: sign * o.sum, ..o })))
    }
}
