//! What is seen and heard of an aircraft that breaks, burns or crashes: Air
//! Combat's smoke, fire and explosions (`combat::Puff`), where the aircraft
//! leaves them, and the pieces that come off, which tumble down by
//! themselves. A whole aircraft leaves none, and nothing is drawn.

use combat::heard::BURNS;
use combat::round::{blast, wind};
use combat::{Puff, Smoke};
use glam::{DQuat, DVec3};
use sim::atmosphere::G0;
use sim::solid::HARD;
use sim::{Aircraft, Controls, Earth, Part, State, geodesy};
use sound::{Blast, Blasts};

use crate::scene::{Piece, Visual, broken_off};

/// How far apart the puffs of a trail are, m, and the least and the most
/// time between two, s.
const APART: f64 = 5.0;
const EVERY: (f64, f64) = (0.04, 0.2);

/// The most puffs there are at once.
const PUFFS: usize = 300;

/// How worn an engine is when it smokes.
const SMOKES: f64 = 0.2;

/// How loud a crash without a fire is at 1 m, Pa, and how long, s, and a
/// part that breaks off (`sound::Blast`): for the ear, as an explosion is.
const CRASHES: (f64, f64) = (12_000.0, 0.02);
const SNAPS: (f64, f64) = (5_000.0, 0.006);
const SPLASHES: (f64, f64) = (6_000.0, 0.06);

/// How high over the ground a wreck throws up dust or spray, m.
const LOW: f64 = 3.0;

/// How long after a bang of the aircraft's own another's is not told, s.
const LAST: f64 = 0.5;

/// The most pieces there are at once, the largest of those that come off
/// together: each is drawn as an aircraft is.
const PIECES: usize = 8;

/// A piece farther from the aircraft than this many times its length is too
/// small to see.
const SEEN: f64 = 400.0;

/// How a piece falls, estimates: its mass as a share of the aircraft's, both
/// over their areas; the drag of a plate that tumbles; the friction on the
/// ground; the fastest it turns, rad/s; and how fast one that has landed
/// lies down, 1/s.
const HEAVY: f64 = 0.15;
const DRAGS: f64 = 0.8;
const RUBS: f64 = 0.6;
const TURNS: f64 = 6.0;
const LIES: f64 = 4.0;

/// A piece on its way down: its middle, ECEF, its axes, how it moves over
/// the ground, m/s, and turns, rad/s, both ECEF.
pub(crate) struct Falling {
    piece: Piece,
    pos: DVec3,
    axes: DQuat,
    vel: DVec3,
    spin: DVec3,
}

#[derive(Default)]
pub(crate) struct Burning {
    /// The aircraft's own clock, `State::time`.
    pub now: f64,
    pub puffs: Vec<Puff>,
    /// When the next puffs are due.
    next: f64,
    /// How many times puffs have been left.
    turn: usize,
    /// Each bang: when, where, how loud at 1 m and how long.
    bangs: Vec<(f64, DVec3, (f64, f64))>,
    pub pieces: Vec<Falling>,
}

impl Falling {
    /// A piece as it comes off. It tumbles as the air that meets it turns
    /// it, one way or another by chance.
    fn off(piece: Piece, visual: &Visual, state: &State, wind: DVec3) -> Falling {
        let (pos, axes) = piece.on(visual, state);
        let turning = state.att * state.omega;
        let vel = state.vel + turning.cross(pos - state.pos);
        let chance = |n: u32| f64::from(noise::xxh32(noise::COMBAT_LOOK.key().0, &[(state.time * 1e3) as u32, piece.part as u32, n])) / f64::from(u32::MAX) * 2.0 - 1.0;
        let tumble = DVec3::new(chance(0), chance(1), chance(2)) * ((vel - wind).length() / piece.half.length().max(0.1)).min(TURNS);
        Falling { pos, axes, vel, spin: (turning + tumble).clamp_length_max(TURNS), piece }
    }

