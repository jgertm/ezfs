//! The records landmarks are measured from, as the surveyor keeps them:
//!
//! - `osm`: a piece of OpenStreetMap, everything mapped in a box.
//! - `nbi`: one bridge's record in the US National Bridge Inventory.
//! - `faa`: one airport's record in the FAA's NASR.
//! - `stands`: an airport's stands and jet bridges in such a map.
//!
//! The modules are `landmark/src/`'s; `//landmark` re-exports them
//! with the rest. The formats are re-exported here as they are in
//! `//landmark`, so that a survey that links this alone names them as
//! `landmark::plan`.
pub use landmark_geometry::{basis, bridges, mesh, occlusion, paving, plan};

#[path = "../src/faa.rs"]
pub mod faa;
#[path = "../src/nbi.rs"]
pub mod nbi;
#[path = "../src/osm.rs"]
pub mod osm;
#[path = "../src/stands.rs"]
pub mod stands;
