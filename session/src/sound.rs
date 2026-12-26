//! What the `sound` crate needs of a flight: the aircraft's sound from its
//! flight model and its `[sound]` table (flight.toml, carried into
//! flight.json), and an instant's inputs from the state and where the
//! listener is.

use glam::DVec3;
use serde::Deserialize;
use sim::{Aircraft, Earth, State, geodesy};

use crate::flight::{Camera, Flight};
use crate::observer::Observer;

/// The `[sound]` table of an aircraft's flight.toml: what its sound needs
/// that the flight model has no use for.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Table {
    /// The propeller blades' thickness over chord at the root station and
    /// at the tip, straight between; not needed without one.
    #[serde(default)]
    pub thickness: [f64; 2],
    /// How unsteady the propeller's thrust is at rest (`sound::Propeller::ingestion`).
    #[serde(default = "ingestion")]
    pub ingestion: f64,
    /// The canopy's mass per unit area, kg/m^2.
    pub canopy_density: f64,
    /// How far the boundary layer runs from the nose to the canopy, m.
    pub canopy_run: f64,
    /// The canopy's area, m^2.
    pub canopy_area: f64,
    /// The structure's transfer of the forward fuselage's pressure into
    /// the cockpit (`sound::Cabin::transfer`); 0 for none.
    #[serde(default)]
    pub structure_transfer: f64,
    /// The cockpit's broadband over the canopy's mass law alone
    /// (`sound::Cabin::wall`); 1 if not given.
    #[serde(default = "one")]
    pub wall_transfer: f64,
    /// The engine's sound carried in by the structure (`sound::Cabin::engine`).
    #[serde(default)]
    pub engine_transfer: f64,
    /// The noise of the cabin's air, Pa (`sound::Cabin::air`).
    #[serde(default)]
    pub cabin_air: f64,
    /// The cockpit's resonances: Hz, dB and Q (`sound::Cabin::resonances`).
    #[serde(default)]
    pub resonances: Vec<[f64; 3]>,
    /// Bands of the jets' noise: Hz, Q, and the level ahead and behind
    /// (`sound::model::Roar`).
    #[serde(default)]
    pub roars: Vec<[f64; 4]>,
    /// A turbine's gas generator, if the engine is one, or the spool of
    /// the jets.
    #[serde(default)]
    pub compressor: Option<CompressorTable>,
    /// The fan of turbofans.
    #[serde(default)]
    pub fan: Option<FanTable>,
    /// The engine's exhaust, if it is heard.
    #[serde(default)]
    pub exhaust: Option<ExhaustTable>,
    /// How far the game turns the aircraft up, dB, outside and in the
    /// cockpit (`Table::gains`); as loud as it is if not given.
    #[serde(default)]
    pub recording_level: [f64; 2],
    /// A helicopter's main and tail rotors, and the horn of a slow rotor, Pa
    /// rms in the cockpit.
    #[serde(default)]
    pub rotors: Option<[RotorTable; 2]>,
    #[serde(default)]
    pub horn: f64,
}

/// What is fitted of `sound::rotor::Blades`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct RotorTable {
    pub unsteady: f64,
    pub slap: f64,
    pub noise: f64,
    pub inside: f64,
}

impl Table {
    /// The gain of a recording of the aircraft, outside and in the cockpit.
    /// Aircraft differ by some 25 dB: with the output set for the loudest a
    /// quiet one would not be heard. Each has its own level, as a recordist
    /// sets one, so that at full power all are about as loud
    /// (sound/tests/synth.rs). The voices keep the sound pressure as it is.
    pub fn gains(&self) -> [f64; 2] {
        self.recording_level.map(|db| 10f64.powf(db / 20.0))
    }
}

/// `[sound.exhaust]`: where the exhaust leaves (from the propeller's hub,
/// body axes, m) and a turbine's or a piston engine's figures; the rated
/// torque and a turbine's jet thrust come from the flight model's engine.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ExhaustTable {
    pub position: [f64; 3],
    #[serde(default)]
    pub turbine: Option<TurbineTable>,
    #[serde(default)]
    pub piston: Option<PistonTable>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct TurbineTable {
    pub mass_flow: f64,
    pub pressure_ratio: f64,
    pub temperature_rise: f64,
    pub jet_temperature: f64,
    pub nozzle_area: f64,
}

