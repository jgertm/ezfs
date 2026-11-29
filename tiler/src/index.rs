//! Writes the root of the terrain index.
//!
//! The build writes the index's layout: the sets there are, their levels
//! and their root tiles. Every directory of tiles already holds its
//! index pages (see `pages`). This completes the layout with the digest
//! of the top page under each root tile, which makes it the root of the
//! index as `terrain::Index` reads it. Only those few pages are read: no
//! tile is hashed here.
//!
//! The layout is JSON, the root of the index without its format number
//! and with each root tile as `[x, y]`:
//!
//! ```json
//! {"sets": [{"name": "bay_area", "dir": "assets/terrain", "root_level": 8,
//!            "block_level": 8, "leaf_level": 13, "page_levels": [8],
//!            "roots": [[81, 180], [82, 180]]}]}
//! ```
//!
//! A set whose roots are known only once it is built (finer ground
//! under carves, `tiler fine`) names instead the directory they are
//! in, `"roots_from": "<directory>"`, one of those given: its roots are
//! the directories in it named for tiles, each a block at the root
//! level, and a set with none is left out of the index. Such a set says
//! `"finer": true`, which the index keeps (`TileSet::finer`): the page
//! draws it only where it differs from the set above it.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::Deserialize;
use terrain::{Digest, Index, TileId, TileSet};

#[derive(Deserialize)]
struct Layout {
    sets: Vec<SetLayout>,
}

#[derive(Deserialize)]
struct SetLayout {
    name: String,
    dir: String,
    root_level: u8,
    block_level: u8,
    leaf_level: u8,
    page_levels: Vec<u8>,
    /// The extension of the set's files; "ter" unless given.
    #[serde(default = "terrain_extension")]
    extension: String,
    #[serde(default)]
    roots: Vec<(u32, u32)>,
    #[serde(default)]
    roots_from: Option<String>,
    /// The set above made finer where a carve asks (`TileSet::finer`).
    #[serde(default)]
    finer: bool,
}

fn terrain_extension() -> String {
    "ter".into()
}

