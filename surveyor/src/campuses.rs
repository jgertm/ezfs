//! The hospital campuses that `hospitals.rs` finds on the map and
//! `hospital_roofs.rs` measures.

use serde::{Deserialize, Serialize};

/// The touchdown and lift-off area: length along the approach and width, or a diameter, m.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tlof {
    Rectangle([f64; 2]),
    Circle(f64),
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Pad {
    pub name: String,
    /// The position of the record that selects the outline, degrees.
    pub record: [f64; 2],
    /// The mapped `aeroway=helipad` outline, or the mapped point.
    pub outline: Option<Vec<[f64; 2]>>,
    pub point: Option<[f64; 2]>,
    pub tlof: Tlof,
    /// The controlling dimension of the design helicopter, m.
    pub d: f64,
    pub msl_ft: f64,
    pub agl_ft: f64,
    pub rooftop: bool,
    pub perimeter_lights: bool,
    /// The primary approach course, degrees true.
    pub course: Option<f64>,
    /// The FAA surface code of the helipad, `SURFACE_TYPE_CODE`: `CONC`, `ASPH`, `MATS`.
    pub surface: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Heliport {
    pub faa: String,
    pub name: String,
    /// The FAA reference point, NAD 83 degrees.
    pub reference: [f64; 2],
    pub elevation_ft: f64,
    pub plate: String,
    pub revised: String,
    pub pads: Vec<Pad>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Outline {
    pub source: i64,
    pub part: bool,
    pub mapped_height: Option<f32>,
    pub mapped_levels: Option<f32>,
    pub parking: bool,
    pub microsoft_height: Option<f32>,
    pub kind: u8,
    pub wall_family: Option<usize>,
    pub wall_colour: Option<[u8; 3]>,
    pub roof_family: Option<usize>,
    pub roof_colour: Option<[u8; 3]>,
    pub rings: Vec<Vec<[f64; 2]>>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Campus {
    pub name: String,
    pub bounds: [f64; 4],
    pub area_m2: f64,
    pub buildings: Vec<Outline>,
    pub heliports: Vec<Heliport>,
}
