//! Bridges: a girder bridge as measured (`bridge`, `profile`), every
//! bridge of the map (`span`), and the generators of their shapes
//! (`girder`, `viaduct`).
//!
//! The modules are `landmark/src/`'s; `//landmark` re-exports them
//! with the rest. The formats and records they use are re-exported
//! here as they are in `//landmark`, so that a module names them as
//! `crate::index`, and a tool that links this alone names them as
//! `landmark::index`.
pub use landmark_format::{basis, bridges, index, mesh, occlusion, paving, plan};
pub use landmark_records::{faa, nbi, osm};

#[path = "../src/bridge.rs"]
pub mod bridge;
#[path = "../src/embankment.rs"]
pub mod embankment;
#[path = "../src/girder.rs"]
pub mod girder;
#[path = "../src/grade.rs"]
pub mod grade;
#[path = "../src/profile.rs"]
pub mod profile;
#[path = "../src/span.rs"]
pub mod span;
#[path = "../src/viaduct.rs"]
pub mod viaduct;
