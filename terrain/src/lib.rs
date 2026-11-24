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
//! samples. Which tiles exist is recorded in an index; see `index`.

mod address;
mod codec;
mod geoid;
mod index;
mod pack;
mod store;
mod tile;

pub use address::TileId;
pub use codec::{DecodeError, decode, encode};
pub use geoid::Geoid;
pub use index::{Index, IndexError, TileSet};
pub use store::Tiles;
pub use tile::{GRID, QUANTUM, Tile};
