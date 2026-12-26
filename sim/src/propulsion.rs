//! Engines and propellers: a piston engine or a turboprop, turning a
//! fixed-pitch or a governed (constant-speed) propeller. A jet is apart
//! from them: see `jet`.
//!
//! **Propeller.** Blade-element theory: each blade is cut into stations
//! with a chord and a pitch angle, and each station is an aerofoil
//! section (`section`) in the flow it meets, which is its own motion
//! round the shaft, the air coming at the disc, and the velocity the
//! propeller itself induces. The induced velocity is uniform over the
//! disc and comes from Glauert's momentum equation for a disc in any
//! flow,
//!
//!     T = 2 rho A v sqrt(U_p^2 + (U_a + v)^2),
//!
//! with U_a and U_p the flow through and across the disc (Glauert,
//! "Airplane propellers", in Durand's "Aerodynamic Theory" vol. IV,
//! 1935). It is a state: it follows the thrust with the lag of the air
//! the disc has to set moving, an apparent mass of 8/(3 pi) rho A R
//! (Pitt and Peters, "Theoretical prediction of dynamic-inflow
//! derivatives", Vertica 5, 1981). Lift near the tips is reduced by
//! Prandtl's tip-loss factor.
//!
//! The blades are evaluated at four positions round the disc, so a disc
//! that meets the air at an angle has more thrust on the side where the
//! blade goes down into the flow (P-factor) and a force in its own
//! plane, without either being put in by hand. Thrust, torque and their
//! variation with airspeed and engine speed all come from the blade
//! geometry.
//!
//! Left out: the swirl the propeller induces in its own inflow (a few
//! percent of efficiency), radial variation of the induced velocity, and
//! the loss of lift at the tips near Mach 1. The drag that the shocks
//! make there is in for a propeller whose blades have a `thickness`
//! (`section::shock_drag`).
//!
//! **Slipstream.** Behind the disc the induced velocity grows from v at
//! the disc towards 2v, as v (1 + s / sqrt(s^2 + R^2)) at a distance s
//! (McCormick, "Aerodynamics of V/STOL Flight", 1967, the velocity on
//! the axis of a vortex tube). The stream also turns with the propeller:
//! the torque is the angular momentum given to the air each second. As
//! the stream gains speed it contracts, and turns faster to keep that
//! momentum. A wing straightens it and meets
//! `WING_SWIRL` of the rotation. `Slipstream` carries both to the surfaces behind.
//!
//! **Engine.** A piston engine, as a mean-value model, first without a
//! supercharger. The power the gas does on the pistons is proportional to the
//! air the engine breathes: to manifold pressure, to engine speed, and
//! to a power of the air temperature. Friction and pumping take a torque
//! that grows with speed. So
//!
//!     Q = Q_i (b delta theta^-n  -  f (1 + w / w_rated) / 2  -  p delta (1 - b))
//!
//! with b the air breathed per revolution as a fraction of full
//! throttle's, delta and theta the ambient
//! pressure and temperature over sea-level standard, w the shaft speed
//! and f the friction fraction; half the friction torque is there at any
//! speed and half grows with it, which is how friction mean effective
//! pressure behaves (Heywood, "Internal Combustion Engine
//! Fundamentals", 1988, section 13.6). The last term is the work of
//! pumping the air in past the throttle, which the pistons do against
//! the difference between exhaust and manifold pressure: nothing at
//! full throttle, and p of the full-throttle torque with the manifold
//! at a vacuum. Q_i is such that the rated power comes out at rated
//! speed at sea level.
//!
//! The throttle is an opening that the engine draws its air through.
//! Wide open it does not restrict; nearly closed it passes a fixed flow
//! of air however fast the engine turns, so the air per revolution falls
//! as the speed rises:
//!
//!     1 / b = 1 + (w / w_rated) (1 - t) / (t + t0)
//!
//! for a throttle position t, with t0 the opening left when it is
//! closed. That is why a closed throttle holds a steady idle on the
//! ground, and why in a glide the propeller, turning faster, drives the
//! engine and is a brake. With
//! n = 1 and f = 0.117 that is the altitude law of Gagg and Farrar
//! ("Altitude performance of aircraft engines equipped with
//! gear-driven superchargers", SAE Transactions 29, 1934), which a test
//! checks. The mixture is not a control: power is at best-power mixture
//! everywhere, and fuel flow is that of a leaned engine in cruise, a
//! fixed amount of fuel per unit of work done on the pistons, up to the
//! load above which the carburettor enriches the mixture for cooling
//! (`Enrichment`). The engine
//! can be starved (`Controls::cutoff`), after which the propeller turns
//! it; it cannot be stopped or started otherwise.
//!
//! A supercharged engine (`Supercharger`) has the power at full throttle
//! that its rating gives at each height, by the pressure at its intake:
//! the flight speed raises its critical heights. Above the last of them
//! the charge falls with that pressure, as in an engine without one. The
//! supercharger is always in the gear that gives the most power.
//!
//! **Turboprop.** A free-turbine engine as a mean-value model with one
//! state, the power its gas generator delivers to the power turbine,
//! `State::core`. The power lever asks for a power between flight idle
//! and what is available; the gas generator follows with a first-order
//! lag, its spool time. What is available is the least of three:
//!
//! - the rating, the shaft power the engine is certified to deliver,
//!   held at any altitude and temperature as long as it can make it (it
//!   is flat-rated);
//! - an installation limit that rises with equivalent airspeed, where
//!   the aircraft's power management restricts low-speed power (for
//!   torque reaction and P-factor), as a straight line between two
//!   speeds;
//! - the thermodynamic limit, set by the turbine temperature. At fixed
//!   corrected conditions a gas turbine's power scales as delta sqrt
//!   theta of its inlet (Walsh and Fletcher, "Gas Turbine
//!   Performance", 2nd edition, 2004, chapter 4, the quasi-dimensionless
//!   groups); with the turbine temperature held fixed in absolute terms
//!   it falls faster with inlet temperature than that. So
//!
//!       P_thermo = P_rated delta_2 (theta_2 / theta_flat)^n
//!
//!   with delta_2 and theta_2 the inlet's total pressure and temperature
//!   over sea-level standard (ram recovery of the dynamic pressure at
//!   the intake, full recovery of temperature), theta_flat the inlet
//!   temperature up to which the engine is flat-rated, which the engine's
//!   type certificate gives, and n an exponent fitted or estimated per
//!   engine.
//!
//! Torque at the shaft is the power over the shaft's speed, up to the
//! gearbox's limit, the rated torque. The exhaust adds a jet thrust along
//! the shaft in proportion to power. Fuel flow is a specific fuel
//! consumption times the gas generator's power. Starting, the ITT and
//! gas generator speed limits and the torque surges of a real engine are
//! not modelled; cut off, the gas generator runs down and the propeller
//! windmills.
//!
//! **Governor.** A constant-speed propeller's blades turn together
//! (`State::blade_pitch`, added to every station's pitch) to hold the
//! shaft at a set speed: the governor moves them at a rate in proportion
//! to the speed error, up to a largest rate, between the low pitch stop
//! and feather. At low power on the ground it sits on the low pitch stop
//! and the shaft runs slower; that is the propeller's fine pitch.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::atmosphere::{Air, SEA_LEVEL_PRESSURE, SEA_LEVEL_TEMPERATURE, pressure_altitude};
use crate::section::{FlapEffect, Section};

