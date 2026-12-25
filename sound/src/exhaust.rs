//! The engine's exhaust.
//!
//! A turbine's (`Turbine`), as two broadband sources:
//!
//! - **Core noise**, the combustor's low-frequency rumble carried out
//!   through the turbine and nozzle: the interim method of Huff, Clark and
//!   Dorsch, "Interim Prediction Method for Low Frequency Core Engine
//!   Noise", NASA TM X-71627 (1974), which recommends Motsinger's
//!   equation (their eq. 9), OAPWL = 56.5 + 10 log10[ m_a ((T4 - T3)
//!   (P3/P0)(T0/T3))^2 ] dB re 1e-13 W, m_a in lbm/s and temperatures in
//!   degrees Rankine; its directivity, their Fig. 1 (`CORE_DIRECTIVITY`);
//!   and the peak of its spectrum at 400 Hz, which they recommend for
//!   hydrocarbon fuels.
//! - **Jet mixing noise**: Stone, "An Improved Method for Predicting the
//!   Effects of Flight on Jet Mixing Noise", NASA TM-79155 (1979): the
//!   level at 90 degrees, eq. (6), with the flight's effective velocity,
//!   eq. (6b), and the convective factor of the directivity, eq. (5).
//!
//! A turbojet's (`Jet`), as the same two sources. The simulation gives the
//! state of its cycle, and its afterburner makes the jet hotter and faster.
//! Jets add as powers do. NASA TP-3053 (1991) has the levels of a J85 around
//! it, which //sound:synth_test compares.
//!
//! A turbofan's are its core and two jets. The core's jet mixes with the
//! bypass stream, which takes the place of the flight for it. The bypass
//! stream mixes with the air outside, and is as cold as that. Both are
//! simplifications of Stone's method for coaxial jets. TM X-71627 has no loss
//! in the turbine, which a turbofan's many stages make large: its core has
//! the level of L. S. Hultgren, NASA/TM-20220008026 (2022), equations (B 4a)
//! with the constant of the SAE's method and (B 4b).
//!
//! A piston engine's (`Piston`), as tones at the orders of its cycle, two
//! turns of the crankshaft: each cylinder's blowdown is a pulse of exhaust
//! gas leaving the pipe, which radiates as a simple source of that volume
//! velocity, p = rho0 omega Q / (4 pi r) (Kinsler, Frey et al.,
//! Fundamentals of Acoustics, 4th ed. 2000, sec. 7.2). The pulse is a sharp
//! rise and an exponential fall, t exp(-t / tau), whose spectrum is
//! 1 / (1 + (omega tau)^2). Cylinders all alike would leave only the
//! firing frequency and its harmonics; they are not alike (their pipes
//! differ in length and place), and recordings have every order of the
//! cycle. How strong each is, is `Piston::orders`, fitted to recordings
//! (assets/aircraft/*/recordings.toml). The orders of a train of N unequal
//! pulses would repeat after N; pulses that differ in shape as well lose
//! that pattern as the frequency rises. Which few orders stand out of the
//! rest makes the engine's note: with all of them alike it has none.
//! The gas makes noise as well, and no two cycles burn alike
//! (`Piston::noise`, `Piston::roughness`, `synth`). At full power the noise
//! does not pulse with the firing: in recordings of the F4U and the 172 its
//! envelope has a twentieth to a tenth of its mean at that frequency; at
//! idle it does (`PULSING`). The pulse's length and the muffler's loss are
//! estimates.

use crate::model::{Band, Inputs, Tone};

