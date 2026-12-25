//! Landmarks: structures that stand out of the terrain, as they are
//! known before a model is made of them, and what is made of them.
//!
//! A landmark's model is a pure function of a description of it, run in
//! the build: a girder bridge of this centreline, this deck, these
//! piers. The descriptions are plain data, kept with the files the build
//! makes on the way to them:
//!
//! - records (`//landmark/records`): `osm`, a piece of OpenStreetMap;
//!   `nbi`, a bridge's record in the National Bridge Inventory; `faa`,
//!   an airport's record.
//! - bridges (`//landmark/bridges`): `bridge`, a girder bridge as
//!   measured; `profile`, its deck in another survey; `span`, every
//!   bridge of the map; `girder` and `viaduct`, their plans and the
//!   generators of their shapes.
//! - airports (`//landmark/airports`): `airport`, as measured;
//!   `aerodrome`, its plan and the generator of its shape; `pavement`,
//!   its pavement and paint as flat shapes.
//! - formats (`//landmark/format`): `plan`, the frame; `basis`, what a
//!   number rests on; `mesh`, a shape at one level of detail as the page
//!   downloads it; `occlusion`, the sky each vertex sees, baked in;
//!   `index`, the list of landmarks the page reads; `budget`, what one
//!   landmark may cost the page; `bridges`, the
//!   bridges of the map as the page draws them; `paving`, an airport's
//!   pavement as meshes, as the page reads it.
//!
//! This crate is all of them under one name. What uses one kind links
//! its crate alone, under this name, and is rebuilt only when that
//! changes (`landmark/BUILD.bazel`). The surveyor (`surveyor/`) writes
//! the descriptions and the modeller (`modeller/`) the rest; the rules
//! are in `landmark/defs.bzl`.

pub use landmark_airports::{aerodrome, airport, pavement};
pub use landmark_bridges::{bridge, embankment, girder, grade, profile, span, viaduct};
pub use landmark_format::{basis, bridges, budget, index, mesh, occlusion, paving, plan};
pub use landmark_records::{faa, nbi, osm, stands};
