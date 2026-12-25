//! The autothrottle: it holds an airspeed with the throttle, an indicated
//! one or, high up in a jet, a Mach number (SPD, the speed mode of FAA
//! AC 25.1329-1C, 66).
//!
//! **The law.** The acceleration wanted along the flight is `K_SPEED` times
//! what the airspeed lacks, at most `ACCELERATION`, and the acceleration of
//! the speed asked for (`Autothrottle::ahead`). The thrust for it is what
//! the aircraft flies against now, plus the mass times that. What it flies
//! against, its drag and its weight along the path, is the thrust it makes
//! less the mass times its acceleration: both are read, so a climb, a
//! turn, gear, flaps and ice change nothing in the law, and a wrong guess
//! of the effect of the throttle is put right at the next look. This is the
//! incremental inversion the autopilot flies by (`autopilot`), and like it
//! has no gains of an aircraft.
//!
//! **The throttle for a thrust** is looked for on the aircraft's own
//! engine. A jet's is where its steady thrust in this air is the one
//! wanted. Behind a propeller a thrust is a power: that of the propeller
//! now, and for each newton more the speed of the air through the disc
//! (Froude's momentum theory) over the efficiency of its blades
//! (`BLADES`). The propeller's speed or its governor follows by itself.
//!
//! **Thrust mode.** While the autopilot changes the altitude at an airspeed
//! (FLC), it gives all the power it uses, or none (THR, IDLE).
//!
//! **Limits.** It keeps to the power the engine may give without a limit
//! of time: the piston's `continuous_power`, a turbofan's maximum
//! continuous thrust, and a turbojet's without its afterburner, unless the
//! speed asked for is supersonic. It holds no speed under `MARGIN` times
//! the stall speed of the aircraft as it is loaded, with its flaps where
//! they are (`stall`), nor over the limits of the airframe, its flaps and
//! its gear.
//!
//! At the touchdown it closes the throttle (RETARD) and disconnects.
//!
//! The pilot moving the throttle disconnects it, and the throttle is then
//! where the pilot moves it from there.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use sim::aero::{AirData, calibrated_airspeed};
use sim::{Aircraft, Controls, Earth, State};

use crate::stall;

const G: f64 = sim::atmosphere::G0;

/// How fast a speed error is taken out, 1/s: a time constant of 7 s, slow
/// against every engine's spool.
const K_SPEED: f64 = 0.15;
/// The most acceleration it asks for on its own, m/s^2: 2 kt a second.
pub(crate) const ACCELERATION: f64 = 2.0 * 1852.0 / 3600.0;

/// How often it looks, s.
const UPDATE: f64 = 0.1;

/// How long gusts are averaged over, s: in the airspeed, whose changes in
/// between are the accelerometers', and in what the aircraft flies against.
const SPEED_SMOOTH: f64 = 8.0;
const DRAG_SMOOTH: f64 = 3.0;

/// The most it moves the throttle, of its travel a second: a servo's, and
/// slow enough that a gust is not heard in the engine.
const RATE: f64 = 0.25;
/// How far ahead of the climb the thrust is while FLC takes the climb up, s:
/// what it flies against is known `DRAG_SMOOTH` late, and an engine follows.
const LEAD: f64 = 2.0;

/// What a propeller's blades lose to their drag: an efficiency of 0.85 in
/// a uniform flow (McCormick, "Aerodynamics, Aeronautics, and Flight
/// Mechanics", 2nd edition, 1995, 6.6). A guess is good enough (see the
/// top).
const BLADES: f64 = 0.85;

/// The least speed it holds over the stall speed at the load factor flown.
/// FAA AC 25.1329-1C, 57.b(2), has the low speed protection at 1.13 of it:
/// this stays clear of that.
pub const MARGIN: f64 = 1.2;
/// How far it stays under the limit speeds, m/s: 5 kt.
const UNDER: f64 = 5.0 * 1852.0 / 3600.0;

/// From here up a jet's speeds are Mach numbers, m above sea level (FL 250:
/// ICAO Doc 4444, 16th edition, 4.6.1.6), and the steps of a speed are 0.01
/// of Mach or 10 kt.
const MACH_FROM: f64 = 7600.0;
pub const MACH_STEP: f64 = 0.01;
pub const SPEED_STEP: f64 = 10.0 * 1852.0 / 3600.0;

