//! Turbofans with separate exhausts: thrust and fuel from the engine's
//! cycle, at any height, speed and temperature.
//!
//! The fan turns with the low-pressure turbine, and the core has a spool
//! of its own. The pilot and the engine's control set the fan's speed,
//! which gives the thrust, and the core follows. So `Jet::speed` is the
//! fan's (N1).
//!
//! **Matching.** The design point is the rated thrust on a test bed at sea
//! level. Away from it the components are matched as in Mattingly,
//! "Elements of Gas Turbine Propulsion", 1996, chapter 8, and Walsh and
//! Fletcher, "Gas Turbine Performance", 2nd edition, 2004, chapter 7:
//!
//! - The fan's work per kilogram, over the inlet's temperature, goes with
//!   the square of its corrected speed.
//! - The bypass stream is what the fan's nozzle lets through at that
//!   pressure. In fast flight the nozzle chokes, and more air goes round
//!   the core.
//! - Both turbines' nozzles are choked. So the core compressor's work, over
//!   the inlet's temperature, goes with the temperature ahead of the
//!   turbine, over the same, and the core's flow with its pressure over
//!   the root of that temperature.
//! - The low-pressure turbine gives the fan its work.
//! - The core's nozzle lets the core's flow through. One temperature ahead
//!   of the turbine does that: `output` looks for it.
//!
//! The booster stages behind the fan's root count with the core compressor,
//! and each component keeps its efficiency at every speed.
//!
//! **Ratings.** The control holds a corrected speed of the fan, so the
//! thrust is flat below `flat_temperature`. Above it the temperature ahead
//! of the turbine is held instead, and the corrected speed falls as the
//! inlet's temperature rises.
//!
//! **Reverser.** Doors in the fan's duct turn the bypass stream forward.
//! The core's exhaust still goes aft. A lever below zero asks for it, and
//! the fan stays at idle while the doors move.
//!
//! Not modelled: bleed air and the generators' load, starts and relights,
//! surge, and a higher idle for the approach or with the anti-ice on.

use serde::{Deserialize, Serialize};

use crate::atmosphere::{Air, SEA_LEVEL_PRESSURE, SEA_LEVEL_TEMPERATURE};
use crate::jet::{BURNER, BURNER_PRESSURE, COLD, COLD_CP, HEAT, HOT, HOT_CP, INTAKE_MACH, Jet, Output, shock_recovery};

/// The fan's speed in a flight with no fuel, of full speed, per unit of
/// Mach number, and the flight's speed that the air through it loses:
/// estimates.
const WINDMILL: f64 = 0.45;
const WINDMILL_LOSS: f64 = 0.3;
/// The doors are open or closed for the control when they are this near.
const DOORS: f64 = 0.05;

/// A turbofan: see the top of this file.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turbofan {
    /// Through the fan, kg/s, and how much goes round the core for each
    /// kilogram through it.
    pub airflow: f64,
    pub bypass_ratio: f64,
    /// At the core compressor's delivery, and behind the fan.
    pub pressure_ratio: f64,
    pub fan_pressure_ratio: f64,
    /// Behind the last turbine, K.
    pub exhaust_temperature: f64,
    pub compressor_efficiency: f64,
    pub fan_efficiency: f64,
    pub turbine_efficiency: f64,
    /// Exhaust velocity over that of an ideal expansion.
    pub nozzle: f64,
    /// The intake's loss of stagnation pressure: standing still, and in flight.
    pub intake_loss: [f64; 2],
    /// The fan's speed at 100 %, rev/min, and both spools' at the design
    /// point, as fractions of their 100 %.
    pub rpm: f64,
    pub design_speeds: [f64; 2],
    /// The fan's highest corrected speed, over the design point's: at sea
    /// level, and at the pressure of 11 km.
    pub rating: [f64; 2],
    /// The highest inlet temperature with that rating, K.
    pub flat_temperature: f64,
    /// The fan's highest speed when another engine has failed, over that
    /// with all of them: the reserve take-off thrust.
    #[serde(default = "one")]
    pub reserve: f64,
    /// The fan's highest speed without a limit of time, over that of the
    /// take-off, which has five minutes: the maximum continuous thrust.
    #[serde(default = "one")]
    pub continuous: f64,
    /// The fan's idle speed on the ground, of 100 %.
    pub idle_speed: f64,
    /// Time constant of the fan's speed, s: near full speed, and at idle.
    pub spool_times: [f64; 2],
    /// Moment of inertia of the fan's spool, kg m^2, and which way it turns:
    /// +1 clockwise seen from behind.
    pub inertia: f64,
    pub direction: f64,
    #[serde(default)]
    pub reverser: Option<Reverser>,
}

