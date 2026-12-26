//! What happens to the airframe where it touches the ground or a solid
//! without a wheel: it stops there, scrapes along, and breaks. A crashed
//! aircraft goes on by the same laws, its engines out and its controls let
//! go, until it lies still. Water stops what meets it as the ground does,
//! and then lets it sink.
//!
//! Each step finds the points of the airframe that are in something
//! (`touches`), and changes the velocity by impulses at them (`stopped`):
//! no point goes on into what it touches, nothing springs back, and
//! friction takes up to `FRICTION` and more of what stops it. The impulses are found
//! one after another, several times round (Catto, "Iterative dynamics with
//! temporal coherence", Game Developers Conference 2005).

use glam::{DMat3, DVec3};

use crate::aircraft::Aircraft;
use crate::atmosphere::G0;
use crate::damage::{Damage, Part};
use crate::dynamics::DT;
use crate::earth::Earth;
use crate::solid::{HARD, Solid};
use crate::state::{Controls, State};

/// Of metal on pavement and on earth; and how much more for each m/s that
/// something meets it with, straight on, for it digs in: estimates.
const FRICTION: f64 = 0.5;
const DIGS: f64 = 0.03;

/// The same of what water holds back with, over the weight: an estimate.
const DRAGS: f64 = 1.5;

/// How fast a part meets something, straight on, when that breaks it, m/s;
/// less wears it by the square. An estimate.
const BREAKS: f64 = 5.0;

/// How fast the fuselage meets something, straight on, when the stop alone
/// tears the wings off, m/s: an estimate.
const TEARS: f64 = 10.0;

/// How much of what a wing tip strikes with beyond its own strength goes
/// on into the wing: an estimate.
const PASSED_ON: f64 = 0.25;

/// How fast an aircraft that crashes meets something, straight on, when its
/// fuel burns, m/s: an estimate. The cabin of a small aeroplane protects its
/// people to 9.4 m/s (14 CFR 23.562(b)(1)).
pub(crate) const BURNS: f64 = 12.0;

/// How often the impulses go round.
const ROUNDS: usize = 8;

/// A point this near to something is stopped short of going in, m, so that
/// what a wreck lies on holds it in every step.
const NEAR: f64 = 0.05;

/// What a point may be in something without being moved out, m; how much of
/// the rest it is moved in a step, and by how much at most, m.
const SLOP: f64 = 0.01;
const OUT: f64 = 0.2;
const AT_MOST: f64 = 0.1;

/// Slower than this, m/s and rad/s, a wreck stays where it is, if in a step
/// its speed changes by less than the third, m/s: half of what it does in a
/// fall.
const STILL: (f64, f64, f64) = (0.25, 0.1, 0.5 * G0 * DT);

/// Slower than this a rotor stands, rad/s.
const STOPS: f64 = 1.0;

/// A wreck spins no faster, rad/s, and leaves what it struck no faster, m/s:
/// it bends, and loses the rest. Estimates.
const SPINS: f64 = 12.0;
const LEAVES: f64 = 6.0;

/// The skin that the ground has crushed is flat: a round fuselage without its
/// wings does not roll on for minutes. How much this slows its turn, rad/s
/// each second: an estimate.
const FLAT: f64 = 0.2;

/// How fast a wreck sinks, m/s: an estimate. A small aeroplane floats for a
/// minute or two, which is long to look at.
const SINKS: f64 = 0.5;

/// Faster than this it stays up on the water, m/s: an estimate.
const PLANES: f64 = 10.0;

/// Where a wreck that sinks stays is not known: out of sight, this far under
/// the water and its own reach, m.
const UNDER: f64 = 1.0;

/// A point of the airframe that can touch something: a ball about a place in
/// body axes.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub at: DVec3,
    pub radius: f64,
    pub part: Part,
}