/// How long its annunciation shows amber after it disconnects, s.
pub use crate::autopilot::ALERT;

/// A speed to hold.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Speed {
    /// Indicated, m/s.
    Ias(f64),
    Mach(f64),
}

impl Speed {
    /// The speed of the aircraft now, as it is flown at that height.
    pub fn now(ac: &Aircraft, altitude: f64, air: &AirData) -> Speed {
        if !ac.jets.is_empty() && altitude >= MACH_FROM { Speed::Mach(air.mach) } else { Speed::Ias(calibrated_airspeed(air)) }
    }

    /// The next step of it up or down.
    pub fn stepped(self, up: bool) -> Speed {
        let next = |v: f64, step: f64| {
            let steps = v / step;
            step * if up { (steps + 1.0 + 1e-6).floor() } else { (steps - 1.0 - 1e-6).ceil() }.max(1.0)
        };
        match self {
            Speed::Ias(v) => Speed::Ias(next(v, SPEED_STEP)),
            Speed::Mach(m) => Speed::Mach(next(m, MACH_STEP)),
        }
    }

    /// The next step, where it is within `range`, indicated, m/s, by what a
    /// Mach number is there for each m/s; else the speed as it is.
    pub fn stepped_within(self, up: bool, range: (f64, f64), mach: f64) -> Speed {
        let next = self.stepped(up);
        let ias = match next {
            Speed::Ias(v) => v,
            Speed::Mach(m) => m / mach.max(1e-9),
        };
        if if up { ias <= range.1 } else { ias >= range.0 } { next } else { self }
    }

    /// As the instruments show it: `120 KT` or `M 0.80`.
    pub fn shown(self) -> String {
        match self {
            Speed::Ias(v) => format!("{:.0} KT", v * 3600.0 / 1852.0),
            Speed::Mach(m) => format!("M {m:.2}"),
        }
    }

    /// It as an indicated speed in this air, m/s.
    pub fn ias(self, air: &AirData) -> f64 {
        match self {
            Speed::Ias(v) => v,
            Speed::Mach(mach) => calibrated_airspeed(&AirData { mach, ..*air }),
        }
    }
}

/// The indicated airspeed of a true one in this air, m/s.
pub fn indicated(air: &AirData, tas: f64) -> f64 {
    calibrated_airspeed(&AirData { mach: tas / air.air.speed_of_sound, ..*air })
}

/// What holds the throttle back from the speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stop {
    /// All the power it uses is not enough.
    Most,
    /// Idle is too much.
    Idle,
}

/// What FLC has it do in place of holding a speed
/// (`autopilot::level_change`).
#[derive(Clone, Copy, Debug)]
pub struct Change {
    pub end: Stop,
    /// How fast the climb still changes, m/s^2; None once it is there.
    pub building: Option<f64>,
}

/// Its state: plain data, carried in `Flight`.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Autothrottle {
    /// The speed it holds; None while it is off.
    pub speed: Option<Speed>,
    /// How fast that speed changes, m/s^2: of a path flown by its times.
    pub ahead: f64,
    /// The throttle it last set, and the one it moves it to.
    pub throttle: f64,
    pub aim: f64,
    /// The airspeed, true, without its gusts, m/s, and the force it flies
    /// against, N.
    pub airspeed: Option<f64>,
    pub against: Option<f64>,
    pub stop: Option<Stop>,
    /// In FLC: the end of its power it goes to, and whether it is let go
    /// there; and the climb that the rest of the way gives, m/s.
    pub end: Option<(Stop, bool)>,
    pub coming: f64,
    /// The least and the most indicated airspeed it holds, m/s, and what a
    /// Mach number is there for each m/s.
    pub range: (f64, f64),
    pub mach: f64,
    pub worked: Option<f64>,
    pub alert: Option<f64>,
    /// The aircraft's stall speeds. Kept while it is off.
    pub stall: stall::Solve,
}