    /// It `dt` seconds later. None once it is in water.
    fn after(mut self, ac: &Aircraft, earth: &Earth, dt: f64) -> Option<Falling> {
        let up = geodesy::local(self.pos).frame * DVec3::NEG_Z;
        let at = geodesy::from_ecef(self.pos);
        let wind = wind(earth, self.pos);
        let thin = self.piece.half.min_element();
        let lands = |at: &geodesy::Geodetic| at.height - (earth.ground)(at.lat, at.lon) - thin;
        if lands(&at) <= 0.02 {
            if (earth.water)(at.lat, at.lon) {
                return None;
            }
            // It slides, and falls over on its flat side.
            let along = self.vel.reject_from_normalized(up);
            self.vel = along * (1.0 - RUBS * G0 * dt / along.length().max(1e-9)).max(0.0);
            self.spin *= (-LIES * dt).exp();
            let flat = self.axes * DVec3::AXES[self.piece.half.min_position()];
            let over = DQuat::from_rotation_arc(flat, up * flat.dot(up).signum());
            self.axes = DQuat::IDENTITY.slerp(over, 1.0 - (-LIES * dt).exp()) * self.axes;
        } else {
            let heavy = HEAVY * ac.description.mass / ac.description.wing_area;
            let slows = DRAGS * earth.weather.air(at.height).density / (2.0 * heavy);
            let through = self.vel - wind;
            self.vel = wind + (through - up * G0 * dt) / (1.0 + slows * through.length() * dt);
        }
        self.axes = (DQuat::from_scaled_axis(self.spin * dt) * self.axes).normalize();
        let next = self.pos + self.vel * dt;
        let mut stopped = false;
        for solid in earth.solids.iter().filter(|s| s.crush == HARD) {
            solid.crossings(self.pos, next, &mut |c| stopped |= c.out < 0.0);
        }
        if stopped {
            self.vel = self.vel.reject_from_normalized(up) * -0.2;
            return Some(self);
        }
        let at = geodesy::from_ecef(next);
        self.pos = next + up * (-lands(&at)).max(0.0);
        Some(self)
    }
}

