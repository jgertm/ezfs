//! An aircraft's sound, synthesised from its state: no recordings.
//!
//! `model::voices` says what is heard (frequencies and sound pressures at
//! the listener, from published models of each source); `synth::Synth`
//! makes samples of it. Neither knows of a browser: the page runs them in
//! an AudioWorklet from a wasm module of their own (`web`), the tests and
//! `listen` natively. Another aircraft is other parameters
//! (`model::Aircraft`), not other code. README, "Sound".

pub mod bessel;
pub mod spectrum;
pub mod exhaust;
pub mod model;
pub mod near;
pub mod scatter;
pub mod synth;
#[cfg(target_arch = "wasm32")]
mod web;

pub use model::{Aircraft, Airframe, Cabin, Compressor, Inputs, Propeller, Station, Voices, mixed, voices};
pub use synth::{Synth, Volume};

/// An aircraft's parameters as numbers, for the page to hand the
/// worklet: `Aircraft::words` and `Aircraft::from_words`.
pub const AIRCRAFT_WORDS: usize = 66;
/// An instant's inputs, and the volume, as numbers: `Inputs::words`.
/// The volume is the last.
pub const INPUT_WORDS: usize = 25;

impl Aircraft {
    pub fn words(&self) -> [f64; AIRCRAFT_WORDS] {
        let mut w = [0.0; AIRCRAFT_WORDS];
        if let Some(p) = &self.propeller {
            w[0] = 1.0;
            w[1] = p.blades as f64;
            w[2] = p.radius;
            w[3] = p.count as f64;
            for (i, s) in p.stations.iter().enumerate() {
                w[4 + 3 * i..7 + 3 * i].copy_from_slice(&[s.z, s.chord, s.thickness]);
            }
        }
        if let Some(c) = &self.compressor {
            w[65] = c.twin_detune;
            w[28..34].copy_from_slice(&[1.0, c.blades as f64, c.rpm, c.idle_speed, c.idle_power, c.level]);
        }
        let a = &self.airframe;
        w[34..39].copy_from_slice(&[a.wing_area, a.wing_span, a.wing[0], a.wing[1], a.wing[2]]);
        w[39] = self.cabin.surface_density;
        w[40] = self.cabin.run;
        w[41] = self.cabin.area;
        if let Some(p) = &self.propeller {
            w[42..45].copy_from_slice(&[p.direction, p.nacelle, p.lift_slope]);
        }
        w[45] = self.cabin.transfer;
        w[46] = self.cabin.wall;
        if let Some(e) = &self.exhaust {
            w[47] = 1.0;
            w[48..51].copy_from_slice(&e.position);
            if let Some(t) = &e.turbine {
                w[51] = 1.0;
                w[52..58].copy_from_slice(&[t.mass_flow, t.pressure_ratio, t.temperature_rise, t.jet_temperature, t.nozzle_area, t.jet_thrust]);
            }
            if let Some(p) = &e.piston {
                w[58] = 1.0;
                w[59..65].copy_from_slice(&[p.cylinders as f64, p.displacement, p.rated_power, p.exhaust_temperature, p.pulse, p.muffler]);
            }
        }
        w
    }

    pub fn from_words(w: &[f64; AIRCRAFT_WORDS]) -> Aircraft {
        let propeller = (w[0] != 0.0).then(|| Propeller {
            blades: w[1] as u32,
            radius: w[2],
            stations: std::array::from_fn(|i| Station { z: w[4 + 3 * i], chord: w[5 + 3 * i], thickness: w[6 + 3 * i] }),
            count: (w[3] as usize).clamp(1, model::STATIONS),
            direction: w[42],
            nacelle: w[43],
            lift_slope: w[44],
        });
        let compressor = (w[28] != 0.0).then(|| Compressor {
            twin_detune: w[65],
            blades: w[29] as u32,
            rpm: w[30],
            idle_speed: w[31],
            idle_power: w[32],
            level: w[33],
        });
        Aircraft {
            propeller,
            compressor,
            airframe: Airframe { wing_area: w[34], wing_span: w[35], wing: [w[36], w[37], w[38]] },
            exhaust: (w[47] != 0.0).then(|| exhaust::Exhaust {
                position: [w[48], w[49], w[50]],
                turbine: (w[51] != 0.0).then(|| exhaust::Turbine {
                    mass_flow: w[52],
                    pressure_ratio: w[53],
                    temperature_rise: w[54],
                    jet_temperature: w[55],
                    nozzle_area: w[56],
                    jet_thrust: w[57],
                }),
                piston: (w[58] != 0.0).then(|| exhaust::Piston {
                    cylinders: w[59] as u32,
                    displacement: w[60],
                    rated_power: w[61],
                    exhaust_temperature: w[62],
                    pulse: w[63],
                    muffler: w[64],
                }),
            }),
            cabin: Cabin { surface_density: w[39], run: w[40], area: w[41], transfer: w[45], wall: w[46] },
        }
    }
}

impl Inputs {
    /// The inputs and a volume as numbers.
    pub fn words(&self, volume: f64) -> [f64; INPUT_WORDS] {
        let mut w = [0.0; INPUT_WORDS];
        w[0..4].copy_from_slice(&[self.shaft_speed, self.thrust, self.torque, self.core]);
        w[4..7].copy_from_slice(&self.velocity);
        w[7..10].copy_from_slice(&self.axis);
        w[10..13].copy_from_slice(&[self.density, self.speed_of_sound, self.viscosity]);
        w[13..16].copy_from_slice(&self.listener);
        w[16..19].copy_from_slice(&self.listener_velocity);
        w[19] = if self.inside { 1.0 } else { 0.0 };
        w[20..23].copy_from_slice(&self.inflow);
        w[23] = self.induced;
        w[24] = volume;
        w
    }

    /// The inputs and the volume from their numbers.
    pub fn from_words(w: &[f64; INPUT_WORDS]) -> (Inputs, f64) {
        let three = |i: usize| [w[i], w[i + 1], w[i + 2]];
        let inputs = Inputs {
            shaft_speed: w[0],
            thrust: w[1],
            torque: w[2],
            core: w[3],
            velocity: three(4),
            axis: three(7),
            density: w[10],
            speed_of_sound: w[11],
            viscosity: w[12],
            listener: three(13),
            listener_velocity: three(16),
            inside: w[19] != 0.0,
            inflow: three(20),
            induced: w[23],
        };
        (inputs, w[24])
    }
}
