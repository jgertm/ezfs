//! Rigid body equations of motion, integrated in ECEF, which turns with
//! the earth.
//!
//! Position and velocity are relative to the earth. In those axes
//! Newton's law gains two terms: the centrifugal acceleration, which is
//! part of gravity as `geodesy::gravity` gives it, and the Coriolis
//! acceleration, -2 W x v, with W the earth's angular velocity.
//!
//! `State::omega` is the body's angular velocity relative to the earth,
//! which is what the attitude integrates. The angular momentum is that
//! of the airframe turning at w_i = w + W relative to inertial space
//! (in body axes) plus the propeller and crankshaft spinning on the
//! shaft and the jets' spools, H = I w_i + h, so
//!
//!     I dw_i/dt = M - dh/dt - w_i x (I w_i + h),    dw/dt = dw_i/dt + w x W
//!
//! the last term because W, fixed in the earth, turns as seen from the
//! body. M is every moment from outside, the air's torque on the
//! propeller included; dh/dt is what is left of the engine's torque
//! after the propeller's, so what the airframe feels about the shaft is
//! the engine's torque, and w_i x h is the gyroscopic moment. A parked
//! aircraft turns with the earth with no moment on it.
//!
//! The aerodynamic states (circulations, separation, the propeller's
//! induced velocity) each relax towards a target at a rate; they are
//! advanced by the exact solution of that over the step, which is stable
//! at any speed.

use glam::{DQuat, DVec3};

use crate::aero::{Evaluation, GroundPlane, air_at, evaluate_after};
use crate::aircraft::Aircraft;
use crate::earth::Earth;
use crate::ground::{GroundLoads, ground_loads, tyre_after};
use crate::solid::after_strikes;
use crate::state::{Controls, State};
use crate::damage::Part;
use crate::structure::{Strain, after_strain, load, strain};
use crate::wreck;
use geodesy::gravity::{ROTATION, normal_gravity};
use geodesy::local;

/// Fixed simulation timestep, s. The gear springs need a small step.
pub const DT: f64 = 1.0 / 250.0;

/// The most a circulation may close on its target in one step. The
/// circulations are coupled through the velocities they induce, and
/// taken all the way each step that coupling would overshoot. A strip
/// narrow for its chord works on itself the most: it takes less
/// (`Strip::self_gain`).
const CIRCULATION_STEP: f64 = 0.25;

/// A state `x` relaxing towards `target` at `rate`, after `dt`.
fn relax(x: f64, target: f64, rate: f64, dt: f64, most: f64) -> f64 {
    x + (target - x) * (1.0 - (-rate * dt).exp()).min(most)
}

/// How the state is changing: everything `step` integrates.
#[derive(Clone, Copy, Debug)]
pub struct Rates {
    /// Acceleration relative to the earth, ECEF, m/s^2.
    pub acceleration: DVec3,
    /// What an accelerometer at the centre of gravity reads, body axes,
    /// m/s^2: every force but gravity, over the mass.
    pub specific_force: DVec3,
    /// Rate of change of `State::omega`, body axes, rad/s^2.
    pub angular_acceleration: DVec3,
    /// Rate of change of the engine's speed, rad/s^2.
    pub shaft_acceleration: f64,
    /// Rate at which a propeller's governor turns the blades, rad/s.
    pub pitch_rate: f64,
    /// How hard the airframe is loaded.
    pub strain: Strain,
    pub evaluation: Evaluation,
    pub ground: GroundLoads,
    pub on_ground: bool,
    pub crashed: bool,
}

impl Rates {
    /// The normal load factor, what a g meter shows: the specific force
    /// along the airframe's up, in units of standard gravity (`G0`,
    /// 9.80665 m/s^2, CGPM 1901). One in unaccelerated level flight and
    /// standing on the ground, zero in free fall, negative pushed over.
    pub fn load_factor(&self) -> f64 {
        -self.specific_force.z / crate::atmosphere::G0
    }
}

/// The rates with the controls where the forces on them balance.
pub fn rates(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls) -> Rates {
    rates_after(ac, earth, s, c, f64::INFINITY)
}