fn one() -> f64 {
    1.0
}

/// A thrust reverser in the fan's duct.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reverser {
    /// The forward part of the turned stream's momentum.
    pub effect: f64,
    /// The highest fan speed with the doors open, of 100 %.
    pub speed: f64,
    /// Seconds the doors take.
    pub time: f64,
}

/// Flow through a nozzle or a fixed area for each unit of stagnation
/// pressure and of area, times the root of the stagnation temperature,
/// without the gas constant: it stops growing where the flow is sonic.
fn passes(ratio: f64, gamma: f64) -> f64 {
    let critical = (0.5 * (gamma + 1.0)).powf(gamma / (gamma - 1.0));
    let m2 = (ratio.clamp(1.0, critical).powf((gamma - 1.0) / gamma) - 1.0) * 2.0 / (gamma - 1.0);
    m2.sqrt() * (1.0 + 0.5 * (gamma - 1.0) * m2).powf(-0.5 * (gamma + 1.0) / (gamma - 1.0))
}

/// The velocity of an ideal expansion from a temperature and a pressure ratio.
fn expands(temperature: f64, ratio: f64, cp: f64, gamma: f64) -> f64 {
    (2.0 * cp * temperature * (1.0 - ratio.max(1.0).powf((1.0 - gamma) / gamma))).sqrt()
}

/// The core at a temperature ahead of the turbine. Temperatures are over
/// the inlet's, pressures over that at the inlet.
#[derive(Clone, Copy)]
struct Core {
    t4: f64,
    rise: f64,
    ratio: f64,
    /// Corrected flow over the design point's.
    flow: f64,
    t5: f64,
    p5: f64,
}

/// `HOT_CP` over `COLD_CP`, upside down: a rise of the air's temperature as
/// a fall of the gas's.
const FALL: f64 = COLD_CP / HOT_CP;

impl Turbofan {
    /// The design point's work over the inlet's enthalpy: the core
    /// compressor's and the fan's.
    fn design_rises(&self) -> [f64; 2] {
        let rise = |ratio: f64, efficiency: f64| (ratio.powf((COLD - 1.0) / COLD) - 1.0) / efficiency;
        [rise(self.pressure_ratio, self.compressor_efficiency), rise(self.fan_pressure_ratio, self.fan_efficiency)]
    }

    /// The bypass stream's corrected flow, without its size.
    fn round(&self, fan_rise: f64, ram: f64) -> f64 {
        let ratio = (1.0 + self.fan_efficiency * fan_rise).powf(COLD / (COLD - 1.0));
        ratio / (1.0 + fan_rise).sqrt() * passes(ratio * ram, COLD)
    }

    fn core(&self, t4: f64, design: f64, rises: [f64; 2], fan_rise: f64, bypass_flow: f64) -> Core {
        let x = t4 / design;
        let rise = rises[0] * x;
        let ratio = (1.0 + self.compressor_efficiency * rise).powf(COLD / (COLD - 1.0));
        let flow = ratio / self.pressure_ratio / x.sqrt();
        let bypass = self.bypass_ratio * bypass_flow / flow;
        let fall = FALL * (rise + bypass * fan_rise);
        let left = (1.0 - fall / (self.turbine_efficiency * t4)).max(0.0);
        Core { t4, rise, ratio, flow, t5: t4 - fall, p5: ratio * BURNER_PRESSURE * left.powf(HOT / (HOT - 1.0)) }
    }

