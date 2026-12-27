//! Where the learner is to fly now, and what is drawn of it in the world:
//! a mark, a line to it from the aircraft, and the enemy's path. A scripted
//! pilot that flies to the mark does the lesson (`tests/flown.rs`), so what
//! is drawn is what works.

use glam::{DVec3, Vec2, Vec3};
use sim::State;
use sim::armament::Guns;

use crate::limits::{Limits, Turn};
use crate::plan::Guide;
use crate::script::{self, Script};
use crate::situation::Situation;

/// Where to fly to, ECEF, m, and the speed for it, m/s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    pub at: DVec3,
    pub speed: f64,
}

/// The share of the height that the extra speed is worth which a high yo-yo
/// takes: as little as takes the closure away.
pub(crate) const RISES: f64 = 0.3;

/// On the way down from it: the share of the height that the speed still to
/// lose is worth which is kept, and how far ahead the closure is thought
/// of, s.
const KEEPS: f64 = 0.4;
const LEADS: f64 = 2.0;

/// How fast the closure is lost there, m/s^2, and how much higher it is
/// flown for each metre that is too short for it.
pub(crate) const SLOWS: f64 = 2.0;
const HIGHER: f64 = 2.0;

/// How much more a metre that is too few along the enemy's path slows the
/// player than a metre of range: one that is over the enemy must fall back.
const FALLS: f64 = 2.0;

/// How much of the way to the enemy its path is led by, in the time that
/// the player needs for it.
const AHEADS: f64 = 0.3;

/// How much harder to pull for each part that the speed is over that of the
/// best turn, and less under it.
const HARDER: f64 = 2.0;

/// How far ahead of the player the mark on the enemy's path is at least, s.
const AHEAD_OF: f64 = 1.6;

/// How far on round a turn its mark is, s: far enough to
/// ask for all of the turn from one who looks at it once a second.
const CARROT: f64 = 3.5;

/// How far off the nose the enemy is for one who still has to turn, rad.
const ROUND: f64 = 0.6;

/// The same for one who turns back after an attacker that has flown past.
const TURNED: f64 = 1.2;

/// The points of a line that is drawn.
const POINTS: usize = 24;

/// How far ahead the enemy's path is drawn, s.
const AHEAD: f64 = 5.0;

/// How far behind the enemy the place to be is, m: where the guns meet, or
/// nearer behind one that turns tight.
pub fn behind(limits: &Limits, script: Script, guns: &Guns) -> f64 {
    guns.converge.min(0.6 * script.turn(limits).radius())
}

/// Where the enemy will be in `time` s, or was before, in the turn that it
/// flies now.
fn along(enemy: &State, turns: f64, time: f64) -> DVec3 {
    let up = enemy.pos.normalize();
    let ahead = enemy.vel.normalize();
    let (speed, angle) = (enemy.vel.length(), turns * time);
    if angle.abs() < 1e-3 {
        return enemy.pos + enemy.vel * time;
    }
    enemy.pos + (ahead * angle.sin() + ahead.cross(up).normalize() * (1.0 - angle.cos())) * (speed / turns)
}

/// How fast an aircraft turns over the ground, rad/s, right positive.
pub fn turns(s: &State) -> f64 {
    let up = s.pos.normalize();
    let right = s.vel.cross(up).normalize_or_zero();
    -(s.att * DVec3::Z).dot(right) * s.load_factor * sim::atmosphere::G0 / s.vel.length().max(1.0)
}

/// How high over the enemy a high yo-yo goes, m.
pub fn height(limits: &Limits, script: Script) -> f64 {
    let slow = script.turn(limits).speed;
    RISES * (limits.fast.powi(2) - slow.powi(2)) / (2.0 * sim::atmosphere::G0)
}

