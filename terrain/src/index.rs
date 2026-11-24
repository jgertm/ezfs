//! Which terrain tiles exist, and where their files are.
//!
//! Tiles are published in sets. A set is every tile from a list of root
//! tiles down to a leaf level: complete subtrees of the quadtree. Sets do
//! not overlap, so a tile belongs to at most one, and coverage of any
//! shape and depth is a list of sets: a coarse one for the whole world,
//! regional ones below it, finer patches below those.
//!
//! The index is a JSON file listing the sets:
//!
//! ```json
//! {
//!   "format": 2,
//!   "sets": [
//!     {
//!       "name": "bay_area",
//!       "dir": "assets/terrain",
//!       "root_level": 8,
//!       "block_level": 8,
//!       "leaf_level": 13,
//!       "roots": [[81, 180], [82, 180]],
//!       "digests": {"bay_area_8_81_180": "3f9a01c2d4e5b677"}
//!     }
//!   ]
//! }
//! ```
//!
//! A set's files are grouped into directories under `dir`, one for each
//! tile at the set's block level and everything below it:
//! `<name>_<block level>_<x>_<y>/<level>/<x>/<y>.ter`. Tiles above the
//! block level, if the roots are, go by root:
//! `<name>_top_<root level>_<x>_<y>/<level>/<x>/<y>.ter`.
//!
//! `digests` gives a digest of each directory's contents, written by the
//! tiler (`tiler/src/index.rs`). A tile asked for as `<path>?v=<digest>`
//! never changes, so the server lets browsers keep it for good; after a
//! rebuild the digest, and so the address, is different. A set without
//! digests is fetched without them and checked with the server each time.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::Deserialize;

use crate::address::TileId;

const FORMAT: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TileSet {
    pub name: String,
    /// Directory holding the set's files, as a path the files are served
    /// under.
    pub dir: String,
    pub root_level: u8,
    /// The level the set's files are grouped into directories at; between
    /// the root and leaf levels.
    pub block_level: u8,
    pub leaf_level: u8,
    /// (x, y) of each root tile, at `root_level`.
    pub roots: BTreeSet<(u32, u32)>,
    /// A digest of each of the set's directories, by directory name. A
    /// tile's file is the same for as long as its directory's digest is,
    /// so a file fetched under a digest can be kept for good.
    #[serde(default)]
    pub digests: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Index {
    pub sets: Vec<TileSet>,
}

#[derive(Debug)]
pub enum IndexError {
    Malformed(String),
    UnsupportedFormat(u32),
    /// Two sets both claim a tile.
    Overlap(String, String, TileId),
}

impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            IndexError::Malformed(e) => write!(f, "malformed terrain index: {e}"),
            IndexError::UnsupportedFormat(v) => write!(f, "unsupported terrain index format {v}"),
            IndexError::Overlap(a, b, id) => write!(
                f,
                "tile sets {a} and {b} both hold tile {}/{}/{}",
                id.level, id.x, id.y
            ),
        }
    }
}

impl std::error::Error for IndexError {}

impl TileSet {
    /// The root of this set that `id` is under, if the set holds `id`.
    fn root_of(&self, id: TileId) -> Option<TileId> {
        if id.level < self.root_level || id.level > self.leaf_level {
            return None;
        }
        let root = id.ancestor(self.root_level);
        self.roots.contains(&(root.x, root.y)).then_some(root)
    }

    fn root_tiles(&self) -> impl Iterator<Item = TileId> + '_ {
        self.roots.iter().map(|&(x, y)| TileId {
            level: self.root_level,
            x,
            y,
        })
    }

    /// A tile both sets hold, if they overlap. Sets are whole subtrees,
    /// so they overlap exactly when a root of one is held by the other.
    fn overlap(&self, other: &TileSet) -> Option<TileId> {
        self.root_tiles()
            .find(|&root| other.root_of(root).is_some())
            .or_else(|| other.root_tiles().find(|&root| self.root_of(root).is_some()))
    }
}

impl Index {
    /// Builds an index, checking that no two sets hold the same tile.
    pub fn new(sets: Vec<TileSet>) -> Result<Index, IndexError> {
        for (n, a) in sets.iter().enumerate() {
            for b in &sets[n + 1..] {
                if let Some(id) = a.overlap(b) {
                    return Err(IndexError::Overlap(a.name.clone(), b.name.clone(), id));
                }
            }
        }
        Ok(Index { sets })
    }

    pub fn from_json(json: &str) -> Result<Index, IndexError> {
        #[derive(Deserialize)]
        struct File {
            format: u32,
            sets: Vec<TileSet>,
        }
        let file: File =
            serde_json::from_str(json).map_err(|e| IndexError::Malformed(e.to_string()))?;
        if file.format != FORMAT {
            return Err(IndexError::UnsupportedFormat(file.format));
        }
        Index::new(file.sets)
    }

    /// The set holding a tile, and the name of the directory its file
    /// is in.
    fn directory(&self, id: TileId) -> Option<(&TileSet, String)> {
        self.sets.iter().find_map(|set| {
            let root = set.root_of(id)?;
            let (group, top) = if id.level >= set.block_level {
                (id.ancestor(set.block_level), "")
            } else {
                (root, "top_")
            };
            let name = format!("{}_{top}{}_{}_{}", set.name, group.level, group.x, group.y);
            Some((set, name))
        })
    }

    /// The path of a tile's file, or `None` if no set holds the tile.
    pub fn locate(&self, id: TileId) -> Option<String> {
        let (set, directory) = self.directory(id)?;
        Some(format!("{}/{directory}/{}", set.dir, id.path()))
    }

