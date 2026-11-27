//! Landmarks: structures that stand out of the terrain, as they are
//! known before a model is made of them.
//!
//! A landmark's model will be a pure function of a description of it,
//! run in the build: a girder bridge of this centreline, this deck,
//! these piers. This crate holds the descriptions, as plain data, and
//! the files the build keeps on the way to them:
//!
//! - `osm`: a piece of OpenStreetMap, everything mapped in a box.
//! - `nbi`: one bridge's record in the US National Bridge Inventory.
//! - `bridge`: a girder bridge as measured from those and from lidar.
//! - `profile`: the same deck in another survey, to check the first.
//!
//!
//! and what is made of them:
//!
//! - `girder`: a girder bridge's plan, which fills what its description
//!   leaves open by rules, and the generator, a pure function from the
//!   description, the plan and a tolerance to a shape.
//! - `mesh`: a landmark's shape at one level of detail, as the page
//!   downloads it.
//! - `occlusion`: how much of the sky each vertex of a shape sees past
//!   the shape itself, baked into it.
//! - `index`: the list of landmarks the page reads.
//!
//! The surveyor (`surveyor/`) writes the first four and the modeller
//! (`modeller/`) the rest; the rules are in `landmark/defs.bzl`.

pub mod aerodrome;
pub mod airport;
pub mod bridge;
pub mod bridges;
pub mod faa;
pub mod girder;
pub mod ground;
pub mod index;
pub mod mesh;
pub mod nbi;
pub mod occlusion;
pub mod osm;
pub mod pavement;
pub mod plan;
pub mod profile;
pub mod span;
pub mod viaduct;