/// The least and the most indicated airspeed the aircraft is flown at now,
/// m/s: over the stall with the flaps where they are, and under the limits
/// of where the flaps and the gear go. `load` is the load factor flown.
pub fn range(ac: &Aircraft, s: &State, c: &Controls, air: &AirData, stall: &stall::Solve, load: f64) -> (f64, f64) {
    let mass = sim::mass::properties(ac, s).mass;
    // Equivalent airspeeds, as the limits are, made indicated ones.
    let of_equivalent = |v: f64| indicated(air, v * (sim::atmosphere::SEA_LEVEL_DENSITY / air.density).sqrt());
    // Not until the aircraft's own is known: it can fly slower than a guess.
    let least = stall.speed(ac, mass, s.flap).map_or(0.0, |v| of_equivalent(MARGIN * v * load.max(1.0).sqrt()));
    let most = limit(ac, s.flap.max(c.flaps), s.gear.min(c.gear), air).map_or(f64::INFINITY, |v| v - UNDER);
    (least.min(most), most)
}

/// The indicated airspeed the airframe is limited to with its flaps and its
/// gear so, m/s, if limits are published.
pub fn limit(ac: &Aircraft, flap: f64, gear: f64, air: &AirData) -> Option<f64> {
    let structure = ac.structure.as_ref()?;
    let of_equivalent = |v: f64| indicated(air, v * (sim::atmosphere::SEA_LEVEL_DENSITY / air.density).sqrt());
    let flaps = structure.flap_limit(flap);
    let gear = structure.gear.filter(|_| ac.gear_time.is_some() && gear < 0.98);
    let by_speed = [Some(structure.never_exceed), flaps, gear].into_iter().flatten().fold(f64::INFINITY, f64::min);
    let by_mach = structure.never_exceed_mach.map_or(f64::INFINITY, |mach| calibrated_airspeed(&AirData { mach, ..*air }));
    Some(of_equivalent(by_speed).min(by_mach))
}

impl Autothrottle {
    pub fn engaged(&self) -> bool {
        self.speed.is_some()
    }

    pub fn amber(&self, time: f64) -> bool {
        self.alert.is_some_and(|until| time < until)
    }

    /// It at the next step of its speed, where it can hold that.
    pub fn stepped(&self, up: bool) -> Autothrottle {
        Autothrottle { speed: self.speed.map(|now| now.stepped_within(up, self.range, self.mach)), ..*self }
    }

    fn off(&self, alert: Option<f64>) -> Autothrottle {
        Autothrottle { alert, stall: self.stall, ..Autothrottle::default() }
    }
}

/// Engages it at `speed`, taking the throttle over where it is; not on the
/// ground, after a crash, or without a running engine.
pub fn engage(ac: &Aircraft, earth: &Earth, at: &Autothrottle, s: &State, controls: &Controls, speed: Speed) -> Autothrottle {
    if s.crashed || sim::telemetry(ac, earth, s).on_ground || !runs(ac, s, controls) {
        return at.off(Some(s.time + ALERT));
    }
    Autothrottle { speed: Some(speed), throttle: controls.throttle, aim: controls.throttle, stall: at.stall, ..Autothrottle::default() }
}

/// Engages it at the present speed if it is off, disconnects it if it is
/// on.
pub fn toggle(ac: &Aircraft, earth: &Earth, at: &Autothrottle, s: &State, controls: &Controls) -> Autothrottle {
    if at.engaged() {
        return at.off(Some(s.time + ALERT));
    }
    let local = sim::geodesy::local(s.pos);
    let g = local.geodetic;
    let now = Speed::now(ac, earth.altitude(g.lat, g.lon, g.height), &sim::aero::air_at(ac, earth, s, &local));
    engage(ac, earth, at, s, controls, now)
}

/// Whether an engine has fuel and answers the throttle.
fn runs(ac: &Aircraft, s: &State, c: &Controls) -> bool {
    let shaft = ac.engine.is_some() && s.damage.left(sim::Part::Engine1) > 0.0 && s.damage.left(sim::Part::Propeller) > 0.0;
    let jet = (0..ac.jets.len()).any(|i| !c.shut[i] && s.damage.left(sim::Part::engine(i)) > 0.0);
    !c.cutoff && sim::fuel::supplied(ac, s) && (shaft || jet)
}

