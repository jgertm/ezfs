//! The ground as the page draws it, read from a built terrain set's
//! files: the height of the finest tile there is at a point. For the
//! build's tools, which hold what they make to that ground: a deck meets
//! the road drawn on it, and clears the road drawn under it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use terrain::{Surface, Tile, TileId};

/// A terrain set's block directories (`<name>_<block level>_<x>_<y>`,
/// `terrain::index`), each with its tiles at `<level>/<x>/<y>.ter`, and
/// those of the sets of finer ground under it, whose roots are blocks in
/// a directory of the set's name (`tiler fine`).
pub struct Ground {
    blocks: HashMap<TileId, PathBuf>,
    /// The levels of the blocks, coarsest first.
    block_levels: Vec<u8>,
    leaf_level: u8,
    /// Read as they are asked about, by any thread: the build's tools
    /// ask of many decks at once.
    loaded: RwLock<HashMap<TileId, Option<Arc<Tile>>>>,
}

impl Ground {
    /// Reads nothing yet: tiles are read as they are asked about. The
    /// leaf is `leaf_level`, or the finest level a set of finer ground
    /// among `dirs` has.
    pub fn new(dirs: &[PathBuf], leaf_level: u8) -> Result<Ground, String> {
        let block = |dir: &Path| -> Option<TileId> {
            let name = dir.file_name()?.to_str()?;
            let parts: Vec<&str> = name.rsplitn(4, '_').collect();
            let number = |n: usize| parts.get(n).and_then(|p| p.parse::<u32>().ok());
            Some(TileId { level: number(2)? as u8, x: number(1)?, y: number(0)? })
        };
        let mut blocks = HashMap::new();
        let mut leaf_level = leaf_level;
        for dir in dirs {
            if let Some(id) = block(dir) {
                blocks.insert(id, dir.clone());
                continue;
            }
            // A set of finer ground: its roots, and the levels in them.
            let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: not a block directory, nor a set of them: {e}", dir.display()))?;
            for entry in entries {
                let root = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
                let id = block(&root).ok_or(format!("{}: not a block directory", root.display()))?;
                for level in std::fs::read_dir(&root).map_err(|e| format!("{}: {e}", root.display()))? {
                    let name = level.map_err(|e| format!("{}: {e}", root.display()))?.file_name();
                    if let Some(level) = name.to_str().and_then(|n| n.parse::<u8>().ok()) {
                        leaf_level = leaf_level.max(level);
                    }
                }
                blocks.insert(id, root);
            }
        }
        let mut block_levels: Vec<u8> = blocks.keys().map(|id| id.level).collect();
        block_levels.sort_unstable();
        block_levels.dedup();
        if block_levels.is_empty() {
            return Err("no terrain blocks".into());
        }
        Ok(Ground { blocks, block_levels, leaf_level, loaded: RwLock::new(HashMap::new()) })
    }

    /// The block that holds a tile, the finest of those that might.
    fn block_of(&self, id: TileId) -> Option<&PathBuf> {
        self.block_levels.iter().rev().filter(|&&level| level <= id.level).find_map(|&level| self.blocks.get(&id.ancestor(level)))
    }

    /// A tile of the set, if it has it.
    pub fn tile(&self, id: TileId) -> Option<Arc<Tile>> {
        if let Some(tile) = self.loaded.read().expect("no reader panics").get(&id) {
            return tile.clone();
        }
        let tile = self.block_of(id).and_then(|dir| {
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
        (self.block_levels[0]..=self.leaf_level).rev().find_map(|level| self.tile(TileId::containing(level, lat, lon)))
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

    /// `height` and `water` there, with the tile found once.
    pub fn height_and_water(&self, lat: f64, lon: f64) -> Option<(f64, f64)> {
        self.finest(lat, lon).map(|tile| (tile.height(lat, lon), tile.water(lat, lon)))
    }

    /// Whether the set has a block at a point.
    pub fn covers(&self, lat: f64, lon: f64) -> bool {
        self.blocks.contains_key(&TileId::containing(self.block_levels[0], lat, lon))
    }
}

/// The block directories among `paths`: those named as a set's blocks.
pub fn blocks(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths.iter().filter(|p| Path::new(p).is_dir()).cloned().collect()
}
