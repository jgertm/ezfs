//! Terrain tiles: how the earth's surface is cut up, what one tile holds,
//! and how it is stored in a file. Also the geoid model that says where
//! sea level is.
//!
//! Positions are WGS 84 latitude and longitude, and heights are above the
//! WGS 84 ellipsoid, not above sea level.
//!
//! Tiles form a quadtree over latitude and longitude. Level 0 is two
//! tiles, each 180 degrees square, side by side; every level below halves
//! the tile size. A tile holds a square grid of heights whose outermost
//! samples lie exactly on its edges, so neighbours share their edge
//! samples. Which tiles exist is recorded in an index, a tree of pages
//! under a small root; see `index` and `page`.
//!
//! This is the terrain's format, what the tiler that cuts the tiles
//! links; what the ground is between samples, and the tiles a page has
//! loaded, are `terrain` (`surface`, `store`), which re-exports all of
//! this, so that a change there cuts no tile again.

/// Addresses and the lattice, a crate of their own (`//terrain:address`)
/// for the tools that only need to know where tiles are.
mod address {
    pub use terrain_address::*;
}
mod carve;
mod codec;
mod index;
mod pack;
mod page;
mod tile;

pub use address::TileId;
pub use carve::{CARVE_FORMAT, Carve, CarveArea, CarveSurface, metres_per_degree};
pub use codec::{DecodeError, decode, encode};
pub use index::{Fetch, INDEXES, Index, IndexError, Item, Presence, TileSet};
pub use page::{DIGEST_BYTES, Digest, MAX_DIGESTS, Page, PageError, extent as page_extent};
pub use tile::{FINE_GRADE, GRADE, GRID, GROUND_STEPS, SPAN, Tile, UNIT, on_edge};

/// How a grid of whole numbers is packed: for the geoid model
/// (`//terrain:geoid`), which is a crate of its own.
#[doc(hidden)]
pub use pack::{pack, unpack};

/// Indexes made up for tests, here and in `terrain`.
#[doc(hidden)]
pub use index::testing;