/// The points of an airframe: its hull's, the fuselage's circles, and the
/// ends of its lifting surfaces, for what a lost tip leaves.
pub(crate) fn points(ac: &Aircraft) -> Vec<Point> {
    let hull = ac.hull.points.iter().zip(&ac.hull_parts).map(|(&at, &part)| Point { at, radius: 0.0, part });
    let body = ac.bodies.iter().flat_map(|b| &b.profile).map(|c| Point { at: DVec3::new(c[0], c[1], c[2]), radius: 0.9 * c[3], part: Part::Fuselage });
    let ends = [Part::LeftWing, Part::RightWing, Part::LeftTip, Part::RightTip, Part::LeftTail, Part::RightTail, Part::Fin].into_iter().filter_map(|part| {
        let far = |p: DVec3| if part == Part::Fin { -p.z } else { p.y.abs() };
        let of = ac.strips.iter().filter(move |s| s.part == part);
        let (at, s) = of.flat_map(|s| [(s.horseshoe.a, s), (s.horseshoe.b, s)]).max_by(|a, b| far(a.0).total_cmp(&far(b.0)))?;
        Some(Point { at: at + s.chord_dir * (0.25 * s.chord), radius: 0.05, part })
    });
    hull.chain(body).chain(ends).collect()
}

/// The most points that touch something in a step, and the most solids
/// near an aircraft: a step does not allocate.
const TOUCHES: usize = 96;
const SOLIDS: usize = 16;

/// A point that is in something, or `NEAR` it.
#[derive(Clone, Copy)]
struct Touch {
    /// From `State::pos`, ECEF, m.
    arm: DVec3,
    /// Out of it, a unit vector.
    out: DVec3,
    /// Negative short of it, m.
    depth: f64,
    part: Part,
    /// How fast it sinks in, m/s, where it is water.
    sinks: Option<f64>,
}

/// The touches of a step, the first `count` of `all`.
struct Touches {
    all: [Touch; TOUCHES],
    count: usize,
}

impl Touches {
    fn push(&mut self, touch: Touch) {
        if let Some(free) = self.all.get_mut(self.count) {
            *free = touch;
            self.count += 1;
        }
    }
}

impl std::ops::Deref for Touches {
    type Target = [Touch];
    fn deref(&self) -> &[Touch] {
        &self.all[..self.count]
    }
}

impl Touch {
    /// How fast it may still come closer, m/s, not to be in in a step, or
    /// to sink.
    fn free(&self) -> f64 {
        ((-self.depth).max(0.0) / DT).max(self.sinks.unwrap_or(0.0))
    }
}

/// The controls of a wreck: nobody holds them, no fuel flows, and wheels
/// that are left on it do not turn.
pub(crate) fn let_go(s: &State, c: &Controls) -> Controls {
    Controls { trim: c.trim, flaps: s.flap, gear: s.gear, airbrake: s.airbrake, cutoff: true, brake: 1.0, ..Controls::default() }
}

/// Whether a wreck lies where it will stay.
pub(crate) fn lies(s: &State) -> bool {
    s.crashed && s.vel == DVec3::ZERO && s.omega == DVec3::ZERO
}

/// The points in the ground or in a solid. `from`: the state a step before.
fn touches(ac: &Aircraft, earth: &Earth, from: &State, s: &State) -> Touches {
    let local = geodesy::local(s.pos);
    let to_ned = local.frame.conjugate();
    let mut close = earth.solids.iter().map(|s| &**s).filter(|solid| solid.crush == HARD && solid.near(s.pos, ac.skeleton.reach));
    let near: [Option<&Solid>; SOLIDS] = std::array::from_fn(|_| close.next());
    let there = |p: &&Point| p.part == Part::Fuselage || !s.damage.gone(p.part);
    let sinks = SINKS * (1.0 - s.vel.length() / PLANES).max(0.0);
    let mut found = Touches { all: [Touch { arm: DVec3::ZERO, out: DVec3::ZERO, depth: 0.0, part: Part::Fuselage, sinks: None }; TOUCHES], count: 0 };
    for p in ac.points.iter().filter(there) {
        let arm = s.att * p.at;
        let at = local.offset(to_ned * arm);
        let depth = (earth.ground)(at.lat, at.lon) - at.height + p.radius;
        if depth > -NEAR {
            let out = local.frame * crate::ground::normal(earth.ground, &local, to_ned * arm);
            found.push(Touch { arm: arm - out * p.radius, out, depth, part: p.part, sinks: (earth.water)(at.lat, at.lon).then_some(sinks) });
        }
        let before = from.pos + from.att * p.at;
        for solid in near.iter().flatten() {
            if let Some((out, depth)) = solid.stops(before, s.pos + arm, p.radius + NEAR, s.pos) {
                found.push(Touch { arm: arm - out * p.radius, out, depth: depth - NEAR, part: p.part, sinks: None });
            }
        }
    }
    found
}

/// How many places of a disc's edge are looked at.
const EDGE: usize = 12;

