//! Roads and railways: the network as OpenStreetMap maps it, cut along
//! the terrain's quadtree and drawn on the terrain by the terrain's own
//! shader; and with them an airport's pavement and paint, areas and
//! marks (`tile::Area`, `tile::Mark`), drawn the same way from the same
//! tiles.
//!
//! # How a road is drawn
//!
//! A road is not a mesh. It is a line with a width, and the terrain's
//! fragment shader (`render/shaders/roads.wgsl`) works out, for every
//! pixel of ground, how much of it the roads nearby cover. So a road
//! lies on the ground that is drawn, whatever level of detail and
//! however many triangles that is: it cannot float over it, sink into
//! it or fight it for depth, and it needs no heights of its own. Its
//! edges are the exact share of each pixel it covers, so a road
//! narrower than a pixel is as much fainter and neither shimmers nor
//! pops (the same rule as `landmark`'s thin parts).
//!
//! # What is in a tile
//!
//! Roads are cut into tiles with the addresses of terrain tiles
//! (`terrain::TileId`) and indexed as terrain tiles are, by a second
//! instance of `terrain::Index` whose set says its files end in
//! `.road`. A tile holds every line that comes within reach of it,
//! simplified to a sixteenth of the tile's sample spacing, of the
//! classes that can be seen where that tile is drawn (`rules`, "How far
//! a road is seen"). `tile` has the file.
//!
//! The page turns a tile into a table for the shader, `grid`: the
//! segments, sides of areas and marks, a quadtree of cells listing those
//! near each, and for ground seen at so flat an angle that a pixel spans
//! many cells, how much of each cell is road.
//!
//! # From the data, and from a rule
//!
//! OpenStreetMap says where a way runs and what kind it is; often how
//! many lanes, sometimes its surface, seldom its width, never where its
//! paint is. What the tags leave open, `rules` fills by the road's
//! class and jurisdiction, each rule with its source, and every line
//! says which of its numbers were tagged (`tile::Basis`).
//!
//! Positions are OpenStreetMap's "WGS 84" taken as this simulation's
//! (README, World); distances are metres on the ellipsoid.

pub mod class;
pub mod grid;
pub mod lighting;
mod packing;
pub mod rules;
pub mod simplify;
pub mod tile;

pub use class::{Class, Surface};
pub use rules::{Jurisdiction, Style};
pub use tile::{Basis, Line, RoadTile};

/// The extension of a road tile's file, and of the set's in the index.
pub const EXTENSION: &str = "road";

/// What must be said wherever these tiles, or anything made from them,
/// are shown: they are OpenStreetMap's data.
/// <https://www.openstreetmap.org/copyright>
pub const ATTRIBUTION: &str = "© OpenStreetMap contributors, Open Database License 1.0, \
                               https://www.openstreetmap.org/copyright";
