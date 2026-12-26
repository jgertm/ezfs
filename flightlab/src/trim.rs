//! Steady flight: the attitude, controls and power at which the
//! aircraft does not accelerate.
//!
//! Straight flight with the wings level is described by nine numbers:
//! angle of attack, sideslip, pitch control, throttle, flight path
//! angle, true airspeed, engine speed, aileron and rudder. Seven
//! equations must hold: no linear acceleration (three), no angular
//! acceleration (three), and the engine's torque equal to the
//! propeller's. So two of the nine are given and the rest follow: speed
//! and a level path give the throttle; speed and throttle give the climb
//! angle; engine speed and a level path give the cruising speed.
//!
//! The equations are the simulation's own (`sim::rates`), solved by
//! Newton's method with a finite-difference Jacobian. The aerodynamic
//! states (circulations, separation, propeller inflow) are run to their
//! steady values for every trial.
//!
//! A governed propeller holds its shaft speed itself: for one, the
//! engine speed is the governor's and the blades' pitch is solved for
//! instead. If that pitch is beyond the blades' travel (the governor on
//! its low pitch stop at low power), the pitch is held at the stop and
//! the engine speed solved for, as for a fixed-pitch propeller.
//!
//! Retractable gear is up in a trim with the flaps up and down with
//! them down: the configurations handbooks quote ("flaps and gear up").
//!
//! The aircraft flies wings level with whatever sideslip that takes
//! (little: it balances the propeller's side loads), on a heading of
//! north. "No acceleration" is relative to the earth, in the earth's
//! turning axes: the centripetal acceleration of following the earth's
//! curve, a part in two thousand of gravity at light-aircraft speeds, is
//! left in.

use glam::{DQuat, DVec3, EulerRot};
use sim::geodesy::{ned_frame, to_ecef};
use sim::{Aircraft, Controls, Earth, Geodetic, State, rates};

/// The nine numbers of a steady straight flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steady {
    /// Rad.
    pub alpha: f64,
    pub beta: f64,
    /// The trim tab, -1 to 1, if the stick is free; the stick if not.
    pub pitch: f64,
    pub throttle: f64,
    /// Flight path angle, rad, positive climbing.
    pub gamma: f64,
    /// True airspeed, m/s.
    pub speed: f64,
    /// Rad/s.
    pub engine_speed: f64,
    pub aileron: f64,
    pub rudder: f64,
    /// A governed propeller's blades, rad from their low pitch stop.
    pub blade_pitch: f64,
}

/// One of the numbers of `Steady`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Variable {
    Alpha,
    Beta,
    Pitch,
    Throttle,
    Gamma,
    Speed,
    EngineSpeed,
    Aileron,
    Rudder,
    BladePitch,
}

const VARIABLES: [Variable; 10] = [
    Variable::Alpha,
    Variable::Beta,
    Variable::Pitch,
    Variable::Throttle,
    Variable::Gamma,
    Variable::Speed,
    Variable::EngineSpeed,
    Variable::Aileron,
    Variable::Rudder,
    Variable::BladePitch,
];

impl Steady {
    fn get(&self, v: Variable) -> f64 {
        match v {
            Variable::Alpha => self.alpha,
            Variable::Beta => self.beta,
            Variable::Pitch => self.pitch,
            Variable::Throttle => self.throttle,
            Variable::Gamma => self.gamma,
            Variable::Speed => self.speed,
            Variable::EngineSpeed => self.engine_speed,
            Variable::Aileron => self.aileron,
            Variable::Rudder => self.rudder,
            Variable::BladePitch => self.blade_pitch,
        }
    }

    fn set(&mut self, v: Variable, x: f64) {
        match v {
            Variable::Alpha => self.alpha = x.clamp(-0.4, 0.6),
            Variable::Beta => self.beta = x.clamp(-0.4, 0.4),
            Variable::Pitch => self.pitch = x.clamp(-1.0, 1.0),
            Variable::Throttle => self.throttle = x.clamp(0.0, 1.0),
            Variable::Gamma => self.gamma = x.clamp(-1.2, 1.2),
            Variable::Speed => self.speed = x.clamp(5.0, 800.0),
            Variable::EngineSpeed => self.engine_speed = x.clamp(0.0, 600.0),
            Variable::Aileron => self.aileron = x.clamp(-1.0, 1.0),
            Variable::Rudder => self.rudder = x.clamp(-1.0, 1.0),
            Variable::BladePitch => self.blade_pitch = x.clamp(-0.5, 1.6),
        }
    }
}

