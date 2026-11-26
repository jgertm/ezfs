//! The roads as they were built, read from the files the way a browser
//! reads them: the root of the index, every page it leads to, and a
//! tile by its address. For the tests of the built tiles.

use std::fs;
use std::sync::OnceLock;

use road::RoadTile;
use terrain::{Digest, Index, Page, Presence, TileId};

/// The root of the roads' index.
pub const ROOT: &str = "assets/roads/roads.json";

fn read() -> Index {
    let root = fs::read_to_string(ROOT).unwrap_or_else(|e| panic!("{ROOT}: {e}"));
    let mut index = Index::from_json(&root).unwrap();
    loop {
        let unloaded = index.unloaded_pages();
        if unloaded.is_empty() {
            return index;
        }
        for fetch in unloaded {
            let file = fs::read(&fetch.path).unwrap_or_else(|e| panic!("{}: {e}", fetch.path));
            assert_eq!(Digest::of(&file), fetch.version, "{} is not the page the index names", fetch.path);
            index.insert_page(Page::decode(&file).unwrap()).unwrap();
        }
    }
}

/// The index with every page loaded.
pub fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(read)
}

/// A tile's file, if the index has the tile: under the digest the
/// index names.
pub fn file(id: TileId) -> Option<Vec<u8>> {
    let Presence::Present(digest) = index().presence(id) else {
        return None;
    };
    let path = index().locate(id).expect("a tile that is present has a path");
    let file = fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    assert_eq!(Digest::of(&file), digest, "{path} is not the tile the index names");
    Some(file)
}

/// A tile of roads, if there is one.
pub fn tile(id: TileId) -> Option<RoadTile> {
    file(id).map(|file| {
        let tile = RoadTile::decode(&file).unwrap_or_else(|e| panic!("{id:?}: {e}"));
        assert_eq!(tile.id, id);
        tile
    })
}

/// The tile of a level at a place.
pub fn at(level: u8, lat: f64, lon: f64) -> Option<RoadTile> {
    tile(TileId::containing(level, lat, lon))
}