/// What an engine needs to know at an instant.
#[derive(Clone, Copy, Debug)]
pub struct Drive<'a> {
    pub throttle: f64,
    /// Shaft speed, rad/s.
    pub speed: f64,
    pub air: &'a Air,
    /// Dynamic pressure at the intake, Pa.
    pub ram: f64,
    /// Fuel on.
    pub firing: bool,
    /// Flight Mach number and equivalent airspeed, m/s.
    pub mach: f64,
    pub equivalent_airspeed: f64,
    /// A turboprop's gas generator power, W (`State::core`).
    pub core: f64,
    /// Weight on the wheels: a turboprop idles at ground idle.
    pub on_ground: bool,
}

/// An engine. An aircraft's file says which with `model = "..."`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "model", rename_all = "snake_case")]
pub enum Engine {
    Piston(Piston),
    Turboprop(Turboprop),
}

impl Engine {
    /// Torque on the shaft, N m.
    pub fn torque(&self, d: &Drive) -> f64 {
        match self {
            Engine::Piston(p) => p.torque(d.throttle, d.speed, d.air, d.ram, d.firing),
            Engine::Turboprop(t) => t.torque(d),
        }
    }

    /// What `State::core` is heading for, and how fast, 1/s.
    pub fn core_target(&self, d: &Drive) -> (f64, f64) {
        match self {
            Engine::Piston(_) => (0.0, 1.0),
            Engine::Turboprop(t) => (t.demanded(d), 1.0 / t.spool_time),
        }
    }

    /// Fuel burnt, kg/s.
    pub fn fuel_flow(&self, d: &Drive) -> f64 {
        match self {
            Engine::Piston(p) => if d.firing { p.fuel_flow(d.throttle, d.speed, d.air, d.ram) } else { 0.0 },
            Engine::Turboprop(t) => t.specific_fuel * d.core.max(0.0),
        }
    }

    /// Force of the exhaust along the shaft, N.
    pub fn jet_thrust(&self, d: &Drive) -> f64 {
        match self {
            Engine::Piston(_) => 0.0,
            Engine::Turboprop(t) => t.jet_thrust * d.core.max(0.0) / t.rated_power,
        }
    }

    /// The power the engine is rated at, W.
    pub fn rated_power(&self) -> f64 {
        match self {
            Engine::Piston(p) => p.rated_power,
            Engine::Turboprop(t) => t.rated_power,
        }
    }

    /// The most power it may give without a limit of time, W.
    pub fn continuous_power(&self) -> f64 {
        match self {
            Engine::Piston(p) => p.continuous_power.unwrap_or(f64::INFINITY),
            Engine::Turboprop(_) => f64::INFINITY,
        }
    }

    /// The absolute pressure in a piston engine's manifold, Pa, with the
    /// throttle at an opening and the intake's dynamic pressure `ram`;
    /// ambient for a turbine, which has none.
    pub fn manifold_pressure(&self, throttle: f64, speed: f64, air: &Air, ram: f64) -> f64 {
        match self {
            Engine::Piston(p) => p.boost(speed, air.pressure + p.ram_recovery * ram) * p.manifold(throttle, speed),
            Engine::Turboprop(_) => air.pressure,
        }
    }

    /// The shaft speed it is rated at, rad/s.
    pub fn rated_speed(&self) -> f64 {
        match self {
            Engine::Piston(p) => rad_per_s(p.rated_rpm),
            Engine::Turboprop(t) => rad_per_s(t.rated_rpm),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Piston {
    /// Brake power at rated speed, full throttle, sea level standard, W.
    pub rated_power: f64,
    /// Rev/min.
    pub rated_rpm: f64,
    /// Friction and pumping power at rated speed, as a fraction of the
    /// power done on the pistons there. 0.10 to 0.18.
    pub friction: f64,
    /// Exponent of the fall of power with air temperature at a given
    /// pressure: 0.5 is the usual test-bed correction, 1 makes power
    /// follow density.
    pub temperature_exponent: f64,
    /// The opening left with the throttle closed, as a throttle
    /// position. Sets the idle speed. 0.02 to 0.08.
    pub closed_throttle: f64,
    /// Fuel per unit of work done on the pistons, leaned for cruise, kg/J.
    pub indicated_fuel: f64,
    /// Pumping torque with the manifold at a vacuum, as a fraction of the
    /// torque done on the pistons at full throttle: ambient pressure over
    /// the full-throttle indicated mean effective pressure, 1 bar over 10
    /// to 13 for unsupercharged aircraft engines.
    pub pumping: f64,
    /// Fraction of the dynamic pressure of the air coming at the intake
    /// (the flight speed and the propeller's wash) that is recovered as
    /// pressure ahead of the throttle. 0 for a flush or sheltered
    /// intake, towards 1 for a forward-facing scoop.
    pub ram_recovery: f64,
    /// Brake power it may give without a limit of time, W, where that is
    /// less than all of it: a military engine's normal power.
    #[serde(default)]
    pub continuous_power: Option<f64>,
    #[serde(default)]
    pub supercharger: Option<Supercharger>,
    #[serde(default)]
    pub enrichment: Option<Enrichment>,
}

/// What a supercharger leaves of the power at each height.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Supercharger {
    /// Standard height, m, and the brake power at full throttle and rated
    /// speed over `Piston::rated_power`, without the pressure of the
    /// flight speed: straight lines between.
    pub power: [[f64; 2]; 6],
    /// The absolute pressure that it holds in the manifold at full throttle,
    /// Pa, and the pressure at the intake down to which it can. For the gauge.
    #[serde(default)]
    pub boost: Option<[f64; 2]>,
}

/// The share of the rated speed above which a supercharger gives its full
/// pressure: an estimate.
const BOOSTS: f64 = 0.5;

/// The mixture of an engine at high power.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Enrichment {
    /// The power done on the pistons, over that at the rating, above
    /// which the mixture is richer than `Piston::indicated_fuel`.
    pub above: f64,
    /// Fuel per unit of work done on the pistons at the rating, kg/J.
    pub fuel: f64,
}

/// Shaft speed, rad/s, for rev/min.
pub fn rad_per_s(rpm: f64) -> f64 {
    rpm * std::f64::consts::TAU / 60.0
}

impl Piston {
    /// Torque done on the pistons per unit of breathing, N m.
    fn indicated_torque(&self) -> f64 {
        self.rated_power / (1.0 - self.friction) / rad_per_s(self.rated_rpm)
    }

