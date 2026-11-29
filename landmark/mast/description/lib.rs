//! A self-supporting triangular lattice mast. The survey stores its three
//! legs at two measured sections in local east/north/up metres.
pub use landmark_geometry::plan::Plan;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Array {
    pub name: String,
    pub attribution: String,
    pub plan: Plan,
    pub masts: Vec<Mast>,
}

#[derive(Serialize, Deserialize)]
pub struct Mast {
    pub obstacle: String,
    pub ground: f64,
    pub foot: f64,
    pub top: f64,
    pub sections: [[[f64; 3]; 3]; 2],
}

impl Mast {
    pub fn legs(&self, z: f64) -> [glam::DVec3; 3] {
        std::array::from_fn(|i| {
            let a = glam::DVec3::from_array(self.sections[0][i]);
            let b = glam::DVec3::from_array(self.sections[1][i]);
            a.lerp(b, (z - a.z) / (b.z - a.z))
        })
    }
}