/// `to`, the state after `from`, without the rotors that met the ground or a
/// solid as they turned. The main rotor's blades that strike something end
/// the flight.
pub(crate) fn after_blades(ac: &Aircraft, earth: &Earth, from: &State, to: State) -> State {
    let Some(h) = ac.helicopter.as_ref().filter(|_| to.rotors.speed > STOPS && !lies(&to)) else { return to };
    let local = geodesy::local(to.pos);
    let to_ned = local.frame.conjugate();
    let near = || earth.solids.iter().map(|s| &**s).filter(|solid| solid.crush == HARD && solid.near(to.pos, ac.skeleton.reach + h.main.radius));
    let strikes = |disc: &crate::helicopter::Disc, now: &crate::helicopter::Rotors| {
        (0..EDGE).any(|i| {
            let at = disc.edge(i as f64 * std::f64::consts::TAU / EDGE as f64, now);
            let arm = to.att * at;
            let there = local.offset(to_ned * arm);
            (earth.ground)(there.lat, there.lon) > there.height || near().any(|solid| solid.stops(from.pos + from.att * at, to.pos + arm, NEAR, to.pos).is_some())
        })
    };
    let still = crate::helicopter::Rotors::default();
    [(Part::MainRotor, &h.main, &to.rotors), (Part::TailRotor, &h.tail, &still)].into_iter().fold(to, |s, (part, disc, now)| {
        if s.damage.gone(part) || !strikes(disc, now) {
            return s;
        }
        let damage = if earth.loads_break { s.damage.struck(ac, part, 1.0) } else { s.damage };
        State { damage, crashed: s.crashed || part == Part::MainRotor || !earth.loads_break, ..s }
    })
}

/// `to`, the state after `from`, stopped by what the airframe is in.
/// The fuselage on the ground ends the flight, and so does any other part
/// of an aircraft that does not break. `wheels`: some stand on the ground.
pub(crate) fn after_touches(ac: &Aircraft, earth: &Earth, from: &State, to: State, wheels: bool) -> State {
    let touches = touches(ac, earth, from, &to);
    // How fast a point meets it; nothing for one that will be short of it.
    let speed = |t: &Touch| {
        let speed = -(to.vel + to.att * to.omega.cross(to.att.conjugate() * t.arm)).dot(t.out);
        if speed > t.free() { speed } else { 0.0 }
    };
    if !touches.iter().any(|t| t.depth > 0.0 || speed(t) > 0.0) {
        return if wheels { if_still(from, to) } else { to };
    }
    // Each part meets it as fast as its fastest point.
    let mut damage = to.damage;
    if earth.loads_break {
        for part in Part::ALL {
            let fastest = touches.iter().filter(|t| t.part == part).map(speed).fold(0.0, f64::max);
            damage = struck(ac, damage, part, fastest);
        }
    }
    let crashed = to.crashed || !earth.loads_break || touches.iter().any(|t| t.part == Part::Fuselage && t.depth > 0.0);
    if crashed && earth.loads_break && touches.iter().any(|t| t.part == Part::Fuselage && speed(t) > BURNS) {
        damage = burning(ac, &to, damage);
    }
    let at = geodesy::from_ecef(to.pos);
    let under = (earth.ground)(at.lat, at.lon) - at.height;
    let wet = under > 0.0 && (earth.water)(at.lat, at.lon);
    if wet {
        damage = damage.doused();
    }
    if wet && to.crashed && under > ac.skeleton.reach + UNDER {
        return at_rest(State { damage, ..to });
    }
    let hold = if touches.iter().any(|t| t.sinks.is_some()) { DRAGS } else { FRICTION };
    let friction = hold + DIGS * touches.iter().map(speed).fold(0.0, f64::max);
    stopped(ac, &touches, friction, from, State { damage, crashed, ..to })
}

/// The damage of a part that meets something this fast.
fn struck(ac: &Aircraft, damage: Damage, part: Part, speed: f64) -> Damage {
    let share = (speed / BREAKS).powi(2);
    // To stand on it, or to touch it lightly, wears nothing.
    if share < 0.05 {
        return damage;
    }
    if part == Part::Fuselage {
        let torn = (speed / TEARS).powi(2);
        let carries = if ac.helicopter.is_some() { [Part::MainRotor, Part::TailRotor] } else { [Part::LeftWing, Part::RightWing] };
        return carries.into_iter().filter(|&wing| !damage.gone(wing)).fold(damage, |d, wing| d.struck(ac, wing, torn));
    }
    if damage.gone(part) {
        return damage;
    }
    let wing = match part {
        Part::LeftTip => Some(Part::LeftWing),
        Part::RightTip => Some(Part::RightWing),
        _ => None,
    };
    let damage = damage.struck(ac, part, share);
    wing.filter(|_| share > 1.0).map_or(damage, |wing| damage.struck(ac, wing, PASSED_ON * (share - 1.0)))
}

