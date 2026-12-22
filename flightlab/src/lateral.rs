//! Lateral and directional trim: what an aircraft does with the
//! ailerons and rudder left alone, and where its rolling and yawing
//! moments come from.
//!
//! `hands_off` flies on from a trim with the stick free in pitch and
//! the ailerons and pedals where the pilot's hands and feet leave them
//! (centred, unless a trim is given), and reports how far the bank and
//! the heading wander. `breakdown` takes the moments of a trimmed
//! flight apart by source.

use glam::DVec3;
use sim::aircraft::LateralTrim;
use sim::{Aircraft, Controls, Earth, State, Telemetry, rates, telemetry};

use crate::fly;
use crate::trim::{Problem, Steady, Trimmed, settle, state};

/// What a flight left alone for a while did.
#[derive(Clone, Copy, Debug)]
pub struct HandsOff {
    /// Largest bank, rad, either way, and the bank at the end.
    pub most_bank: f64,
    pub bank: f64,
    /// Heading at the end less the heading at the start, rad.
    pub heading_change: f64,
    /// Mean roll rate over the first five seconds, rad/s.
    pub early_roll_rate: f64,
    /// Largest sideslip, rad.
    pub most_beta: f64,
}

/// Flies `seconds` from a trim with `controls` (the trim's pitch and
/// power, the pilot's hands and feet as given) and nothing touched.
pub fn hands_off(ac: &Aircraft, earth: &Earth, start: &State, controls: &Controls, seconds: f64) -> HandsOff {
    let first = telemetry(ac, earth, start);
    let (end, trace) = fly(ac, earth, *start, seconds, 25, |_: &State, _: &Telemetry| *controls);
    let last = telemetry(ac, earth, &end);
    let wrap = |a: f64| (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
    let early: Vec<_> = trace.iter().filter(|x| x.state.time <= 5.0).collect();
    let early_roll_rate = early.last().map_or(0.0, |x| (x.telemetry.roll - first.roll) / x.state.time.max(1e-9));
    HandsOff {
        most_bank: trace.iter().map(|x| x.telemetry.roll.abs()).fold(0.0, f64::max),
        bank: last.roll,
        heading_change: wrap(last.heading - first.heading),
        early_roll_rate,
        most_beta: trace.iter().map(|x| x.telemetry.beta.abs()).fold(0.0, f64::max),
    }
}

/// Rolling (x) and yawing (z) moments of a flight, body axes, N m, by
/// source. They add up to `total`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Moments {
    pub total: DVec3,
    /// The engine's torque, as the airframe feels it: about the shaft.
    pub torque: DVec3,
    /// The propeller's moments other than about its shaft: P-factor,
    /// the down-going blade's greater thrust at an angle of attack.
    pub p_factor: DVec3,
    /// The moment of the propeller's force (thrust, and its in-plane
    /// force) about the centre of gravity: the thrust line's offset.
    pub thrust_line: DVec3,
    /// Gyroscopic: the spinning propeller turned with the airframe.
    pub gyroscopic: DVec3,
    /// What the turning slipstream does to the surfaces behind it.
    pub swirl: DVec3,
    /// The elevator's trim tab, where it is on one side only: its roll
    /// and yaw (its pitch is left out: that is what it is for).
    pub tab: DVec3,
    /// Everything else: the airframe in the flow, controls included.
    pub airframe: DVec3,
}

/// The moments of `s` with `c`, by source.
pub fn breakdown(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls) -> Moments {
    let r = rates(ac, earth, s, c);
    let e = &r.evaluation;
    let shaft = ac.rotor.axis * ac.rotor.direction;
    // The propeller's moment about its shaft is the air's torque on it;
    // in a steady flight the engine's torque is the same, and that is
    // what the airframe feels (see sim::dynamics).
    let axis = ac.rotor.axis;
    let about_shaft = axis * e.rotor.moment.dot(axis);
    let reaction = about_shaft;
    let p_factor = e.rotor.moment - about_shaft;
    let jet = ac.rotor.axis * ac.engine.jet_thrust(&sim::aero::drive(&sim::aero::air_at(earth, s, &sim::geodesy::local(s.pos)), s, c, 0.0));
    let thrust_line = ac.rotor.hub.cross(e.rotor.force + jet);
    let earth_rate = s.att.conjugate() * sim::geodesy::gravity::ROTATION;
    let spin = shaft * (ac.rotor.inertia * s.engine_speed);
    let gyroscopic = -(s.omega + earth_rate).cross(spin);
    // The swirl: the same flight with a slipstream that does not turn.
    let mut still = ac.clone();
    still.rotor.swirl = 0.0;
    // The circulations are states, and those of the surfaces in the
    // slipstream carry the swirl's loading: they are settled again.
    let settled = settle(&still, earth, *s, c, 600);
    let without = rates(&still, earth, &settled, c).evaluation.loads.moment;
    let swirl = e.loads.moment - without;
    // A trim tab on one side of the elevator only.
    let untabbed = Controls { trim: 0.0, ..*c };
    let settled = settle(ac, earth, *s, &untabbed, 600);
    let tab = e.loads.moment - rates(ac, earth, &settled, &untabbed).evaluation.loads.moment;
    let tab = DVec3::new(tab.x, 0.0, tab.z);
    let total = e.loads.moment + gyroscopic;
    Moments {
        total,
        torque: reaction,
        p_factor,
        thrust_line,
        gyroscopic,
        swirl,
        tab,
        airframe: total - reaction - p_factor - thrust_line - gyroscopic - swirl - tab,
    }
}

