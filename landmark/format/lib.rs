//! The formats every landmark shares, and the frame and provenance of
//! their plans: what the page reads and every generator writes.
//!
//! - `plan`: the spatial frame a landmark is planned in.
//! - `basis`: what a number of a plan rests on.
//! - `mesh`: a landmark's shape at one level of detail, as the page
//!   downloads it.
//! - `occlusion`: how much of the sky each vertex of a shape sees past
//!   the shape itself, baked into it.
//! - `trees`: a tile of trees, and the shapes of their kinds.
//! - `index`: the list of landmarks the page reads.
//! - `budget`: what one landmark may cost the page.
//! - `bridges`: every bridge of the map as the page draws them.
//! - `paving`: the levels of an airport's pavement as meshes, as the
//!   page reads them (`landmark_paving` makes them).
//!
//! The modules are `landmark/src/`'s; `//landmark` re-exports them
//! with the rest.
pub use landmark_geometry::{basis, bridges, mesh, occlusion, paving, plan, trees};

#[path = "../src/index.rs"]
pub mod index;

/// What one landmark may cost the page, checked as the list is built.
#[path = "../src/budget.rs"]
pub mod budget;
