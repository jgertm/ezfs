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
//! A piston engine's (`Piston`), as tones at its firing frequency and
//! harmonics: each cylinder's blowdown is a pulse of exhaust gas leaving
//! the pipe, which radiates as a simple source of that volume velocity,
//! p = rho0 omega Q / (4 pi r) (Kinsler, Frey et al., Fundamentals of
//! Acoustics, 4th ed. 2000, sec. 7.2). The pulse's size and length and the
//! muffler's loss are estimates: no published method could be had.

use crate::model::{Band, Inputs, Tone};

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

/// A piston engine's exhaust.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piston {
    pub cylinders: u32,
    /// Displacement, all cylinders, m^3.
    pub displacement: f64,
    /// The power at which the cylinders breathe fully, W.
    pub rated_power: f64,
    /// The exhaust gas's temperature at the pipe, K.
    pub exhaust_temperature: f64,
    /// The blowdown's share of the time between firings.
    pub pulse: f64,
    /// The muffler's loss, dB.
    pub muffler: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exhaust {
    /// Where it leaves, from the propeller's hub, body axes, m.
    pub position: [f64; 3],
    pub turbine: Option<Turbine>,
    pub piston: Option<Piston>,
}

/// Harmonics of a piston engine's firing frequency synthesised.
pub const FIRING_HARMONICS: usize = 8;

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
/// hydrocarbon fuels.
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

/// What the exhaust adds: its core and jet bands, and a piston engine's
/// firing frequency and harmonics.
pub struct Heard {
    pub core: Band,
    pub jet: Band,
    pub firing: f64,
    pub tones: [Tone; FIRING_HARMONICS],
}

/// `speed`: the gas generator's speed as a fraction of 100 %; `core`:
/// its power over the rated (`Inputs::core`). `heard`: the Doppler factor.
pub fn heard(e: &Exhaust, s: &Inputs, speed: f64, heard: f64, jet_thrust: Option<f64>) -> Heard {
    let mut out = Heard { core: Band::default(), jet: Band::default(), firing: 0.0, tones: [Tone::default(); FIRING_HARMONICS] };
    let c = s.speed_of_sound.max(1.0);
    // Ambient temperature and pressure from the speed of sound and the
    // density, for dry air: c^2 = gamma R T.
    let t0 = c * c / (1.4 * 287.05);
    let p0 = s.density * 287.05 * t0;
    let to = [s.listener[0] - e.position[0], s.listener[1] - e.position[1], s.listener[2] - e.position[2]];
    let r = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt().max(0.5);
    let along = to[0] * s.axis[0] + to[1] * s.axis[1] + to[2] * s.axis[2];
    // The angle from the engine's inlet axis (forward).
    let theta = (along / r).clamp(-1.0, 1.0).acos();
    let flight = (s.velocity[0] * s.axis[0] + s.velocity[1] * s.axis[1] + s.velocity[2] * s.axis[2]).max(0.0);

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
            let rankine = 1.8;
            let oapwl = 56.5 + 10.0 * (mass / 0.4536 * (rise * rankine * ratio * t0 / t3).powi(2)).max(1e-30).log10();
            let level = oapwl + directivity(theta) - 20.0 * r.log10();
            out.core = Band { low: CORE_PEAK / 2.0 * heard, high: CORE_PEAK * 2.0 * heard, rms: 20e-6 * 10f64.powf(level / 20.0) };

            // The jet: its velocity from its thrust, F = m (Vj - V0).
            let thrust = jet_thrust.unwrap_or_else(|| t.jet_thrust * s.core.max(0.0));
            let vj = flight + thrust / mass;
            if vj > flight + 1.0 {
                let ve = vj * (1.0 - flight / vj).powf(2.0 / 3.0);
                let m = ve / c;
                let w = 3.0 * m.powf(3.5) / (0.6 + m.powf(3.5)) - 1.0;
                let density = p0 / (287.05 * t.jet_temperature) / s.density;
                let oaspl = 141.0
                    + 10.0 * (t.nozzle_area / (r * r) * density.powf(w)).log10()
                    + 10.0 * (m.powf(7.5) / (1.0 + 0.01 * m.powf(4.5))).log10();
                let mc = 0.62 * (vj - flight) / c;
                let convection = -15.0 * (((1.0 + mc * theta.cos()).powi(2) + 0.04 * mc * mc) / (1.0 + 0.04 * mc * mc)).log10();
                let diameter = (4.0 * t.nozzle_area / std::f64::consts::PI).sqrt();
                let peak = JET_STROUHAL * ve / diameter * heard;
                out.jet = Band { low: peak / 2.0, high: peak * 2.0, rms: 20e-6 * 10f64.powf((oaspl + convection) / 20.0) };
            }
        }
    }

    if let Some(p) = &e.piston {
        let revs = s.shaft_speed.max(0.0) / std::f64::consts::TAU;
        let firing = p.cylinders as f64 / 2.0 * revs;
        if firing > 1.0 {
            out.firing = firing * heard;
            // The mean volume flow of exhaust: the displacement breathed at
            // the power's share of full breathing (a four-stroke breathes
            // its displacement every second turn), expanded to the
            // exhaust's temperature.
            let power = (s.torque.max(0.0) * s.shaft_speed / p.rated_power).clamp(0.05, 1.2);
            let mean = p.displacement * revs / 2.0 * power * p.exhaust_temperature / t0;
            let loss = 10f64.powf(-p.muffler / 20.0);
            for (i, tone) in out.tones.iter_mut().enumerate() {
                let n = (i + 1) as f64;
                // A train of rectangular pulses of the blowdown's share d
                // of the period: its harmonic n is 2 mean |sinc(pi n d)|.
                let x = std::f64::consts::PI * n * p.pulse;
                let q = 2.0 * mean * (x.sin() / x).abs();
                let omega = std::f64::consts::TAU * n * firing;
                let amplitude = s.density * omega * q / (4.0 * std::f64::consts::PI * r) * loss;
                *tone = Tone { cos: 0.0, sin: amplitude };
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
