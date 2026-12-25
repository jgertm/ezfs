//! Jet engines: turbojets, with or without an afterburner, here, and
//! turbofans in `turbofan`. Thrust and fuel come from the engine's cycle, at
//! any height, speed and temperature.
//!
//! An aircraft has up to `MAX_JETS` of them, each at its own place and
//! with its own state (`Jet`: its spool's speed and its afterburner), so
//! that one can stop while another runs. They are apart from the shaft
//! engine and propeller of `propulsion`, which such an aircraft lacks.
//!
//! **Cycle.** One spool at steady state, station by station, with the
//! usual numbers (Walsh and Fletcher, "Gas Turbine Performance", 2nd
//! edition, 2004, chapters 3 and 5; Mattingly, "Elements of Gas Turbine
//! Propulsion", 1996, chapter 8):
//!
//! - 2, the compressor's face: the stagnation state of the flight, less
//!   a normal shock ahead of the intake above Mach 1 (Rankine and
//!   Hugoniot; NACA Report 1135, equation 99), less the intake's own
//!   loss, which goes with the square of the flow through it. The loss
//!   of a sharp-lipped intake is worst standing still, where the air
//!   comes round the lips, and falls until Mach 0.5.
//! - 3, its delivery: the work per kilogram, over the inlet's
//!   temperature, goes with the square of the corrected speed n / sqrt
//!   theta up to the design point. Above it the guide vanes and the
//!   blades' loading hold it back: it goes with `overspeed_work`.
//! - 5, behind the turbine: the exhaust temperature. The engine's
//!   control holds it at `exhaust_temperature` at full speed, by the
//!   variable nozzle, and it falls to `idle_temperature` of that at idle.
//! - 4, ahead of the turbine: what station 5 and the compressor's work
//!   make it. The turbine's nozzles are choked, which gives the flow:
//!   W sqrt(T4) / P4 is that of the design point.
//! - 7, the afterburner: up to `reheat_temperature`, with a loss of
//!   pressure.
//! - 9, the exhaust: expanded to the outside pressure, times
//!   `nozzle` for everything that falls short of that.
//!
//! Net thrust is the exhaust's momentum less that of the air taken in.
//! The two act at their own places: the first at the nozzle along the
//! engine, the second at the intake along the flow.
//!
//! **Cold air.** Below an inlet temperature of `cutback_temperature` the
//! fuel control lowers the speed, to hold the corrected speed there.
//!
//! **Spool.** The speed follows the lever with a first-order lag, and
//! the afterburner, which burns only near full speed, with its own.
//! With no fuel the spool runs down to the speed at which the flight
//! turns it, and the engine is a drag.
//!
//! Not modelled: starts and relights (the fuel lights it at once), stalls
//! and flameouts, the exhaust's swirl and its pull on the air about it,
//! and the ejector as a separate nozzle.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::atmosphere::{Air, SEA_LEVEL_PRESSURE, SEA_LEVEL_TEMPERATURE};
pub use crate::turbofan::{Reverser, Turbofan};

/// The most jets an aircraft may have.
pub const MAX_JETS: usize = 4;

/// Specific heats at constant pressure, J/(kg K), and their ratio, of
/// the air, the burnt gas, and the gas in an afterburner; and the lower
/// heating value of kerosene, J/kg (Walsh and Fletcher, chapter 3).
pub(crate) const COLD_CP: f64 = 1004.5;
pub(crate) const HOT_CP: f64 = 1148.0;
const REHEAT_CP: f64 = 1250.0;
pub(crate) const COLD: f64 = 1.4;
pub(crate) const HOT: f64 = 1.333;
pub(crate) const HEAT: f64 = 43.0e6;
/// Of the burner: heat released, and pressure kept.
pub(crate) const BURNER: f64 = 0.98;
pub(crate) const BURNER_PRESSURE: f64 = 0.95;
/// The Mach number at which the intake's loss is that of flight.
pub(crate) const INTAKE_MACH: f64 = 0.5;
/// The afterburner burns above this speed, of full speed.
const REHEAT_SPEED: f64 = 0.95;
/// The spool's speed in a flight with no fuel, of full speed, per unit
/// of Mach number, and the flight's speed that the air through it loses.
const WINDMILL: f64 = 0.3;
const WINDMILL_LOSS: f64 = 0.5;