/// `rate`: how fast the enemy turns (`turns`), without its hands' unrest.
/// `side`: of a break turn and of the turn back after it (`crate::broke`).
pub fn goal(guide: Guide, script: Script, limits: &Limits, guns: &Guns, (enemy, rate): (&State, f64), player: &State, side: f64) -> Option<Goal> {
    let s = Situation::of(player, enemy);
    let back = behind(limits, script, guns);
    // Faster while it is far, and as fast as the enemy once there.
    let speed = s.enemy_speed + 0.1 * (s.range - back).max(-150.0);
    // The speed that turns quickest, for one who still has to come round.
    let turns = limits.corner.max(limits.sustained.speed);
    let trail = |back: f64| along(enemy, rate, -back / s.enemy_speed.max(1.0));
    let up = enemy.pos.normalize();
    match guide {
        // As far ahead as it is off, but not across its nose.
        Guide::Lead => Some(Goal { at: along(enemy, rate, (AHEADS * (s.range - back).max(0.0) / s.speed).min(2.0)), speed: 1.2 * s.enemy_speed }),
        Guide::Round => {
            let best = limits.sustained;
            let load = (best.load * (1.0 + HARDER * (s.speed / best.speed - 1.0))).clamp(1.2, limits.load);
            let round = Turn { speed: s.speed, load }.rate() * rate.signum();
            Some(Goal { at: along(player, round, CARROT), speed: 2.0 * limits.fast })
        }
        Guide::Low => {
            let time = (s.range / s.speed).min(4.0);
            Some(Goal { at: along(enemy, rate, time) - up * 0.4 * script.turn(limits).radius(), speed: 1.2 * s.enemy_speed })
        }
        Guide::Over => {
            // The turn that the enemy makes now has its inside on the right.
            let right = enemy.vel.cross(up).normalize() * rate.signum();
            let radius = script.turn(limits).radius();
            Some(Goal { at: trail(0.3 * radius) + up * height(limits, script) - right * 0.3 * radius, speed: s.enemy_speed })
        }
        Guide::Weave => {
            // Wide across the course that the two share, to its side.
            let course = (enemy.vel.normalize() + player.vel.normalize()).normalize_or(enemy.vel);
            let right = course.cross(up).normalize_or(course);
            let side = right.dot(enemy.pos - player.pos).signum() * 0.9;
            Some(Goal { at: player.pos - up * s.above + (course * side.abs().cos() + right * side.sin()) * CARROT * s.speed, speed: 1.25 * limits.stall })
        }
        Guide::Meet => {
            // Straight on, until half a turn from now ends at its tail.
            let load = limits.load.min(0.9 * (s.speed / limits.stall).powi(2)).max(1.2);
            let turn = Turn { speed: s.speed, load };
            let ahead = (enemy.pos - player.pos).dot(player.vel.normalize());
            let right = player.vel.cross(up).dot(enemy.pos - player.pos).signum();
            let until = std::f64::consts::PI / turn.rate() * s.enemy_speed;
            let round = if ahead > until && s.closure > 0.0 { 1e-3 } else { turn.rate() * right };
            Some(Goal { at: along(player, round, CARROT) - up * s.above, speed: turns })
        }
        Guide::Wait => Some(Goal { at: player.pos + (player.vel - up * player.vel.dot(up)) * CARROT, speed: s.speed }),
        Guide::Break | Guide::Back if guide == Guide::Break || s.off_nose > TURNED => {
            let round = Turn { speed: s.speed, load: limits.load }.rate() * side;
            Some(Goal { at: along(player, round, CARROT), speed: if guide == Guide::Back { turns } else { 2.0 * limits.fast } })
        }
        Guide::Lag => {
            let back = (0.65 * guns.range).min(0.9 * script.turn(limits).radius());
            Some(Goal { at: trail(back.min(s.range - AHEAD_OF * s.speed)), speed: s.enemy_speed + 0.1 * (s.range - back).max(-400.0) })
        }
        Guide::Trail | Guide::Break | Guide::Back => Some(Goal { at: trail(back.min(s.range - AHEAD_OF * s.speed)), speed: if s.off_nose > ROUND { speed.min(turns.max(s.enemy_speed)) } else { speed } }),
        Guide::Down => {
            let spare = (s.speed.powi(2) - s.enemy_speed.powi(2)).max(0.0) / (2.0 * sim::atmosphere::G0);
            let short = (s.closure.max(0.0).powi(2) / (2.0 * SLOWS) - (s.range - back)).clamp(0.0, 300.0);
            Some(Goal { at: trail(back + LEADS * s.closure.max(0.0)) + up * (KEEPS * spare + HIGHER * short), speed: s.enemy_speed + 0.06 * (s.range - back).max(-300.0).min(FALLS * (s.range * s.off_tail.cos() - back)) })
        }
        Guide::High => Some(Goal { at: trail(0.5 * script.turn(limits).radius()) + up * 1.25 * height(limits, script), speed: s.speed }),
        Guide::Aim => Some(Goal { at: enemy.pos, speed: s.enemy_speed + 0.1 * (s.range - 0.8 * back).max(-150.0) }),
        Guide::None => None,
    }
}

