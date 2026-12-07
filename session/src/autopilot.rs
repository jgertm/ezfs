//! The autopilot: a wing leveller. Engaged, it holds the wings level,
//! the nose on the horizon (pitch attitude 0, not a height) and the
//! throttle at full, so that the aircraft flies straight ahead.
//!
//! It flies as a pilot does, through the pilot's controls: its commands
//! are forces on the stick and the pedals, a fraction of all a pilot has
//! (`sim::controls`), so the control forces, the trim, the surfaces'
//! stops and their hinge moments all apply to it as to a hand. Its own
//! state is plain data (`Autopilot`), and `fly` is a pure function of it,
//! the state and the pilot's controls, called before each step of the
//! simulation, so that it does the same at any frame rate.
//!
//! **The law.** An outer loop turns the attitude into the rates it
//! wants about the body's axes; an inner loop turns those into forces
//! by incremental nonlinear dynamic inversion (Sieberling, Chu and
//! Mulder, "Robust flight control using incremental nonlinear dynamic
//! inversion and angular acceleration prediction", J. Guidance, Control
//! and Dynamics 33(6), 2010): the force is the one now, plus what the
//! angular acceleration wanted lacks, over how much angular acceleration
//! a unit of force gives (the control effectiveness). The effectiveness is
//! not a table of gains for each aircraft: it is measured from the
//! aircraft's own model where it flies, by moving each force a little
//! and asking the model (`sim::rates`) what that does, every
//! `MEASURE` seconds. So the same law holds the 172S at 50 kt and the
//! PC-21 at 300, and any aircraft added later, whatever its stick force
//! per g, boosters, servo tabs or Mach number; the loops' bandwidths,
//! in time alone, are the only gains.
//!
//! - **Roll**: the bank's rate is `-K_BANK` times the bank, at most
//!   `ROLL_RATE` either way, through the shortest way to level.
//! - **Pitch**: the pitch attitude's rate is `-K_PITCH` times the
//!   pitch, at most `PITCH_RATE`, and never a pull or a push outside
//!   `LOAD_FACTOR`. Banked past 60 degrees it does not pull: it rolls
//!   first, as an upset is recovered from (FAA, "Airplane Upset
//!   Recovery Training Aid", rev. 2, 2008, 2.6.3).
//! - **Yaw**: the turn rate a coordinated turn at that bank has, and the
//!   ball held in the middle: the lateral specific force taken out. Any
//!   rudder of the pilot's own wins over it.
//! - **Trim**: it trims as an autopilot with a trim servo does, so that
//!   it hands the pilot an aircraft in trim (the Bendix/King KAP 140
//!   and Garmin GFC 500 do the same): the pitch force it holds is run
//!   off into the trim at `TRIM_RATE` at most. The pilot trimming while
//!   it flies disconnects it (`Disconnect`), as the KAP 140's manual
//!   electric trim does; so it never fights the pilot's trim.
//! - **Stall**: it never pulls into a stall. Where the main wing's flow
//!   begins to separate (its attached fraction, as the model's sections
//!   head for it at the angle of attack they meet, under `PROTECT`) it
//!   lowers the nose, whatever the horizon wants. Where that does not
//!   keep the flow on (under `FAIL` for `FAIL_TIME`, or the wing stalled
//!   as the stall warning has it) it disconnects, with the warning.
//! - **Ground**: it cannot be engaged on the ground, and disconnects
//!   when the wheels touch.

use glam::{DVec3, EulerRot};
use serde::{Deserialize, Serialize};
use sim::{Aircraft, Controls, Earth, State};

/// Standard gravity, m/s^2.
const G: f64 = sim::atmosphere::G0;

/// How fast the bank is taken out, 1/s, and the most roll rate it uses,
/// rad/s: 10 degrees a second, half what a light aircraft's pilot rolls
/// at in a brisk turn entry, so that an upset of 45 degrees is level in
/// under six seconds without a lurch.
pub const K_BANK: f64 = 1.0;
pub const ROLL_RATE: f64 = 10.0 * std::f64::consts::PI / 180.0;

/// How fast the pitch attitude is brought to the horizon, 1/s, and the
/// most pitch rate it uses, rad/s.
pub const K_PITCH: f64 = 0.6;
pub const PITCH_RATE: f64 = 4.0 * std::f64::consts::PI / 180.0;