/// A turbojet: see the top of this file. The design point is full speed
/// without the afterburner on a test bed at sea level.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Turbojet {
    /// kg/s.
    pub airflow: f64,
    pub pressure_ratio: f64,
    /// Behind the turbine, K.
    pub exhaust_temperature: f64,
    pub compressor_efficiency: f64,
    pub turbine_efficiency: f64,
    /// Exponent of the work with the corrected speed above the design
    /// point's: 2 for none of the vanes' effect.
    pub overspeed_work: f64,
    /// Exhaust velocity over that of an ideal expansion.
    pub nozzle: f64,
    /// The intake's loss of stagnation pressure at the design point's
    /// corrected flow, as a fraction: standing still, and in flight.
    pub intake_loss: [f64; 2],
    /// Below this inlet temperature, K, the control lowers the speed.
    #[serde(default)]
    pub cutback_temperature: f64,
    /// Speed at 100 %, rev/min, and at idle, as a fraction of it.
    pub rpm: f64,
    pub idle_speed: f64,
    /// Exhaust temperature at idle over that at full speed.
    pub idle_temperature: f64,
    /// Time constant of the spool, s.
    pub spool_time: f64,
    /// Moment of inertia of the spool, kg m^2, and which way it turns:
    /// +1 clockwise seen from behind.
    pub inertia: f64,
    pub direction: f64,
    #[serde(default)]
    pub reheat: Option<Reheat>,
}

/// An afterburner.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Reheat {
    /// Lever position at which it lights, the full speed of the spool.
    pub from: f64,
    /// Exhaust temperature with all of it burning, K.
    pub temperature: f64,
    /// Fraction of the fuel's heat that it releases.
    pub efficiency: f64,
    /// Fraction of the pressure it loses, all of it burning.
    pub pressure_loss: f64,
    /// Time constant, s.
    pub time: f64,
}

/// Where a jet is on the aircraft, body axes.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Mounted {
    pub intake: DVec3,
    pub nozzle: DVec3,
    /// Unit vector along the engine, the way the thrust goes.
    pub axis: DVec3,
    pub engine: JetEngine,
}

/// The lever's place that asks a turbofan for its reserve too: full thrust
/// when another engine has failed.
pub const RESERVE: f64 = 2.0;

/// The engine of a jet.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JetEngine {
    Turbojet(Turbojet),
    Turbofan(Turbofan),
}

impl JetEngine {
    /// The cycle at a flight Mach number, for a state, with or without fuel.
    pub fn output(&self, air: &Air, mach: f64, jet: &Jet, firing: bool) -> Output {
        match self {
            JetEngine::Turbojet(e) => e.output(air, mach, jet, firing),
            JetEngine::Turbofan(e) => e.output(air, mach, jet, firing),
        }
    }

    /// Where a jet's state heads for with the lever at `lever`, below 0 for
    /// reverse thrust, and how fast, 1/s, in the order of `Jet`'s fields.
    pub fn target(&self, air: &Air, mach: f64, jet: &Jet, lever: f64, firing: bool) -> (Jet, [f64; 3]) {
        match self {
            JetEngine::Turbojet(e) => e.target(air, mach, jet, lever, firing),
            JetEngine::Turbofan(e) => e.target(air, mach, jet, lever, firing),
        }
    }

    /// The lever's farthest place without a limit of time, without the
    /// afterburner.
    pub fn continuous_lever(&self, air: &Air, mach: f64) -> f64 {
        match self {
            JetEngine::Turbojet(e) => e.reheat.map_or(1.0, |r| r.from),
            JetEngine::Turbofan(e) => e.continuous_lever(air, mach),
        }
    }

    /// The state the lever holds in a steady flight.
    pub fn steady(&self, air: &Air, mach: f64, lever: f64, firing: bool) -> Jet {
        // The afterburner lights at the speed that the lever gives, and a
        // reversed fan speeds up when its doors are open.
        let first = self.target(air, mach, &Jet::default(), lever, firing).0;
        self.target(air, mach, &first, lever, firing).0
    }

    /// The angular momentum at a state of the spool that `Jet::speed` is
    /// of, N m s, clockwise seen from behind.
    pub fn momentum(&self, jet: &Jet) -> f64 {
        let (direction, inertia) = match self {
            JetEngine::Turbojet(e) => (e.direction, e.inertia),
            JetEngine::Turbofan(e) => (e.direction, e.inertia),
        };
        direction.signum() * inertia * jet.speed * crate::propulsion::rad_per_s(self.rpm())
    }