    /// How much air the engine breathes per revolution, relative to full
    /// throttle at sea level. `ram` is the dynamic pressure at the
    /// intake, Pa.
    fn breathing(&self, throttle: f64, speed: f64, air: &Air, ram: f64) -> f64 {
        let pressure = air.pressure + self.ram_recovery * ram;
        let (charge, temperature) = match self.supercharger {
            Some(s) => self.supercharged(&s, pressure),
            None => (pressure / SEA_LEVEL_PRESSURE, SEA_LEVEL_TEMPERATURE),
        };
        self.manifold(throttle, speed) * charge * (temperature / air.temperature).powf(self.temperature_exponent)
    }

    /// The breathing at full throttle with an intake at `pressure`, Pa,
    /// and the air temperature it is for, K.
    fn supercharged(&self, s: &Supercharger, pressure: f64) -> (f64, f64) {
        let height = pressure_altitude(pressure);
        let last = s.power[s.power.len() - 1];
        let after = s.power.iter().position(|p| p[0] > height).unwrap_or(s.power.len());
        let power = if after == 0 {
            s.power[0][1]
        } else if after == s.power.len() {
            last[1]
        } else {
            let ([h0, p0], [h1, p1]) = (s.power[after - 1], s.power[after]);
            p0 + (p1 - p0) * (height - h0) / (h1 - h0)
        };
        let standard = crate::atmosphere::air(height.clamp(0.0, last[0]), 0.0);
        let charge = (self.friction + (1.0 - self.friction) * power) * (pressure / standard.pressure).min(1.0);
        (charge, standard.temperature)
    }

    /// Torque at the shaft, N m, at a shaft speed in rad/s. An engine
    /// that is not `firing` (no fuel, or no spark) does no work on its
    /// pistons and is left with its friction and pumping.
    pub fn torque(&self, throttle: f64, speed: f64, air: &Air, ram: f64, firing: bool) -> f64 {
        let breathing = if firing { self.breathing(throttle, speed, air, ram) } else { 0.0 };
        let pressure = air.pressure / SEA_LEVEL_PRESSURE;
        // The manifold's pressure over ambient is the breathing without
        // its density terms.
        let manifold = self.manifold(throttle, speed);
        self.indicated_torque()
            * (breathing
                - self.friction * 0.5 * (1.0 + speed / rad_per_s(self.rated_rpm))
                - self.pumping * pressure * (1.0 - manifold))
    }

    /// The pressure before the throttle, Pa, from that at the intake.
    fn boost(&self, speed: f64, intake: f64) -> f64 {
        let Some([held, least]) = self.supercharger.and_then(|s| s.boost) else { return intake };
        let turning = (speed / (BOOSTS * rad_per_s(self.rated_rpm))).clamp(0.0, 1.0);
        intake + turning * (held * (intake / least).min(1.0) - intake)
    }

    /// Manifold pressure over that before the throttle.
    fn manifold(&self, throttle: f64, speed: f64) -> f64 {
        let t = throttle.clamp(0.0, 1.0);
        let relative = speed.max(0.0) / rad_per_s(self.rated_rpm);
        1.0 / (1.0 + relative * (1.0 - t) / (t + self.closed_throttle))
    }

    /// Fuel burnt by a firing engine, kg/s.
    pub fn fuel_flow(&self, throttle: f64, speed: f64, air: &Air, ram: f64) -> f64 {
        let breathing = self.breathing(throttle, speed, air, ram);
        let load = breathing * speed.max(0.0) / rad_per_s(self.rated_rpm);
        let fuel = match self.enrichment {
            Some(e) => self.indicated_fuel + (e.fuel - self.indicated_fuel) * ((load - e.above) / (1.0 - e.above)).clamp(0.0, 1.0),
            None => self.indicated_fuel,
        };
        fuel * self.indicated_torque() * breathing * speed.max(0.0)
    }
}

/// A turboprop: see the top of this file.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Turboprop {
    /// The certified shaft power, W, flat-rated.
    pub rated_power: f64,
    /// Shaft speed at 100 %, rev/min. The rated power at this speed is
    /// the gearbox's torque limit.
    pub rated_rpm: f64,
    /// Inlet temperature up to which the rating holds at sea-level
    /// pressure, K: the type certificate's flat-rating temperature.
    pub flat_rated_temperature: f64,
    /// Exponent n of the thermodynamic limit's inlet temperature ratio.
    /// 0.5 at fixed corrected conditions; less, down to about -2, with
    /// the turbine temperature limited.
    pub lapse_exponent: f64,
    /// Fraction of the intake's dynamic pressure recovered as total
    /// pressure. 0.7 to 0.95 for a pitot intake behind a propeller.
    pub ram_recovery: f64,
    /// Power with the lever at flight idle, W.
    pub idle_power: f64,
    /// Power at ground idle, W, which the engine's control selects with
    /// weight on the wheels; flight idle if absent.
    #[serde(default)]
    pub ground_idle_power: Option<f64>,
    /// The installation's low-speed power limit, W, and the equivalent
    /// airspeeds, m/s, below which it holds and above which the rating
    /// does, straight between.
    pub low_speed_power: f64,
    pub low_speed: f64,
    pub full_power_speed: f64,
    /// Time constant of the gas generator, s.
    pub spool_time: f64,
    /// Fuel per unit of gas generator power, kg/J.
    pub specific_fuel: f64,
    /// Jet thrust of the exhaust at the rated power, N.
    pub jet_thrust: f64,
}