/// What the pilot's hand did this frame: a throttle that is not the one it
/// set (`before`) disconnects it.
pub fn hands(at: &Autothrottle, time: f64, before: f64, now: f64) -> Autothrottle {
    if at.engaged() && now != before { at.off(Some(time + ALERT)) } else { *at }
}

/// The throttle for the next step of `dt`, and the autothrottle after it.
/// `c` are the controls flown. In a `change` it goes to an end of its power,
/// but no faster than the climb takes that power up: the airspeed stays.
pub fn fly(ac: &Aircraft, earth: &Earth, at: &Autothrottle, s: &State, c: &Controls, change: Option<Change>, dt: f64) -> (Autothrottle, f64) {
    let Some(speed) = at.speed else { return (*at, c.throttle) };
    let moved = |at: Autothrottle| {
        let throttle = at.throttle + (at.aim - at.throttle).clamp(-RATE * dt, RATE * dt);
        (Autothrottle { throttle, ..at }, throttle)
    };
    if at.worked.is_some_and(|t| s.time - t < UPDATE - 1e-9) {
        return moved(*at);
    }
    let c = &Controls { throttle: at.throttle, ..*c };
    let r = sim::rates(ac, earth, s, c);
    // At the touchdown it closes the throttle and is then off: the brakes
    // and the reversers that work by themselves wait for idle.
    if r.on_ground && !r.crashed && at.throttle > 0.0 {
        return moved(Autothrottle { aim: 0.0, ..*at });
    }
    if r.on_ground || r.crashed || !runs(ac, s, c) {
        return (at.off(Some(s.time + ALERT)), at.throttle);
    }
    let local = sim::geodesy::local(s.pos);
    let air = sim::aero::air_at(ac, earth, s, &local);
    let tas = air.tas.max(1.0);
    let ahead = s.att * air.v_body / tas;
    let gain = r.acceleration.dot(ahead);
    let smooth = |before: Option<f64>, now: f64, over: f64| before.map_or(now, |b| b + (now - b) * (UPDATE / over));
    // The airspeed: the accelerometers' between gusts.
    let airspeed = smooth(at.airspeed.map(|v| v + gain * UPDATE), tas, SPEED_SMOOTH);

    let engines = Engines::at(ac, s, &air, c, &r.evaluation, s.att.conjugate() * ahead);
    let mass = sim::mass::properties(ac, s).mass;
    let against = smooth(at.against, engines.thrust - mass * gain, DRAG_SMOOTH);

    let (least, fastest) = range(ac, s, c, &air, &at.stall, s.load_factor.clamp(1.0, 2.5));
    let wanted = speed.ias(&air).clamp(least, fastest);
    // As true airspeeds: near enough in proportion, and exact at the speed.
    let lacks = airspeed * (wanted / indicated(&air, airspeed) - 1.0);
    let asked = (K_SPEED * lacks).clamp(-ACCELERATION, ACCELERATION) + at.ahead;
    let supersonic = match speed {
        Speed::Mach(m) => m > 1.0,
        Speed::Ias(_) => wanted > calibrated_airspeed(&AirData { mach: 1.0, ..air }),
    };
    let top = engines.top(supersonic);
    let most = if change.is_some_and(|change| change.end == Stop::Most) { engines.throttle(f64::INFINITY, top) } else { top };
    let end = change.map(|change| (change.end, change.building.is_none() && at.end.is_some_and(|(end, _)| end == change.end) || at.end == Some((change.end, true))));
    let building = change.and_then(|change| change.building).unwrap_or(0.0) * LEAD * G / tas;
    let aim = match end {
        Some((Stop::Most, true)) => most,
        Some((Stop::Idle, true)) => 0.0,
        // What the climb does for the speed, the thrust leaves to it.
        Some((Stop::Most, false)) => engines.throttle(against + mass * (asked.max(0.0) + building), top),
        Some((Stop::Idle, false)) => engines.throttle(against + mass * (asked.min(0.0) + building), top),
        None => engines.throttle(against + mass * asked, top),
    };
    let coming = end.map_or(0.0, |(end, _)| (engines.gives(if end == Stop::Most { most } else { 0.0 }) - engines.thrust) * tas / (mass * G));
    let stop = if aim >= top { Some(Stop::Most) } else if aim <= 0.0 { Some(Stop::Idle) } else { None };
    let at = Autothrottle { aim, airspeed: Some(airspeed), against: Some(against), stop, end, coming, range: (least, fastest), mach: air.mach / calibrated_airspeed(&air).max(1.0), worked: Some(s.time), ..*at };
    moved(at)
}

