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
//! The surveyor (`surveyor/`) writes them; the rules are in
//! `landmark/defs.bzl`. Nothing here is drawn yet.

pub mod bridge;
pub mod nbi;
pub mod osm;
pub mod profile;
