//! The ground as the page draws it, read from a built terrain set's
//! files: the height of the finest tile there is at a point. For the
//! build's tools, which hold what they make to that ground: a deck meets
//! the road drawn on it, and clears the road drawn under it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use terrain::{Surface, Tile, TileId};

/// A terrain set's block directories (`<name>_<block level>_<x>_<y>`,
/// `terrain::index`), each with its tiles at `<level>/<x>/<y>.ter`.
pub struct Ground {
    blocks: HashMap<TileId, PathBuf>,
    block_level: u8,
    leaf_level: u8,
    /// Read as they are asked about, by any thread: the build's tools
    /// ask of many decks at once.
    loaded: RwLock<HashMap<TileId, Option<Arc<Tile>>>>,
}

impl Ground {
    /// Reads nothing yet: tiles are read as they are asked about.
    pub fn new(dirs: &[PathBuf], leaf_level: u8) -> Result<Ground, String> {
        let mut blocks = HashMap::new();
        let mut block_level = None;
        for dir in dirs {
            let name = dir.file_name().and_then(|n| n.to_str()).ok_or(format!("{}: not a block directory", dir.display()))?;
            let parts: Vec<&str> = name.rsplitn(4, '_').collect();
            let number = |n: usize| parts.get(n).and_then(|p| p.parse::<u32>().ok()).ok_or(format!("{name}: not <name>_<level>_<x>_<y>"));
            let (y, x, level) = (number(0)?, number(1)?, number(2)? as u8);
            if *block_level.get_or_insert(level) != level {
                return Err(format!("{name}: blocks of two levels"));
            }
            blocks.insert(TileId { level, x, y }, dir.clone());
        }
        let block_level = block_level.ok_or("no terrain blocks")?;
        Ok(Ground { blocks, block_level, leaf_level, loaded: RwLock::new(HashMap::new()) })
    }

    /// A tile of the set, if it has it.
    pub fn tile(&self, id: TileId) -> Option<Arc<Tile>> {
        if let Some(tile) = self.loaded.read().expect("no reader panics").get(&id) {
            return tile.clone();
        }
        let tile = self.blocks.get(&id.ancestor(self.block_level)).and_then(|dir| {
            let path: PathBuf = dir.join(id.path());
            let bytes = std::fs::read(&path).ok()?;
            terrain::decode(&bytes).ok().map(Arc::new)
        });
        // Two threads may read the same tile at once: the first to
        // finish is kept, and both have the same tile.
        self.loaded.write().expect("no writer panics").entry(id).or_insert(tile).clone()
    }

    /// The set's finest level.
    pub fn leaf_level(&self) -> u8 {
        self.leaf_level
    }

    /// The finest tile there is at a point given in degrees.
    pub fn finest(&self, lat: f64, lon: f64) -> Option<Arc<Tile>> {
        (self.block_level..=self.leaf_level).rev().find_map(|level| self.tile(TileId::containing(level, lat, lon)))
    }

    /// The height of the ground above the ellipsoid at a point given in
    /// degrees, m: the finest tile's. `None` outside the set.
    pub fn height(&self, lat: f64, lon: f64) -> Option<f64> {
        self.finest(lat, lon).map(|tile| tile.height(lat, lon))
    }

    /// The share of water there, 0 to 1.
    pub fn water(&self, lat: f64, lon: f64) -> Option<f64> {
        self.finest(lat, lon).map(|tile| tile.water(lat, lon))
    }

    /// Whether the set has a block at a point.
    pub fn covers(&self, lat: f64, lon: f64) -> bool {
        self.blocks.contains_key(&TileId::containing(self.block_level, lat, lon))
    }
}

/// The block directories among `paths`: those named as a set's blocks.
pub fn blocks(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths.iter().filter(|p| Path::new(p).is_dir()).cloned().collect()
}