/// The rates with the controls as far toward that balance as they travel
/// in `dt` seconds from where `s` has them.
fn rates_after(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls, dt: f64) -> Rates {
    let local = local(s.pos);
    let g = local.geodetic;
    let air = air_at(ac, earth, s, &local);
    let plane = GroundPlane {
        up: s.att.conjugate() * (local.frame * DVec3::NEG_Z),
        height: g.height - (earth.ground)(g.lat, g.lon),
    };
    let ground = ground_loads(ac, earth, s, &local, c);
    let c = &if ground.on_ground { *c } else { Controls { reverse: 0.0, ..*c } };
    let e = evaluate_after(ac, &air, s, c, Some(plane), dt);

    let force = s.att * e.loads.force + ground.force;
    let gravity = normal_gravity(s.pos);
    let coriolis = -2.0 * ROTATION.cross(s.vel);

    // The shaft, and what it does to the airframe.
    let shaft = ac.rotor.axis * ac.rotor.direction;
    let shaft_acceleration = e.rotors.map_or((e.engine_torque - e.rotor.torque) / ac.rotor.inertia, |t| t.engine_acceleration);
    let mast = ac.helicopter.as_ref().zip(e.rotors).map_or(DVec3::ZERO, |(h, t)| h.momentum(t.acceleration));
    let spin = spin(ac, s);
    // The gas turns a jet's spool, and leaves without swirl: what speeds
    // it up is taken from the airframe.
    let spools: DVec3 = ac
        .jets
        .iter()
        .zip(e.jets.iter().zip(&s.jets))
        .map(|(j, (run, now))| {
            let change = crate::jet::Jet { speed: (run.target.speed - now.speed) * run.rate[0], ..*now };
            j.axis * j.engine.momentum(&change)
        })
        .sum();
    let moment = e.loads.moment + ground.moment - shaft * (ac.rotor.inertia * shaft_acceleration) - spools - mast;

    let earth_rate = s.att.conjugate() * ROTATION;
    let w = s.omega + earth_rate;
    let body = crate::mass::properties(ac, s);
    let mut specific_force = s.att.conjugate() * force / body.mass;
    let mut acceleration = force / body.mass + gravity + coriolis;
    let mut moment = moment;
    let moved = body.centre != DVec3::ZERO;
    if moved {
        moment -= body.centre.cross(s.att.conjugate() * force);
    }
    let angular_acceleration = body.inertia_inverse * (moment - w.cross(body.inertia * w + spin)) + s.omega.cross(earth_rate);
    if moved {
        // `State::pos` is a point of the airframe that goes round the
        // centre of gravity.
        let round = -(angular_acceleration.cross(body.centre) + s.omega.cross(s.omega.cross(body.centre)));
        specific_force += round;
        acceleration += s.att * round;
    }
    Rates {
        acceleration,
        specific_force,
        angular_acceleration,
        shaft_acceleration,
        pitch_rate: ac.rotor.governor.map_or(0.0, |g| {
            g.pitch_rate(s.engine_speed, g.set(c.throttle), s.blade_pitch, g.low_stop(ground.on_ground, c.throttle))
        }),
        strain: strain(ac, s, load(ac, s, e.loads.force), air.qbar, air.mach),
        evaluation: e,
        ground,
        on_ground: ground.on_ground,
        crashed: ground.crashed,
    }
}

/// The angular momentum of what spins on board, body axes, N m s: the
/// propeller and its shaft, and the jets' spools. A helicopter's main rotor
/// hangs on a hinge, and holds back only a turn about its shaft.
pub fn spin(ac: &Aircraft, s: &State) -> DVec3 {
    ac.rotor.axis * (ac.rotor.direction * ac.rotor.inertia * s.engine_speed)
        + ac.jets.iter().zip(&s.jets).map(|(j, now)| j.axis * j.engine.momentum(now)).sum::<DVec3>()
}

/// `s` with what follows the levers slowly where it is in the end: a
/// turboprop's gas generator, the jets, and the flaps behind radiators.
pub fn spooled(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls) -> State {
    let e = rates(ac, earth, s, c).evaluation;
    State { core: e.core_target, jets: e.jets.map(|j| j.steady), cooling: e.cooling, ..*s }
}