/// A turbojet, or the core of a turbofan, at an instant, as `sim::jet::Output` has it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Jet {
    /// Its nozzle, from the propeller's hub, body axes, m.
    pub nozzle: [f64; 3],
    /// The spool's speed as a fraction of 100 %; 0 for no engine.
    pub speed: f64,
    /// The thrust of the exhaust, N, its velocity, m/s, and its stagnation
    /// temperature, K.
    pub thrust: f64,
    pub velocity: f64,
    pub temperature: f64,
    /// The air that goes through the burner, kg/s.
    pub flow: f64,
    /// The compressor's delivery pressure over that outside, its delivery
    /// temperature, K, and how much hotter the burner makes the gas, K.
    pub delivery_pressure: f64,
    pub delivery_temperature: f64,
    pub rise: f64,
    /// A turbofan's stream round the core, kg/s and m/s; 0 for a turbojet.
    pub bypass_flow: f64,
    pub bypass_velocity: f64,
    /// How much the gas cools in its turbines at the design point, K.
    pub turbine_drop: f64,
    /// How much a turbofan's fan heats the air, K, and its core's speed as a
    /// fraction of 100 %.
    pub fan_rise: f64,
    pub core_speed: f64,
}

/// The most jets an aircraft may have, and the numbers of one.
pub const JETS: usize = 4;
pub const JET_WORDS: usize = 16;

impl Jet {
    pub fn words(&self) -> [f64; JET_WORDS] {
        let [x, y, z] = self.nozzle;
        [x, y, z, self.speed, self.thrust, self.velocity, self.temperature, self.flow, self.delivery_pressure, self.delivery_temperature, self.rise, self.bypass_flow, self.bypass_velocity, self.turbine_drop, self.fan_rise, self.core_speed]
    }

    pub fn from_words(w: &[f64]) -> Jet {
        Jet {
            nozzle: [w[0], w[1], w[2]],
            speed: w[3],
            thrust: w[4],
            velocity: w[5],
            temperature: w[6],
            flow: w[7],
            delivery_pressure: w[8],
            delivery_temperature: w[9],
            rise: w[10],
            bypass_flow: w[11],
            bypass_velocity: w[12],
            turbine_drop: w[13],
            fan_rise: w[14],
            core_speed: w[15],
        }
    }
}

/// A turbine engine's exhaust.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turbine {
    /// Core mass flow at 100 % gas generator speed, kg/s.
    pub mass_flow: f64,
    /// Compressor pressure ratio at 100 %.
    pub pressure_ratio: f64,
    /// The combustor's temperature rise T4 - T3 at the rated power, K.
    pub temperature_rise: f64,
    /// The exhaust's temperature, K, and its nozzles' area, m^2.
    pub jet_temperature: f64,
    pub nozzle_area: f64,
    /// The exhaust's jet thrust at the rated power, N.
    pub jet_thrust: f64,
}

/// What an idling engine repeats every cycle. Each cylinder has its own weak
/// or late pulse, always the same one: in recordings of two F4Us the strong
/// orders keep their level and their phase to a few per cent, and their
/// phases make the rhythm, as much as their levels do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rhythm {
    /// The orders in place of `Piston::orders`, with their phases.
    pub orders: Orders,
    /// How far the noise swells at the orders from the first, over its mean.
    pub swells: [Tone; SWELLS],
    /// The noise that swells, if not as at power, and one that does not: the
    /// rumble of the airframe the engine shakes. Their `rms` is over that of
    /// the orders; 0 for none.
    pub hiss: Band,
    pub rumble: Band,
    /// The propeller's sound in the cockpit, over the model's.
    pub propeller: f64,
}

/// The orders its noise swells at.
pub const SWELLS: usize = 12;

/// How much of a rhythm's wandering is left at idle: there the orders are
/// steadier than at full power (`synth::WANDER`).
const STEADY: f64 = 0.4;

/// The share of the rated torque at which the last of the rhythm at idle has
/// gone: an estimate.
const IDLING: f64 = 0.5;

