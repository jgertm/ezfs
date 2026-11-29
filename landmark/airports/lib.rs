//! Airports: an airport as measured (`airport`), the generator of its
//! plan, buildings, lights and markings (`aerodrome`), and its pavement
//! and paint as flat shapes (`pavement`).
//!
//! The modules are `landmark/src/`'s; `//landmark` re-exports them
//! with the rest. The formats and records they use are re-exported
//! here as they are in `//landmark`, so that a module names them as
//! `crate::index`, and a tool that links this alone names them as
//! `landmark::index`.
pub use landmark_format::{basis, bridges, index, mesh, occlusion, paving, plan};
pub use landmark_records::{faa, nbi, osm};

#[path = "../src/aerodrome.rs"]
pub mod aerodrome;
#[path = "../src/airport.rs"]
pub mod airport;
#[path = "../src/pavement.rs"]
pub mod pavement;