/// The aerodynamic states of `s` after `dt`, given an evaluation of it.
pub fn relaxed(ac: &Aircraft, s: &State, e: &Evaluation, dt: f64) -> State {
    let mut next = State {
        induced: relax(s.induced, e.rotor.induced_target, e.rotor.induced_rate, dt, 1.0),
        rotors: ac.helicopter.as_ref().zip(e.rotors).map_or(s.rotors, |(h, t)| h.settled(&s.rotors, &t, dt)),
        core: relax(s.core, e.core_target, e.core_rate, dt, 1.0),
        jets: std::array::from_fn(|i| {
            let (now, run) = (s.jets[i], &e.jets[i]);
            now.towards(&run.target, run.rate, dt)
        }),
        slats: ac.description.free_slats.map_or(s.slats, |free| {
            std::array::from_fn(|k| s.slats[k] + (e.slats[k] - s.slats[k]).clamp(-dt / free.time, dt / free.time))
        }),
        cooling: s.cooling + (e.cooling - s.cooling).clamp(-dt * e.cooling_rate, dt * e.cooling_rate),
        elevator: e.elevator,
        stick: e.stick,
        aileron: e.inputs[crate::aircraft::Input::Aileron as usize],
        rudder: e.inputs[crate::aircraft::Input::Rudder as usize],
        yaw_lasting: match ac.lateral_trim.rudder.and_then(|k| k.damper) {
            Some(d) => relax(s.yaw_lasting, s.omega.z, 1.0 / d.washout, dt, 1.0),
            None => 0.0,
        },
        ..*s
    };
    for i in 0..ac.strips.len() {
        let most = CIRCULATION_STEP.min(1.0 / (1.0 + ac.strips[i].self_gain));
        next.circulation[i] = relax(s.circulation[i], e.circulation[i], e.circulation_rate[i], dt, most);
        next.wake[i] = relax(s.wake[i], s.circulation[i], e.wake_rate, dt, 1.0);
        next.attached[i] = relax(s.attached[i], e.attached[i], e.attached_rate[i], dt, 1.0);
    }
    next
}

/// Advances the simulation by `dt` seconds. A crashed aircraft falls and
/// slides on, with nobody at its controls, until it lies still: `wreck`.
pub fn step(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls, dt: f64) -> State {
    if wreck::lies(s) {
        return State { time: s.time + dt, ..*s };
    }
    let c = &if s.crashed { wreck::let_go(s, c) } else { *c };
    let r = rates_after(ac, earth, s, c, dt);
    // Semi-implicit Euler: new velocities first, then positions from them.
    let vel = s.vel + r.acceleration * dt;
    let omega = s.omega + r.angular_acceleration * dt;
    let turn = s.att * DQuat::from_xyzw(omega.x, omega.y, omega.z, 0.0);
    let mut tyres = s.tyres;
    for (i, tyre) in tyres.iter_mut().enumerate() {
        let (feed, decay) = (r.ground.tyre_feed[i], r.ground.tyre_decay[i]);
        *tyre = tyre_after(*tyre, feed, decay, crate::ground::touching(&r.ground, i), dt);
    }
    let engine_speed = (s.engine_speed + r.shaft_acceleration * dt).max(0.0);
    let next = State {
        time: s.time + dt,
        pos: s.pos + vel * dt,
        vel,
        att: (s.att + turn * (0.5 * dt)).normalize(),
        omega,
        engine_speed,
        // With the speed just found, as the position is.
        propeller_angle: (s.propeller_angle + engine_speed * dt).rem_euclid(std::f64::consts::TAU),
        flap: s.flap + (c.flaps.clamp(0.0, 1.0) - s.flap).clamp(-dt / ac.flap_time, dt / ac.flap_time),
        blade_pitch: ac.rotor.governor.map_or(0.0, |g| {
            (s.blade_pitch + r.pitch_rate * dt).clamp(g.low_stop(r.on_ground, c.throttle).min(s.blade_pitch), g.travel)
        }),
        gear: ac.gear_time.map_or(0.0, |time| {
            // The squat switch: with weight on the wheels it stays down.
            let lever = if r.on_ground { s.gear.min(c.gear) } else { c.gear };
            s.gear + (lever.clamp(0.0, 1.0) - s.gear).clamp(-dt / time, dt / time)
        }),
        airbrake: ac.airbrake_time.map_or(0.0, |time| {
            s.airbrake + (airbrake_lever(ac, s, c, r.on_ground) - s.airbrake).clamp(-dt / time, dt / time)
        }),
        autobrake: autobrake(ac, s, c, &r, dt),
        tyres,
        used: crate::fuel::after(ac, s, &r.evaluation.fuel_flow, dt),
        load_factor: r.load_factor(),
        pitching: r.angular_acceleration.y,
        damage: damaged(ac, earth, s, c, &r.strain, dt),
        crashed: s.crashed || (r.crashed && !earth.loads_break),
        rotors: ac.helicopter.as_ref().zip(r.evaluation.rotors).map_or(s.rotors, |(h, t)| h.after(&s.rotors, &t, dt)),
        ..relaxed(ac, s, &r.evaluation, dt)
    };
    let next = if earth.loads_break { after_landing(ac, &r.ground, next) } else { next };
    let next = if ac.helicopter.is_some() { wreck::after_blades(ac, earth, s, next) } else { next };
    let next = after_strikes(ac, earth.solids, s, next);
    // The airframe itself touches nothing in a flight that goes well.
    if next.crashed || r.crashed { wreck::after_touches(ac, earth, s, next, r.on_ground) } else { next }
}