/// The fuel left on board, and the engine, on fire.
pub(crate) fn burning(ac: &Aircraft, s: &State, damage: Damage) -> Damage {
    let left = crate::fuel::left(ac, s);
    let tanks = (0..ac.tanks.len()).filter(|&i| left[i] > 0.0).map(Part::tank).filter(|&t| !damage.gone(t));
    let engine = if ac.jets.is_empty() { 1 } else { ac.jets.len() };
    tanks.chain((0..engine).map(Part::engine)).fold(damage, |d, part| d.lit(part, 1.0))
}

/// A wreck on something, a step after `from`: at rest if it hardly moves.
fn if_still(from: &State, s: State) -> State {
    let still = s.crashed && s.vel.length() < STILL.0 && s.omega.length() < STILL.1 && s.vel.distance(from.vel) < STILL.2;
    // A rotor that still turns runs down first.
    let still = still && (s.rotors.speed < STOPS || s.damage.gone(Part::MainRotor));
    if still { at_rest(s) } else { s }
}

/// A wreck where it will stay (`lies`).
fn at_rest(s: State) -> State {
    let rotors = crate::helicopter::Rotors { speed: 0.0, ..s.rotors };
    State { vel: DVec3::ZERO, omega: DVec3::ZERO, rotors, engine_speed: 0.0, core: 0.0, jets: Default::default(), ..s }
}

fn stopped(ac: &Aircraft, touches: &[Touch], friction: f64, from: &State, s: State) -> State {
    let body = crate::mass::properties(ac, &s);
    let turn = DMat3::from_quat(s.att);
    let inverse = turn * body.inertia_inverse * turn.transpose();
    let centre = s.att * body.centre;
    let mut spin = s.att * s.omega;
    let mut vel = s.vel + spin.cross(centre);
    // How little an impulse along a way at an arm changes the speed there.
    let gives = |arm: DVec3, way: DVec3| 1.0 / body.mass + way.dot((inverse * arm.cross(way)).cross(arm));
    let mut given = [(0.0f64, DVec3::ZERO); TOUCHES];
    for _ in 0..ROUNDS {
        for (t, (hard, along)) in touches.iter().zip(&mut given) {
            let arm = t.arm - centre;
            let push = |vel: &mut DVec3, spin: &mut DVec3, impulse: DVec3| {
                *vel += impulse / body.mass;
                *spin += inverse * arm.cross(impulse);
            };
            let into = -(vel + spin.cross(arm)).dot(t.out) - t.free();
            let more = (*hard + into / gives(arm, t.out)).max(0.0) - *hard;
            *hard += more;
            push(&mut vel, &mut spin, t.out * more);
            let slides = vel + spin.cross(arm);
            let slides = slides - t.out * slides.dot(t.out);
            let speed = slides.length();
            if speed > 1e-9 {
                let way = slides / speed;
                let held = (*along - way * (speed / gives(arm, way))).clamp_length_max(friction * *hard);
                push(&mut vel, &mut spin, held - *along);
                *along = held;
            }
        }
    }
    // Out of the deepest that bears it, a little each step.
    let depth = |t: &&Touch| if t.sinks.is_some() { 0.0 } else { t.depth };
    let deepest = touches.iter().max_by(|a, b| depth(a).total_cmp(&depth(b))).expect("one at least");
    let pos = s.pos + deepest.out * (OUT * (depth(&deepest) - SLOP)).clamp(0.0, AT_MOST);
    if s.crashed {
        spin = spin.clamp_length_max(SPINS);
        spin -= spin.clamp_length_max(FLAT * DT);
        vel -= deepest.out * (vel.dot(deepest.out) - LEAVES).max(0.0);
    }
    let vel = vel - spin.cross(centre);
    let omega = s.att.conjugate() * spin;
    let next = State { pos, vel, omega, ..s };
    // Water does not hold it: it only stops there for a moment. A shore does.
    if touches.iter().all(|t| t.sinks.is_some()) { next } else { if_still(from, next) }
}