/// A piston engine's exhaust.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piston {
    pub cylinders: u32,
    /// Displacement, all cylinders, m^3.
    pub displacement: f64,
    /// The propeller's torque at which the cylinders breathe fully, N m.
    pub rated_torque: f64,
    /// The exhaust gas's temperature at the pipe, K.
    pub exhaust_temperature: f64,
    /// Turns of the crankshaft to one of the propeller.
    pub gearing: f64,
    /// The blowdown's time constant tau, in degrees of the crankshaft.
    pub decay: f64,
    /// The size of the cycle's orders, over the firing order's with
    /// cylinders all alike (`every_order`).
    pub orders: [f64; ORDERS],
    /// The rms of the exhaust's noise over that of its tones, at idle and at
    /// full power, and in proportion to the torque between.
    pub noise: [f64; 2],
    /// Its rhythm at idle as heard outside and in the cockpit, if measured.
    pub idle: Option<[Rhythm; 2]>,
    /// How much one cylinder's pulse differs from the next at idle, rms
    /// over the mean; at full power, a quarter of it (an estimate).
    pub roughness: f64,
    /// The muffler's loss, dB.
    pub muffler: f64,
    /// The valves' clatter at 1 m and `RATED` turns a second of the
    /// crankshaft, Pa rms: two valves to a cylinder, each closing once a
    /// cycle (`synth`).
    pub clatter: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exhaust {
    /// Where it leaves, from the propeller's hub, body axes, m.
    pub position: [f64; 3],
    pub turbine: Option<Turbine>,
    pub piston: Option<Piston>,
}

/// The most cylinders a piston engine may have: the R-4360's.
pub const CYLINDERS: usize = 28;

/// Orders of a piston engine's cycle synthesised.
pub const ORDERS: usize = 48;

/// The tones of the orders 1 to `ORDERS`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orders(pub [Tone; ORDERS]);

impl Default for Orders {
    fn default() -> Orders {
        Orders([Tone::default(); ORDERS])
    }
}

/// For an engine whose orders are given for one round of its cylinders only:
/// up to which order they repeat, and from which all are at their rms.
const ALIKE: (f64, f64) = (12.0, 36.0);

/// Every order's size from those given, the first and up: as many as the
/// cylinders, and the rest follow from them (`ALIKE`), or all `ORDERS`.
pub fn every_order(given: &[f64]) -> [f64; ORDERS] {
    let all = (given.iter().map(|g| g * g).sum::<f64>() / given.len() as f64).sqrt();
    std::array::from_fn(|i| {
        if given.len() >= ORDERS {
            return given[i];
        }
        let order = (i + 1) as f64;
        let lost = ((order - ALIKE.0) / (ALIKE.1 - ALIKE.0)).clamp(0.0, 1.0);
        // Into the noise by the last of them, not to a sudden end.
        let fade = ((ORDERS as f64 + 1.0 - order) / (ORDERS as f64 + 1.0 - ALIKE.1)).min(1.0);
        (given[i % given.len()] * (1.0 - lost) + all * lost) * fade
    })
}

/// The charge an idling cylinder takes over a full one's: an estimate (an
/// idling engine's manifold is at a quarter to a third of the air's
/// pressure).
const IDLE: f64 = 0.25;

/// How much longer an idling cylinder's pulse is than a full one's: an
/// estimate, fitted to recordings of the F4U and the 172 at idle, which have
/// more bass and less from 600 to 1500 Hz than at full power.
const SOFT: f64 = 0.5;

/// The crankshaft's speed `Piston::clatter` is given at, turns a second:
/// 2700 rev/min.
const RATED: f64 = 45.0;

/// The piston exhaust's noise, Hz: its octaves are about level from the
/// lower to the upper in recordings of the F4U and the 172 on the ground.
const NOISE: (f64, f64) = (60.0, 1100.0);

/// Where that noise falls off once more, Hz: above it, in recordings of the
/// F4U on the ground from close by (2ZkLQw3Rrg4, 4Vp0Z2uhKaU), it is weaker
/// than one low-pass leaves it. Many cameras cut more: the one in the F4U's
/// cockpit (AEMvXnJsKV8) has the same edge at 6 kHz at idle and at full power.
const DULL: f64 = 4500.0;

