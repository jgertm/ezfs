//! The pilot's head while the cockpit camera keeps a target in view: a
//! gaze that follows the target within what a neck can do.
//!
//! The axes are the model's: +x right, +y up, and -z along the nose. The
//! gaze is a direction with a speed of its own, so it moves evenly whatever
//! the target does: it takes up the speed of the target, and closes what is
//! left between them. The head turns by the shortest way and rights itself
//! to the cockpit as it goes, the slower the nearer it looks to straight
//! overhead, where no way is upright. A target that goes over the canopy
//! thus does not spin the picture.
//!
//! It moves in the simulation's steps, so it is the same at each frame
//! rate.
//!
//! The numbers are choices, by eye.

use std::f64::consts::{FRAC_PI_2, PI};

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use sim::State;

const fn rad(degrees: f64) -> f64 {
    degrees * PI / 180.0
}

/// How far to each side the head turns, and from which elevation up it goes
/// farther, until it goes all the way round: overhead, behind is near.
const ROUND: f64 = rad(150.0);
const BACK_FROM: f64 = rad(45.0);
const BACK_TO: f64 = rad(75.0);

/// How far down it looks: over the panel, and over the cockpit's side.
const DOWN_AHEAD: f64 = rad(-15.0);
const DOWN_ASIDE: f64 = rad(-40.0);
const ASIDE: f64 = rad(60.0);

/// How far within the limit on the other side a target that went by behind
/// must be, for the head to turn there.
const SURE: f64 = rad(10.0);

/// How far below the limit a target is out of sight, and how long the head
/// looks after it, s.
const LOST: f64 = rad(10.0);
const PATIENCE: f64 = 2.5;

/// How fast the gaze closes on the target, 1/s, how fast its speed changes,
/// 1/s (four times that: no overshoot), and how fast it closes at most,
/// rad/s: to another target, and after one out of sight.
const CLOSES: f64 = 4.0;
const CHANGES: f64 = 4.0 * CLOSES;
const TURNS: f64 = rad(280.0);
const SEEKS: f64 = rad(50.0);

/// The most of the target's own speed that the gaze takes up, rad/s: one
/// that flashes by is not followed at once.
const FOLLOWS: f64 = rad(240.0);

/// How fast the head rights itself, 1/s, looking level, and at most, rad/s:
/// after a target went over the canopy the picture is upside down.
const RIGHTS: f64 = 9.0;
const ROLLS: f64 = rad(110.0);

/// Below this elevation the head goes from one side to the other round by
/// the nose, and is led by a point so far ahead of it.
const BY_NOSE: f64 = rad(60.0);
const LEADS: f64 = FRAC_PI_2;

/// The head moves in the simulation's steps.
const PART: f64 = sim::DT;

/// How far the head leans to the side it looks to, and forward, m, and
/// between which angles from the nose it comes to that.
const LEAN: f64 = 0.10;
const FORWARD: f64 = 0.04;
const LEANS_FROM: f64 = rad(80.0);
const LEANS_TO: f64 = rad(145.0);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Head {
    /// The camera's attitude in the model's axes: it looks along its -z.
    pub att: DQuat,
    /// How fast the gaze moves, rad/s, across it.
    pub rate: DVec3,
    /// The shoulder it looks over: 1 the right one, -1 the left.
    pub side: f64,
    /// How long the target has been out of sight under the aircraft, s.
    pub lost: f64,
    /// The pilot let go of the lock: the head turns ahead, and is then free.
    #[serde(default)]
    pub leaves: bool,
}

/// A target from the pilot's eye: the direction, a unit's length, and how
/// fast that changes, 1/s.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub to: DVec3,
    pub rate: DVec3,
}

/// What is at `pos` and moves at `vel`, ECEF, seen from an eye that is `eye`
/// from the aircraft's centre of gravity, m.
pub fn seen(state: &State, eye: DVec3, pos: DVec3, vel: DVec3) -> Seen {
    // From the body's axes, x forward and z down.
    let model = |v: DVec3| DVec3::new(v.y, -v.z, -v.x);
    let own = |v: DVec3| model(state.att.conjugate() * v);
    let at = own(pos - state.pos);
    let way = at - eye;
    let moves = own(vel - state.vel) - model(state.omega).cross(at);
    let far = way.length().max(1.0);
    let to = way.normalize_or(DVec3::NEG_Z);
    Seen { to, rate: (moves - to * moves.dot(to)) / far }
}