/// The load factors it keeps within, g: half a g either way of level
/// flight, as a passenger takes it, and enough to hold the nose up in a
/// 45-degree bank (1.41 g) while it rolls out.
pub const LOAD_FACTOR: (f64, f64) = (0.5, 1.5);

/// The inner loops' bandwidths, 1/s: how fast each body rate follows
/// what the outer loop asks. Roll and pitch four to six times their outer
/// loops, so the two are well apart and the attitude settles without
/// overshoot; yaw slower, as the ball needs.
const K_P: f64 = 5.0;
const K_Q: f64 = 4.0;
const K_R: f64 = 2.0;

/// How strongly the ball is centred: the turn rate it adds, rad/s, for
/// each m/s^2 of lateral specific force, times the airspeed.
const K_BALL: f64 = 2.0;

/// How often the forces are worked out, s, held between: 50 times a
/// second, ten times the fastest loop.
pub const UPDATE: f64 = 0.02;

/// How often the control effectiveness is measured, s, and the force it
/// is measured with, of the pilot's whole force.
pub const MEASURE: f64 = 0.1;
const PROBE: f64 = 0.05;

/// The least effectiveness taken, rad/s^2 for the pilot's whole force:
/// where a surface is at its stop or has no air on it the measure goes
/// to nothing, and the force is then moved at its rate limit alone.
const LEAST_EFFECT: f64 = 0.2;

/// How fast it moves a force, of the pilot's whole force a second:
/// full force in half a second, about as fast as a hand, so that gusts
/// are not chased with a buzzing stick.
const FORCE_RATE: f64 = 2.0;

/// The trim: of its travel a second, for each of the pilot's whole force
/// held, and the most it moves a second (2%: at cruise a climb of 400
/// fpm a second in the 172S, README "Controls").
const K_TRIM: f64 = 0.1;
pub const TRIM_RATE: f64 = 0.02;

/// The main wing's attached fraction (as the sections head for it at
/// the angle of attack they meet, `sim::aero::Evaluation::attached`)
/// under which it lowers the nose: about four degrees of angle of attack
/// short of the stall for a gentle stall, two for a sharp one
/// (`sim::section`'s logistic of 15 to 60 per radian). And under which,
/// for `FAIL_TIME`, it gives up.
pub const PROTECT: f64 = 0.9;
const K_PROTECT: f64 = 1.0;
pub const FAIL: f64 = 0.75;
pub const FAIL_TIME: f64 = 1.0;

/// How long the annunciation shows amber after it disconnects, or was
/// asked and could not engage, s.
pub const ALERT: f64 = 3.0;

/// Whether a deliberate input of the pilot's on the stick (pitch or
/// roll beyond what was held when it engaged) or on the pitch trim
/// disconnects it, as a real autopilot's control wheel and trim switch
/// do. Off, those inputs are ignored while it flies.
pub const DISCONNECT_ON_INPUT: bool = true;

/// The autopilot's state: plain data, carried in `Flight`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Autopilot {
    pub engaged: bool,
    /// How far from centre the pilot's pitch and roll were when it
    /// engaged, or have come back towards it since: further is an input.
    pub held: [f64; 2],
    /// The forces it holds, pitch, roll and yaw, of the pilot's whole
    /// force (`Controls::pitch`, `roll`, `yaw`).
    pub force: [f64; 3],
    /// The pitch trim it last set: another is the pilot's.
    pub trim: f64,
    /// Angular acceleration for the pilot's whole force about each axis,
    /// rad/s^2: roll, pitch, yaw.
    pub effect: [f64; 3],
    /// When the forces were last worked out and the effectiveness last
    /// measured, `State::time`.
    pub worked: Option<f64>,
    pub measured: Option<f64>,
    /// How long the wing's flow has been under `FAIL`, s.
    pub failing: f64,
    /// Until when its annunciation shows amber, `State::time`.
    pub alert: Option<f64>,
}

/// Why it disconnected or did not engage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Off {
    /// Asked to, by the long press, the key or the list.
    Asked,
    /// The pilot moved the stick or the trim.
    Input,
    /// On the ground, or crashed.
    Ground,
    /// It could not keep the wing's flow attached.
    Stall,
}

impl Autopilot {
    /// Whether its annunciation is amber at `time` (`State::time`).
    pub fn amber(&self, time: f64) -> bool {
        self.alert.is_some_and(|until| time < until)
    }