/// What is asked of a trim.
#[derive(Clone, Copy, Debug)]
pub struct Problem {
    /// Height above sea level, m.
    pub altitude: f64,
    /// Flap position, 0 to 1.
    pub flap: f64,
    /// With the stick free, `Steady::pitch` is the trim tab and the stick
    /// is centred. Otherwise it is the stick, with the tab here.
    pub stick_free: bool,
    pub tab: f64,
    /// Engine starved of fuel, the propeller turning it.
    pub cutoff: bool,
    /// One jet starved of fuel, in the order of the aircraft's.
    pub shut: [bool; sim::jet::MAX_JETS],
    /// The cockpit's aileron and rudder trims, held where they are: the
    /// trim's aileron and rudder are the stick and pedals from there.
    pub roll_trim: f64,
    pub yaw_trim: f64,
    /// What the tanks have lost, kg: `State::used`.
    pub used: [f64; sim::fuel::MAX_TANKS],
    /// The two numbers that are given; the other seven are solved for.
    pub given: [Variable; 2],
    /// Where to start: the given numbers, and a guess at the rest.
    pub start: Steady,
}

impl Problem {
    /// Level flight at a true airspeed, stick free: the usual start.
    pub fn level(altitude: f64, speed: f64) -> Problem {
        Problem {
            altitude,
            flap: 0.0,
            stick_free: true,
            tab: 0.0,
            cutoff: false,
            shut: Default::default(),
            roll_trim: 0.0,
            yaw_trim: 0.0,
            used: Default::default(),
            given: [Variable::Speed, Variable::Gamma],
            start: Steady {
                alpha: 0.05,
                beta: 0.0,
                pitch: 0.0,
                throttle: 0.6,
                gamma: 0.0,
                speed,
                engine_speed: 240.0,
                aileron: 0.0,
                rudder: 0.0,
                blade_pitch: 0.0,
            },
        }
    }

    /// A climb or descent at a true airspeed and a throttle setting.
    pub fn at_throttle(altitude: f64, speed: f64, throttle: f64) -> Problem {
        let level = Problem::level(altitude, speed);
        Problem {
            given: [Variable::Speed, Variable::Throttle],
            start: Steady { throttle, engine_speed: if throttle > 0.5 { 250.0 } else { 120.0 }, ..level.start },
            ..level
        }
    }

    /// Level flight at an engine speed, rad/s, with a guess at the speed.
    pub fn level_at_engine_speed(altitude: f64, engine_speed: f64, speed: f64) -> Problem {
        let level = Problem::level(altitude, speed);
        Problem {
            given: [Variable::EngineSpeed, Variable::Gamma],
            start: Steady { engine_speed, ..level.start },
            ..level
        }
    }
}

/// A trim's outcome.
#[derive(Clone, Copy, Debug)]
pub struct Trimmed {
    pub steady: Steady,
    /// The aircraft in that flight, aerodynamic states settled, at the
    /// test site heading north, and the controls that hold it there.
    pub state: State,
    pub controls: Controls,
    /// Largest remaining acceleration, in m/s^2 or rad/s^2.
    pub residual: f64,
    pub converged: bool,
}

pub fn controls(p: &Problem, x: &Steady) -> Controls {
    Controls {
        pitch: if p.stick_free { 0.0 } else { x.pitch },
        trim: if p.stick_free { x.pitch } else { p.tab },
        roll: x.aileron,
        yaw: x.rudder,
        throttle: x.throttle,
        brake: 0.0,
        flaps: p.flap,
        cutoff: p.cutoff,
        shut: p.shut,
        gear: gear(p),
        airbrake: 0.0,
        spoilers_armed: false,
        autobrake: 0,
        reverse: 0.0,
        roll_trim: p.roll_trim,
        yaw_trim: p.yaw_trim,
        damper_off: false,
        governor_off: false,
        grip: None,
        // The trim's pilot holds the controls where the trim needs
        // them, as the scripted pilots that start from it do.
        by_position: true,
    }
}

/// The gear lever of a trim: up clean, down with flaps.
fn gear(p: &Problem) -> f64 {
    if p.flap > 0.0 { 0.0 } else { 1.0 }
}