impl Turboprop {
    /// Power available, W.
    pub fn available(&self, d: &Drive) -> f64 {
        let (v0, v1) = (self.low_speed, self.full_power_speed);
        let t = ((d.equivalent_airspeed - v0) / (v1 - v0).max(1e-6)).clamp(0.0, 1.0);
        let installed = self.low_speed_power + t * (self.rated_power - self.low_speed_power);
        let delta = (d.air.pressure + self.ram_recovery * d.ram) / SEA_LEVEL_PRESSURE;
        let theta = d.air.temperature * (1.0 + 0.2 * d.mach * d.mach) / SEA_LEVEL_TEMPERATURE;
        let flat = self.flat_rated_temperature / SEA_LEVEL_TEMPERATURE;
        let thermo = self.rated_power * delta * (theta / flat).powf(self.lapse_exponent);
        installed.min(thermo).min(self.rated_power)
    }

    /// The power the lever and the fuel ask of the gas generator, W.
    fn demanded(&self, d: &Drive) -> f64 {
        if !d.firing {
            return 0.0;
        }
        let idle = if d.on_ground { self.ground_idle_power.unwrap_or(self.idle_power) } else { self.idle_power };
        let top = self.available(d).max(idle);
        idle + d.throttle.clamp(0.0, 1.0) * (top - idle)
    }

    fn torque(&self, d: &Drive) -> f64 {
        let limit = self.rated_power / rad_per_s(self.rated_rpm);
        (d.core.max(0.0) / d.speed.max(1.0)).min(limit)
    }
}

/// A constant-speed propeller's governor.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Governor {
    /// The speed it holds, rev/min.
    pub rpm: f64,
    /// Travel of the blades from the low pitch stop (where the blade
    /// stations are) to feather, rad.
    pub travel: f64,
    /// Rate of blade travel per unit of fractional speed error, rad/s,
    /// and the fastest the blades turn, rad/s.
    pub gain: f64,
    pub rate: f64,
    /// The ground stop, rad from the low pitch stop (negative): how fine
    /// the blades may go with weight on the wheels and the lever at idle,
    /// where they make little thrust (the start of the beta range). None
    /// for a propeller that has none.
    #[serde(default)]
    pub ground_stop: Option<f64>,
    /// For one lever that works the throttle and the propeller: a lower
    /// speed, rev/min, and the lever up to which the governor holds it.
    /// From there the speed rises evenly to `rpm` at the full lever.
    /// None for a governor that holds `rpm` everywhere.
    #[serde(default)]
    pub cruise: Option<[f64; 2]>,
}

/// Below this, the power lever is at idle.
const LEVER_AT_IDLE: f64 = 0.02;

impl Governor {
    /// The speed it holds with the lever at `throttle`, rad/s.
    pub fn set(&self, throttle: f64) -> f64 {
        rad_per_s(self.cruise.map_or(self.rpm, |[rpm, lever]| {
            rpm + (self.rpm - rpm) * ((throttle - lever) / (1.0 - lever)).clamp(0.0, 1.0)
        }))
    }

    /// The finest the blades may go, rad from the low pitch stop.
    pub fn low_stop(&self, on_ground: bool, throttle: f64) -> f64 {
        match self.ground_stop {
            Some(stop) if on_ground && throttle < LEVER_AT_IDLE => stop,
            _ => 0.0,
        }
    }

    /// How fast the blades turn, rad/s, at a shaft speed and blade pitch,
    /// with `set` the speed to hold and `low` the finest they may go.
    pub fn pitch_rate(&self, speed: f64, set: f64, pitch: f64, low: f64) -> f64 {
        let rate = (self.gain * (speed - set) / set).clamp(-self.rate, self.rate);
        if pitch < low {
            // Back up to the flight stop at the governor's rate.
            return self.rate;
        }
        if (pitch <= low && rate < 0.0) || (pitch >= self.travel && rate > 0.0) { 0.0 } else { rate }
    }
}

/// One station along a blade.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct BladeStation {
    /// Distance from the shaft, m.
    pub radius: f64,
    /// Blade chord, m.
    pub chord: f64,
    /// Angle of the blade's chord to the plane of rotation, rad.
    pub pitch: f64,
}

/// A propeller as the aircraft file describes it. Positions and
/// directions in body axes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Propeller {
    /// Centre of the disc.
    pub hub: DVec3,
    /// Unit vector along the shaft, the way the thrust goes.
    pub axis: DVec3,
    /// Tip radius, m.
    pub radius: f64,
    pub blades: u32,
    /// +1 if it turns clockwise seen from behind, -1 otherwise.
    pub direction: f64,
    /// From root to tip. The blade is taken as straight segments between
    /// them.
    pub stations: Vec<BladeStation>,
    /// Name of the blade's aerofoil section.
    pub section: String,
    /// Added to every station's pitch, rad. Propeller pitch is quoted
    /// from the flat lower face of the blade, not from its chord line or
    /// its zero-lift line, so this is a few degrees.
    pub pitch_offset: f64,
    /// Multiplies every station's chord.
    pub chord_scale: f64,
    /// Moment of inertia of everything that turns with the shaft, kg m^2.
    pub inertia: f64,
    /// The part of the slipstream's rotation that the fin meets: 1 for a
    /// fin that stands clear in the stream, less behind a cabin and a
    /// high wing.
    pub fin_swirl: f64,
    /// For a constant-speed propeller; none for a fixed-pitch one.
    #[serde(default)]
    pub governor: Option<Governor>,
    /// Thickness of the blade over its chord, by radius over the tip's:
    /// straight lines between. None: no drag of shocks.
    #[serde(default)]
    pub thickness: Option<[[f64; 2]; 4]>,
}