    /// The cycle at a flight Mach number, for a state, with or without fuel.
    pub fn output(&self, air: &Air, mach: f64, jet: &Jet, firing: bool) -> Output {
        let heated = 1.0 + 0.2 * mach * mach;
        let t2 = air.temperature * heated;
        let theta = t2 / SEA_LEVEL_TEMPERATURE;
        let loss = self.intake_loss[0] + (self.intake_loss[1] - self.intake_loss[0]) * (mach / INTAKE_MACH).clamp(0.0, 1.0);
        let ram = heated.powf(3.5) * shock_recovery(mach) * (1.0 - loss);
        let size = self.airflow / (1.0 + self.bypass_ratio) * ram * air.pressure / SEA_LEVEL_PRESSURE / theta.sqrt();
        let rises = self.design_rises();
        let design_round = self.round(rises[1], 1.0);
        let speed = mach * air.speed_of_sound;
        if !firing {
            let airflow = size * self.bypass_ratio * self.round(0.0, ram) / design_round;
            return Output {
                gross: (1.0 - WINDMILL_LOSS) * airflow * speed,
                airflow,
                exhaust_temperature: t2,
                jet_temperature: t2,
                jet_velocity: (1.0 - WINDMILL_LOSS) * speed,
                delivery_pressure: ram,
                delivery_temperature: t2,
                turbine_temperature: t2,
                ..Output::default()
            };
        }

        let corrected = jet.speed.max(0.0) / self.design_speeds[0] / theta.sqrt();
        let fan_rise = rises[1] * corrected * corrected;
        let bypass_flow = self.round(fan_rise, ram) / design_round;
        let design = self.exhaust_temperature / SEA_LEVEL_TEMPERATURE + FALL * (rises[0] + self.bypass_ratio * rises[1]);
        let nozzle = |c: &Core, ram: f64| c.p5 / c.t5.sqrt() * passes(c.p5 * ram, HOT);
        let area = 1.0 / nozzle(&self.core(design, design, rises, rises[1], 1.0), 1.0);
        // What the nozzle passes over what the core sends it grows with the
        // temperature ahead of the turbine: regula falsi, the Illinois way.
        let core = |t4: f64| self.core(t4, design, rises, fan_rise, bypass_flow);
        let excess = |c: &Core| if c.t5 > 0.0 { nozzle(c, ram) * area / c.flow - 1.0 } else { -1.0 };
        let (mut low, mut high) = ((1.05, excess(&core(1.05))), (2.0 * design, excess(&core(2.0 * design))));
        let mut found = high.0;
        for _ in 0..40 {
            found = if high.1 > low.1 { low.0 + (high.0 - low.0) * (-low.1 / (high.1 - low.1)).clamp(0.02, 0.98) } else { 0.5 * (low.0 + high.0) };
            let e = excess(&core(found));
            if e.abs() < 1e-6 || high.0 - low.0 < 1e-9 {
                break;
            }
            if e > 0.0 {
                high = (found, e);
                low.1 *= 0.5;
            } else {
                low = (found, e);
                high.1 *= 0.5;
            }
        }
        let c = core(found);

        let through = size * c.flow;
        let round = size * self.bypass_ratio * bypass_flow;
        let burnt = HOT_CP * t2 * (c.t4 - 1.0 - c.rise).max(0.0) / (BURNER * HEAT);
        let hot = self.nozzle * expands(c.t5 * t2, c.p5 * ram, HOT_CP, HOT);
        let fan_ratio = (1.0 + self.fan_efficiency * fan_rise).powf(COLD / (COLD - 1.0));
        let cold = self.nozzle * expands((1.0 + fan_rise) * t2, fan_ratio * ram, COLD_CP, COLD);
        let forward = self.reverser.map_or(1.0, |r| 1.0 - jet.reverse * (1.0 + r.effect));
        Output {
            gross: through * (1.0 + burnt) * hot + round * cold * forward,
            airflow: through + round,
            fuel_flow: through * burnt,
            // Behind the turbine of the core compressor, where the gauge is.
            exhaust_temperature: (c.t4 - FALL * c.rise) * t2,
            jet_temperature: c.t5 * t2,
            jet_velocity: hot,
            delivery_pressure: c.ratio * ram,
            delivery_temperature: t2 * (1.0 + c.rise),
            turbine_temperature: c.t4 * t2,
            bypass_flow: round,
            bypass_velocity: cold,
            turbine_drop: FALL * (rises[0] + self.bypass_ratio * rises[1]) * SEA_LEVEL_TEMPERATURE,
            core_speed: self.design_speeds[1] * (c.rise / rises[0] * theta).sqrt(),
            fan_rise: fan_rise * t2,
        }
    }