/// The rigid-body state of a steady flight, with the aerodynamic states
/// taken from `from`.
pub fn state(p: &Problem, x: &Steady, from: &State) -> State {
    let site = crate::site();
    let position = Geodetic { height: p.altitude, ..site };
    let ned = ned_frame(site.lat, site.lon);
    // Wind axes (x along the flight path), then back through sideslip and
    // angle of attack to the body.
    let att = ned * DQuat::from_euler(EulerRot::ZYX, 0.0, x.gamma, 0.0)
        * DQuat::from_rotation_z(-x.beta)
        * DQuat::from_rotation_y(x.alpha);
    State {
        time: 0.0,
        pos: to_ecef(position),
        vel: ned * DVec3::new(x.speed * x.gamma.cos(), 0.0, -x.speed * x.gamma.sin()),
        att,
        omega: DVec3::ZERO,
        crashed: false,
        engine_speed: x.engine_speed,
        blade_pitch: x.blade_pitch,
        flap: p.flap,
        gear: gear(p),
        airbrake: 0.0,
        load_factor: 1.0,
        pitching: 0.0,
        ..*from
    }
}

/// Runs the aerodynamic states to their steady values with the rigid
/// body held.
pub fn settle(ac: &Aircraft, earth: &Earth, s: State, c: &Controls, rounds: usize) -> State {
    (0..rounds).fold(s, |s, _| sim::dynamics::relaxed(ac, &s, &rates(ac, earth, &s, c).evaluation, 0.02))
}

/// The seven accelerations that must vanish, with the settled state.
fn residual(ac: &Aircraft, earth: &Earth, p: &Problem, x: &Steady, from: &State, rounds: usize) -> ([f64; 7], State) {
    let c = controls(p, x);
    // A gas turbine is where the lever puts it: in a steady flight it
    // has long since spooled up.
    let s = state(p, x, from);
    let s = sim::dynamics::spooled(ac, earth, &s, &c);
    let s = settle(ac, earth, s, &c, rounds);
    let r = rates(ac, earth, &s, &c);
    let a = s.att.conjugate() * r.acceleration;
    let w = r.angular_acceleration;
    // The shaft's is scaled to the size of the others.
    ([a.x, a.y, a.z, w.x, w.y, w.z, r.shaft_acceleration * 0.01], s)
}

fn norm(r: &[f64; 7]) -> f64 {
    r.iter().fold(0.0, |m, x| m.max(x.abs()))
}

/// Solves `a x = b` by Gaussian elimination with partial pivoting.
fn solve(mut a: [[f64; 7]; 7], mut b: [f64; 7]) -> Option<[f64; 7]> {
    for col in 0..7 {
        let pivot = (col..7).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..7 {
            let k = a[row][col] / a[col][col];
            for j in col..7 {
                a[row][j] -= k * a[col][j];
            }
            b[row] -= k * b[col];
        }
    }
    let mut x = [0.0; 7];
    for row in (0..7).rev() {
        let sum: f64 = (row + 1..7).map(|j| a[row][j] * x[j]).sum();
        x[row] = (b[row] - sum) / a[row][row];
    }
    Some(x)
}

/// Accelerations below this, m/s^2 or rad/s^2, count as steady.
const STEADY: f64 = 1e-5;

pub fn trim(ac: &Aircraft, earth: &Earth, p: &Problem) -> Trimmed {
    // With no propeller the shaft's equation says that it is at rest.
    let at_rest = Problem { start: Steady { engine_speed: 0.0, ..p.start }, ..*p };
    let p = if ac.rotor.present() { p } else { &at_rest };
    let Some(governor) = ac.rotor.governor else {
        let fixed = Problem { start: Steady { blade_pitch: 0.0, ..p.start }, ..*p };
        return solve_with(ac, earth, &fixed, Variable::BladePitch);
    };
    if p.given.contains(&Variable::EngineSpeed) {
        return solve_with(ac, earth, p, Variable::BladePitch);
    }
    // The speed that the governor holds can depend on the lever, which the
    // trim may be asked for: take the lever of the last answer.
    let mut set = governor.set(p.start.throttle);
    let mut t = held_by_governor(ac, earth, p, governor, set);
    for _ in 0..LEVER_ROUNDS {
        let next = governor.set(t.steady.throttle);
        if !t.converged || (next - set).abs() < 1e-3 {
            break;
        }
        set = next;
        t = held_by_governor(ac, earth, p, governor, set);
    }
    t
}

/// How often a trim takes the governor's speed from the last lever. Each
/// round leaves a small part of the error: more speed at the same power
/// moves the lever little.
const LEVER_ROUNDS: usize = 12;