/// A trimmed flight's state with sideslip, aileron and rudder taken to
/// zero, the aerodynamic states settled again: the moments that the
/// trim's aileron and rudder were holding.
pub fn untrimmed(ac: &Aircraft, earth: &Earth, p: &Problem, t: &Trimmed) -> (State, Controls) {
    let x = Steady { beta: 0.0, aileron: 0.0, rudder: 0.0, ..t.steady };
    let c = Controls { roll: 0.0, yaw: 0.0, ..t.controls };
    (settle(ac, earth, state(p, &x, &t.state), &c, 600), c)
}

// ---------------------------------------------------------------------
// Rigging.

/// The conditions an aircraft is rigged in: it is to fly hands off,
/// wings level and the ball centred, in `cruise`; and, if it has an
/// automatic rudder trim, also at `climb`, full power at climb speed.
#[derive(Clone, Copy, Debug)]
pub struct Rigging {
    pub cruise: Problem,
    pub climb: Option<Problem>,
}

/// The engine's torque over the dynamic pressure, m^3, in a trimmed
/// flight: what an automatic rudder trim goes by (`sim::aircraft::TrimAid`).
pub fn torque_over_pressure(ac: &Aircraft, earth: &Earth, t: &Trimmed) -> f64 {
    let r = rates(ac, earth, &t.state, &t.controls);
    let air = sim::aero::air_at(earth, &t.state, &sim::geodesy::local(t.state.pos));
    let least = ac.lateral_trim.rudder.and_then(|k| k.aid).map_or(0.0, |aid| aid.least_pressure);
    r.evaluation.engine_torque / air.qbar.max(least).max(1.0)
}

/// The aileron and rudder (stick and pedals, -1 to 1) a trimmed flight
/// in `p` holds from hands off (`held`), and the trim.
fn needs(ac: &Aircraft, earth: &Earth, p: &Problem) -> (f64, f64, Trimmed) {
    let t = crate::trim::trim(ac, earth, p);
    assert!(t.converged, "no trim for rigging: {p:?}");
    let (aileron, rudder) = held(ac, earth, &t);
    (aileron, rudder, t)
}

/// How far a trimmed flight holds the ailerons and the rudder from where
/// they would float with the stick and pedals let go, as the stick and
/// pedals (-1 to 1 of the surfaces' travel, rolling right and yawing
/// right). Zero for both is hands off. (`Steady::aileron` and `rudder`
/// are from where the trims set them, which is not where they float.)
pub fn held(ac: &Aircraft, earth: &Earth, t: &Trimmed) -> (f64, f64) {
    let e = rates(ac, earth, &t.state, &t.controls).evaluation;
    let from_float = |input: sim::aircraft::Input, k: usize| e.inputs[input as usize] - e.floats[k];
    // Nose right is rudder trailing edge right, its input's negative.
    (from_float(sim::aircraft::Input::Aileron, 1), -from_float(sim::aircraft::Input::Rudder, 2))
}