/// `sound::exhaust::Piston`, `orders` in decibels.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct PistonTable {
    pub cylinders: u32,
    pub displacement: f64,
    pub exhaust_temperature: f64,
    /// 1 if not given.
    #[serde(default = "one")]
    pub gearing: f64,
    pub decay: f64,
    /// As many as the cylinders, or all (`sound::exhaust::every_order`), dB.
    pub orders: Vec<f64>,
    pub noise: [f64; 2],
    /// `sound::exhaust::Piston::idle`: outside, and in the cockpit. One
    /// alone is for both.
    #[serde(default)]
    pub idle: Vec<RhythmTable>,
    pub roughness: f64,
    pub muffler: f64,
    /// 0 if not given.
    #[serde(default)]
    pub clatter: f64,
}

/// `sound::exhaust::Rhythm`: each order's level, dB, and phase, degrees.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct RhythmTable {
    pub orders: Vec<[f64; 2]>,
    pub swells: Vec<[f64; 2]>,
    /// Bands of noise: the corners `low`, `high` and `end`, Hz, and the rms
    /// over the orders'. None if not given.
    #[serde(default)]
    pub hiss: [f64; 4],
    #[serde(default)]
    pub rumble: [f64; 4],
    #[serde(default = "one")]
    pub propeller: f64,
}

impl RhythmTable {
    fn rhythm(&self) -> sound::exhaust::Rhythm {
        let tone = |of: &[[f64; 2]], i: usize| {
            of.get(i).map_or(sound::model::Tone::default(), |[db, degrees]| {
                let (sin, cos) = degrees.to_radians().sin_cos();
                let size = 10f64.powf(db / 20.0);
                sound::model::Tone { cos: size * cos, sin: size * sin }
            })
        };
        let band = |[low, high, end, rms]: [f64; 4]| sound::model::Band { low, high, end, rms };
        sound::exhaust::Rhythm {
            orders: sound::exhaust::Orders(std::array::from_fn(|i| tone(&self.orders, i))),
            swells: std::array::from_fn(|i| tone(&self.swells, i)),
            hiss: band(self.hiss),
            rumble: band(self.rumble),
            propeller: self.propeller,
        }
    }
}

/// `sound::fan::Fan`: its speed and its design point are the flight model's.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct FanTable {
    pub blades: f64,
    pub diameter: f64,
    pub lining: [f64; 2],
    pub core_blades: [f64; 2],
    pub core_rpm: f64,
    pub stages: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct CompressorTable {
    /// Blades of the first rotor.
    pub blades: u32,
    /// Speed at 100 %, rev/min.
    pub rpm: f64,
    /// Speed at ground idle (the engine's `ground_idle_power`, else its
    /// `idle_power`), as a fraction of 100 %.
    pub idle_speed: f64,
    /// The speed at which the whine is loudest, as a fraction of 100 %
    /// (`sound::Compressor::loudest`); 1 if not given.
    #[serde(default = "one")]
    pub loudest: f64,
    /// The whine at 1 m at that speed, Pa rms, ahead of the engine.
    pub level: f64,
    /// The same behind it; by `sound::model::WHINE_BEHIND` if not given.
    #[serde(default)]
    pub level_behind: Option<f64>,
    /// The other tones: how many times a turn, and the levels ahead and behind
    /// (`sound::Compressor::tones`).
    #[serde(default)]
    pub tones: Vec<[f64; 3]>,
    /// `sound::Compressor::uneven` and `haze`.
    #[serde(default)]
    pub uneven: f64,
    #[serde(default)]
    pub haze: f64,
    /// The gearbox, if its tones are heard.
    #[serde(default)]
    pub gearbox: Option<GearboxTable>,
    /// The compressor's hiss, ahead and behind.
    #[serde(default)]
    pub hiss: [f64; 2],
    /// The shaft's tone, likewise (`sound::model::SHAFT_ORDER`).
    #[serde(default)]
    pub shaft_level: f64,
    #[serde(default)]
    pub shaft_inside: f64,
}

/// `sound::model::Gearbox`, its tones as `CompressorTable::tones`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct GearboxTable {
    pub shift: f64,
    pub ratio: f64,
    pub tones: Vec<[f64; 3]>,
}

/// As many tones as the model takes, of those listed.
fn rotors<const N: usize>(tones: &[[f64; 3]]) -> [sound::model::Rotor; N] {
    std::array::from_fn(|i| tones.get(i).map_or_else(Default::default, |t| sound::model::Rotor { blades: t[0], level: [t[1], t[2]] }))
}

/// The `[sound]` table of a flight model file, if it has one.
pub fn table(flight_json: &str) -> Result<Option<Table>, String> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        sound: Option<Table>,
    }
    serde_json::from_str::<File>(flight_json).map(|f| f.sound).map_err(|e| e.to_string())
}