/// The damage after `dt`, by its fires and by what the airframe bears.
fn damaged(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls, strain: &Strain, dt: f64) -> crate::damage::Damage {
    let burnt = s.damage.after(ac, c, dt);
    if !earth.loads_break {
        return burnt;
    }
    let strained = after_strain(ac, burnt, strain, dt);
    match ac.helicopter.as_ref().map_or(0.0, |h| h.bumps(&s.rotors)) {
        0.0 => strained,
        rate => strained.struck(ac, Part::MainRotor, rate * dt),
    }
}

/// With less lever than this the engines idle, for what works by itself
/// after a landing.
const IDLE_LEVER: f64 = 0.02;

/// The speed, m/s, that turns the wheels fast enough for the armed spoilers:
/// 60 kt, an estimate.
const WHEELS_TURN: f64 = 31.0;

/// Where the airbrake heads for: the lever, or all the way after a touchdown
/// with the engines idle, if it is armed or the engines reverse.
fn airbrake_lever(ac: &Aircraft, s: &State, c: &Controls, on_ground: bool) -> f64 {
    let flight = ac.description.airbrake_flight;
    let out = s.vel.length() > WHEELS_TURN || s.airbrake > flight;
    let lever = c.airbrake.clamp(0.0, 1.0);
    match on_ground {
        true if out && c.throttle < IDLE_LEVER && (c.spoilers_armed || c.reverse > 0.0) && flight < 1.0 => 1.0,
        true => lever,
        false => lever.min(flight),
    }
}

/// How fast the autobrake's pressure follows the deceleration, 1/s for each
/// m/s^2 that is missing, and how fast it lets go, 1/s: estimates.
const AUTOBRAKE_GAIN: f64 = 0.15;
const AUTOBRAKE_RELEASE: f64 = 2.0;

/// The autobrake after `dt`: it holds its setting's deceleration, with the
/// spoilers and the reversers, from the touchdown until the pilot brakes or
/// opens the throttle.
fn autobrake(ac: &Aircraft, s: &State, c: &Controls, r: &Rates, dt: f64) -> f64 {
    let asked = usize::from(c.autobrake).checked_sub(1).and_then(|i| ac.description.autobrake.get(i));
    match asked {
        Some(asked) if r.on_ground && c.throttle < IDLE_LEVER && c.brake < 0.05 => {
            let slows = -r.acceleration.dot(s.vel.normalize_or_zero());
            (s.autobrake + AUTOBRAKE_GAIN * (asked - slows) * dt).clamp(0.0, 1.0)
        }
        _ => (s.autobrake - AUTOBRAKE_RELEASE * dt).max(0.0),
    }
}

/// `next` without the legs that bore too much. A skid that did is the end
/// of the fuselage.
fn after_landing(ac: &Aircraft, ground: &GroundLoads, next: State) -> State {
    if ground.broken == [false; crate::ground::MAX_CONTACTS] {
        return next;
    }
    ac.contacts.iter().zip(ground.broken).filter(|&(_, broken)| broken).fold(next, |s, (k, _)| match k.part() {
        Part::Fuselage => State { crashed: true, ..s },
        leg => State { damage: s.damage.struck(ac, leg, 1.0), ..s },
    })
}