/// The engines where the aircraft flies, along the way it flies.
struct Engines<'a> {
    ac: &'a Aircraft,
    s: &'a State,
    air: &'a AirData,
    c: &'a Controls,
    /// The way it flies, body axes.
    ahead: DVec3,
    /// The thrust along it now, N.
    thrust: f64,
    /// The power the propeller takes now, W, and what each newton more of
    /// thrust takes.
    power: f64,
    each: f64,
    /// What the air that the engine takes in is rammed by.
    ram: f64,
}

impl<'a> Engines<'a> {
    fn at(ac: &'a Aircraft, s: &'a State, air: &'a AirData, c: &'a Controls, e: &sim::aero::Evaluation, ahead: DVec3) -> Engines<'a> {
        let exhaust = ac.engine.map_or(0.0, |engine| engine.jet_thrust(&sim::aero::drive(ac, air, s, c, 0.0)) * s.damage.shaft(s.time));
        let flow = -(air.v_body + s.omega.cross(ac.rotor.hub));
        Engines {
            ram: ac.rotor.ram(&air.air, flow, s.induced),
            ac,
            s,
            air,
            c,
            ahead,
            thrust: e.jet_loads.force.dot(ahead) + (ac.rotor.axis * (e.rotor.thrust + exhaust)).dot(ahead),
            power: e.rotor.torque * s.engine_speed,
            // Of P = T (V + v), T = 2 rho A (V + v) v.
            each: {
                let (v, w) = (air.tas, s.induced.max(0.0));
                (v + w) * (1.0 + w / (v + 2.0 * w).max(1.0)) / BLADES
            },
        }
    }

    /// The farthest the throttle is opened.
    fn top(&self, supersonic: bool) -> f64 {
        if supersonic {
            return 1.0;
        }
        self.ac.jets.iter().map(|j| j.engine.continuous_lever(&self.air.air, self.air.mach)).fold(1.0, f64::min)
    }

    /// The thrust along the way it flies, at a throttle, N, once the engine
    /// has followed it.
    fn gives(&self, throttle: f64) -> f64 {
        let c = Controls { throttle, ..*self.c };
        if !self.ac.jets.is_empty() {
            let jets = std::array::from_fn(|i| self.ac.jets.get(i).map_or(Default::default(), |j| j.engine.steady(&self.air.air, self.air.mach, throttle, true)));
            return sim::aero::jets(self.ac, self.air, &State { jets, ..*self.s }, &c).1.force.dot(self.ahead);
        }
        let Some(engine) = &self.ac.engine else { return 0.0 };
        let drive = sim::aero::drive(self.ac, self.air, self.s, &c, self.ram);
        let power = match engine {
            sim::propulsion::Engine::Piston(_) => engine.torque(&drive) * self.s.engine_speed,
            sim::propulsion::Engine::Turboprop(_) => engine.core_target(&drive).0,
        };
        self.thrust + (power - self.power) / self.each
    }

    /// The throttle between idle and `top` whose thrust is `thrust`.
    fn throttle(&self, thrust: f64, top: f64) -> f64 {
        let most = self.ac.engine.as_ref().map_or(f64::INFINITY, |engine| self.thrust + (engine.continuous_power() - self.power) / self.each);
        opened(top, thrust.min(most), |throttle| self.gives(throttle))
    }
}

/// The throttle from 0 to `top` at which `gives`, which rises with it, is
/// `wanted`.
fn opened(top: f64, wanted: f64, gives: impl Fn(f64) -> f64) -> f64 {
    if gives(top) <= wanted {
        return top;
    }
    if gives(0.0) >= wanted {
        return 0.0;
    }
    let (low, high) = (0..10).fold((0.0, top), |(low, high), _| {
        let middle = 0.5 * (low + high);
        if gives(middle) < wanted { (middle, high) } else { (low, middle) }
    });
    0.5 * (low + high)
}