/// The propeller's blades as the flight model has them.
fn blades(ac: &Aircraft, p: &sim::propulsion::Propeller, table: &Table) -> sound::Propeller {
    let radius = p.radius;
    let stations = &p.stations;
    let n = stations.len().min(sound::model::STATIONS);
    // Evenly through the flight model's stations when it has more.
    let picked: Vec<_> = (0..n).map(|i| &stations[i * (stations.len() - 1) / (n - 1).max(1)]).collect();
    let (z0, z1) = (picked[0].radius / radius, picked[n - 1].radius / radius);
    let mut out = [sound::Station::default(); sound::model::STATIONS];
    for (o, s) in out.iter_mut().zip(&picked) {
        let z = s.radius / radius;
        let t = if z1 > z0 { (z - z0) / (z1 - z0) } else { 0.0 };
        *o = sound::Station {
            z,
            chord: s.chord * p.chord_scale,
            thickness: table.thickness[0] + t * (table.thickness[1] - table.thickness[0]),
        };
    }
    sound::Propeller {
        blades: p.blades,
        radius,
        stations: out,
        count: n,
        direction: p.direction,
        nacelle: nacelle(ac, p.hub.x),
        lift_slope: match ac.description.sections.get(&p.section) {
            Some(s) => s.low_speed().lift_slope,
            None => std::f64::consts::TAU,
        },
        ingestion: table.ingestion,
    }
}

/// A helicopter's rotor.
fn rotor(ac: &Aircraft, b: &sim::helicopter::Blades, direction: f64, fitted: &RotorTable) -> sound::rotor::Blades {
    let near = |z: f64| b.stations.iter().min_by(|x, y| (x[0] - z * b.radius).abs().total_cmp(&(y[0] - z * b.radius).abs())).map_or(0.0, |s| s[1]);
    sound::rotor::Blades {
        count: b.blades,
        radius: b.radius,
        root: b.stations[0][0] / b.radius,
        chord: near(0.7),
        thickness: b.thickness,
        hub: (b.hub - ac.rotor.hub).to_array(),
        axis: b.axis.normalize().to_array(),
        direction,
        unsteady: fitted.unsteady,
        slap: fitted.slap,
        noise: fitted.noise,
        inside: fitted.inside,
    }
}

