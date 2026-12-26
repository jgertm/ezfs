//! Values a pilot reads off the instruments, derived from the state.

use glam::EulerRot;
use serde::{Deserialize, Serialize};

use crate::aero::{air_at, calibrated_airspeed};
use crate::aircraft::Aircraft;
use crate::damage::Part;
use crate::earth::Earth;
use crate::ground::ground_loads;
use crate::state::{Controls, State};
use geodesy::local;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Telemetry {
    /// Latitude and longitude, rad.
    pub lat: f64,
    pub lon: f64,
    /// Indicated airspeed, m/s: calibrated airspeed, what an instrument
    /// without errors shows.
    pub ias: f64,
    /// True airspeed, m/s.
    pub tas: f64,
    pub mach: f64,
    /// Altitude above sea level, m.
    pub altitude: f64,
    /// Height above the ground directly below, m.
    pub height: f64,
    /// Climb rate, m/s.
    pub vertical_speed: f64,
    /// Speed over the ground, along it, m/s.
    pub ground_speed: f64,
    /// True heading, pitch and roll, rad. Heading is 0..2pi from north.
    pub heading: f64,
    pub pitch: f64,
    pub roll: f64,
    /// Angle of attack and sideslip, rad.
    pub alpha: f64,
    pub beta: f64,
    /// Engine speed, rev/min.
    pub rpm: f64,
    /// The jets, in the order of the aircraft's; None where there is none.
    #[serde(default)]
    pub jets: [Option<crate::jet::Jet>; crate::jet::MAX_JETS],
    /// Where the flaps are, 0 to 1, and that as an angle, rad: the flap
    /// surfaces' largest travel times it.
    pub flap: f64,
    #[serde(default)]
    pub flap_angle: f64,
    /// Retractable gear, 0 down and locked to 1 up; None for fixed gear.
    #[serde(default)]
    pub gear: Option<f64>,
    /// An airbrake, 0 in to 1 out; None for none.
    #[serde(default)]
    pub airbrake: Option<f64>,
    /// Fraction of the wing's flow that is attached, by area.
    pub attached: f64,
    pub stalled: bool,
    pub on_ground: bool,
    /// What is left in each tank, kg, and whether one is low, or all are
    /// empty: see `fuel`.
    #[serde(default)]
    pub fuel: [f64; crate::fuel::MAX_TANKS],
    #[serde(default)]
    pub fuel_low: bool,
    #[serde(default)]
    pub fuel_out: bool,
    /// How hard the airframe is loaded: see `structure`.
    #[serde(default)]
    pub strain: crate::structure::Strain,
    /// Whether the aircraft has aileron and rudder trim in the cockpit.
    #[serde(default)]
    pub aileron_trim: bool,
    #[serde(default)]
    pub rudder_trim: bool,
    /// A helicopter's main rotor.
    #[serde(default)]
    pub rotor: Option<RotorSeen>,
}

/// What the cockpit shows of a helicopter's rotor and what turns it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RotorSeen {
    /// Its speed and the engine's, over those that the governor holds.
    pub speed: f64,
    pub engine: f64,
    /// Its speed as the instrument is marked, %.
    pub percent: f64,
    /// So slow that the horn sounds, with the light; and so slow that the
    /// blades stall.
    pub low: bool,
    pub stalled: bool,
    /// The speeds between which it is turned without power, over the
    /// governed one.
    pub range: [f64; 2],
}

/// What the cockpit shows of a piston engine and what it turns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Drive {
    /// Absolute pressure in the manifold, Pa.
    pub manifold: f64,
    /// How far the governor has turned the propeller's blades from the fine
    /// stop, rad.
    pub blades: f64,
    /// A helicopter's rotor is slow: the horn and its light. A switch at the bottom of
    /// the collective silences them (R22 handbook, p. 3-10).
    pub low: bool,
    /// The carburettor is open as far as it goes: the governor can do no more.
    pub full: bool,
    pub ungoverned: bool,
    /// The starter turns the engine; and the engine does not turn.
    pub starter: bool,
    pub stopped: bool,
}

/// The collective's switch is made below this.
pub const COLLECTIVE_DOWN: f64 = 0.02;
/// The light of a full throttle comes on just before it.
const FULL_THROTTLE: f64 = 0.98;
/// An engine below this share of its governed speed does not run.
const RUNS: f64 = 0.15;

pub fn drive(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls) -> Option<Drive> {
    let engine = ac.engine.filter(|e| matches!(e, crate::propulsion::Engine::Piston(_)))?;
    let air = air_at(ac, earth, s, &local(s.pos));
    let ram = ac.rotor.ram(&air.air, air.flow(s.omega, ac.rotor.hub), s.induced);
    let run = crate::aero::drive(ac, &air, s, c, ram);
    let open = run.throttle;
    let stopped = s.engine_speed < RUNS * ac.helicopter.as_ref().map_or(engine.rated_speed(), |h| h.description.throttle.speed);
    Some(Drive {
        manifold: engine.manifold_pressure(open, s.engine_speed, &air.air, ram),
        blades: s.blade_pitch,
        low: ac.helicopter.as_ref().is_some_and(|h| s.rotors.speed < h.description.main.warning) && c.throttle > COLLECTIVE_DOWN,
        full: open > FULL_THROTTLE && !stopped,
        ungoverned: c.governor_off,
        starter: stopped && !c.cutoff,
        stopped,
    })
}