/// How far that noise swells and sinks with the gas's flow at idle (the
/// pressure is the flow's rate of change), over the flow's rms: in recordings at idle its envelope has the strongest orders,
/// to 0.1 to 0.35 of its mean. At full power the pulses run into each other,
/// and it has not.
const PULSING: f64 = 0.18;

/// TM X-71627 Fig. 1: the overall level at 1 m, less the overall power
/// level, dB, at angles from the engine's inlet axis, degrees (read off
/// the curve).
const CORE_DIRECTIVITY: [(f64, f64); 10] = [
    (0.0, -32.0),
    (20.0, -30.0),
    (40.0, -27.5),
    (60.0, -25.0),
    (80.0, -23.0),
    (100.0, -21.0),
    (120.0, -18.5),
    (140.0, -18.0),
    (160.0, -18.5),
    (180.0, -19.0),
];

/// The core noise's spectral peak, Hz: TM X-71627's recommendation for
/// hydrocarbon fuels. Its Fig. 2 has the third octaves 1, 4 and 9.5 dB down
/// at 2, 4 and 10 times the peak: the band's corners at 2 and 5 times it have
/// them within 3 dB of that. The figure is jet noise's (SAE), so the jet's
/// band is alike.
const CORE_PEAK: f64 = 400.0;

/// The jet noise's spectral peak's Strouhal number on the nozzle's
/// diameter and the effective velocity: an estimate (jet mixing noise
/// peaks near 0.2 to 0.3 at 90 degrees).
const JET_STROUHAL: f64 = 0.2;

fn directivity(theta: f64) -> f64 {
    let d = theta.to_degrees().clamp(0.0, 180.0);
    for w in CORE_DIRECTIVITY.windows(2) {
        if d <= w[1].0 {
            let t = (d - w[0].0) / (w[1].0 - w[0].0);
            return w[0].1 + t * (w[1].1 - w[0].1);
        }
    }
    CORE_DIRECTIVITY[CORE_DIRECTIVITY.len() - 1].1
}

/// The air a listener hears an exhaust through, and where they are from it.
pub(crate) struct Place {
    /// Temperature, K, pressure, Pa, and speed of sound, m/s.
    pub(crate) temperature: f64,
    pressure: f64,
    pub(crate) sound: f64,
    /// The distance, m, and the angle from the engine's inlet axis, forward.
    pub(crate) distance: f64,
    pub(crate) theta: f64,
    /// The flight's speed along that axis, m/s.
    pub(crate) flight: f64,
}

impl Place {
    pub(crate) fn new(s: &Inputs, exhaust: [f64; 3]) -> Place {
        let c = s.speed_of_sound.max(1.0);
        // From the speed of sound and the density, for dry air: c^2 = gamma R T.
        let temperature = c * c / (1.4 * GAS);
        let to = [s.listener[0] - exhaust[0], s.listener[1] - exhaust[1], s.listener[2] - exhaust[2]];
        let distance = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt().max(0.5);
        let along = to[0] * s.axis[0] + to[1] * s.axis[1] + to[2] * s.axis[2];
        Place {
            temperature,
            pressure: s.density * GAS * temperature,
            sound: c,
            distance,
            theta: (along / distance).clamp(-1.0, 1.0).acos(),
            flight: (s.velocity[0] * s.axis[0] + s.velocity[1] * s.axis[1] + s.velocity[2] * s.axis[2]).max(0.0),
        }
    }