impl Propeller {
    /// The blade's thickness over its chord at a radius, 0 if not given.
    fn thickness(&self, radius: f64) -> f64 {
        let Some(t) = self.thickness else { return 0.0 };
        let x = radius / self.radius;
        let i = t.windows(2).position(|w| x < w[1][0]).unwrap_or(t.len() - 2);
        let k = ((x - t[i][0]) / (t[i + 1][0] - t[i][0])).clamp(0.0, 1.0);
        t[i][1] + k * (t[i + 1][1] - t[i][1])
    }
}

/// Blade elements per blade and positions round the disc.
const ELEMENTS: usize = 6;
const AZIMUTHS: usize = 4;

/// A blade element, ready to evaluate.
#[derive(Clone, Copy, Debug, Default)]
struct Element {
    radius: f64,
    chord: f64,
    pitch: f64,
    width: f64,
    /// Thickness over chord; 0 if not given.
    thickness: f64,
}

/// A propeller with its blade cut into elements.
#[derive(Clone, Debug)]
pub struct Rotor {
    pub hub: DVec3,
    pub axis: DVec3,
    pub radius: f64,
    pub blades: f64,
    pub direction: f64,
    pub inertia: f64,
    /// The part of the slipstream's rotation to count: 1, or 0 to see an
    /// aircraft without it.
    pub swirl: f64,
    /// The fin's part of it (`Propeller::fin_swirl`).
    pub fin_swirl: f64,
    pub governor: Option<Governor>,
    section: Section,
    elements: [Element; ELEMENTS],
    /// Two unit vectors square to the shaft and to each other.
    across: [DVec3; 2],
}

/// What the propeller does to the aircraft, and what the engine feels.
#[derive(Clone, Copy, Debug, Default)]
pub struct RotorLoads {
    /// Force at the hub, body axes, N.
    pub force: DVec3,
    /// Moment about the hub, body axes, N m, the torque about the shaft
    /// included.
    pub moment: DVec3,
    /// Torque the air puts on the shaft against its rotation, N m.
    pub torque: f64,
    /// Force along the shaft, N.
    pub thrust: f64,
    /// Induced velocity the momentum equation asks for, m/s, and how fast
    /// the actual one approaches it, 1/s.
    pub induced_target: f64,
    pub induced_rate: f64,
}

/// The friction of no shaft, N m s, on its inertia of 1 kg m^2: it is at
/// rest within seconds of any speed it is given.
const NO_SHAFT: f64 = 1.0;

impl Rotor {
    /// No propeller: no blades, no force, no slipstream, and a shaft
    /// that comes to rest and turns nothing (`direction` 0).
    pub fn absent() -> Rotor {
        Rotor {
            hub: DVec3::ZERO,
            axis: DVec3::X,
            radius: 0.0,
            blades: 0.0,
            direction: 0.0,
            inertia: 1.0,
            swirl: 0.0,
            fin_swirl: 0.0,
            governor: None,
            section: Section::Subsonic(Default::default()),
            elements: [Element::default(); ELEMENTS],
            across: [DVec3::Y, DVec3::Z],
        }
    }

    /// Whether there is a propeller at all.
    pub fn present(&self) -> bool {
        self.blades > 0.0
    }

    pub fn new(p: &Propeller, section: Section) -> Result<Rotor, String> {
        if p.stations.len() < 2 {
            return Err("propeller: needs at least two blade stations".into());
        }
        let at = |radius: f64| {
            let i = p.stations.windows(2).position(|w| radius <= w[1].radius).unwrap_or(p.stations.len() - 2);
            let (s0, s1) = (p.stations[i], p.stations[i + 1]);
            let t = (radius - s0.radius) / (s1.radius - s0.radius);
            (s0.chord + t * (s1.chord - s0.chord), s0.pitch + t * (s1.pitch - s0.pitch))
        };
        let root = p.stations[0].radius;
        let width = (p.radius - root) / ELEMENTS as f64;
        let mut elements = [Element::default(); ELEMENTS];
        for (i, e) in elements.iter_mut().enumerate() {
            let radius = root + (i as f64 + 0.5) * width;
            let (chord, pitch) = at(radius);
            *e = Element { radius, chord: chord * p.chord_scale, pitch: pitch + p.pitch_offset, width, thickness: p.thickness(radius) };
        }
        let axis = p.axis.normalize();
        let first = axis.any_orthonormal_vector();
        Ok(Rotor {
            hub: p.hub,
            axis,
            radius: p.radius,
            blades: p.blades as f64,
            direction: p.direction.signum(),
            inertia: p.inertia,
            swirl: 1.0,
            fin_swirl: p.fin_swirl,
            governor: p.governor,
            section,
            elements,
            across: [first, axis.cross(first)],
        })
    }

    /// Dynamic pressure of the air passing through the disc, Pa: what an
    /// engine intake behind the propeller meets.
    pub fn ram(&self, air: &Air, flow: DVec3, induced: f64) -> f64 {
        let through = (-flow.dot(self.axis) + induced).max(0.0);
        0.5 * air.density * through * through
    }

    pub fn disc_area(&self) -> f64 {
        std::f64::consts::PI * self.radius * self.radius
    }

    /// The turn of the blades from their low pitch stop, rad, at which
    /// they meet the air along their chord at three quarters of the
    /// radius, within a governor's travel: near where it holds them in
    /// flight at `through`, m/s, and a shaft speed, rad/s.
    pub fn pitch_along(&self, through: f64, speed: f64) -> f64 {
        let Some(governor) = self.governor else { return 0.0 };
        let off = |e: &&Element| (e.radius - 0.75 * self.radius).abs();
        let Some(e) = self.elements.iter().min_by(|a, b| off(a).total_cmp(&off(b))) else { return 0.0 };
        (through.atan2(speed * e.radius) - e.pitch).clamp(0.0, governor.travel)
    }