/// A direction's angle to the right of the nose and its elevation.
pub fn angles(to: DVec3) -> (f64, f64) {
    (to.x.atan2(-to.z), to.y.clamp(-1.0, 1.0).asin())
}

fn direction(yaw: f64, pitch: f64) -> DVec3 {
    DVec3::new(yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos())
}

fn smooth(from: f64, to: f64, x: f64) -> f64 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn round(pitch: f64) -> f64 {
    ROUND + (PI - ROUND) * ((pitch - BACK_FROM) / (BACK_TO - BACK_FROM)).clamp(0.0, 1.0)
}

fn down(yaw: f64) -> f64 {
    DOWN_AHEAD + (DOWN_ASIDE - DOWN_AHEAD) * smooth(0.0, ASIDE, yaw.abs())
}

/// The shoulder to look over at a target: the one it is on, but behind the
/// aircraft the one of before.
fn shoulder(to: DVec3, before: f64) -> f64 {
    let (yaw, pitch) = angles(to);
    if yaw.abs() < round(pitch) - SURE { if yaw < 0.0 { -1.0 } else { 1.0 } } else { before }
}

/// The nearest to `to` that the neck lets the eye look, over a shoulder.
fn within(to: DVec3, side: f64) -> DVec3 {
    let (yaw, pitch) = angles(to);
    let most = round(pitch);
    let yaw = if yaw.abs() > most || (yaw * side < 0.0 && yaw.abs() > most - SURE) { side * most } else { yaw };
    direction(yaw, pitch.max(down(yaw)))
}

/// Where the gaze goes on its way to `to`: there, but round by the nose
/// where the short way is through what the neck does not do.
fn led(gaze: DVec3, to: DVec3) -> DVec3 {
    let ((yaw, pitch), (yaw_to, pitch_to)) = (angles(gaze), angles(to));
    let way = yaw_to - yaw;
    if way.abs() <= LEADS || pitch.min(pitch_to) > BY_NOSE {
        return to;
    }
    let part = LEADS / way.abs();
    direction(yaw + way * part, pitch + (pitch_to - pitch) * part)
}

/// `v` without what is along `axis`.
fn across(v: DVec3, axis: DVec3) -> DVec3 {
    v - axis * v.dot(axis)
}

impl Head {
    /// A head turned as the view was.
    pub fn turned(offset: crate::look::Offset) -> Head {
        Head { att: offset.rotation(), rate: DVec3::ZERO, side: if offset.yaw < 0.0 { -1.0 } else { 1.0 }, lost: 0.0, leaves: false }
    }

    /// Which way it looks.
    pub fn gaze(&self) -> DVec3 {
        self.att * DVec3::NEG_Z
    }

    /// How far the eye is from its place, m.
    pub fn lean(&self) -> DVec3 {
        let gaze = self.gaze();
        let far = smooth(LEANS_FROM, LEANS_TO, gaze.angle_between(DVec3::NEG_Z));
        DVec3::new(LEAN * (2.0 * gaze.x).clamp(-1.0, 1.0), 0.0, -FORWARD) * far
    }

    /// Whether it looks ahead, upright: as far as an eye can tell.
    pub fn ahead(&self) -> bool {
        self.att.angle_between(DQuat::IDENTITY) < rad(0.5)
    }

    /// The head `dt` s of the simulation later, when the target is `seen`;
    /// it looks ahead without one.
    pub fn advance(&self, seen: Option<Seen>, dt: f64) -> Head {
        let parts = (dt / PART).round().max(0.0) as usize;
        (1..=parts).fold(*self, |head, n| {
            let ago = (parts - n) as f64 * PART;
            head.part(seen.map(|s| Seen { to: (s.to - s.rate * ago).normalize_or(s.to), ..s }))
        })
    }