    /// The fan's highest speed, of 100 %.
    fn most_speed(&self, air: &Air, t2: f64) -> f64 {
        /// The pressure at 11 km, over that at sea level (ISO 2533).
        const HIGH: f64 = 0.2234;
        let low = ((1.0 - air.pressure / SEA_LEVEL_PRESSURE) / (1.0 - HIGH)).clamp(0.0, 1.0);
        let corrected = self.rating[0] + (self.rating[1] - self.rating[0]) * low;
        self.design_speeds[0] * corrected * (self.flat_temperature / t2).min(1.0) * (t2 / SEA_LEVEL_TEMPERATURE).sqrt()
    }

    /// The lever's place for the maximum continuous thrust.
    pub fn continuous_lever(&self, air: &Air, mach: f64) -> f64 {
        let most = self.most_speed(air, air.temperature * (1.0 + 0.2 * mach * mach));
        let idle = self.idle_speed.hypot((WINDMILL * mach).min(1.0)).min(most);
        ((self.continuous * most - idle) / (most - idle).max(1e-6)).clamp(0.0, 1.0)
    }

    /// Where a jet's state heads for with the lever at `lever`, 0 to 1, or
    /// below 0 for reverse thrust, and how fast, 1/s: the fan, nothing, and
    /// the reverser's doors.
    pub fn target(&self, air: &Air, mach: f64, jet: &Jet, lever: f64, firing: bool) -> (Jet, [f64; 3]) {
        let t2 = air.temperature * (1.0 + 0.2 * mach * mach);
        let turned = (WINDMILL * mach).min(1.0);
        let doors = if lever < 0.0 && self.reverser.is_some() { 1.0 } else { 0.0 };
        let most = match self.reverser {
            Some(r) if doors > 0.0 => r.speed.min(self.most_speed(air, t2)),
            _ if lever > 1.0 => self.most_speed(air, t2) * self.reserve,
            _ => self.most_speed(air, t2),
        };
        // The flight helps to turn the fan at idle.
        let idle = self.idle_speed.hypot(turned).min(most);
        let asked = if (jet.reverse - doors).abs() > DOORS || (doors == 0.0 && lever < 0.0) { 0.0 } else { lever.abs().min(1.0) };
        let speed = if firing { idle + (most - idle) * asked } else { turned };
        let x = ((jet.speed - self.idle_speed) / (1.0 - self.idle_speed)).clamp(0.0, 1.0);
        let time = self.spool_times[1] + (self.spool_times[0] - self.spool_times[1]) * x;
        (Jet { speed, reheat: 0.0, reverse: doors }, [1.0 / time, 1.0, self.reverser.map_or(1.0, |r| 1.0 / r.time)])
    }