    /// What `Jet::speed` is a fraction of, rev/min.
    pub fn rpm(&self) -> f64 {
        match self {
            JetEngine::Turbojet(e) => e.rpm,
            JetEngine::Turbofan(e) => e.rpm,
        }
    }

    /// At idle on the ground, of full speed.
    pub fn idle_speed(&self) -> f64 {
        match self {
            JetEngine::Turbojet(e) => e.idle_speed,
            JetEngine::Turbofan(e) => e.idle_speed,
        }
    }

    /// Whether it has a thrust reverser.
    pub fn reverses(&self) -> bool {
        matches!(self, JetEngine::Turbofan(e) if e.reverser.is_some())
    }

    pub fn reheat(&self) -> Option<Reheat> {
        match self {
            JetEngine::Turbojet(e) => e.reheat,
            JetEngine::Turbofan(_) => None,
        }
    }

    pub fn check(&self) -> Result<(), String> {
        match self {
            JetEngine::Turbojet(e) => e.check(),
            JetEngine::Turbofan(e) => e.check(),
        }
    }
}

/// A jet's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Jet {
    /// Of full speed: a turbofan's is its fan's.
    pub speed: f64,
    /// Of all of the afterburner, 0 to 1.
    pub reheat: f64,
    /// The thrust reverser's doors, 0 closed to 1 open.
    #[serde(default)]
    pub reverse: f64,
}

impl Jet {
    /// This state after `dt` on its way to `target`.
    pub fn towards(&self, target: &Jet, rate: [f64; 3], dt: f64) -> Jet {
        let part = |now: f64, to: f64, rate: f64| now + (to - now) * (1.0 - (-rate * dt).exp());
        Jet {
            speed: part(self.speed, target.speed, rate[0]),
            reheat: part(self.reheat, target.reheat, rate[1]),
            // The doors move at one speed.
            reverse: self.reverse + (target.reverse - self.reverse).clamp(-rate[2] * dt, rate[2] * dt),
        }
    }
}

/// What a jet does at an instant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Output {
    /// Thrust of the exhaust, N, and the air taken in, kg/s. The net
    /// thrust in a flight at V is `gross - airflow V`.
    pub gross: f64,
    pub airflow: f64,
    /// kg/s.
    pub fuel_flow: f64,
    /// Behind the turbine, and in the exhaust, K.
    pub exhaust_temperature: f64,
    pub jet_temperature: f64,
    /// Exhaust velocity, m/s.
    pub jet_velocity: f64,
    /// At the compressor's delivery: the pressure over that outside, and
    /// the temperature, K. Ahead of the turbine, K.
    pub delivery_pressure: f64,
    pub delivery_temperature: f64,
    pub turbine_temperature: f64,
    /// A turbofan's: the part of `airflow` that goes round the core, its
    /// exhaust velocity, m/s, and the core's speed, of its full speed. The
    /// temperature and the velocity of the exhaust above are the core's.
    #[serde(default)]
    pub bypass_flow: f64,
    #[serde(default)]
    pub bypass_velocity: f64,
    #[serde(default)]
    pub core_speed: f64,
    /// How much its fan heats the air, K.
    #[serde(default)]
    pub fan_rise: f64,
    /// How much the gas cools in a turbofan's turbines at the design point, K.
    #[serde(default)]
    pub turbine_drop: f64,
}

/// Stagnation pressure behind a normal shock over that ahead of it.
/// NACA Report 1135, equation 99.
pub fn shock_recovery(mach: f64) -> f64 {
    if mach <= 1.0 {
        return 1.0;
    }
    let m2 = mach * mach;
    (6.0 * m2 / (m2 + 5.0)).powf(3.5) * (6.0 / (7.0 * m2 - 1.0)).powf(2.5)
}

impl Turbojet {
    /// The design point's compressor work over its inlet's enthalpy.
    fn design_rise(&self) -> f64 {
        (self.pressure_ratio.powf((COLD - 1.0) / COLD) - 1.0) / self.compressor_efficiency
    }

    /// The speed the control allows at an inlet temperature, of full speed.
    fn most_speed(&self, inlet: f64) -> f64 {
        if inlet < self.cutback_temperature { (inlet / self.cutback_temperature).sqrt() } else { 1.0 }
    }