    fn part(&self, seen: Option<Seen>) -> Head {
        let gaze = self.gaze();
        let side = seen.map_or(self.side, |s| shoulder(s.to, self.side));
        let under = seen.is_some_and(|s| {
            let (yaw, pitch) = angles(s.to);
            pitch < down(yaw) - LOST
        });
        let lost = if under { self.lost + PART } else { 0.0 };
        let (to, moves, most) = match seen.filter(|_| lost < PATIENCE) {
            None => (DVec3::NEG_Z, DVec3::ZERO, TURNS),
            Some(s) if under => (within(s.to, side), DVec3::ZERO, SEEKS),
            Some(s) => {
                const SOON: f64 = 1e-3;
                let to = within(s.to, side);
                let moves = (within((s.to + s.rate * SOON).normalize(), side) - to) / SOON;
                (to, moves, TURNS)
            }
        };
        let goal = led(gaze, to);
        let way = across(goal, gaze).normalize_or_zero();
        let closes = way * (CLOSES * gaze.angle_between(goal)).min(most);
        // The target's speed where it is, as far as it is that way.
        let follows = across(moves, gaze).clamp_length_max(FOLLOWS) * gaze.dot(to).max(0.0);
        let rate = self.rate + (closes + follows - self.rate) * (1.0 - (-CHANGES * PART).exp());
        let turn = DQuat::from_scaled_axis(gaze.cross(rate) * PART);
        let (att, gaze) = (turn * self.att, turn * gaze);
        let upright = across(DVec3::Y, gaze);
        let up = att * DVec3::Y;
        let off = up.cross(upright).dot(gaze).atan2(up.dot(upright));
        let rights = (off * (1.0 - (-RIGHTS * upright.length() * PART).exp())).clamp(-ROLLS * PART, ROLLS * PART);
        Head { att: (DQuat::from_axis_angle(gaze, rights) * att).normalize(), rate: across(turn * rate, gaze), side, lost, leaves: self.leaves }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Offset;

    const FRAME: f64 = 1.0 / 50.0;

    fn at(yaw: f64, pitch: f64) -> DVec3 {
        direction(rad(yaw), rad(pitch))
    }

    fn degrees(v: DVec3) -> (f64, f64) {
        let (yaw, pitch) = angles(v);
        (yaw.to_degrees(), pitch.to_degrees())
    }

    /// The head after each frame of a target that is where `path` has it.
    fn follow(head: Head, seconds: f64, frame: f64, path: impl Fn(f64) -> DVec3) -> Vec<Head> {
        let frames = (seconds / frame).round() as usize;
        let mut heads = vec![head];
        for n in 1..=frames {
            let t = n as f64 * frame;
            let rate = (path(t + 1e-4) - path(t - 1e-4)) / 2e-4;
            heads.push(heads[n - 1].advance(Some(Seen { to: path(t), rate }), frame));
        }
        heads
    }

    fn ahead() -> Head {
        Head::turned(Offset::default())
    }

    /// The fastest that the gaze and the picture turn between two frames.
    fn fastest(heads: &[Head], frame: f64) -> f64 {
        heads.windows(2).map(|w| w[0].att.angle_between(w[1].att) / frame).fold(0.0, f64::max).to_degrees()
    }

    #[test]
    fn it_keeps_a_target_that_moves_in_the_middle() {
        let path = |t: f64| at(20.0 + 25.0 * t, 40.0 + 10.0 * (1.5 * t).sin());
        let heads = follow(ahead(), 4.0, FRAME, path);
        for (n, head) in heads.iter().enumerate().skip(90) {
            let off = head.gaze().angle_between(path(n as f64 * FRAME)).to_degrees();
            assert!(off < 1.0, "{off} degrees after {n} frames");
        }
    }

    #[test]
    fn it_stops_where_a_neck_does() {
        for (to, want) in [((170.0, 0.0), (150.0, 0.0)), ((-170.0, 20.0), (-150.0, 20.0)), ((90.0, -45.0), (90.0, -40.0)), ((0.0, -20.0), (0.0, -15.0)), ((0.0, 90.0), (0.0, 90.0))] {
            let head = *follow(Head { side: f64::signum(to.0), ..ahead() }, 5.0, FRAME, |_| at(to.0, to.1)).last().unwrap();
            let off = head.gaze().angle_between(at(want.0, want.1)).to_degrees();
            assert!(off < 0.5, "{to:?}: {:?}", degrees(head.gaze()));
        }
    }

    /// Behind, from the right to the left: the head waits at the right, and
    /// then goes round by the nose, never through the neck.
    #[test]
    fn it_does_not_flip_when_the_target_passes_behind() {
        let path = |t: f64| at(120.0 + 20.0 * t, 5.0);
        let heads = follow(Head { ..follow(ahead(), 3.0, FRAME, |_| at(120.0, 5.0)).pop().unwrap() }, 7.0, FRAME, path);
        for (n, head) in heads.iter().enumerate() {
            let (yaw, pitch) = degrees(head.gaze());
            let there = 120.0 + 20.0 * n as f64 * FRAME;
            assert!(yaw.abs() < 152.0 && pitch < 40.0, "{yaw}, {pitch}");
            assert!(there > 219.0 || yaw > 119.0, "at {there}: {yaw}");
        }
        assert!(heads.iter().any(|h| degrees(h.gaze()).0.abs() < 5.0), "not by the nose");
        let (yaw, _) = degrees(heads.last().unwrap().gaze());
        assert!((yaw + 100.0).abs() < 1.0, "{yaw}");
        // To and fro behind the tail, it stays.
        let heads = follow(heads[100], 8.0, FRAME, |t| at(180.0 + 30.0 * (2.0 * t).sin(), 0.0));
        assert!(heads.iter().skip(60).all(|h| degrees(h.gaze()).0 > 145.0));
    }

    /// Over the canopy from the front to the back, a little to the side.
    #[test]
    fn a_target_overhead_does_not_spin_the_picture() {
        let path = |t: f64| DQuat::from_rotation_z(-0.05) * at(0.0, 30.0 + 30.0 * t);
        let heads = follow(follow(ahead(), 2.0, FRAME, |_| path(0.0)).pop().unwrap(), 3.4, FRAME, path);
        assert!(fastest(&heads, FRAME) < 150.0, "{}", fastest(&heads, FRAME));
        let off = heads.last().unwrap().gaze().angle_between(path(3.4)).to_degrees();
        assert!(off < 25.0, "{off}");
    }

    #[test]
    fn it_is_upright_to_the_cockpit() {
        for (yaw, pitch) in [(60.0, 0.0), (-120.0, 30.0), (140.0, 50.0)] {
            let head = *follow(ahead(), 3.0, FRAME, |_| at(yaw, pitch)).last().unwrap();
            let right = head.att * DVec3::X;
            assert!(right.y.abs() < 0.01 && (head.att * DVec3::Y).y > 0.0, "{yaw}, {pitch}: {right}");
        }
    }

    /// A target 5 m to the side at 400 m/s, and another chosen at once.
    #[test]
    fn it_neither_whips_nor_jumps() {
        let pass = |t: f64| DVec3::new(5.0, 2.0, -400.0 * (1.0 - t)).normalize();
        let heads = follow(ahead(), 2.0, FRAME, pass);
        assert!(fastest(&heads, FRAME) < 540.0, "{}", fastest(&heads, FRAME));
        let other = follow(follow(ahead(), 2.0, FRAME, |_| at(-100.0, 10.0)).pop().unwrap(), 2.5, FRAME, |_| at(100.0, 30.0));
        assert!(fastest(&other, FRAME) < 320.0, "{}", fastest(&other, FRAME));
        assert!(other[1].att.angle_between(other[0].att).to_degrees() < 1.0, "it jumps");
        let (yaw, pitch) = degrees(other.last().unwrap().gaze());
        assert!((yaw - 100.0).abs() < 1.0 && (pitch - 30.0).abs() < 1.0, "{yaw}, {pitch}");
    }

    #[test]
    fn it_looks_ahead_without_a_target_or_after_one_long_under_the_nose() {
        let turned = follow(ahead(), 2.0, FRAME, |_| at(110.0, 20.0)).pop().unwrap();
        let alone = (0..120).fold(turned, |h, _| h.advance(None, FRAME));
        assert!(alone.gaze().angle_between(DVec3::NEG_Z) < 0.01);
        let under = follow(turned, 6.0, FRAME, |_| at(80.0, -75.0));
        assert!(under[90].gaze().angle_between(DVec3::NEG_Z) > 1.0, "too soon");
        assert!(under.last().unwrap().gaze().angle_between(DVec3::NEG_Z) < 0.01);
        let back = follow(*under.last().unwrap(), 2.0, FRAME, |_| at(80.0, 0.0));
        assert!(back.last().unwrap().gaze().angle_between(at(80.0, 0.0)) < 0.02);
    }

    #[test]
    fn it_is_the_same_at_each_frame_rate() {
        let path = |t: f64| at(-30.0 + 50.0 * t, 50.0 + 30.0 * (1.3 * t).sin());
        let ends: Vec<Head> = [25.0, 50.0, 125.0].map(|hz| *follow(ahead(), 4.0, 1.0 / hz, path).last().unwrap()).into();
        for end in &ends[1..] {
            assert!(end.att.angle_between(ends[0].att).to_degrees() < 0.5, "{ends:?}");
        }
    }

    #[test]
    fn it_leans_only_far_round() {
        let lean = |yaw: f64| Head::turned(Offset { yaw: rad(yaw), pitch: 0.0 }).lean();
        assert_eq!(lean(60.0), DVec3::ZERO);
        assert!((lean(145.0).x - LEAN).abs() < 0.01 && (lean(-145.0).x + LEAN).abs() < 0.01);
        assert!(lean(150.0).length() < 0.12);
    }
}