/// The aircraft rigged: the ground settings of its trimmers (and the
/// gain of an automatic rudder trim) at which it needs no aileron and
/// no rudder in the rigging conditions. Each round flies the conditions,
/// reads off what the pilot has to hold, and moves the settings by as
/// much, as a rigger bends a tab between flights.
pub fn rig(ac: &Aircraft, earth: &Earth, rigging: &Rigging) -> Aircraft {
    let mut ac = ac.clone();
    // The wings' incidence moves strips, so the aircraft is built again
    // for each setting; how much aileron a setting saves is measured once.
    let with_wings = |ac: &Aircraft, incidence: f64| {
        let mut d = ac.description.clone();
        d.lateral_trim = LateralTrim { wing_incidence: Some(incidence), ..ac.lateral_trim };
        Aircraft { lateral_trim: d.lateral_trim, ..Aircraft::new(d).expect("rigged as built") }
    };
    let wings = ac.lateral_trim.wing_incidence.filter(|_| ac.lateral_trim.aileron.is_none());
    let per_incidence = wings.map(|w| {
        let step = 0.002;
        let a0 = needs(&with_wings(&ac, w), earth, &rigging.cruise).0;
        let a1 = needs(&with_wings(&ac, w + step), earth, &rigging.cruise).0;
        (a1 - a0) / step
    });
    for _ in 0..12 {
        let (aileron, rudder, cruise) = needs(&ac, earth, &rigging.cruise);
        let climb = rigging.climb.map(|p| needs(&ac, earth, &p));
        let travel = (ac.aileron_travel, ac.rudder_travel);
        let mut t = ac.lateral_trim;
        if let Some(k) = &mut t.aileron {
            k.rig += aileron * travel.0 / k.gearing;
        }
        if let Some(k) = &mut t.rudder {
            let at_cruise = rudder * travel.1 / k.gearing;
            match (&mut k.aid, climb) {
                (Some(aid), Some((_, climb_rudder, climb))) => {
                    // Two conditions, two settings: the rig and the gain.
                    let at_climb = climb_rudder * travel.1 / k.gearing;
                    let (x0, x1) = (torque_over_pressure(&ac, earth, &cruise), torque_over_pressure(&ac, earth, &climb));
                    let gain = (at_climb - at_cruise) / (x1 - x0);
                    aid.per_torque += gain;
                    k.rig += at_cruise - gain * x0;
                }
                _ => k.rig += at_cruise,
            }
        }
        ac.lateral_trim = t;
        if let (Some(w), Some(per)) = (t.wing_incidence, per_incidence) {
            ac = with_wings(&ac, w - aileron / per);
        }
        let rolls = t.aileron.is_some() || per_incidence.is_some();
        let worst = climb.map_or(0.0, |c| c.1.abs()).max(rudder.abs()).max(if rolls { aileron.abs() } else { 0.0 });
        if worst < 1e-4 {
            break;
        }
    }
    ac
}

#[derive(clap::Parser)]
#[command(about = "Rig an aircraft's trim tabs to fly hands off, and write them into its flight.toml")]
struct Args {
    /// The built flight model file.
    #[arg(long)]
    flight: std::path::PathBuf,
    /// The flight.toml to write the settings to, relative to the workspace.
    #[arg(long)]
    source: std::path::PathBuf,
}

/// The rigging tool: `bazelisk run //assets/aircraft/<id>:flight_rig`.
pub fn main(rigging: fn(&Earth) -> Rigging) {
    use clap::Parser;
    let args = Args::parse();
    let ac = crate::load(args.flight.to_str().expect("a path"));
    let rigged = crate::Day::STANDARD.earth(|earth| {
        let r = rigging(earth);
        let rigged = rig(&ac, earth, &r);
        for (name, p) in [("cruise", Some(r.cruise)), ("climb", r.climb)] {
            let Some(p) = p else { continue };
            let t = crate::trim::trim(&rigged, earth, &p);
            let (aileron, rudder) = held(&rigged, earth, &t);
            let force = t.state.stick / sim::controls::POUND_FORCE;
            println!("{name}: aileron {aileron:+.5}, rudder {rudder:+.5} held, {:+.3} and {:+.3} lbf; sideslip {:+.3} deg", force.y, force.z, t.steady.beta.to_degrees());
        }
        rigged
    });
    let workspace = std::env::var("BUILD_WORKSPACE_DIRECTORY").map(std::path::PathBuf::from).unwrap_or_default();
    let path = workspace.join(&args.source);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut doc: toml_edit::DocumentMut = text.parse().expect("flight.toml");
    let t = rigged.lateral_trim;
    // A balance, not a measurement: what rounding leaves of a roll grows
    // in the spiral, so it is written to 1e-7 rad.
    let round = |x: f64| (x * 1e7).round() / 1e7;
    if let Some(k) = t.aileron {
        crate::fitting::set_toml(&mut doc, "lateral_trim.aileron.rig", round(k.rig));
        println!("aileron rig {:.3} deg", k.rig.to_degrees());
    }
    if let Some(w) = t.wing_incidence {
        crate::fitting::set_toml(&mut doc, "lateral_trim.wing_incidence", round(w));
        println!("wing incidence, right less left, {:.4} deg", w.to_degrees());
    }
    if let Some(k) = t.rudder {
        crate::fitting::set_toml(&mut doc, "lateral_trim.rudder.rig", round(k.rig));
        println!("rudder rig {:.3} deg", k.rig.to_degrees());
        if let Some(aid) = k.aid {
            crate::fitting::set_toml(&mut doc, "lateral_trim.rudder.aid.per_torque", round(aid.per_torque));
            println!("rudder aid {:.6} rad per m^3", aid.per_torque);
        }
    }
    std::fs::write(&path, doc.to_string()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    println!("wrote {}", path.display());
}