/// A trim with the propeller at `set`, rad/s, or with its blades on a stop.
fn held_by_governor(ac: &Aircraft, earth: &Earth, p: &Problem, governor: sim::propulsion::Governor, set: f64) -> Trimmed {
    // The governor holds its speed if the blades can reach the pitch
    // that takes; otherwise they are on a stop. Newton's method finds the
    // pitch from a start not too far off it: from the one given, then
    // from across the blades' travel. A pitch outside the travel is not an
    // answer while another start can still find one inside it.
    let reached = |t: &Trimmed| t.converged && (0.0..=governor.travel).contains(&t.steady.blade_pitch);
    let starts = [p.start.blade_pitch, 0.15 * governor.travel, 0.45 * governor.travel, 0.75 * governor.travel];
    let mut t: Option<Trimmed> = None;
    let mut nearest: Option<Trimmed> = None;
    for pitch in starts.into_iter().filter(|&x| x > 0.0) {
        let governed = Problem {
            start: Steady { engine_speed: set, blade_pitch: pitch, ..p.start },
            ..*p
        };
        let attempt = solve_with(ac, earth, &governed, Variable::EngineSpeed);
        if reached(&attempt) {
            return attempt;
        }
        if attempt.converged || t.is_none() {
            t = Some(attempt);
        }
        if nearest.is_none_or(|n| attempt.residual < n.residual) {
            nearest = Some(attempt);
        }
    }
    // Near the stall the flow lags behind the search and stops it early.
    // From where it came nearest, with the flow settled there, it goes on.
    if let Some(near) = nearest.filter(|n| !n.converged && n.residual < 0.1) {
        let again = solve_with(ac, earth, &Problem { start: near.steady, ..*p }, Variable::EngineSpeed);
        if reached(&again) {
            return again;
        }
    }
    let pitch = t.expect("at least one start").steady.blade_pitch;
    let held = Problem { start: Steady { blade_pitch: pitch.clamp(0.0, governor.travel), ..p.start }, ..*p };
    solve_with(ac, earth, &held, Variable::BladePitch)
}

/// Trims with `held` kept at its starting value as well as the given two.
fn solve_with(ac: &Aircraft, earth: &Earth, p: &Problem, held: Variable) -> Trimmed {
    let free: Vec<Variable> = VARIABLES.iter().copied().filter(|v| !p.given.contains(v) && *v != held).collect();
    assert_eq!(free.len(), 7, "exactly two variables are given");
    let step = |v: Variable| match v {
        Variable::Speed => 0.05,
        Variable::EngineSpeed => 0.2,
        Variable::BladePitch => 1e-3,
        _ => 1e-4,
    };

    let blank = State { used: p.used, ..State::at(crate::site(), 0.0, 0.0) };
    let mut x = p.start;
    let (mut r, mut s) = residual(ac, earth, p, &x, &blank, 600);
    for _ in 0..40 {
        if norm(&r) < STEADY {
            break;
        }
        // Jacobian by forward differences, each column from the settled
        // state of the current point.
        let mut jacobian = [[0.0; 7]; 7];
        for (col, &v) in free.iter().enumerate() {
            let mut moved = x;
            moved.set(v, x.get(v) + step(v));
            let h = moved.get(v) - x.get(v);
            let h = if h == 0.0 {
                moved.set(v, x.get(v) - step(v));
                moved.get(v) - x.get(v)
            } else {
                h
            };
            let (rm, _) = residual(ac, earth, p, &moved, &s, 150);
            for row in 0..7 {
                jacobian[row][col] = (rm[row] - r[row]) / h;
            }
        }
        let Some(dx) = solve(jacobian, r.map(|v| -v)) else { break };
        // Take the Newton step, or as much of it as helps.
        let mut scale = 1.0;
        let mut improved = false;
        while scale > 1e-3 {
            let mut trial = x;
            for (&v, d) in free.iter().zip(dx) {
                trial.set(v, x.get(v) + scale * d);
            }
            let (rt, st) = residual(ac, earth, p, &trial, &s, 150);
            if norm(&rt) < norm(&r) {
                (x, r, s) = (trial, rt, st);
                improved = true;
                break;
            }
            scale *= 0.5;
        }
        if !improved {
            break;
        }
    }
    // Let the last of the lag out and measure what is left.
    let (r, s) = residual(ac, earth, p, &x, &s, 400);
    Trimmed { steady: x, state: s, controls: controls(p, &x), residual: norm(&r), converged: norm(&r) < 1e-3 }
}
