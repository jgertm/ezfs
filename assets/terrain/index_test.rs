//! Checks the built terrain index against the built tiles: that it
//! lists every tile file there is, under the digest the file has, and
//! nothing else.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::thread;

use built::built;
use terrain::{Digest, MAX_DIGESTS, TileId};

/// Every file under `dir`, as paths that begin with it.
fn files(dir: &Path, found: &mut BTreeSet<String>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, found);
        } else {
            found.insert(path.to_str().unwrap().to_string());
        }
    }
}

#[test]
fn every_tile_listed_is_there_under_its_digest() {
    let index = &built().index;
    let tiles: Vec<(TileId, Digest)> = index.tiles().collect();
    assert!(!tiles.is_empty());
    // A gigabyte to hash: on every core.
    let cores = thread::available_parallelism().map_or(1, |n| n.get());
    thread::scope(|scope| {
        for share in tiles.chunks(tiles.len().div_ceil(cores)) {
            scope.spawn(move || {
                for &(id, digest) in share {
                    let path = index.locate(id).unwrap();
                    let file = fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
                    assert_eq!(Digest::of(&file), digest, "{path} is not the tile the index lists");
                }
            });
        }
    });
}

#[test]
fn every_file_there_is_listed() {
    let built = built();
    let listed: BTreeSet<String> = built
        .index
        .tiles()
        .map(|(id, _)| built.index.locate(id).unwrap())
        .chain(built.pages.iter().cloned())
        .collect();

    // Each set's directories, which hold tiles and pages and nothing
    // else. Beside them is the root of the index.
    let mut found = BTreeSet::new();
    for entry in fs::read_dir("assets/terrain").unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, &mut found);
        }
    }
    let unlisted: Vec<&String> = found.difference(&listed).take(10).collect();
    let missing: Vec<&String> = listed.difference(&found).take(10).collect();
    assert!(unlisted.is_empty(), "files the index does not list: {unlisted:?}");
    assert!(missing.is_empty(), "listed by the index but not there: {missing:?}");
    // The world's 43,690 tiles, the Bay Area's 12,285, and six of the
    // finer ground under Palo Alto's and San Carlos's runways.
    assert_eq!(built.index.tiles().count(), 55_981);
}

#[test]
fn the_root_and_the_pages_are_small() {
    // The root is what a browser asks for on every visit, and a page is
    // what it waits for before it can ask for tiles.
    let root = fs::read(built::ROOT).unwrap().len();
    assert!(root < 2048, "the root of the index is {root} bytes");
    let pages = &built().pages;
    // Two top pages and 128 below them for the world, one for each of
    // the Bay Area's nine root tiles, and one for each of the six of the
    // finer ground under Palo Alto's and San Carlos's runways.
    assert_eq!(pages.len(), 2 + 128 + 9 + 6);
    for path in pages {
        let size = fs::metadata(path).unwrap().len() as usize;
        assert!(size <= 16 + 171 + 8 * MAX_DIGESTS, "{path} is {size} bytes");
    }
}

#[test]
fn a_cold_start_takes_two_round_trips_of_pages_and_tiles() {
    // What the app does at the default start, Palo Alto: ask for
    // everything `towards` gives for the tiles at the point, take it in,
    // and ask again. See `load_at` in app/src/tiles.rs.
    let full = &built().index;
    let mut index = terrain::Index::new(full.sets.clone()).unwrap();
    let (lat, lon) = (37.4611, -122.1150);
    let mut tiles = BTreeSet::new();
    let mut rounds = Vec::new();
    loop {
        let fetches: BTreeSet<_> = index
            .column(lat, lon)
            .into_iter()
            .filter(|(id, _)| !tiles.contains(id))
            .flat_map(|(id, _)| index.towards(id))
            .map(|fetch| (fetch.item, fetch.path))
            .collect();
        if fetches.is_empty() {
            break;
        }
        rounds.push(fetches.len());
        for (item, path) in fetches {
            match item {
                terrain::Item::Page(_) => {
                    let page = terrain::Page::decode(&fs::read(&path).unwrap()).unwrap();
                    index.insert_page(page).unwrap();
                }
                terrain::Item::Tile(id) => {
                    tiles.insert(id);
                }
            }
        }
    }
    // The world's top page, the page of its block, the Bay Area's page
    // and that of the finer ground under the runway, together; then the
    // fifteen tiles from level 0 to level 14.
    assert_eq!(rounds, vec![4, 15]);
}