    /// The cycle at a flight Mach number, for a state, with or without
    /// fuel.
    pub fn output(&self, air: &Air, mach: f64, jet: &Jet, firing: bool) -> Output {
        let ram = 1.0 + 0.2 * mach * mach;
        let t2 = air.temperature * ram;
        let theta = t2 / SEA_LEVEL_TEMPERATURE;
        let n = jet.speed.max(0.0);
        let corrected = n / theta.sqrt();

        let k = self.design_rise();
        let rise = k * corrected.powf(if corrected < 1.0 { 2.0 } else { self.overspeed_work });
        let ratio = (1.0 + self.compressor_efficiency * rise).powf(COLD / (COLD - 1.0));

        // The exhaust temperature between idle and full speed, and the
        // turbine's inlet from it.
        let idle2 = self.idle_speed * self.idle_speed;
        let x = ((n * n - idle2) / (1.0 - idle2)).clamp(0.0, 1.0);
        let t5 = self.exhaust_temperature * (self.idle_temperature + (1.0 - self.idle_temperature) * x.powf(1.5));
        let turbine_drop = rise * t2 * COLD_CP / HOT_CP;
        let t4 = t5 + turbine_drop;
        let design_t4 = self.exhaust_temperature + k * SEA_LEVEL_TEMPERATURE * COLD_CP / HOT_CP;
        // Corrected flow over the design point's: the turbine is choked.
        let flow = ratio / self.pressure_ratio / (t4 / t2 * SEA_LEVEL_TEMPERATURE / design_t4).sqrt();

        let loss = self.intake_loss[0] + (self.intake_loss[1] - self.intake_loss[0]) * (mach / INTAKE_MACH).clamp(0.0, 1.0);
        let p2 = air.pressure * ram.powf(3.5) * shock_recovery(mach) * (1.0 - loss * flow * flow);
        let airflow = self.airflow * flow * p2 / SEA_LEVEL_PRESSURE / theta.sqrt();
        if !firing {
            let speed = mach * air.speed_of_sound;
            return Output {
                gross: (1.0 - WINDMILL_LOSS) * airflow * speed,
                airflow,
                fuel_flow: 0.0,
                exhaust_temperature: t2,
                jet_temperature: t2,
                jet_velocity: (1.0 - WINDMILL_LOSS) * speed,
                delivery_pressure: p2 * ratio / air.pressure,
                delivery_temperature: t2 * (1.0 + rise),
                turbine_temperature: t2 * (1.0 + rise),
                ..Output::default()
            };
        }

        let burnt = HOT_CP * (t4 - t2 * (1.0 + rise)).max(0.0) / (BURNER * HEAT);
        let p5 = p2 * ratio * BURNER_PRESSURE
            * (1.0 - turbine_drop / (self.turbine_efficiency * t4)).max(0.0).powf(HOT / (HOT - 1.0));
        let (t7, p7, more) = match self.reheat {
            Some(r) if jet.reheat > 0.0 => {
                let t7 = t5 + jet.reheat * (r.temperature - t5);
                (t7, p5 * (1.0 - r.pressure_loss * jet.reheat), REHEAT_CP * (t7 - t5) / (r.efficiency * HEAT))
            }
            _ => (t5, p5, 0.0),
        };
        let expansion = 1.0 - (air.pressure / p7).min(1.0).powf((HOT - 1.0) / HOT);
        let velocity = self.nozzle * (2.0 * HOT_CP * t7 * expansion).sqrt();
        Output {
            gross: airflow * (1.0 + burnt + more) * velocity,
            airflow,
            fuel_flow: airflow * (burnt + more),
            exhaust_temperature: t5,
            jet_temperature: t7,
            jet_velocity: velocity,
            delivery_pressure: p2 * ratio / air.pressure,
            delivery_temperature: t2 * (1.0 + rise),
            turbine_temperature: t4,
            ..Output::default()
        }
    }

