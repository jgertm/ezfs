//! What the `sound` crate needs of a flight: the aircraft's sound from its
//! flight model and its `[sound]` table (flight.toml, carried into
//! flight.json), and an instant's inputs from the state and where the
//! listener is.

use glam::DVec3;
use serde::Deserialize;
use sim::{Aircraft, Earth, State};

/// The `[sound]` table of an aircraft's flight.toml: what its sound needs
/// that the flight model has no use for.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Table {
    /// The propeller blades' thickness over chord at the root station and
    /// at the tip, straight between.
    pub thickness: [f64; 2],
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
    /// A turbine's gas generator, if the engine is one.
    #[serde(default)]
    pub compressor: Option<CompressorTable>,
    /// The engine's exhaust, if it is heard.
    #[serde(default)]
    pub exhaust: Option<ExhaustTable>,
}

/// `[sound.exhaust]`: where the exhaust leaves (from the propeller's hub,
/// body axes, m) and a turbine's or a piston engine's figures; the rated
/// power and a turbine's jet thrust come from the flight model's engine.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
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

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct PistonTable {
    pub cylinders: u32,
    pub displacement: f64,
    pub exhaust_temperature: f64,
    pub pulse: f64,
    pub muffler: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct CompressorTable {
    #[serde(default)]
    pub twin_detune: f64,
    /// Blades of the first rotor.
    pub blades: u32,
    /// Speed at 100 %, rev/min.
    pub rpm: f64,
    /// Speed at ground idle (the engine's `ground_idle_power`, else its
    /// `idle_power`), as a fraction of 100 %.
    pub idle_speed: f64,
    /// The whine at 1 m and 100 %, Pa rms.
    pub level: f64,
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

/// The aircraft's sound: its propeller's blades as the flight model has
/// them, its wing, and the table's.
pub fn aircraft(ac: &Aircraft, table: &Table) -> sound::Aircraft {
    let p = &ac.description.propeller;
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
    let compressor = table.compressor.map(|c| {
        let idle = match &ac.engine {
            sim::propulsion::Engine::Turbojet(_) => 0.025,
            sim::propulsion::Engine::Turboprop(t) => t.ground_idle_power.unwrap_or(t.idle_power) / t.rated_power,
            sim::propulsion::Engine::Piston(_) => 0.0,
        };
        sound::Compressor { twin_detune: c.twin_detune, blades: c.blades, rpm: c.rpm, idle_speed: c.idle_speed, idle_power: idle, level: c.level }
    });
    // The wing's noise from the centre of gravity, relative to the hub.
    let wing = -ac.rotor.hub;
    sound::Aircraft {
        propeller: (p.blades > 0 && n > 0).then_some(sound::Propeller {
            blades: p.blades,
            radius,
            stations: out,
            count: n,
            direction: p.direction,
            nacelle: nacelle(ac),
            lift_slope: match ac.description.sections.get(&p.section) {
                Some(sim::section::Section::Subsonic(s)) => s.lift_slope,
                None => std::f64::consts::TAU,
            },
        }),
        compressor,
        exhaust: table.exhaust.map(|e| sound::exhaust::Exhaust {
            position: e.position,
            turbine: e.turbine.map(|t| sound::exhaust::Turbine {
                mass_flow: t.mass_flow,
                pressure_ratio: t.pressure_ratio,
                temperature_rise: t.temperature_rise,
                jet_temperature: t.jet_temperature,
                nozzle_area: t.nozzle_area,
                jet_thrust: match &ac.engine {
                    sim::propulsion::Engine::Turbojet(j) => j.wet_thrust,
                    sim::propulsion::Engine::Turboprop(t) => t.jet_thrust,
                    sim::propulsion::Engine::Piston(_) => 0.0,
                },
            }),
            piston: e.piston.map(|p| sound::exhaust::Piston {
                cylinders: p.cylinders,
                displacement: p.displacement,
                rated_power: ac.engine.rated_power(),
                exhaust_temperature: p.exhaust_temperature,
                pulse: p.pulse,
                muffler: p.muffler,
            }),
        }),
        airframe: sound::Airframe { wing_area: ac.wing_area, wing_span: ac.wing_span, wing: wing.to_array() },
        cabin: sound::Cabin { surface_density: table.canopy_density, run: table.canopy_run, area: table.canopy_area, transfer: table.structure_transfer, wall: table.wall_transfer },
    }
}

/// An instant's inputs for a listener at `listener` (ECEF, m) who rides
/// with the aircraft, inside it or not.
pub fn inputs(ac: &Aircraft, earth: &Earth, s: &State, controls: &sim::Controls, listener: DVec3, inside: bool) -> sound::Inputs {
    let h = sim::heard(ac, earth, s, controls);
    let body = s.att.conjugate() * (listener - s.pos) - ac.rotor.hub;
    sound::Inputs {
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
    }
}

/// The radius of the body at the propeller: the first circle of the
/// flight model's profile of its fuselage behind the disc (the cowling's
/// front), 0 if it has none.
fn nacelle(ac: &Aircraft) -> f64 {
    let hub = ac.description.propeller.hub.x;
    ac.description
        .bodies
        .iter()
        .flat_map(|b| &b.profile)
        .filter(|p| p[0] <= hub)
        .max_by(|a, b| a[0].total_cmp(&b[0]))
        .map_or(0.0, |p| p[3])
}

fn one() -> f64 {
    1.0
}
