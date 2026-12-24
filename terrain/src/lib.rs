//! Terrain tiles as the simulator and the build's tools read them: the
//! format (`terrain_format`, re-exported here whole), what the ground is
//! between a tile's samples (`Surface`), and the tiles loaded so far
//! (`Tiles`).

pub use terrain_format::*;
pub use terrain_geoid::{Geoid, TILE as GEOID_TILE, label as geoid_label, TileId as GeoidTile};

mod store;
mod surface;

pub use store::{Patch, Tiles};
pub use surface::{Surface, along, height_at};