    pub fn check(&self) -> Result<(), String> {
        let fraction = |x: f64| (0.0..1.0).contains(&x);
        if self.airflow <= 0.0 || self.bypass_ratio <= 0.0 || self.pressure_ratio <= self.fan_pressure_ratio || self.fan_pressure_ratio <= 1.0 {
            return Err("turbofan: the flows must be positive, and the pressure ratios above 1, the core's the higher".into());
        }
        if !fraction(self.idle_speed) || self.intake_loss.iter().any(|&l| !fraction(l)) {
            return Err("turbofan: the idle speed and the intake's loss are fractions".into());
        }
        if self.spool_times.iter().any(|&t| t <= 0.0) || self.reverser.is_some_and(|r| r.time <= 0.0) {
            return Err("turbofan: the spool's and the reverser's times must be positive".into());
        }
        if !(0.5..=1.0).contains(&self.continuous) {
            return Err("turbofan: the continuous speed must be a part of the take-off's".into());
        }
        if self.reserve < 1.0 {
            return Err("turbofan: the reserve must not be below 1".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atmosphere::air;
    use crate::jet::RESERVE;

    /// CFM International's CFM56-7B26, as the Boeing 737-800 has it. Its
    /// component efficiencies are fitted to the figures below.
    fn cfm56() -> Turbofan {
        Turbofan {
            airflow: 353.4,
            bypass_ratio: 5.1,
            pressure_ratio: 27.6,
            fan_pressure_ratio: 1.705,
            exhaust_temperature: 905.0,
            compressor_efficiency: 0.797,
            fan_efficiency: 0.89,
            turbine_efficiency: 0.883,
            nozzle: 0.985,
            intake_loss: [0.005, 0.005],
            rpm: 5175.0,
            design_speeds: [1.0, 0.96],
            rating: [1.0, 1.06],
            flat_temperature: 303.15,
            reserve: 1.0,
            continuous: 0.9935,
            idle_speed: 0.21,
            spool_times: [1.0, 2.2],
            inertia: 60.0,
            direction: 1.0,
            reverser: Some(Reverser { effect: 0.4, speed: 0.85, time: 2.0 }),
        }
    }

    /// General Electric's CF34-8C5B1, as the CRJ-700 has it. Its component
    /// efficiencies and pressures are fitted to the figures below.
    fn cf34() -> Turbofan {
        Turbofan {
            airflow: 185.0,
            bypass_ratio: 5.13,
            pressure_ratio: 22.08,
            fan_pressure_ratio: 1.564,
            exhaust_temperature: 902.5,
            compressor_efficiency: 0.8152,
            fan_efficiency: 0.8783,
            turbine_efficiency: 0.8658,
            rpm: 7030.0,
            reserve: 1.034,
            continuous: 1.0,
            idle_speed: 0.23,
            inertia: 15.0,
            ..cfm56()
        }
    }

    fn net(e: &Turbofan, a: &Air, mach: f64, speed: f64) -> (f64, Output) {
        let o = e.output(a, mach, &Jet { speed, ..Jet::default() }, true);
        (o.gross - o.airflow * mach * a.speed_of_sound, o)
    }

    /// The fan speed and the output that give a net thrust.
    fn giving(e: &Turbofan, a: &Air, mach: f64, thrust: f64) -> (f64, Output) {
        let (low, high) = (0..40).fold((0.1, 1.2), |(low, high), _| {
            let mid = 0.5 * (low + high);
            if net(e, a, mach, mid).0 < thrust { (mid, high) } else { (low, mid) }
        });
        (0.5 * (low + high), net(e, a, mach, high).1)
    }

    /// The rated thrust: UK CAA type certificate data sheets UK.TC.E.00104
    /// and UK.TC.E.00119 (the normal take-off thrust).
    /// The fuel at the four settings of the landing and take-off cycle:
    /// ICAO Aircraft Engine Emissions Databank, 8CM051 and 8GE112.
    #[test]
    fn has_the_thrust_and_the_fuel_flow_of_its_certification() {
        let a = air(0.0, 0.0);
        for (e, rated, fuels) in [(cfm56(), 116_990.0, [1.221, 0.999, 0.338, 0.113]), (cf34(), 56_360.0, [0.606, 0.497, 0.171, 0.063])] {
            let thrust = net(&e, &a, 0.0, 1.0).0;
            assert!((thrust / rated - 1.0).abs() < 0.02, "{thrust} N");
            for (part, published) in [1.0, 0.85, 0.30, 0.07].into_iter().zip(fuels) {
                let fuel = giving(&e, &a, 0.0, part * rated).1.fuel_flow;
                assert!((fuel / published - 1.0).abs() < 0.05, "{part}: {fuel} kg/s against {published}");
            }
        }
    }

    /// UK.TC.E.00119: 61.34 kN for a CF34-8C5B1 when the other engine fails.
    #[test]
    fn gives_its_reserve_when_another_fails() {
        let (e, a) = (cf34(), air(0.0, 0.0));
        let thrust = net(&e, &a, 0.0, e.target(&a, 0.0, &Jet::default(), RESERVE, true).0.speed).0;
        assert!((thrust / 61_340.0 - 1.0).abs() < 0.01, "{thrust} N");
    }

    /// UK.TC.E.00104, 6: 11,521 daN for a CFM56-7B26 without a limit of time.
    #[test]
    fn has_its_continuous_thrust() {
        let (e, a) = (cfm56(), air(0.0, 0.0));
        let lever = e.continuous_lever(&a, 0.0);
        let thrust = net(&e, &a, 0.0, e.target(&a, 0.0, &Jet::default(), lever, true).0.speed).0;
        assert!((thrust / net(&e, &a, 0.0, 1.0).0 / (115_210.0 / 116_990.0) - 1.0).abs() < 0.002, "{thrust} N at {lever}");
    }

    /// The cruise thrust of the same databank's engine list, 24,376 N at
    /// Mach 0.8 and 35,000 ft, is within its climb rating. Drela, AIAA
    /// 2011-3970, has the engine's bypass ratio there.
    #[test]
    fn has_its_cruise_thrust() {
        let e = cfm56();
        let a = air(10668.0, 0.0);
        let most = e.most_speed(&a, a.temperature * 1.128);
        let (thrust, o) = net(&e, &a, 0.8, most);
        assert!((24_376.0..29_000.0).contains(&thrust), "{thrust} N");
        assert!(((o.bypass_flow / (o.airflow - o.bypass_flow)) / 5.1 - 1.0).abs() < 0.1);
    }

    #[test]
    fn its_thrust_is_flat_until_the_day_is_hot() {
        let e = cfm56();
        let at = |celsius: f64| {
            let a = air(0.0, celsius - 15.0);
            net(&e, &a, 0.0, e.target(&a, 0.0, &Jet::default(), 1.0, true).0.speed).0
        };
        assert!((at(29.0) / at(0.0) - 1.0).abs() < 0.01, "{} and {}", at(0.0), at(29.0));
        assert!((0.8..0.93).contains(&(at(45.0) / at(15.0))), "{}", at(45.0) / at(15.0));
    }

    fn run(e: &Turbofan, a: &Air, mut jet: Jet, lever: f64, seconds: f64, until: impl Fn(&Jet) -> bool) -> (Jet, f64) {
        for i in 0..(seconds * 250.0) as usize {
            if until(&jet) {
                return (jet, i as f64 / 250.0);
            }
            let (to, rate) = e.target(a, 0.2, &jet, lever, true);
            jet = jet.towards(&to, rate, 1.0 / 250.0);
        }
        (jet, seconds)
    }

    /// 14 CFR 25.119 gives a transport 8 s from idle to the thrust of a
    /// go-around, and 14 CFR 33.73 an engine 5 s from its flight idle.
    #[test]
    fn spools_up_and_reverses() {
        let e = cfm56();
        let a = air(0.0, 0.0);
        let idle = e.target(&a, 0.2, &Jet::default(), 0.0, true).0;
        let full = 0.95 * net(&e, &a, 0.2, e.target(&a, 0.2, &idle, 1.0, true).0.speed).0;
        let (jet, time) = run(&e, &a, idle, 1.0, 15.0, |j| net(&e, &a, 0.2, j.speed).0 > full);
        assert!((4.0..8.0).contains(&time), "{time} s");
        // The doors do not open before the fan's thrust has gone, and the
        // fan does not speed up before they are open.
        let (open, _) = run(&e, &a, idle, -1.0, 15.0, |_| false);
        assert!(open.reverse > 0.99 && (open.speed - 0.85).abs() < 0.02, "{open:?}");
        let o = e.output(&a, 0.2, &open, true);
        let back = o.airflow * 0.2 * a.speed_of_sound - o.gross;
        assert!((0.2..0.6).contains(&(back / 116_990.0)), "{back} N backwards");
        let (closed, _) = run(&e, &a, jet, 0.0, 30.0, |_| false);
        assert!((closed.speed - idle.speed).abs() < 0.01 && closed.reverse < 0.01);
    }

    #[test]
    fn thrust_grows_with_the_lever_everywhere() {
        let e = cfm56();
        for height in [0.0, 5000.0, 11000.0, 13000.0] {
            let a = air(height, 0.0);
            for m in 0..=10 {
                let mach = m as f64 * 0.1;
                let at = |k: usize| net(&e, &a, mach, e.target(&a, mach, &Jet::default(), k as f64 * 0.05, true).0.speed);
                let runs: Vec<(f64, Output)> = (0..=20).map(at).collect();
                assert!(runs.iter().all(|(t, o)| t.is_finite() && o.fuel_flow > 0.0), "{height} m, Mach {mach}: {runs:?}");
                assert!(runs.windows(2).all(|w| w[1].0 >= w[0].0 - 1.0), "{height} m, Mach {mach}: {runs:?}");
            }
        }
    }
}