    /// Core noise, TM X-71627, of a mass flow, kg/s, with the pressure ratio
    /// and the delivery temperature of the compressor and the temperature
    /// rise of the burner, K; or of a turbofan, whose turbines cool the gas
    /// by `drop`, K.
    fn core(&self, mass: f64, ratio: f64, delivery: f64, rise: f64, drop: f64, peak: f64) -> Band {
        let rankine = 1.8;
        let oapwl = 56.5 + 10.0 * (mass / 0.4536 * (rise * rankine * ratio * self.temperature / delivery).powi(2)).max(1e-30).log10();
        // Watts, over 1e-13 W.
        let fan = || {
            let power = self.sound.powi(2) * mass * (rise / delivery * ratio).powi(2) * (drop / self.temperature).powi(-4);
            -60.53 + 10.0 * power.max(1e-30).log10() + 130.0
        };
        let oapwl = if drop > 0.0 { fan() } else { oapwl };
        let level = oapwl + directivity(self.theta) - 20.0 * self.distance.log10();
        Band { low: peak / 2.0, high: peak * 2.0, end: peak * 5.0, rms: 20e-6 * 10f64.powf(level / 20.0) }
    }

    /// The Mach number at which the eddies of a jet go past the air.
    fn convective(&self, velocity: f64) -> f64 {
        0.62 * (velocity - self.flight) / self.sound
    }

    /// Mixing noise, TM-79155, of a jet at `velocity`, m/s, and `temperature`,
    /// K, from `area`, m^2.
    fn mixing(&self, velocity: f64, temperature: f64, area: f64, heard: f64) -> Band {
        if velocity <= self.flight + 1.0 {
            return Band::default();
        }
        let ve = velocity * (1.0 - self.flight / velocity).powf(2.0 / 3.0);
        let m = ve / self.sound;
        let w = 3.0 * m.powf(3.5) / (0.6 + m.powf(3.5)) - 1.0;
        let density = self.temperature / temperature;
        // The levels are for the standard day at sea level: they go with
        // rho c^2, which is the pressure.
        let oaspl = 141.0
            + 20.0 * (self.pressure / SEA_LEVEL).log10()
            + 10.0 * (area / self.distance.powi(2) * density.powf(w)).log10()
            + 10.0 * (m.powf(7.5) / (1.0 + 0.01 * m.powf(4.5))).log10();
        let mc = self.convective(velocity);
        let convection = -15.0 * (((1.0 + mc * self.theta.cos()).powi(2) + 0.04 * mc * mc) / (1.0 + 0.04 * mc * mc)).log10();
        let diameter = (4.0 * area / std::f64::consts::PI).sqrt();
        let peak = JET_STROUHAL * ve / diameter * heard;
        let k = large(self.theta, mc);
        Band { low: LARGE[0].powf(k) * peak / 2.0, high: peak * 2.0, end: LARGE[1].powf(k) * peak * 5.0, rms: 20e-6 * 10f64.powf((oaspl + convection) / 20.0) }
    }
}

/// The gas constant of air, J/(kg K), its pressure at sea level, Pa, and the
/// specific heat of burnt gas, J/(kg K).
const GAS: f64 = 287.05;
const SEA_LEVEL: f64 = 101_325.0;
const BURNT_CP: f64 = 1148.0;

/// Two jets, one round the other, are quieter than each by itself, which the
/// sum above has: 5 dB, an estimate from the certified noise and from
/// recordings of the 737-800 and the CRJ-700 (their recordings.toml).
const COAXIAL: f64 = 0.56;