/// The aircraft's sound: its propeller's blades as the flight model has
/// them, its wing, and the table's.
pub fn aircraft(ac: &Aircraft, table: &Table) -> sound::Aircraft {
    let propeller = ac.description.propeller.as_ref().map(|p| blades(ac, p, table));
    let rated = ac.engine.map_or(1.0, |e| e.rated_power());
    let compressor = table.compressor.as_ref().map(|c| {
        let idle = match &ac.engine {
            Some(sim::propulsion::Engine::Turboprop(t)) => t.ground_idle_power.unwrap_or(t.idle_power),
            _ => 0.0,
        };
        let behind = c.level_behind.unwrap_or(c.level * 10f64.powf(sound::model::WHINE_BEHIND / 20.0));
        sound::Compressor {
            blades: c.blades,
            rpm: c.rpm,
            idle_speed: c.idle_speed,
            idle_power: idle / rated,
            loudest: c.loudest,
            level: [c.level, behind],
            tones: rotors(&c.tones),
            gearbox: c.gearbox.as_ref().map_or_else(Default::default, |g| sound::model::Gearbox { shift: g.shift, ratio: g.ratio, tones: rotors(&g.tones) }),
            uneven: c.uneven,
            haze: c.haze,
            hiss: c.hiss,
            shaft_level: c.shaft_level,
            shaft_inside: c.shaft_inside,
        }
    });
    let rotors = ac.helicopter.as_ref().zip(table.rotors).map_or_else(Default::default, |(h, [main, tail])| {
        let d = &h.description;
        [rotor(ac, &d.main.blades, d.main.direction, &main), rotor(ac, &d.tail.blades, 1.0, &tail)]
    });
    // A helicopter's dimensions are its rotor's: it has no wing to hear.
    let (wing_area, wing_span) = if ac.helicopter.is_some() { (0.0, 0.0) } else { (ac.wing_area, ac.wing_span) };
    // The wing's noise from the centre of gravity, relative to the hub.
    let wing = -ac.rotor.hub;
    sound::Aircraft {
        propeller,
        compressor,
        fan: table.fan.as_ref().zip(ac.jets.iter().find_map(|j| match &j.engine {
            sim::jet::JetEngine::Turbofan(t) => Some(t),
            _ => None,
        })).map(|(f, t)| {
            // The standard day at sea level, ISO 2533.
            let [_, design] = sound::fan::tip_mach(f.diameter, t.rpm / 60.0, t.airflow, 1.225, 340.294);
            sound::fan::Fan { blades: f.blades, rpm: t.rpm, diameter: f.diameter, design, lining: f.lining, core_blades: f.core_blades, core_rpm: f.core_rpm, stages: f.stages }
        }),
        roars: std::array::from_fn(|i| table.roars.get(i).map_or_else(Default::default, |r| sound::model::Roar { frequency: r[0], q: r[1], level: [r[2], r[3]] })),
        exhaust: table.exhaust.as_ref().map(|e| sound::exhaust::Exhaust {
            position: e.position,
            turbine: e.turbine.map(|t| sound::exhaust::Turbine {
                mass_flow: t.mass_flow,
                pressure_ratio: t.pressure_ratio,
                temperature_rise: t.temperature_rise,
                jet_temperature: t.jet_temperature,
                nozzle_area: t.nozzle_area,
                jet_thrust: match &ac.engine {
                    Some(sim::propulsion::Engine::Turboprop(t)) => t.jet_thrust,
                    _ => 0.0,
                },
            }),
            piston: e.piston.as_ref().map(|p| sound::exhaust::Piston {
                cylinders: p.cylinders,
                displacement: p.displacement,
                rated_torque: ac.engine.map_or(0.0, |e| e.rated_power() / e.rated_speed()),
                exhaust_temperature: p.exhaust_temperature,
                gearing: p.gearing,
                decay: p.decay,
                orders: sound::exhaust::every_order(&p.orders.iter().map(|db| 10f64.powf(db / 20.0)).collect::<Vec<_>>()),
                noise: p.noise,
                idle: p.idle.last().map(|last| std::array::from_fn(|i| p.idle.get(i).unwrap_or(last).rhythm())),
                roughness: p.roughness,
                muffler: p.muffler,
                clatter: p.clatter,
            }),
        }),
        rotors,
        horn: table.horn,
        airframe: sound::Airframe { wing_area, wing_span, wing: wing.to_array() },
        cabin: sound::Cabin { surface_density: table.canopy_density, run: table.canopy_run, area: table.canopy_area, transfer: table.structure_transfer, wall: table.wall_transfer, engine: table.engine_transfer, air: table.cabin_air, resonances: std::array::from_fn(|i| table.resonances.get(i).copied().unwrap_or_default()) },
    }
}

/// An instant's inputs for a listener at `listener` (ECEF, m) who rides
/// with the aircraft, inside it or not.
pub fn inputs(ac: &Aircraft, earth: &Earth, s: &State, listener: DVec3, inside: bool) -> sound::Inputs {
    flown(ac, earth, s, &sim::Controls::default(), listener, inside)
}

/// The same with the controls, which a helicopter's sound follows.
pub fn flown(ac: &Aircraft, earth: &Earth, s: &State, controls: &sim::Controls, listener: DVec3, inside: bool) -> sound::Inputs {
    let h = sim::heard(ac, earth, s, controls);
    let body = s.att.conjugate() * (listener - s.pos) - ac.rotor.hub;
    let jet = |i: usize| {
        let (Some(at), out) = (ac.jets.get(i), h.jets[i]) else {
            return sound::exhaust::Jet::default();
        };
        sound::exhaust::Jet {
            nozzle: (at.nozzle - ac.rotor.hub).to_array(),
            speed: s.jets[i].speed,
            // The core's alone, where there is a stream round it.
            thrust: if out.bypass_flow > 0.0 { (out.airflow - out.bypass_flow) * out.jet_velocity } else { out.gross },
            velocity: out.jet_velocity,
            temperature: out.jet_temperature,
            flow: out.airflow - out.bypass_flow,
            delivery_pressure: out.delivery_pressure,
            delivery_temperature: out.delivery_temperature,
            rise: out.turbine_temperature - out.delivery_temperature,
            bypass_flow: out.bypass_flow,
            bypass_velocity: out.bypass_velocity,
            turbine_drop: out.turbine_drop,
            fan_rise: out.fan_rise,
            core_speed: out.core_speed,
        }
    };
    sound::Inputs {
        jets: std::array::from_fn(jet),
        shaft_speed: h.shaft_speed,
        thrust: h.thrust,
        torque: h.torque,
        core: h.core,
        velocity: h.velocity.to_array(),
        axis: ac.rotor.axis.to_array(),
        density: h.air.density,
        speed_of_sound: h.air.speed_of_sound,
        viscosity: h.air.viscosity,
        listener: body.to_array(),
        listener_velocity: [0.0; 3],
        inside,
        inflow: h.inflow.to_array(),
        induced: h.induced,
        blasts: Default::default(),
        ground: Default::default(),
        rain: s.around.rain(s.time),
        rotors: h.rotors.map(|r| sound::rotor::Spin { speed: r.speed, thrust: r.thrust, torque: r.torque, through: r.through }),
        horn: h.horn,
    }
}