    /// Off, its annunciation amber for `ALERT`: whatever the reason, as
    /// a real autopilot's flashes on a disconnect.
    fn off(time: f64) -> Autopilot {
        Autopilot { alert: Some(time + ALERT), ..Autopilot::default() }
    }
}

/// The main wing's attached fraction as its sections head for it, area
/// weighted.
fn wing_flow(ac: &Aircraft, e: &sim::aero::Evaluation) -> f64 {
    let (area, sum) = ac
        .strips
        .iter()
        .zip(&e.attached)
        .filter(|(strip, _)| strip.main)
        .fold((0.0, 0.0), |(area, sum), (strip, f)| (area + strip.area, sum + strip.area * f));
    if area > 0.0 { sum / area } else { 1.0 }
}

/// Engages it, if it can be: not on the ground, not crashed, not with
/// the wing stalled. `controls` are the pilot's, whose forces it takes
/// over from where they are, so that nothing jumps.
pub fn engage(ac: &Aircraft, earth: &Earth, s: &State, controls: &Controls) -> Result<Autopilot, Off> {
    let t = sim::telemetry(ac, earth, s);
    if s.crashed || t.on_ground {
        return Err(Off::Ground);
    }
    if t.stalled {
        return Err(Off::Stall);
    }
    Ok(Autopilot {
        engaged: true,
        held: [controls.pitch.abs(), controls.roll.abs()],
        force: [controls.pitch, controls.roll, controls.yaw],
        trim: controls.trim,
        ..Autopilot::default()
    })
}

/// Engages it if it is off, disconnects it if it is on: the long press,
/// the key and the list's row. Refused, it shows amber. Engaged, it
/// opens the throttle at once; off, it leaves the controls as they are.
pub fn toggle(ac: &Aircraft, earth: &Earth, ap: &Autopilot, s: &State, controls: &Controls) -> (Autopilot, Controls) {
    if ap.engaged {
        return (Autopilot::off(s.time), *controls);
    }
    match engage(ac, earth, s, controls) {
        Ok(ap) => (ap, Controls { throttle: 1.0, ..*controls }),
        Err(_) => (Autopilot::off(s.time), *controls),
    }
}

/// What the pilot's hands did this frame, against what it holds: the
/// autopilot as it goes on, and the pilot's controls with the throttle
/// it holds. `pilot` are the pilot's controls as the inputs left them.
pub fn hands(ap: &Autopilot, time: f64, pilot: Controls) -> (Autopilot, Controls) {
    if !ap.engaged {
        return (*ap, pilot);
    }
    let held = [ap.held[0].min(pilot.pitch.abs()), ap.held[1].min(pilot.roll.abs())];
    let moved = pilot.pitch.abs() > ap.held[0] || pilot.roll.abs() > ap.held[1] || pilot.trim != ap.trim;
    if DISCONNECT_ON_INPUT && moved {
        return (Autopilot::off(time), pilot);
    }
    let controls = Controls { throttle: 1.0, trim: ap.trim, ..pilot };
    (Autopilot { held, ..*ap }, controls)
}