/// What is drawn: lines through points, ECEF.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Aid {
    pub mark: Option<DVec3>,
    /// From ahead of the aircraft to the mark.
    pub way: Vec<DVec3>,
    /// The enemy's path, on from it.
    pub path: Vec<DVec3>,
    /// From an attacker to where it must aim to hit, and whether it is near
    /// enough to shoot.
    pub threat: Option<(Vec<DVec3>, bool)>,
}

pub fn aid(guide: Guide, script: Script, limits: &Limits, guns: &Guns, (enemy, rate): (&State, f64), player: &State, side: f64) -> Aid {
    let Some(goal) = goal(guide, script, limits, guns, (enemy, rate), player, side) else { return Aid::default() };
    let threat = matches!(guide, Guide::Wait | Guide::Break).then(|| {
        let at = script::aims(guns, enemy, player);
        ((0..=POINTS).map(|i| enemy.pos.lerp(at, i as f64 / POINTS as f64)).collect(), enemy.pos.distance(player.pos) < script::COMMITS.1)
    });
    if guide == Guide::Wait {
        return Aid { threat, ..Aid::default() };
    }
    // The way of an attacker is that line.
    let path = if threat.is_some() { Vec::new() } else { (0..=POINTS).map(|i| along(enemy, rate, AHEAD * i as f64 / POINTS as f64)).collect() };
    if guide == Guide::Aim {
        return Aid { path, ..Aid::default() };
    }
    // A cubic that leaves along the player's way and arrives along the enemy's.
    let far = goal.at.distance(player.pos);
    let ends = if matches!(guide, Guide::Round | Guide::Break | Guide::Weave | Guide::Meet | Guide::Back) { (goal.at - player.pos).normalize() } else { enemy.vel.normalize() };
    let (from, to) = (player.pos, goal.at);
    let (out, back) = (from + player.vel.normalize() * 0.4 * far, to - ends * 0.3 * far);
    let at = |t: f64| {
        let u = 1.0 - t;
        from * (u * u * u) + out * (3.0 * u * u * t) + back * (3.0 * u * t * t) + to * (t * t * t)
    };
    // From clear of the aircraft on.
    let way = (0..=POINTS).map(|i| at(0.12 + 0.88 * i as f64 / POINTS as f64)).collect();
    Aid { mark: Some(goal.at), way, path, threat }
}

/// Where the mark is drawn, from its place before the camera (behind it is
/// +z), and the way to it when it is outside `area`: it then stands where
/// the way from the middle of the picture leaves the area.
pub fn held(at: Vec3, f: f32, [w, h]: [f32; 2], [left, top, right, foot]: [f32; 4]) -> ([f32; 2], Option<[f32; 2]>) {
    let middle = Vec2::new(w, h) / 2.0;
    let flat = Vec2::new(at.x, -at.y);
    if at.z < -0.1 {
        let p = middle + flat * f / -at.z;
        if p.x >= left && p.x <= right && p.y >= top && p.y <= foot {
            return (p.into(), None);
        }
    }
    let way = flat.normalize_or(Vec2::NEG_Y);
    let reach = |d: f32, low: f32, high: f32| if d > 0.0 { high / d } else if d < 0.0 { low / d } else { f32::INFINITY };
    let far = reach(way.x, left - middle.x, right - middle.x).min(reach(way.y, top - middle.y, foot - middle.y));
    ((middle + way * far.max(0.0)).into(), Some(way.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mark goes to the edge and round it without a jump, and its
    /// pointer shows the way when it is out of the picture or behind.
    #[test]
    fn a_mark_out_of_the_picture_is_held_at_its_edge() {
        let (size, area) = ([1280.0, 800.0], [24.0, 200.0, 1256.0, 750.0]);
        let turned = |a: f32, up: bool| if up { Vec3::new(0.0, a.sin(), -a.cos()) } else { Vec3::new(a.sin(), 0.0, -a.cos()) } * 500.0;
        for (up, edge) in [(true, [640.0, 200.0]), (false, [1256.0, 400.0])] {
            let mut last = [640.0f32, 400.0];
            for i in 0..1700 {
                let (at, out) = held(turned(i as f32 * 0.001, up), 700.0, size, area);
                assert!((at[0] - last[0]).hypot(at[1] - last[1]) < 5.0, "{i}: {last:?} to {at:?}");
                assert_eq!(out.is_some(), at == edge, "{i}: {at:?}");
                last = at;
            }
            assert_eq!(last, edge);
        }
    }
}