/// Below this share of the least speed without power a rotor's blades stall
/// where they carry the weight: 80 % for the R22, and 1 % more for each
/// 1000 ft (its handbook, RTR 061, p. 4-9).
const ROTOR_STALLS: f64 = 0.89;

/// Below this attached fraction the wing counts as stalled.
const STALLED: f64 = 0.6;

pub fn telemetry(ac: &Aircraft, earth: &Earth, s: &State) -> Telemetry {
    let local = local(s.pos);
    let g = local.geodetic;
    let altitude = earth.altitude(g.lat, g.lon, g.height);
    let air = air_at(ac, earth, s, &local);
    let to_ned = local.frame.conjugate();
    let (yaw, pitch, roll) = (to_ned * s.att).to_euler(EulerRot::ZYX);
    let (area, attached) = ac
        .strips
        .iter()
        .zip(&s.attached)
        .filter(|(strip, _)| strip.main)
        .fold((0.0, 0.0), |(area, sum), (strip, f)| (area + strip.area, sum + strip.area * f));
    let attached = if area > 0.0 { attached / area } else { 1.0 };
    let on_ground = ground_loads(ac, earth, s, &local, &Controls::default()).on_ground;
    Telemetry {
        lat: g.lat,
        lon: g.lon,
        ias: calibrated_airspeed(&air),
        tas: air.tas,
        mach: air.mach,
        altitude,
        height: g.height - (earth.ground)(g.lat, g.lon),
        vertical_speed: -(to_ned * s.vel).z,
        ground_speed: (to_ned * s.vel).truncate().length(),
        heading: yaw.rem_euclid(std::f64::consts::TAU),
        pitch,
        roll,
        alpha: air.alpha,
        beta: air.beta,
        rpm: s.engine_speed * 60.0 / std::f64::consts::TAU,
        jets: std::array::from_fn(|i| ac.jets.get(i).map(|_| s.jets[i])),
        flap: s.flap,
        flap_angle: s.flap
            * ac.strips
                .iter()
                .flat_map(|strip| strip.controls.iter().flatten())
                .filter(|c| c.input == crate::aircraft::Input::Flap)
                .map(|c| c.max.abs().max(c.min.abs()))
                .fold(0.0, f64::max),
        gear: ac.gear_time.map(|_| s.gear),
        airbrake: ac.airbrake_time.map(|_| s.airbrake),
        attached,
        stalled: air.tas > 5.0 && attached < STALLED,
        on_ground,
        fuel: crate::fuel::left(ac, s),
        fuel_low: crate::fuel::low(ac, s),
        fuel_out: !crate::fuel::supplied(ac, s),
        // The g meter shows the ground's push too.
        strain: crate::structure::strain(ac, s, if on_ground { 0.0 } else { s.load_factor }, air.qbar, air.mach),
        aileron_trim: ac.lateral_trim.aileron.is_some_and(|k| k.cockpit.is_some()),
        rudder_trim: ac.lateral_trim.rudder.is_some_and(|k| k.cockpit.is_some()),
        rotor: ac.helicopter.as_ref().map(|h| {
            let (main, now) = (&h.description.main, s.rotors.speed);
            RotorSeen {
                speed: now / h.governed(),
                engine: s.engine_speed / h.description.throttle.speed,
                percent: 100.0 * now / main.rated,
                low: now < main.warning,
                stalled: now < ROTOR_STALLS * main.limits[0] && !on_ground,
                range: main.limits.map(|limit| limit / h.governed()),
            }
        }),
    }
}

/// What the engines are doing.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Powerplant {
    /// Power at the propeller's shaft, W; 0 without one.
    pub power: f64,
    /// The same as a fraction of rated power.
    pub power_fraction: f64,
    /// Fuel burnt, kg/s.
    pub fuel_flow: f64,
    /// Force along the propeller's shaft, N, and the net thrust of the
    /// jets along the aircraft.
    pub thrust: f64,
    /// What each jet does, in the order of the aircraft's.
    pub jets: [crate::jet::Output; crate::jet::MAX_JETS],
}

