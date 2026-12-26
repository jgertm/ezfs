//! An aircraft's sound, synthesised from its state: no recordings.
//!
//! `model::voices` says what is heard (frequencies and sound pressures at
//! the listener, from published models of each source); `synth::Synth`
//! makes samples of it. Neither knows of a browser: the page runs them in
//! an AudioWorklet from a wasm module of their own (`web`), the tests and
//! `listen` natively. Another aircraft is other parameters
//! (`model::Aircraft`), not other code. README, "Sound".

pub mod bessel;
pub mod ears;
pub mod blasts;
pub mod spectrum;
pub mod exhaust;
pub mod fan;
pub mod ground;
pub mod gunfire;
pub mod model;
pub mod near;
pub mod rotor;
pub mod scatter;
pub mod synth;
#[cfg(target_arch = "wasm32")]
mod web;

pub use blasts::{Blast, Blasts, Guns, Hits, Wave};
pub use ears::{Ears, Other};
pub use model::{Aircraft, Airframe, Cabin, Compressor, Inputs, Propeller, Station, Voices, mixed, voices};
pub use synth::{Synth, Volume};

/// An aircraft's parameters as numbers, for the page to hand the
/// worklet: `Aircraft::words` and `Aircraft::from_words`.
pub const AIRCRAFT_WORDS: usize = ROTORS + rotor::ROTORS * rotor::BLADES_WORDS + 1;
/// Where the rotors begin, and the horn after them.
const ROTORS: usize = FAN + fan::FAN_WORDS + 1 + 4 * model::ROARS;
/// Where the fan begins, and the roars after it.
const FAN: usize = GEARBOX + 2 + 3 * model::GEARS;
/// Where the gearbox begins.
const GEARBOX: usize = SPOOL + 6 + 3 * model::ROTORS;
/// Where the compressor's levels begin that `level` ahead is not.
const SPOOL: usize = RHYTHM + 2 * RHYTHM_WORDS;
/// Where the rhythms at idle begin, and the numbers of one.
const RHYTHM: usize = RESONANT + exhaust::ORDERS + 1;
/// Where the cabin's resonances end.
const RESONANT: usize = 74 + 3 * model::RESONANCES;
const RHYTHM_WORDS: usize = 2 * (exhaust::ORDERS + exhaust::SWELLS) + 9;
/// An instant's inputs, and the volume, as numbers: `Inputs::words`.
/// The volume is the last.
pub const INPUT_WORDS: usize = SPINS + rotor::ROTORS * rotor::SPIN_WORDS + 2;
/// Where the rotors are.
const SPINS: usize = GROUND + 6;
/// Where the blasts begin, and the turbojets after them.
const BLASTS: usize = 24;
const JETS: usize = BLASTS + blasts::WORDS;
/// Where the ground is.
const GROUND: usize = JETS + exhaust::JETS * exhaust::JET_WORDS;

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
            w[28..34].copy_from_slice(&[1.0, c.blades as f64, c.rpm, c.idle_speed, c.idle_power, c.level[0]]);
            w[SPOOL..SPOOL + 6].copy_from_slice(&[c.level[1], c.uneven, c.haze, c.hiss[0], c.hiss[1], c.loudest]);
            let tone = |(w, t): (&mut [f64], &model::Rotor)| w.copy_from_slice(&[t.blades, t.level[0], t.level[1]]);
            w[SPOOL + 6..GEARBOX].chunks_exact_mut(3).zip(&c.tones).for_each(tone);
            w[GEARBOX..GEARBOX + 2].copy_from_slice(&[c.gearbox.shift, c.gearbox.ratio]);
            w[GEARBOX + 2..].chunks_exact_mut(3).zip(&c.gearbox.tones).for_each(tone);
        }
        if let Some(f) = &self.fan {
            w[FAN..FAN + fan::FAN_WORDS].copy_from_slice(&f.words());
        }
        for (w, r) in w[ROTORS - 4 * model::ROARS..ROTORS].chunks_exact_mut(4).zip(&self.roars) {
            w.copy_from_slice(&[r.frequency, r.q, r.level[0], r.level[1]]);
        }
        for (w, b) in w[ROTORS..].chunks_exact_mut(rotor::BLADES_WORDS).zip(&self.rotors) {
            w.copy_from_slice(&b.words());
        }
        w[AIRCRAFT_WORDS - 1] = self.horn;
        w[FAN + fan::FAN_WORDS] = self.cabin.air;
        let a = &self.airframe;
        w[34..39].copy_from_slice(&[a.wing_area, a.wing_span, a.wing[0], a.wing[1], a.wing[2]]);
        w[39] = self.cabin.surface_density;
        w[40] = self.cabin.run;
        w[41] = self.cabin.area;
        if let Some(p) = &self.propeller {
            w[42..45].copy_from_slice(&[p.direction, p.nacelle, p.lift_slope]);
            w[RHYTHM - 1] = p.ingestion;
        }
        w[45] = self.cabin.transfer;
        w[46] = self.cabin.wall;
        w[70] = self.cabin.engine;
        w[74..RESONANT].copy_from_slice(self.cabin.resonances.as_flattened());
        w[71] = self.compressor.map_or(0.0, |c| c.shaft_level);
        w[72] = self.compressor.map_or(0.0, |c| c.shaft_inside);
        if let Some(e) = &self.exhaust {
            w[47] = 1.0;
            w[48..51].copy_from_slice(&e.position);
            if let Some(t) = &e.turbine {
                w[51] = 1.0;
                w[52..58].copy_from_slice(&[t.mass_flow, t.pressure_ratio, t.temperature_rise, t.jet_temperature, t.nozzle_area, t.jet_thrust]);
            }
            if let Some(p) = &e.piston {
                w[58] = 1.0;
                w[59..65].copy_from_slice(&[p.cylinders as f64, p.displacement, p.rated_torque, p.exhaust_temperature, p.gearing, p.muffler]);
                w[65..68].copy_from_slice(&[p.decay, p.noise[1], p.roughness]);
                w[68] = p.noise[0];
                if let Some(places) = &p.idle {
                    w[69] = 1.0;
                    for (w, r) in w[RHYTHM..SPOOL].chunks_exact_mut(RHYTHM_WORDS).zip(places) {
                        for (w, t) in w.chunks_exact_mut(2).zip(r.orders.0.iter().chain(&r.swells)) {
                            w.copy_from_slice(&[t.cos, t.sin]);
                        }
                        let (h, b) = (r.hiss, r.rumble);
                        w[RHYTHM_WORDS - 9..].copy_from_slice(&[h.low, h.high, h.end, h.rms, b.low, b.high, b.end, b.rms, r.propeller]);
                    }
                }
                w[73] = p.clatter;
                w[RESONANT..RHYTHM - 1].copy_from_slice(&p.orders);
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
            ingestion: w[RHYTHM - 1],
        });
        let tone = |at: usize| model::Rotor { blades: w[at], level: [w[at + 1], w[at + 2]] };
        let compressor = (w[28] != 0.0).then(|| Compressor {
            blades: w[29] as u32,
            rpm: w[30],
            idle_speed: w[31],
            idle_power: w[32],
            level: [w[33], w[SPOOL]],
            uneven: w[SPOOL + 1],
            haze: w[SPOOL + 2],
            tones: std::array::from_fn(|i| tone(SPOOL + 6 + 3 * i)),
            gearbox: model::Gearbox { shift: w[GEARBOX], ratio: w[GEARBOX + 1], tones: std::array::from_fn(|i| tone(GEARBOX + 2 + 3 * i)) },
            hiss: [w[SPOOL + 3], w[SPOOL + 4]],
            loudest: w[SPOOL + 5],
            shaft_level: w[71],
            shaft_inside: w[72],
        });
        Aircraft {
            propeller,
            compressor,
            fan: fan::Fan::from_words(&w[FAN..]),
            roars: std::array::from_fn(|i| {
                let w = &w[ROTORS - 4 * (model::ROARS - i)..];
                model::Roar { frequency: w[0], q: w[1], level: [w[2], w[3]] }
            }),
            rotors: std::array::from_fn(|i| rotor::Blades::from_words(&w[ROTORS + i * rotor::BLADES_WORDS..])),
            horn: w[AIRCRAFT_WORDS - 1],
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
                    cylinders: (w[59] as u32).clamp(1, exhaust::CYLINDERS as u32),
                    displacement: w[60],
                    rated_torque: w[61],
                    exhaust_temperature: w[62],
                    gearing: w[63],
                    muffler: w[64],
                    decay: w[65],
                    noise: [w[68], w[66]],
                    idle: (w[69] != 0.0).then(|| {
                        std::array::from_fn(|place| {
                            let tone = |i: usize| {
                                let at = RHYTHM + place * RHYTHM_WORDS + 2 * i;
                                model::Tone { cos: w[at], sin: w[at + 1] }
                            };
                            let end = RHYTHM + (place + 1) * RHYTHM_WORDS;
                            let band = |at: usize| model::Band { low: w[at], high: w[at + 1], end: w[at + 2], rms: w[at + 3] };
                            exhaust::Rhythm {
                                orders: exhaust::Orders(std::array::from_fn(tone)),
                                swells: std::array::from_fn(|i| tone(exhaust::ORDERS + i)),
                                hiss: band(end - 9),
                                rumble: band(end - 5),
                                propeller: w[end - 1],
                            }
                        })
                    }),
                    roughness: w[67],
                    orders: std::array::from_fn(|i| w[RESONANT + i]),
                    clatter: w[73],
                }),
            }),
            cabin: Cabin { surface_density: w[39], run: w[40], area: w[41], transfer: w[45], wall: w[46], engine: w[70], air: w[FAN + fan::FAN_WORDS], resonances: std::array::from_fn(|i| std::array::from_fn(|j| w[74 + 3 * i + j])) },
        }
    }
}