    /// Loads for air moving at `flow` relative to the hub (body axes,
    /// m/s), a shaft speed (rad/s), an induced velocity (m/s) and the
    /// blades turned `collective` (rad) from their stations' pitch.
    pub fn loads(&self, air: &Air, flow: DVec3, speed: f64, induced: f64, collective: f64) -> RotorLoads {
        if !self.present() {
            return RotorLoads { torque: NO_SHAFT * speed, induced_rate: 1.0, ..RotorLoads::default() };
        }
        let through = -flow.dot(self.axis);
        let axial = through + induced;
        let mut force = DVec3::ZERO;
        let mut moment = DVec3::ZERO;
        for e in &self.elements {
            // Tip loss from the mean inflow angle at this radius.
            let x = e.radius / self.radius;
            let sin_phi = axial.abs() / axial.hypot(speed * e.radius).max(1e-9);
            let tip_loss = if sin_phi > 1e-6 {
                let f = 0.5 * self.blades * (1.0 - x) / (x * sin_phi);
                std::f64::consts::FRAC_2_PI * (-f).exp().min(1.0).acos()
            } else {
                1.0
            };
            for k in 0..AZIMUTHS {
                let (sin, cos) = (k as f64 * std::f64::consts::TAU / AZIMUTHS as f64).sin_cos();
                let radial = self.across[0] * cos + self.across[1] * sin;
                // The way the blade moves.
                let tangent = self.direction * self.axis.cross(radial);
                let headwind = speed * e.radius - flow.dot(tangent);
                let w2 = axial * axial + headwind * headwind;
                if w2 < 1e-6 {
                    continue;
                }
                let w = w2.sqrt();
                let alpha = e.pitch + collective - axial.atan2(headwind);
                let none = FlapEffect::default();
                let attached = self.section.steady_attachment(alpha, w / air.speed_of_sound, &none);
                let reynolds = air.density * w * e.chord / air.viscosity;
                let c = self.section.coefficients(alpha, w / air.speed_of_sound, reynolds, attached, &none);
                let drag = c.drag + crate::section::shock_drag(e.thickness, c.lift, w / air.speed_of_sound);
                let lift_dir = (self.axis * headwind - tangent * axial) / w;
                let drag_dir = -(self.axis * axial + tangent * headwind) / w;
                let f = (lift_dir * (c.lift * tip_loss) + drag_dir * drag)
                    * (0.5 * air.density * w2 * e.chord * e.width);
                force += f;
                moment += (radial * e.radius).cross(f);
            }
        }
        let share = self.blades / AZIMUTHS as f64;
        let (force, moment) = (force * share, moment * share);
        let thrust = force.dot(self.axis);

        // Momentum: thrust = 2 rho A v |V|, V the flow at the disc.
        let across = flow + self.axis * through;
        let at_disc = across.length().hypot(axial).max(1.0);
        let mass_flow = 2.0 * air.density * self.disc_area() * at_disc;
        RotorLoads {
            force,
            moment,
            torque: -self.direction * moment.dot(self.axis),
            thrust,
            induced_target: thrust / mass_flow,
            // Apparent mass 8/(3 pi) rho A R.
            induced_rate: mass_flow / (8.0 / (3.0 * std::f64::consts::PI) * air.density * self.disc_area() * self.radius),
        }
    }
}

impl RotorLoads {
    /// The loads of a propeller that does `share` of its work.
    pub fn scaled(self, share: f64) -> RotorLoads {
        RotorLoads {
            force: self.force * share,
            moment: self.moment * share,
            torque: self.torque * share,
            thrust: self.thrust * share,
            induced_target: self.induced_target * share,
            ..self
        }
    }
}

/// The part of the slipstream's rotation that a wing or a tailplane
/// meets: the mean of all of it ahead of the surface and none behind, as
/// a stator that straightens the stream does. Their rolling moment is
/// then about the shaft's torque, which is all there is to recover, and
/// power hardly rolls the aircraft: so it is in Greer, Shivers, Fink and
/// Carter, NASA TN D-7149 (1973), figure 59(a), a light aircraft in the
/// full-scale tunnel. A fin stands in one half of the stream and
/// does not straighten it: `Propeller::fin_swirl`.
pub const WING_SWIRL: f64 = 0.5;

/// The propeller's wake as the surfaces behind it meet it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Slipstream {
    /// Induced velocity at the disc, m/s.
    pub induced: f64,
    /// Speed at which the stream turns about the shaft, m/s, the same at
    /// every radius, in the propeller's direction of rotation.
    pub swirl: f64,
    /// Speed of the air through the disc, m/s.
    pub through: f64,
}

impl Slipstream {
    pub fn new(rotor: &Rotor, air: &Air, flow: DVec3, loads: &RotorLoads, induced: f64) -> Slipstream {
        if !rotor.present() {
            return Slipstream::default();
        }
        // Torque = mass flow through the disc x swirl x radius, with the
        // swirl taken at two thirds of the tip radius.
        let along = -flow.dot(rotor.axis);
        let across = flow + rotor.axis * along;
        let through = across.length().hypot(along + induced).max(5.0);
        let mass_flow = air.density * rotor.disc_area() * through;
        Slipstream {
            induced,
            swirl: rotor.swirl * loads.torque / (mass_flow * rotor.radius * 2.0 / 3.0),
            through,
        }
    }

    /// How far the air that meets the aircraft from one side has carried the
    /// stream off the shaft's line at a distance `behind` the disc, m, for
    /// that air's velocity at the hub and there, body axes. The wing and the
    /// fuselage hold the stream until it is carried by one and a half times
    /// its own radius, `reach`: the surfaces' data come from flight up to a
    /// slow climb's angles, with the stream on the shaft's line. Air from
    /// behind meets the stream head on and does not carry it either, so it
    /// stays as an aircraft stands with a tailwind. Both limits estimated.
    pub fn carried(&self, rotor: &Rotor, behind: f64, hub: DVec3, there: DVec3, reach: f64) -> DVec3 {
        let mean = 0.5 * (hub + there);
        let along = -mean.dot(rotor.axis);
        let faster = self.induced * behind / (behind * behind + rotor.radius * rotor.radius).sqrt();
        let ahead = (4.0 * along / mean.length().max(1e-6)).clamp(0.0, 1.0);
        let free = (mean + rotor.axis * along) * (ahead * behind / (along + self.induced + 0.5 * faster).max(1.0));
        let far = free.length();
        let held = 1.5 * reach;
        if far > held { free * (1.0 - held / far) } else { DVec3::ZERO }
    }