/// The root of the index for `layout`, with the top pages found in
/// `dirs`, the directories of every set in it.
pub fn build(layout: &str, dirs: &[PathBuf]) -> Result<String, String> {
    let layout: Layout = serde_json::from_str(layout).map_err(|e| format!("layout: {e}"))?;
    let mut by_name: HashMap<String, PathBuf> = dirs
        .iter()
        .filter_map(|dir| Some((dir.file_name()?.to_str()?.to_string(), dir.clone())))
        .collect();
    let mut sets_laid = Vec::new();
    for mut set in layout.sets {
        if let Some(from) = &set.roots_from {
            let dir = by_name.get(from).cloned().ok_or(format!("tile set {}: its directory {from} was not given", set.name))?;
            let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
                .map_err(|e| format!("{}: {e}", dir.display()))?
                .map(|e| e.map(|e| e.path()).map_err(|e| format!("{}: {e}", dir.display())))
                .collect::<Result<_, _>>()?;
            entries.sort();
            for block in entries {
                let root = crate::pages::block_of(&block).ok_or(format!("{}: not named for a tile", block.display()))?;
                if root.level != set.root_level {
                    return Err(format!("{}: not a root of level {}", block.display(), set.root_level));
                }
                set.roots.push((root.x, root.y));
                by_name.insert(block.file_name().unwrap().to_string_lossy().into_owned(), block.clone());
            }
            if set.roots.is_empty() {
                continue;
            }
        }
        sets_laid.push(set);
    }
    let sets = sets_laid.into_iter().map(|set| {
        // Without its top pages yet, to ask where they are.
        let mut set = TileSet {
            name: set.name,
            dir: set.dir,
            root_level: set.root_level,
            block_level: set.block_level,
            leaf_level: set.leaf_level,
            page_levels: set.page_levels,
            extension: set.extension,
            roots: set.roots.into_iter().map(|root| (root, Digest([0; 8]))).collect(),
            finer: set.finer,
        };
        let pages: Vec<Digest> = set
            .roots
            .keys()
            .map(|&(x, y)| {
                let root = TileId { level: set.root_level, x, y };
                let directory = set.directory(root);
                let dir = by_name
                    .get(directory.as_str())
                    .ok_or(format!("tile set {}: its directory {directory} was not given", set.name))?;
                let path = dir.join(root.page_path());
                let page = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                Ok(Digest::of(&page))
            })
            .collect::<Result<_, String>>()?;
        for (digest, page) in set.roots.values_mut().zip(pages) {
            *digest = page;
        }
        Ok(set)
    });
    let index = Index::new(sets.collect::<Result<_, String>>()?).map_err(|e| e.to_string())?;
    Ok(index.to_json())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::{self, Paging};
    use std::path::Path;
    use std::collections::BTreeMap;
    use terrain::{Item, Page, Presence};

    // A small set with all the parts of a large one: two root tiles at
    // level 1, their upper levels in a directory each, blocks at level 3
    // down to level 5, and three levels of pages.
    const ROOTS: [(u32, u32); 2] = [(0, 0), (3, 1)];
    const BLOCK_LEVEL: u8 = 3;
    const LEAF_LEVEL: u8 = 5;
    const PAGE_LEVELS: [u8; 3] = [1, 3, 5];

    fn roots() -> impl Iterator<Item = TileId> {
        ROOTS.into_iter().map(|(x, y)| TileId { level: 1, x, y })
    }

    /// Builds the set's pages and the root of its index over the tile
    /// files in `site`, the way the build's actions do: each block, then
    /// the levels above the blocks, then the root. Returns the root.
    fn index(site: &Path) -> String {
        let paging = Paging {
            page_levels: &PAGE_LEVELS,
            leaf_level: LEAF_LEVEL,
            extension: "ter",
        };
        let blocks: Vec<PathBuf> = roots()
            .flat_map(|root| root.descendants(BLOCK_LEVEL))
            .map(|block| site.join(format!("toy_{BLOCK_LEVEL}_{}_{}", block.x, block.y)))
            .collect();
        for dir in &blocks {
            let block = pages::block_of(dir).unwrap();
            pages::write(dir, block, LEAF_LEVEL, &paging, &HashMap::new()).unwrap();
        }
        let tops: Vec<PathBuf> = roots()
            .map(|root| site.join(format!("toy_top_1_{}_{}", root.x, root.y)))
            .collect();
        for (dir, root) in tops.iter().zip(roots()) {
            pages::write(dir, root, BLOCK_LEVEL - 1, &paging, &pages::blocks(&blocks).unwrap()).unwrap();
        }
        let layout = serde_json::json!({"sets": [{
            "name": "toy",
            "dir": site.to_str().unwrap(),
            "root_level": 1,
            "block_level": BLOCK_LEVEL,
            "leaf_level": LEAF_LEVEL,
            "page_levels": PAGE_LEVELS,
            "roots": ROOTS,
        }]});
        build(&layout.to_string(), &[blocks, tops].concat()).unwrap()
    }

    /// Loads the whole index from its root, and returns it with the
    /// address of every page and tile it leads to.
    fn addresses(root: &str) -> (Index, BTreeMap<Item, String>) {
        let mut index = Index::from_json(root).unwrap();
        let mut found = BTreeMap::new();
        loop {
            let pages = index.unloaded_pages();
            if pages.is_empty() {
                break;
            }
            for fetch in pages {
                let file = fs::read(&fetch.path).unwrap();
                assert_eq!(Digest::of(&file), fetch.version, "{}", fetch.path);
                index.insert_page(Page::decode(&file).unwrap()).unwrap();
                found.insert(fetch.item, fetch.address());
            }
        }
        for (id, digest) in index.tiles() {
            let [fetch] = &index.towards(id)[..] else {
                panic!("{id:?}");
            };
            assert_eq!(fetch.version, digest);
            assert_eq!(Digest::of(&fs::read(&fetch.path).unwrap()), digest, "{}", fetch.path);
            found.insert(fetch.item, fetch.address());
        }
        (index, found)
    }

    #[test]
    fn changing_a_tile_changes_its_address_and_those_of_the_pages_above_it() {
        let site = PathBuf::from(std::env::var("TEST_TMPDIR").unwrap()).join("toy");
        // Every tile but those under one tile of level 4.
        let hole = TileId { level: 4, x: 29, y: 13 };
        let set = Index::new(vec![serde_json::from_value(serde_json::json!({
            "name": "toy", "dir": site.to_str().unwrap(), "root_level": 1, "block_level": BLOCK_LEVEL,
            "leaf_level": LEAF_LEVEL, "page_levels": PAGE_LEVELS,
            "roots": ROOTS.map(|(x, y)| serde_json::json!({"x": x, "y": y, "page": "0000000000000000"})),
        }))
        .unwrap()])
        .unwrap();
        let file = |id: TileId| PathBuf::from(set.locate(id).unwrap());
        let mut tiles = 0;
        for id in (1..=LEAF_LEVEL).flat_map(|level| roots().flat_map(move |root| root.descendants(level))) {
            if id.level > hole.level && id.ancestor(hole.level) == hole {
                continue;
            }
            crate::write(&file(id), format!("tile {}", id.path()).as_bytes()).unwrap();
            tiles += 1;
        }
        assert_eq!(tiles, 2 * 341 - 4);

        let root_before = index(&site);
        let (before, addresses_before) = addresses(&root_before);
        // The index holds every tile there is and no other, and knows
        // that there is nothing in the hole.
        assert_eq!(before.tiles().count(), tiles);
        assert_eq!(before.presence(hole.children()[0]), Presence::Absent);
        assert!(matches!(before.presence(hole), Presence::Present(_)));
        // 2 top pages, 32 for the blocks, and one for each tile at
        // level 5 that exists.
        let pages = addresses_before.keys().filter(|item| matches!(item, Item::Page(_))).count();
        assert_eq!(pages, 2 + 32 + 512 - 4);

        // One tile changes, and everything is built again.
        let changed = TileId { level: 5, x: 61, y: 30 };
        crate::write(&file(changed), b"another tile").unwrap();
        let root_after = index(&site);
        let (_, addresses_after) = addresses(&root_after);

        // New addresses: the tile's, and those of the pages from the one
        // that lists it up to the top. Everything else is where it was.
        let different: Vec<Item> = addresses_before
            .iter()
            .filter(|(item, address)| addresses_after[item] != **address)
            .map(|(item, _)| *item)
            .collect();
        assert_eq!(addresses_before.len(), addresses_after.len());
        assert_eq!(
            different,
            vec![
                Item::Tile(changed),
                Item::Page(changed.ancestor(1)),
                Item::Page(changed.ancestor(3)),
                Item::Page(changed),
            ]
        );
        // In the root, only the root tile above it has a new digest.
        let digests = |root: &str| Index::from_json(root).unwrap().sets[0].roots.clone();
        let (was, is) = (digests(&root_before), digests(&root_after));
        assert_ne!(was[&(3, 1)], is[&(3, 1)]);
        assert_eq!(was[&(0, 0)], is[&(0, 0)]);
    }
}