/// The core, jet and shock bands of an aircraft's turbojets, `heard` the Doppler
/// factor.
pub fn turbojets(s: &Inputs, heard: f64) -> [Band; 3] {
    let bands = s.jets.map(|j| {
        if j.speed <= 0.05 || j.velocity <= 0.0 {
            return [Band::default(); 3];
        }
        let place = Place::new(s, j.nozzle);
        // A turbofan's core turns fast at idle too: its peak stays.
        let slower = if j.bypass_flow > 0.0 { 1.0 } else { j.speed.min(1.0) };
        let core = place.core(j.flow, j.delivery_pressure, j.delivery_temperature.max(1.0), j.rise, j.turbine_drop, CORE_PEAK * slower * heard);
        // The nozzle's area as the jet fills it, with the density of the
        // fully expanded gas.
        let expanded = (j.temperature - j.velocity * j.velocity / (2.0 * BURNT_CP)).max(100.0);
        let area = |thrust: f64, velocity: f64, temperature: f64| (thrust / (place.pressure / (GAS * temperature) * velocity * velocity).max(1.0)).max(1e-6);
        // What the core's jet mixes with.
        let place = Place { flight: place.flight.max(j.bypass_velocity), ..place };
        let mut mixing = place.mixing(j.velocity, expanded, area(j.thrust, j.velocity, expanded), heard);
        mixing.rms *= 10f64.powf(-bent(place.theta, place.convective(j.velocity)) / 20.0);
        // `mixing`'s highest corner is twice the peak.
        let corner = SHOCK_CORNER * mixing.high / 2.0;
        let level = SHOCK_LEVEL * large(place.theta, place.convective(j.velocity));
        // The equation's level is that of both.
        mixing.rms /= level.hypot(1.0);
        let shocks = Band { low: corner, high: corner, end: 0.0, rms: level * mixing.rms };
        [core, mixing, shocks]
    });
    let around = s.jets.map(|j| {
        if j.speed <= 0.05 || j.bypass_flow <= 0.0 || j.bypass_velocity <= 1.0 {
            return Band::default();
        }
        let place = Place::new(s, j.nozzle);
        let density = place.pressure / (GAS * place.temperature);
        place.mixing(j.bypass_velocity, place.temperature, j.bypass_flow / (density * j.bypass_velocity), heard)
    });
    let [core, jets, shocks] = std::array::from_fn(|i| together(bands.map(|b| b[i])));
    let mut both = together([jets, together(around)]);
    if around.iter().any(|b| b.rms > 0.0) {
        both.rms *= COAXIAL;
    }
    [core, both, shocks]
}

/// The large eddies of a jet that go past the air faster than sound radiate
/// behind it, in a band of their own (Tam, Golebiowski and Seiner, "On the two
/// components of turbulent mixing noise from supersonic jets", AIAA 96-1716), and
/// their strong waves steepen into shocks, whose spectrum falls by only 6 dB an
/// octave (Gee et al., "The role of nonlinear effects in the propagation of noise
/// from high-power jet aircraft", J. Acoust. Soc. Am. 123, 2008). The band's lower and
/// last corners there over those elsewhere, the shocks' corner over the peak and
/// their rms over the band's. Fitted to a T-38 as it flies away with its
/// afterburners (RtKuFjLUrzM, 111 to 117 s), less what the ground and the air
/// between do. A J85 without, at 545 m/s, has the same peak at all angles
/// (NASA TP-3053). The change between is an estimate.
const LARGE: [f64; 2] = [0.68, 0.41];
const SHOCK_CORNER: f64 = 9.0;
const SHOCK_LEVEL: f64 = 0.45;

/// How much of that there is, 0 to 1.
fn large(theta: f64, convective: f64) -> f64 {
    ((theta.to_degrees() - 110.0) / 40.0).clamp(0.0, 1.0) * ((convective - 1.0) / 0.25).clamp(0.0, 1.0)
}

/// A jet bends its own sound away from its axis, dB lost at an angle from
/// the intake. Equation (5) of TM-79155 does not have this: it is loudest
/// where the eddies come at the speed of sound, or on the axis if they are
/// slower. A J85 at 545 m/s is loudest at 140 degrees, and from there on
/// this much below the equation (NASA TP-3053, figure 21). A faster jet, as
/// with an afterburner, is loudest nearer the side and needs no correction;
/// the change from one to the other is an estimate.
fn bent(theta: f64, convective: f64) -> f64 {
    let loudest = if convective > 1.0 { (-1.0 / convective).acos().to_degrees() } else { 180.0 };
    let share = ((loudest - BENT) / 30.0).clamp(0.0, 1.0);
    0.22 * (theta.to_degrees() - BENT).max(0.0) * share
}