impl Inputs {
    /// The inputs with a crash's low hit as loud as it is in every aircraft,
    /// where the output has a `gain` of the aircraft's and the view's own.
    pub fn at_gain(&self, gain: f64) -> Inputs {
        Inputs { blasts: Blasts { knell: blasts::KNELL_PEAK * synth::FULL_SCALE / gain.max(1e-3), ..self.blasts }, ..*self }
    }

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
        w[BLASTS..JETS].copy_from_slice(&self.blasts.words());
        for (w, j) in w[JETS..GROUND].chunks_exact_mut(exhaust::JET_WORDS).zip(&self.jets) {
            w.copy_from_slice(&j.words());
        }
        let g = &self.ground;
        w[GROUND..GROUND + 3].copy_from_slice(&g.up);
        w[GROUND + 3..SPINS].copy_from_slice(&[g.height, g.resistivity, self.rain]);
        for (w, r) in w[SPINS..].chunks_exact_mut(rotor::SPIN_WORDS).zip(&self.rotors) {
            w.copy_from_slice(&r.words());
        }
        w[INPUT_WORDS - 2..].copy_from_slice(&[f64::from(u8::from(self.horn)), volume]);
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
            blasts: Blasts::from_words(std::array::from_fn(|i| w[BLASTS + i])),
            jets: std::array::from_fn(|i| exhaust::Jet::from_words(&w[JETS + i * exhaust::JET_WORDS..])),
            ground: ground::Below { up: three(GROUND), height: w[GROUND + 3], resistivity: w[GROUND + 4] },
            rain: w[GROUND + 5],
            rotors: std::array::from_fn(|i| rotor::Spin::from_words(&w[SPINS + i * rotor::SPIN_WORDS..])),
            horn: w[INPUT_WORDS - 2] != 0.0,
        };
        (inputs, w[INPUT_WORDS - 1])
    }
}