    /// Where a jet's state heads for with the lever at `throttle`, and
    /// how fast, 1/s, for the spool and for the afterburner.
    pub fn target(&self, air: &Air, mach: f64, jet: &Jet, throttle: f64, firing: bool) -> (Jet, [f64; 3]) {
        let dry = self.reheat.map_or(1.0, |r| r.from);
        let lever = throttle.clamp(0.0, 1.0);
        let t2 = air.temperature * (1.0 + 0.2 * mach * mach);
        let speed = if firing {
            self.idle_speed + (self.most_speed(t2) - self.idle_speed).max(0.0) * (lever / dry).min(1.0)
        } else {
            (WINDMILL * mach).min(1.0)
        };
        let lit = firing && jet.speed >= REHEAT_SPEED * self.most_speed(t2);
        let reheat = if lit && lever > dry { (lever - dry) / (1.0 - dry) } else { 0.0 };
        (Jet { speed, reheat, reverse: 0.0 }, [1.0 / self.spool_time, self.reheat.map_or(1.0, |r| 1.0 / r.time), 1.0])
    }

    pub fn check(&self) -> Result<(), String> {
        let fraction = |x: f64| (0.0..1.0).contains(&x);
        if self.airflow <= 0.0 || self.pressure_ratio <= 1.0 || self.spool_time <= 0.0 {
            return Err("jet: the airflow and the spool's time must be positive, and the pressure ratio above 1".into());
        }
        if !fraction(self.idle_speed) || self.intake_loss.iter().any(|&l| !fraction(l)) {
            return Err("jet: the idle speed and the intake's loss are fractions".into());
        }
        if self.reheat.is_some_and(|r| !(r.from > 0.0 && r.from < 1.0) || r.time <= 0.0) {
            return Err("jet: the afterburner lights between the ends of the lever's travel".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atmosphere::air;

    const LB: f64 = 4.4482216;
    const KNOT: f64 = 0.514444;
    const POUNDS_PER_HOUR: f64 = 0.45359237 / 3600.0;

    /// General Electric's J85-GE-5, as the T-38A has it.
    fn j85() -> Turbojet {
        Turbojet {
            airflow: 19.96,
            pressure_ratio: 7.0,
            exhaust_temperature: 950.0,
            compressor_efficiency: 0.82,
            turbine_efficiency: 0.88,
            overspeed_work: 0.25,
            nozzle: 0.89,
            intake_loss: [0.15, 0.057],
            cutback_temperature: 255.4,
            rpm: 16500.0,
            idle_speed: 0.48,
            idle_temperature: 0.75,
            spool_time: 1.3,
            inertia: 1.0,
            direction: 1.0,
            reheat: Some(Reheat { from: 0.8, temperature: 1889.0, efficiency: 0.75, pressure_loss: 0.033, time: 0.8 }),
        }
    }

    fn net(e: &Turbojet, a: &Air, mach: f64, throttle: f64) -> (f64, f64) {
        let e = JetEngine::Turbojet(*e);
        let o = e.output(a, mach, &e.steady(a, mach, throttle, true), true);
        ((o.gross - o.airflow * mach * a.speed_of_sound) / LB, o.fuel_flow / POUNDS_PER_HOUR)
    }

    /// T.O. 1T-38A-1 (1967), page 1-3: the ratings on the test bed and in
    /// the aircraft, and the fuel with all of the afterburner.
    #[test]
    fn has_the_ratings_of_the_flight_manual() {
        let e = j85();
        let a = air(0.0, 0.0);
        let bed = Turbojet { intake_loss: [0.0; 2], ..e };
        for (engine, lever, published) in [(bed, 0.8, 2680.0), (bed, 1.0, 3850.0), (e, 0.8, 2050.0), (e, 1.0, 2900.0)] {
            let thrust = net(&engine, &a, 0.0, lever).0;
            assert!((thrust / published - 1.0).abs() < 0.04, "{thrust} lb against {published}");
        }
        for (mach, published) in [(0.0, 7300.0), (1.0, 11400.0)] {
            let fuel = net(&e, &a, mach, 1.0).1;
            assert!((fuel / published - 1.0).abs() < 0.04, "{fuel} lb/h against {published}");
        }
    }

    /// The same, figure A7-3: thrust available at sea level by airspeed
    /// and temperature, and 3.3 % less for each 1,000 ft.
    #[test]
    fn has_the_thrust_available_of_the_flight_manual() {
        let e = j85();
        for (kt, celsius, military, maximum) in [
            (130.0, -10.0, 2280.0, 3345.0),
            (130.0, 10.0, 2095.0, 3095.0),
            (130.0, 30.0, 1855.0, 2795.0),
            (220.0, -10.0, 2262.0, 3480.0),
            (220.0, 10.0, 2065.0, 3175.0),
            (220.0, 30.0, 1810.0, 2835.0),
        ] {
            let a = air(0.0, celsius - 15.0);
            // Equivalent airspeed at sea-level pressure fixes the Mach number.
            let mach = kt * KNOT / 340.294;
            for (lever, published) in [(0.8, military), (1.0, maximum)] {
                let thrust = net(&e, &a, mach, lever).0;
                assert!((thrust / published - 1.0).abs() < 0.04, "{kt} kt, {celsius} C: {thrust} lb against {published}");
            }
        }
        let at = |height: f64| net(&e, &Air { temperature: 288.15, ..air(height, 0.0) }, 0.24, 0.8).0;
        let fall = at(1828.8) / at(0.0);
        assert!((fall - (1.0 - 6.0 * 0.033)).abs() < 0.01, "{fall} of the thrust at 6,000 ft");
    }

    #[test]
    fn a_normal_shock_loses_what_the_tables_say() {
        // NACA Report 1135, table II.
        for (mach, ratio) in [(1.0, 1.0), (1.2, 0.9928), (1.5, 0.9298), (2.0, 0.7209)] {
            assert!((shock_recovery(mach) - ratio).abs() < 1e-4, "Mach {mach}: {}", shock_recovery(mach));
        }
    }

    #[test]
    fn spools_up_lights_its_afterburner_and_stops() {
        let e = JetEngine::Turbojet(j85());
        let a = air(0.0, 0.0);
        let run = |mut jet: Jet, mach: f64, throttle: f64, firing: bool, seconds: f64| {
            let mut lit = None;
            for i in 0..(seconds * 250.0) as usize {
                let (to, rate) = e.target(&a, mach, &jet, throttle, firing);
                jet = jet.towards(&to, rate, 1.0 / 250.0);
                if jet.reheat > 0.01 && lit.is_none() {
                    lit = Some(i as f64 / 250.0);
                }
            }
            (jet, lit)
        };
        let idle = e.steady(&a, 0.0, 0.0, true);
        assert_eq!(idle, Jet { speed: 0.48, ..Jet::default() });
        let (jet, lit) = run(idle, 0.0, 1.0, true, 12.0);
        assert!((jet.speed - 1.0).abs() < 1e-3 && (jet.reheat - 1.0).abs() < 1e-3, "{jet:?}");
        assert!((2.0..5.0).contains(&lit.expect("the afterburner lights")), "lit after {lit:?} s");
        // No fuel: it windmills, and holds the aircraft back.
        let (jet, _) = run(jet, 0.5, 1.0, false, 20.0);
        let o = e.output(&a, 0.5, &jet, false);
        assert!((jet.speed - 0.15).abs() < 1e-3 && jet.reheat < 1e-3 && o.fuel_flow == 0.0);
        let drag = o.airflow * 0.5 * a.speed_of_sound - o.gross;
        assert!((10.0..400.0).contains(&(drag / LB)), "{} lb of drag", drag / LB);
    }

    #[test]
    fn cold_air_at_the_inlet_lowers_the_speed() {
        let e = JetEngine::Turbojet(j85());
        let tropopause = air(11000.0, 0.0);
        let slow = e.steady(&tropopause, 0.5, 0.8, true).speed;
        assert!((slow - (216.65f64 * 1.05 / 255.4).sqrt()).abs() < 1e-3, "{slow}");
        assert_eq!(e.steady(&tropopause, 1.2, 0.8, true).speed, 1.0);
        // The afterburner lights at the lower speed as well.
        assert!(e.steady(&tropopause, 0.5, 1.0, true).reheat > 0.99);
    }

    /// Every output is finite over the envelope, and more lever never
    /// gives less thrust.
    #[test]
    fn thrust_grows_with_the_lever_everywhere() {
        let e = j85();
        for height in [0.0, 5000.0, 11000.0, 17000.0] {
            let a = air(height, 0.0);
            for m in 0..=16 {
                let mach = m as f64 * 0.1;
                let thrusts: Vec<f64> = (0..=20).map(|k| net(&e, &a, mach, k as f64 * 0.05).0).collect();
                assert!(thrusts.iter().all(|t| t.is_finite()), "{thrusts:?}");
                assert!(thrusts.windows(2).all(|w| w[1] >= w[0] - 1.0), "{height} m, Mach {mach}: {thrusts:?}");
            }
        }
    }
}