/// Where the bent sound begins to fall, degrees.
const BENT: f64 = 140.0;

/// Bands as one: their powers' sum, and their corners' means by power.
fn together<const N: usize>(bands: [Band; N]) -> Band {
    let power: f64 = bands.iter().map(|b| b.rms * b.rms).sum();
    if power <= 0.0 {
        return Band::default();
    }
    let mean = |of: fn(&Band) -> f64| bands.iter().map(|b| of(b) * b.rms * b.rms).sum::<f64>() / power;
    Band { low: mean(|b| b.low), high: mean(|b| b.high), end: mean(|b| b.end), rms: power.sqrt() }
}

/// What the exhaust adds: its core and jet bands (a piston engine's noise
/// is its core, its rumble at idle in the jet's place), and a piston engine's cycles a second, the pulses in a
/// cycle, its orders and its roughness.
pub struct Heard {
    pub core: Band,
    pub jet: Band,
    pub cycle: f64,
    pub cylinders: f64,
    pub roughness: f64,
    pub tones: Orders,
    pub clatter: f64,
    pub pulsing: f64,
    pub swells: [Tone; SWELLS],
    pub unsteady: f64,
    /// The propeller's sound in the cockpit, over the model's.
    pub propeller: f64,
}

/// `speed`: the gas generator's speed as a fraction of 100 %; `core`:
/// its power over the rated (`Inputs::core`). `heard`: the Doppler factor.
pub fn heard(e: &Exhaust, s: &Inputs, speed: f64, heard: f64) -> Heard {
    let mut out = Heard { core: Band::default(), jet: Band::default(), cycle: 0.0, cylinders: 0.0, roughness: 0.0, tones: Orders::default(), clatter: 0.0, pulsing: 0.0, swells: Default::default(), unsteady: 1.0, propeller: 1.0 };
    let place = Place::new(s, e.position);
    let (t0, r) = (place.temperature, place.distance);

    if let Some(t) = &e.turbine {
        if speed > 0.05 {
            // The cycle at this speed: mass flow with the speed, pressure
            // rise with its square, the compressor's exit temperature by
            // an 85 % efficient compression, the combustor's rise with the
            // power per unit of flow. Scalings estimated.
            let mass = t.mass_flow * speed;
            let ratio = 1.0 + (t.pressure_ratio - 1.0) * speed * speed;
            let t3 = t0 * (1.0 + (ratio.powf(0.2857) - 1.0) / 0.85);
            let rise = t.temperature_rise * (s.core.max(0.0) / speed).min(1.5);
            // Lower at idle: a recording of the PC-21 there (TRVp3RrUolo, 80 s)
            // has it at about 250 Hz. With the speed is an estimate.
            out.core = place.core(mass, ratio, t3, rise, 0.0, CORE_PEAK * speed.min(1.0) * heard);

            // The jet: its velocity from its thrust, F = m (Vj - V0).
            let thrust = t.jet_thrust * s.core.max(0.0);
            out.jet = place.mixing(place.flight + thrust / mass, t.jet_temperature, t.nozzle_area, heard);
        }
    }

    if let Some(p) = &e.piston {
        let revs = s.shaft_speed.max(0.0) / std::f64::consts::TAU * p.gearing;
        let cycle = revs / 2.0;
        if revs > 1.0 {
            out.cycle = cycle * heard;
            out.cylinders = p.cylinders as f64;
            // A valve meets its seat at a speed in proportion to the
            // engine's, as many times more a second, and at idle it floats
            // down on its cam. The power is fitted: recordings of the F4U
            // and the 172 at idle have no strikes that stand out, and with a
            // lower one theirs would sound like cloth tearing.
            out.clatter = p.clatter * (revs / RATED).powi(5) / r;
            // The mean volume flow of exhaust: the displacement breathed at
            // the torque's share of full breathing (a four-stroke breathes
            // its displacement every second turn), expanded to the
            // exhaust's temperature. An engine that drives nothing still
            // breathes for its own friction and pumping (`IDLE`).
            let torque = (s.torque / p.rated_torque).clamp(0.0, 1.2);
            let charge = IDLE + (1.0 - IDLE) * torque;
            let mean = p.displacement * cycle * charge * p.exhaust_temperature / t0;
            out.roughness = p.roughness * (1.0 - 0.75 * torque.min(1.0));
            let loss = 10f64.powf(-p.muffler / 20.0);
            // A cylinder that is barely filled has little pressure left when
            // its valve opens: its pulse is softer, and lower.
            let tau = p.decay / 360.0 / revs * (1.0 + SOFT * (1.0 - torque.min(1.0)));
            // From the rhythm at idle to the orders at power, as powers.
            let rhythm = p.idle.map(|places| places[s.inside as usize]);
            let (power, idle) = if rhythm.is_some() { (std::f64::consts::FRAC_PI_2 * (torque / IDLING).min(1.0)).sin_cos() } else { (1.0, 0.0) };
            let mut energy = 0.0;
            for (i, tone) in out.tones.0.iter_mut().enumerate() {
                let order = i + 1;
                let omega = std::f64::consts::TAU * order as f64 * cycle;
                let q = 2.0 * mean / (1.0 + (omega * tau).powi(2));
                let amplitude = s.density * omega * q / (4.0 * std::f64::consts::PI * r) * loss;
                // The orders' phases: no order in them, or they would meet
                // once a cycle in a click or a chirp.
                let phase = noise::xxh32(noise::ENGINE_SOUND.key().0, &[order as u32]) as f64 / 4_294_967_296.0;
                let (sin, cos) = (std::f64::consts::TAU * phase).sin_cos();
                let at_idle = rhythm.map_or(Tone::default(), |r| r.orders.0[i]);
                let size = p.orders[i] * power;
                *tone = Tone { cos: amplitude * (size * cos + idle * at_idle.cos), sin: amplitude * (size * sin + idle * at_idle.sin) };
                energy += tone.amplitude().powi(2) / 2.0;
            }
            let noise = p.noise[0] + (p.noise[1] - p.noise[0]) * torque.min(1.0);
            // Its corner comes down with the pulses' (`SOFT`).
            let soft = 1.0 / (1.0 + SOFT * (1.0 - torque.min(1.0)));
            out.core = Band { low: NOISE.0 * heard, high: NOISE.1 * soft * heard, end: DULL * heard, rms: noise * energy.sqrt() };
            match rhythm {
                Some(r) => {
                    out.swells = r.swells.map(|t| Tone { cos: idle * t.cos, sin: idle * t.sin });
                    out.unsteady = 1.0 - idle * (1.0 - STEADY);
                    // `idle` and `power` are shares of the pressure: of the
                    // mean square, their squares.
                    let (idle, power) = (idle * idle, power * power);
                    out.propeller = power + idle * r.propeller;
                    let rms = |of: f64| of * energy.sqrt();
                    if r.hiss.rms > 0.0 {
                        let c = out.core;
                        let mix = |a: f64, b: f64| power * a + idle * b * heard;
                        out.core = Band { low: mix(c.low, r.hiss.low), high: mix(c.high, r.hiss.high), end: mix(c.end, r.hiss.end), rms: (power * c.rms.powi(2) + idle * rms(r.hiss.rms).powi(2)).sqrt() };
                    }
                    if r.rumble.rms > 0.0 {
                        let b = r.rumble;
                        out.jet = Band { low: b.low * heard, high: b.high * heard, end: b.end * heard, rms: idle.sqrt() * rms(b.rms) };
                    }
                }
                None => out.pulsing = PULSING * (1.0 - torque.min(1.0)),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::directivity;

    #[test]
    fn the_core_is_loudest_behind() {
        assert!(directivity(130f64.to_radians()) > directivity(90f64.to_radians()));
        assert!(directivity(0.0) < -30.0);
    }
}