/// The ground's flow resistivity at a latitude and longitude, rad, Pa s/m^2
/// (`sound::ground`'s `GRASS`, `PAVED` and `WATER`).
pub type Resistivity<'a> = &'a dyn Fn(f64, f64) -> f64;

/// The ground that returns the aircraft's sound to a `camera` outside (ECEF,
/// m): its plane where the straight way between the camera and the propeller's
/// mirror image meets it, with the terrain's slope there.
pub fn below(ac: &Aircraft, earth: &Earth, s: &State, camera: DVec3, resistivity: Resistivity) -> sound::ground::Below {
    let hub = s.pos + s.att * ac.rotor.hub;
    let over = |p: DVec3| {
        let g = geodesy::from_ecef(p);
        g.height - (earth.ground)(g.lat, g.lon)
    };
    let mut heights = [over(hub), over(camera)];
    // So high that nothing would come back in time to be heard.
    let none = sound::ground::Below::default();
    if heights[0].min(heights[1]) * 2.0 - hub.distance(camera) > HIGH {
        return none;
    }
    let mut found = none;
    // The second time with the plane that the first has found.
    for _ in 0..2 {
        let [from, to] = heights;
        if from <= 0.0 || to <= 0.0 {
            return none;
        }
        let place = geodesy::local(camera + (hub - camera) * (to / (from + to)));
        let g = place.geodetic;
        // The slope of as much ground as takes part, not of its last bump.
        let reach = ((from + to) / 4.0).clamp(5.0, 50.0);
        let rise = |way: DVec3| {
            let [a, b] = [way, -way].map(|way| place.offset(way * reach));
            ((earth.ground)(a.lat, a.lon) - (earth.ground)(b.lat, b.lon)) / (2.0 * reach)
        };
        let up = place.frame * DVec3::new(-rise(DVec3::X), -rise(DVec3::Y), -1.0).normalize();
        let on = geodesy::to_ecef(geodesy::Geodetic { height: (earth.ground)(g.lat, g.lon), ..g });
        heights = [hub, camera].map(|p| (p - on).dot(up));
        found = sound::ground::Below { up: (s.att.conjugate() * up).to_array(), height: heights[0], resistivity: resistivity(g.lat, g.lon) };
    }
    found
}

/// The least way more, m, from which on no return is looked for.
const HIGH: f64 = 150.0;

/// What the camera of a flight at `camera` (ECEF, m) hears, and the gain of
/// its recording: the ground observer stands still while the aircraft
/// passes, and sets its level for each shot (`Observer::gain`). Outside, the
/// ground of that `resistivity` returns the sound.
pub fn at_camera(ac: &Aircraft, earth: &Earth, flight: &Flight, camera: DVec3, resistivity: Resistivity) -> (sound::Inputs, f64) {
    let s = &flight.state;
    let inside = flight.camera == Camera::Cockpit;
    let ground = if inside { Default::default() } else { below(ac, earth, s, camera, resistivity) };
    let heard = sound::Inputs { ground, ..flown(ac, earth, s, &flight.controls, camera, inside) };
    if flight.camera != Camera::Observer {
        return (heard, 1.0);
    }
    let shot = flight.observer.unwrap_or_else(|| Observer::start(ac, earth, flight));
    let passing = s.att.conjugate() * -s.vel;
    (sound::Inputs { listener_velocity: passing.to_array(), ..heard }, shot.gain(ac, camera.distance(s.pos)))
}

/// The radius of the body at the propeller: the first circle of the
/// flight model's profile of its fuselage behind the disc (the cowling's
/// front), 0 if it has none.
fn nacelle(ac: &Aircraft, hub: f64) -> f64 {
    ac.description
        .bodies
        .iter()
        .flat_map(|b| &b.profile)
        .filter(|p| p[0] <= hub)
        .max_by(|a, b| a[0].total_cmp(&b[0]))
        .map_or(0.0, |p| p[3])
}

fn ingestion() -> f64 {
    sound::model::INGESTION
}

fn one() -> f64 {
    1.0
}