pub fn powerplant(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls) -> Powerplant {
    let air = air_at(ac, earth, s, &local(s.pos));
    let flow = air.flow(s.omega, ac.rotor.hub);
    let ram = ac.rotor.ram(&air.air, flow, s.induced);
    let drive = crate::aero::drive(ac, &air, s, c, ram);
    let power = ac.engine.map_or(0.0, |e| e.torque(&drive)) * s.damage.shaft(s.time) * s.engine_speed;
    let (runs, loads) = crate::aero::jets(ac, &air, s, c);
    let jets = runs.map(|j| j.output);
    Powerplant {
        power,
        power_fraction: ac.engine.map_or(0.0, |e| power / e.rated_power()),
        fuel_flow: ac.engine.map_or(0.0, |e| e.fuel_flow(&drive)) + jets.iter().map(|j| j.fuel_flow).sum::<f64>(),
        thrust: ac.rotor.loads(&air.air, flow, s.engine_speed, s.induced, s.blade_pitch).thrust * s.damage.left(Part::Propeller)
            + ac.engine.map_or(0.0, |e| e.jet_thrust(&drive)) * s.damage.shaft(s.time)
            + loads.force.x,
        jets,
    }
}

/// What the aircraft's sound is made from: the propeller's speed and
/// loads, the gas generator, and the air it flies through.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    /// The propeller's speed, rad/s.
    pub shaft_speed: f64,
    /// The propeller's own thrust along its shaft, N, and the torque the
    /// air puts on it, N m: what it does to the air.
    pub thrust: f64,
    pub torque: f64,
    /// A turboprop's gas generator power over its rated power; 0 for a
    /// piston engine.
    pub core: f64,
    /// What each jet does, in the order of the aircraft's.
    pub jets: [crate::jet::Output; crate::jet::MAX_JETS],
    /// The aircraft's velocity through the air, body axes, m/s.
    pub velocity: glam::DVec3,
    /// The air's velocity at the propeller's hub relative to it, body
    /// axes, m/s: the aircraft's motion and rotation, and the velocity
    /// every strip's horseshoe vortex induces there (the wing's upwash),
    /// as `aero` works out the flow at a strip.
    pub inflow: glam::DVec3,
    /// The velocity the propeller induces through its disc, m/s.
    pub induced: f64,
    pub air: crate::atmosphere::Air,
    /// A helicopter's main and tail rotors, and whether its horn sounds. The
    /// torque and the speed above are then its engine's.
    pub rotors: [Turned; 2],
    pub horn: bool,
}

/// A rotor as it is heard: its speed, rad/s, the thrust, N, the torque that it
/// takes, N m, and the air's speed through its disc against the thrust, m/s.
#[derive(Clone, Copy, Debug, Default)]
pub struct Turned {
    pub speed: f64,
    pub thrust: f64,
    pub torque: f64,
    pub through: f64,
}

/// `c` tells what a helicopter's blades and its engine do.
pub fn heard(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls) -> Heard {
    let air = air_at(ac, earth, s, &local(s.pos));
    let flow = air.flow(s.omega, ac.rotor.hub);
    let loads = ac.rotor.loads(&air.air, flow, s.engine_speed, s.induced, s.blade_pitch).scaled(s.damage.left(Part::Propeller));
    let upwash: glam::DVec3 = ac
        .strips
        .iter()
        .zip(&s.circulation)
        .map(|(strip, circulation)| crate::vortex::induced(&strip.horseshoe, ac.rotor.hub, false) * *circulation)
        .sum();
    let core = match &ac.engine {
        Some(crate::propulsion::Engine::Turboprop(t)) => s.core / t.rated_power,
        _ => 0.0,
    };
    // The state does not tell if a jet has fuel: one below idle has none.
    let shut = std::array::from_fn(|i| ac.jets.get(i).is_some_and(|j| s.jets[i].speed < 0.9 * j.engine.idle_speed()));
    let (runs, _) = crate::aero::jets(ac, &air, s, &Controls { shut, ..Controls::default() });
    let turning = ac.helicopter.as_ref().and_then(|h| Some((h, crate::dynamics::rates(ac, earth, s, c).evaluation.rotors?)));
    let rotors = turning.as_ref().map_or_else(Default::default, |(h, t)| {
        let of = |disc: &crate::helicopter::Disc, work: &crate::helicopter::Work, speed: f64, inflow: f64| {
            Turned { speed, thrust: work.force.z, torque: work.torque, through: inflow - air.flow(s.omega, disc.hub).dot(disc.up) }
        };
        [of(&h.main, &t.main, s.rotors.speed, s.rotors.inflow.x), of(&h.tail, &t.tail, s.rotors.speed * h.description.tail.gear, s.rotors.tail_inflow)]
    });
    Heard {
        rotors,
        horn: drive(ac, earth, s, c).is_some_and(|d| d.low),
        jets: runs.map(|j| j.output),
        shaft_speed: s.propeller_speed(),
        thrust: loads.thrust,
        torque: turning.map_or(loads.torque, |(_, t)| t.engine_torque),
        core,
        velocity: air.v_body,
        inflow: flow + upwash,
        induced: s.induced,
        air: air.air,
    }
}