    /// The digest of the directory a tile's file is in, if the index
    /// has one.
    pub fn digest(&self, id: TileId) -> Option<&str> {
        let (set, directory) = self.directory(id)?;
        set.digests.get(&directory).map(String::as_str)
    }

    pub fn exists(&self, id: TileId) -> bool {
        self.sets.iter().any(|set| set.root_of(id).is_some())
    }

    /// The tiles to start from: those that exist and have no parent that
    /// does. With a set covering the whole world these are the two
    /// level 0 tiles; without one, the roots of each region.
    pub fn entry_tiles(&self) -> Vec<TileId> {
        self.sets
            .iter()
            .flat_map(TileSet::root_tiles)
            .filter(|root| root.level == 0 || !self.exists(root.ancestor(root.level - 1)))
            .collect()
    }

    /// The finest existing tile containing a point given in degrees.
    pub fn finest(&self, lat: f64, lon: f64) -> Option<TileId> {
        self.sets
            .iter()
            .filter_map(|set| {
                let id = TileId::containing(set.leaf_level, lat, lon);
                set.root_of(id).map(|_| id)
            })
            .max_by_key(|id| id.level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(name: &str, root_level: u8, leaf_level: u8, roots: &[(u32, u32)]) -> TileSet {
        TileSet {
            digests: BTreeMap::new(),
            name: name.into(),
            dir: "tiles".into(),
            root_level,
            block_level: root_level.max(1),
            leaf_level,
            roots: roots.iter().copied().collect(),
        }
    }

    /// The world to level 2, a region below one of its tiles to level 5,
    /// and a patch below one of the region's to level 7.
    fn layered() -> Index {
        Index::new(vec![
            set("world", 0, 2, &[(0, 0), (1, 0)]),
            set("region", 3, 5, &[(4, 2), (5, 2)]),
            set("patch", 6, 7, &[(40, 23)]),
        ])
        .unwrap()
    }

    #[test]
    fn locates_tiles_in_their_set() {
        let index = layered();
        let id = |level, x, y| TileId { level, x, y };
        // The world set is built in blocks at level 1, with level 0 on top.
        assert_eq!(index.locate(id(1, 3, 1)).as_deref(), Some("tiles/world_1_3_1/1/3/1.ter"));
        assert_eq!(index.locate(id(2, 6, 3)).as_deref(), Some("tiles/world_1_3_1/2/6/3.ter"));
        assert_eq!(index.locate(id(0, 1, 0)).as_deref(), Some("tiles/world_top_0_1_0/0/1/0.ter"));
        assert_eq!(index.locate(id(4, 9, 5)).as_deref(), Some("tiles/region_3_4_2/4/9/5.ter"));
        assert_eq!(index.locate(id(7, 81, 47)).as_deref(), Some("tiles/patch_6_40_23/7/81/47.ter"));
        // Below the world but outside the region, and below the region
        // but outside the patch.
        assert_eq!(index.locate(id(3, 0, 0)), None);
        assert_eq!(index.locate(id(6, 41, 23)), None);
        assert_eq!(index.locate(id(8, 162, 94)), None);
    }

    #[test]
    fn starts_from_the_top() {
        let top = |index: &Index| {
            let mut tiles = index.entry_tiles();
            tiles.sort();
            tiles
        };
        let id = |level, x, y| TileId { level, x, y };
        assert_eq!(top(&layered()), vec![id(0, 0, 0), id(0, 1, 0)]);
        // A region with nothing above it is entered at its own roots.
        let alone = Index::new(vec![set("region", 3, 5, &[(4, 2), (5, 2)])]).unwrap();
        assert_eq!(top(&alone), vec![id(3, 4, 2), id(3, 5, 2)]);
    }

    #[test]
    fn finds_the_finest_tile_at_a_point() {
        let index = layered();
        // The patch's root tile spans 67.5 to 64.6875 west and 25.3125
        // to 22.5 south; the region spans 90 to 45 west, 45 to 22.5 south.
        let level = |lat, lon| index.finest(lat, lon).map(|id| id.level);
        assert_eq!(level(-24.0, -66.0), Some(7));
        assert_eq!(level(-30.0, -80.0), Some(5));
        assert_eq!(level(60.0, 100.0), Some(2));
    }

    #[test]
    fn rejects_overlapping_sets() {
        let clash = Index::new(vec![
            set("world", 0, 3, &[(0, 0), (1, 0)]),
            set("region", 3, 5, &[(4, 2)]),
        ]);
        assert!(matches!(clash, Err(IndexError::Overlap(..))), "{clash:?}");
    }

    #[test]
    fn reads_json() {
        let json = r#"{"format": 2, "sets": [{"name": "region", "dir": "tiles",
            "root_level": 3, "block_level": 3, "leaf_level": 5, "roots": [[4, 2], [5, 2]],
            "digests": {"region_3_4_2": "0123456789abcdef"}}]}"#;
        let index = Index::from_json(json).unwrap();
        let mut region = set("region", 3, 5, &[(4, 2), (5, 2)]);
        region.digests.insert("region_3_4_2".into(), "0123456789abcdef".into());
        assert_eq!(index, Index::new(vec![region]).unwrap());
        // A tile under the first root has its directory's digest; one
        // under the second, whose directory has none, does not.
        let leaf = |x, y| TileId { level: 5, x, y };
        assert_eq!(index.digest(leaf(16, 8)), Some("0123456789abcdef"));
        assert_eq!(index.digest(leaf(20, 8)), None);
        assert!(matches!(
            Index::from_json(r#"{"format": 3, "sets": []}"#),
            Err(IndexError::UnsupportedFormat(3))
        ));
    }
}