/// The smoke after a frame in which the flight went from `before` to
/// `after`. In a `round` of Air Combat the crash is the round's to show.
pub(crate) fn frame(b: Burning, (ac, visual): (&Aircraft, &Visual), earth: &Earth, (before, after): (&State, &State), controls: &Controls, round: bool) -> Burning {
    // Another flight than the last frame's leaves this one's smoke.
    let mut b = if b.now == before.time { b } else { Burning { next: before.time, now: before.time, ..Burning::default() } };
    b.now = after.time;
    if after.time <= before.time || (after.damage.is_whole() && !after.crashed && b.puffs.is_empty()) {
        return b;
    }
    let now = after.time;
    let wind = wind(earth, after.pos);
    let at = |s: &State, part: Part| s.pos + s.att * ac.place(part);
    let puff = |what: Smoke, pos: DVec3, vel: DVec3, born: f64, size: f64| Puff { what, pos, vel, born, size };

    for part in Part::ALL.into_iter().filter(|&p| after.damage.off(p) && !before.damage.off(p)) {
        b.puffs.push(puff(Smoke::Dust, at(after, part), wind, now, 2.0));
        b.bangs.push((now, at(after, part), SNAPS));
    }
    b.pieces = std::mem::take(&mut b.pieces).into_iter().filter_map(|p| p.after(ac, earth, now - before.time)).filter(|p| p.pos.distance(after.pos) < SEEN * p.piece.half.length()).collect();
    b.pieces.extend(broken_off(visual, ac, before, after, controls).into_iter().take(PIECES).map(|piece| Falling::off(piece, visual, after, wind)));
    b.pieces.drain(..b.pieces.len().saturating_sub(PIECES));
    let burns = after.damage.fire.iter().any(|&fire| fire > 0.0);
    if after.crashed && !before.crashed && !round {
        b.bangs.push((now, after.pos, if burns { BURNS } else { CRASHES }));
        if burns {
            b.puffs.extend(blast(after.pos, wind, now, 9.0, 5));
        } else {
            b.puffs.push(puff(Smoke::Dust, after.pos, wind, now, 7.0));
        }
    }

    let up = after.pos.normalize();
    let here = geodesy::from_ecef(after.pos);
    let low = |s: &State| {
        let at = geodesy::from_ecef(s.pos);
        s.crashed && at.height - (earth.ground)(at.lat, at.lon) < LOW
    };
    let slides = low(after) && after.vel.length() > 3.0;
    let water = low(after) && (earth.water)(here.lat, here.lon);
    // Into the water: a column, and drops thrown out of it.
    if water && !low(before) {
        let speed = before.vel.length();
        let size = (0.12 * speed).clamp(1.5, 8.0);
        let (east, north) = up.any_orthonormal_pair();
        for n in 0..12 {
            let (sin, cos) = (std::f64::consts::TAU * f64::from(n) / 8.0).sin_cos();
            let (out, rise) = if n < 8 { (east * cos + north * sin, 0.9) } else { (DVec3::ZERO, 0.6 * f64::from(n - 6)) };
            b.puffs.push(puff(Smoke::Spray, after.pos + out * (0.4 * size), wind + (out + up * rise) * size, now, size * 0.6));
        }
        b.bangs.push((now, after.pos, SPLASHES));
    }
    let every = (APART / after.vel.length()).clamp(EVERY.0, EVERY.1);
    b.next = b.next.max(before.time);
    while b.next < now {
        let born = b.next;
        b.next += every;
        let back = after.vel * (born - now);
        // The parts that burn feed one column of smoke, each in its turn: a
        // column each, one in another, looks no thicker and costs far more.
        let on_fire = || Part::ALL.into_iter().filter(|&p| after.damage.fire(p) > 0.0);
        let smoking = on_fire().nth(b.turn % on_fire().count().max(1));
        b.turn += 1;
        for part in Part::ALL {
            let (heat, worn) = (after.damage.fire(part), after.damage.worn(part));
            let from = at(after, part) + back;
            if heat > 0.0 {
                b.puffs.push(puff(Smoke::Fire, from, wind + up * 4.0, born, 1.2 + 1.3 * heat));
                if smoking == Some(part) {
                    b.puffs.push(puff(Smoke::Smoke, from + up, wind + up * 5.0, born, 2.5 + 2.0 * heat));
                }
            } else if (Part::Engine1..=Part::Engine4).contains(&part) && worn > SMOKES && !after.crashed {
                b.puffs.push(puff(Smoke::Smoke, from, wind + up, born, 1.0 + 1.5 * worn));
            }
        }
        // What a wreck throws up on its way.
        if slides {
            let (what, rise) = if water { (Smoke::Spray, 3.0) } else { (Smoke::Dust, 1.0) };
            b.puffs.push(puff(what, after.pos + back - up, wind + up * rise, born, 1.5 + after.vel.length() / 15.0));
        }
    }
    b.puffs.retain(|p| now - p.born < p.what.life());
    b.puffs.drain(..b.puffs.len().saturating_sub(PUFFS));
    b
}

/// The bangs that have come to a listener, with those of the round.
pub(crate) fn heard(b: &Burning, round: Blasts, who: DVec3, speed_of_sound: f64) -> Blasts {
    let come = b.bangs.iter().filter(|(time, at, _)| b.now >= time + at.distance(who) / speed_of_sound.max(1.0));
    let last = come.clone().last().filter(|(time, ..)| round.bursts == 0.0 || b.now - time < LAST);
    Blasts {
        bursts: round.bursts + come.count() as f64,
        burst: last.map_or(round.burst, |&(_, at, (peak, time))| Blast::at(peak, time, at.distance(who))),
        ..round
    }
}

/// The round's picture, if there is one, with the smoke and the
/// pieces of the aircraft.
pub(crate) fn picture(b: &Burning, round: Option<render::combat::Fight>) -> Option<render::combat::Fight> {
    if b.puffs.is_empty() && b.pieces.is_empty() {
        return round;
    }
    let mut fight = round.unwrap_or_default();
    fight.sprites.extend(crate::air_combat::puffs(&b.puffs, b.now));
    fight.flyers.extend(b.pieces.iter().map(|p| p.piece.drawn(p.pos, p.axes)));
    Some(fight)
}