/// The controls to fly the next step with, and the autopilot after it:
/// `pilot` are the pilot's, whose throttle it has set (`hands`), and
/// whose rudder wins over its own while the pilot pushes one.
pub fn fly(ac: &Aircraft, earth: &Earth, ap: &Autopilot, s: &State, pilot: &Controls, dt: f64) -> (Autopilot, Controls) {
    if !ap.engaged {
        return (*ap, *pilot);
    }
    let with = |force: [f64; 3], trim: f64| Controls {
        pitch: force[0],
        roll: force[1],
        yaw: if pilot.yaw != 0.0 { pilot.yaw } else { force[2] },
        trim,
        by_position: false,
        ..*pilot
    };
    let due = ap.worked.is_none_or(|t| s.time - t >= UPDATE - 1e-9);
    if !due {
        let trim = (ap.trim + (K_TRIM * ap.force[0]).clamp(-TRIM_RATE, TRIM_RATE) * dt).clamp(-input::TRIM_RANGE, input::TRIM_RANGE);
        return (Autopilot { trim, ..*ap }, with(ap.force, trim));
    }
    let now = with(ap.force, ap.trim);
    let r = sim::rates(ac, earth, s, &now);
    if r.on_ground || r.crashed {
        return (Autopilot::off(s.time), *pilot);
    }
    // How much angular acceleration a little more force gives, about
    // each axis, measured on the model where it flies.
    let mut ap = *ap;
    if ap.measured.is_none_or(|t| s.time - t >= MEASURE - 1e-9) {
        for axis in 0..3 {
            let mut force = ap.force;
            let probe = if force[axis] > 0.0 { -PROBE } else { PROBE };
            force[axis] += probe;
            let moved = sim::rates(ac, earth, s, &with(force, ap.trim));
            // Body axes: roll about x, pitch y, yaw z; forces pitch,
            // roll, yaw.
            let about = [1, 0, 2][axis];
            ap.effect[axis] = (moved.angular_acceleration[about] - r.angular_acceleration[about]) / probe;
        }
        ap.measured = Some(s.time);
    }

    let local = sim::geodesy::local(s.pos);
    let (_, pitch, bank) = (local.frame.conjugate() * s.att).to_euler(EulerRot::ZYX);
    let air = sim::aero::air_at(earth, s, &local);
    let speed = air.tas.max(1.0);
    let DVec3 { x: p, y: q, z: r_ } = s.omega;
    let (sin_bank, cos_bank) = bank.sin_cos();

    // Roll: level, the shortest way, at most `ROLL_RATE`; the body's
    // roll rate that gives that bank rate.
    let bank_rate = (-K_BANK * bank).clamp(-ROLL_RATE, ROLL_RATE);
    let p_wanted = bank_rate - (q * sin_bank + r_ * cos_bank) * pitch.clamp(-1.0, 1.0).tan();

    // Pitch: to the horizon, at most `PITCH_RATE`, within the load
    // factors; banked steeply, not at all until the wings come up.
    let pitch_rate = (-K_PITCH * pitch).clamp(-PITCH_RATE, PITCH_RATE);
    let upright = ((cos_bank - 0.5) / 0.3).clamp(0.0, 1.0);
    let mut q_wanted = upright * (pitch_rate + r_ * sin_bank) / cos_bank.max(0.5);
    let level = pitch.cos() * cos_bank;
    q_wanted = q_wanted.clamp(G * (LOAD_FACTOR.0 - level) / speed, G * (LOAD_FACTOR.1 - level) / speed);
    // And as the load factor is, which the angle of attack builds
    // behind the pitch rate: no more pull once at the limit.
    let n = r.load_factor();
    q_wanted = q_wanted.clamp(q + 2.0 * G * (LOAD_FACTOR.0 - n) / speed, q + 2.0 * G * (LOAD_FACTOR.1 - n) / speed);
    // Never into the stall: where the wing's flow begins to go, the nose
    // comes down.
    let flow = wing_flow(ac, &r.evaluation);
    if flow < PROTECT {
        q_wanted = q_wanted.min(-K_PROTECT * (PROTECT - flow));
    }
    ap.failing = if flow < FAIL { ap.failing + UPDATE } else { 0.0 };
    let stalled = sim::telemetry(ac, earth, s).stalled;
    if ap.failing >= FAIL_TIME || stalled {
        return (Autopilot::off(s.time), *pilot);
    }

    // Yaw: the turn rate of a coordinated turn at this bank, and the
    // ball in the middle.
    let r_wanted = (G * sin_bank * pitch.cos() - K_BALL * r.specific_force.y) / speed;

    // Each force: as it is, and what the angular acceleration wanted
    // lacks over how much a unit of force gives.
    let wanted = [K_Q * (q_wanted - q), K_P * (p_wanted - p), K_R * (r_wanted - r_)];
    let have = [r.angular_acceleration.y, r.angular_acceleration.x, r.angular_acceleration.z];
    let step = FORCE_RATE * UPDATE;
    let mut force = ap.force;
    for axis in 0..3 {
        let change = (wanted[axis] - have[axis]) / ap.effect[axis].max(LEAST_EFFECT);
        force[axis] = (force[axis] + change.clamp(-step, step)).clamp(-1.0, 1.0);
    }
    if pilot.yaw != 0.0 {
        force[2] = pilot.yaw;
    }
    let trim = (ap.trim + (K_TRIM * force[0]).clamp(-TRIM_RATE, TRIM_RATE) * dt).clamp(-input::TRIM_RANGE, input::TRIM_RANGE);
    (Autopilot { force, trim, worked: Some(s.time), ..ap }, with(force, trim))
}