    /// Velocity added to the air at a point a distance `behind` the disc
    /// and `off` the shaft (a vector square to it), body axes.
    pub fn velocity(&self, rotor: &Rotor, behind: f64, off: DVec3) -> DVec3 {
        let faster = self.induced * behind / behind.hypot(rotor.radius);
        let contraction = (1.0 + (faster / self.through).max(0.0)).sqrt();
        let round = rotor.direction * rotor.axis.cross(off).normalize_or_zero();
        -rotor.axis * (self.induced + faster) + round * (self.swirl * contraction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atmosphere::air;
    use crate::section::Subsonic;

    fn engine() -> Piston {
        Piston {
            rated_power: 134_226.0,
            rated_rpm: 2700.0,
            friction: 0.117,
            temperature_exponent: 1.0,
            closed_throttle: 0.045,
            indicated_fuel: 7.0e-8,
            pumping: 0.08,
            ram_recovery: 0.0,
            continuous_power: None,
            supercharger: None,
            enrichment: None,
        }
    }

    #[test]
    fn rated_power_at_rated_speed_at_sea_level() {
        let e = engine();
        let w = rad_per_s(2700.0);
        assert!((e.torque(1.0, w, &air(0.0, 0.0), 0.0, true) * w - 134_226.0).abs() < 1e-6);
    }

    #[test]
    fn power_falls_with_altitude_as_gagg_and_farrar_found() {
        // P / P0 = (sigma - 0.117) / 0.883, sigma the density ratio.
        let e = engine();
        let w = rad_per_s(2700.0);
        for height in [0.0, 1500.0, 3000.0, 4500.0, 6000.0] {
            let a = air(height, 0.0);
            let sigma = a.density / crate::atmosphere::SEA_LEVEL_DENSITY;
            let expected = (sigma - 0.117) / 0.883;
            let got = e.torque(1.0, w, &a, 0.0, true) * w / 134_226.0;
            assert!((got - expected).abs() < 1e-9, "{height} m: {got} against {expected}");
        }
    }

    /// A PT6A-68B as its type certificate rates it: 1194 kW, flat-rated
    /// to an inlet at 30.8 C (EASA IM.E.38); the rest illustrative.
    fn turboprop() -> Turboprop {
        Turboprop {
            rated_power: 1_194_000.0,
            rated_rpm: 1995.0,
            flat_rated_temperature: 273.15 + 30.8,
            lapse_exponent: -1.0,
            ram_recovery: 0.8,
            idle_power: 60_000.0,
            ground_idle_power: Some(15_000.0),
            low_speed_power: 805_000.0,
            low_speed: 40.0,
            full_power_speed: 100.0,
            spool_time: 1.0,
            specific_fuel: 1.0e-7,
            jet_thrust: 1014.0,
        }
    }

    fn drive(air: &Air, eas: f64, throttle: f64) -> Drive<'_> {
        Drive { throttle, speed: rad_per_s(1995.0), air, ram: 0.0, firing: true, mach: 0.0, equivalent_airspeed: eas, core: 0.0, on_ground: false }
    }

    #[test]
    fn a_turboprop_is_flat_rated_and_limited_at_low_speed() {
        let t = turboprop();
        let sea = air(0.0, 0.0);
        // Fast, at sea level on a standard day: the rating, which it holds
        // up to the flat-rating temperature and loses above it.
        assert!((t.available(&drive(&sea, 150.0, 1.0)) - 1_194_000.0).abs() < 1.0);
        let warm = air(0.0, 30.8 - 15.0 - 0.1);
        assert!((t.available(&drive(&warm, 150.0, 1.0)) - 1_194_000.0).abs() < 1.0);
        let hot = air(0.0, 40.0 - 15.0);
        assert!(t.available(&drive(&hot, 150.0, 1.0)) < 1_170_000.0);
        // Slow, the installation's limit; between, a straight line.
        assert!((t.available(&drive(&sea, 30.0, 1.0)) - 805_000.0).abs() < 1.0);
        assert!((t.available(&drive(&sea, 70.0, 1.0)) - 999_500.0).abs() < 1.0);
        // High up the thermodynamic limit takes over and falls with pressure.
        let high = air(6000.0, 0.0);
        let p6 = t.available(&drive(&high, 150.0, 1.0));
        assert!(p6 < 1_000_000.0 && p6 > 500_000.0, "{p6}");
        // The lever runs from idle to all of it.
        let e = Engine::Turboprop(t);
        assert!((e.core_target(&drive(&sea, 150.0, 0.0)).0 - 60_000.0).abs() < 1.0);
        let parked = Drive { on_ground: true, ..drive(&sea, 0.0, 0.0) };
        assert!((e.core_target(&parked).0 - 15_000.0).abs() < 1.0, "ground idle on the ground");
        assert!((e.core_target(&drive(&sea, 150.0, 1.0)).0 - 1_194_000.0).abs() < 1.0);
        // Torque at 100 % speed is the power over the speed; no more than
        // the rated torque below it.
        let full = Drive { core: 1_194_000.0, ..drive(&sea, 150.0, 1.0) };
        assert!((e.torque(&full) * rad_per_s(1995.0) - 1_194_000.0).abs() < 1.0);
        let slow = Drive { speed: rad_per_s(1000.0), ..full };
        assert!((e.torque(&slow) - 1_194_000.0 / rad_per_s(1995.0)).abs() < 1e-6);
        assert!((e.jet_thrust(&full) - 1014.0).abs() < 1e-9);
    }

    #[test]
    fn a_governor_turns_the_blades_towards_its_speed_within_their_travel() {
        let g = Governor { rpm: 2000.0, travel: 1.3, gain: 5.0, rate: 0.3, ground_stop: Some(-0.2), cruise: None };
        let set = rad_per_s(2000.0);
        assert_eq!((g.set(0.2), g.set(1.0)), (set, set));
        assert!(g.pitch_rate(1.05 * set, set, 0.5, 0.0) > 0.0, "overspeed coarsens");
        assert!(g.pitch_rate(0.95 * set, set, 0.5, 0.0) < 0.0, "underspeed fines");
        assert_eq!(g.pitch_rate(0.5 * set, set, 0.0, 0.0), 0.0, "on the low pitch stop");
        assert_eq!(g.pitch_rate(1.5 * set, set, 1.3, 0.0), 0.0, "feathered");
        assert!((g.pitch_rate(2.0 * set, set, 0.5, 0.0) - 0.3).abs() < 1e-12, "at most its rate");
        // On the ground at idle the blades go finer, to the ground stop;
        // off it, they come back to the flight stop.
        assert_eq!(g.low_stop(true, 0.0), -0.2);
        assert_eq!(g.low_stop(true, 0.5), 0.0);
        assert_eq!(g.low_stop(false, 0.0), 0.0);
        assert!(g.pitch_rate(0.5 * set, set, -0.1, g.low_stop(true, 0.0)) < 0.0, "fines past the flight stop on the ground");
        assert!(g.pitch_rate(0.5 * set, set, -0.1, 0.0) > 0.0, "back to the flight stop");
    }

    #[test]
    fn one_lever_holds_the_cruise_speed_and_then_raises_it_to_the_rated_one() {
        let g = Governor { rpm: 2700.0, travel: 0.4, gain: 5.0, rate: 0.3, ground_stop: None, cruise: Some([2500.0, 0.9]) };
        for (throttle, rpm) in [(0.0, 2500.0), (0.9, 2500.0), (0.95, 2600.0), (1.0, 2700.0)] {
            assert!((g.set(throttle) - rad_per_s(rpm)).abs() < 1e-9, "{throttle}: {}", g.set(throttle));
        }
    }

    fn rotor() -> Rotor {
        // A 1.93 m propeller of 1.52 m pitch, like a light single's.
        let radius = 0.965;
        let stations = [0.2, 0.45, 0.75, 1.0]
            .iter()
            .zip([0.11, 0.15, 0.125, 0.06])
            .map(|(&x, c): (&f64, f64)| BladeStation {
                radius: x * radius,
                chord: c * radius,
                pitch: (1.524 / (std::f64::consts::TAU * x * radius)).atan(),
            })
            .collect();
        let blade = Section::Subsonic(Subsonic {
            lift_slope: 6.0,
            zero_lift_alpha: -0.05,
            stall_alpha: 0.24,
            negative_stall_alpha: -0.2,
            stall_sharpness: 30.0,
            separation_lag: 3.0,
            drag_min: 0.01,
            drag_min_lift: 0.3,
            drag_rise: 0.01,
            moment: -0.05,
            drag_broadside: 1.98,
            critical_mach: 0.75,
        });
        let p = Propeller {
            hub: DVec3::new(2.0, 0.0, 0.0),
            axis: DVec3::X,
            radius,
            blades: 2,
            direction: 1.0,
            stations,
            section: "blade".into(),
            pitch_offset: 0.0,
            chord_scale: 1.0,
            inertia: 2.0,
            fin_swirl: 1.0,
            governor: None,
            thickness: None,
        };
        Rotor::new(&p, blade).unwrap()
    }

    /// Thrust, torque and induced velocity once the inflow has settled.
    fn settled(r: &Rotor, flow: DVec3, speed: f64) -> (RotorLoads, f64) {
        let a = air(0.0, 0.0);
        let induced = (0..400).fold(0.0, |v, _| {
            let l = r.loads(&a, flow, speed, v, 0.0);
            l.induced_target + (v - l.induced_target) * (-l.induced_rate * 0.004f64).exp()
        });
        (r.loads(&a, flow, speed, induced, 0.0), induced)
    }

    #[test]
    fn a_light_single_propeller_behaves_like_one() {
        let r = rotor();
        // Static at 2300 rev/min: a few kilonewtons for most of 180 hp.
        let w = rad_per_s(2300.0);
        let (still, induced) = settled(&r, DVec3::ZERO, w);
        assert!((1500.0..3200.0).contains(&still.thrust), "static thrust {}", still.thrust);
        assert!((60e3..150e3).contains(&(still.torque * w)), "static power {}", still.torque * w);
        // Momentum theory holds at the settled inflow.
        let ideal = (still.thrust / (2.0 * 1.225 * r.disc_area())).sqrt();
        assert!((induced - ideal).abs() < 0.02 * ideal, "{induced} against {ideal}");

        // In cruise it is an efficient propeller.
        let (w, v) = (rad_per_s(2500.0), 58.0);
        let (cruise, _) = settled(&r, DVec3::new(-v, 0.0, 0.0), w);
        let efficiency = cruise.thrust * v / (cruise.torque * w);
        assert!((0.7..0.92).contains(&efficiency), "efficiency {efficiency}");
        assert!(cruise.thrust < still.thrust);
        // No side loads when the flow is along the shaft.
        assert!(cruise.force.y.abs() < 1e-6 && cruise.moment.z.abs() < 1e-6 && cruise.moment.y.abs() < 1e-6);

        // Fast enough, it windmills: drag, and the air drives the shaft.
        let (dive, _) = settled(&r, DVec3::new(-70.0, 0.0, 0.0), rad_per_s(1000.0));
        assert!(dive.thrust < 0.0 && dive.torque < 0.0, "{dive:?}");
    }

    #[test]
    fn at_an_angle_of_attack_the_thrust_moves_to_the_down_going_blade() {
        // Clockwise from behind, nose up: the right-hand blade goes down
        // into the flow and pulls harder, which yaws the nose left
        // (negative, about the body's z axis, down).
        let r = rotor();
        let alpha = 10f64.to_radians();
        let flow = -DVec3::new(alpha.cos(), 0.0, alpha.sin()) * 35.0;
        let (l, _) = settled(&r, flow, rad_per_s(2400.0));
        assert!(l.moment.z < -5.0, "yawing moment {}", l.moment.z);
        // And the disc is pushed up, the way the flow is turned.
        assert!(l.force.z < -5.0, "normal force {}", l.force.z);
    }
}
