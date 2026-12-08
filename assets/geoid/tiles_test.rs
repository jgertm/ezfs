//! The geoid model's tiles as built hold the model's own values: every
//! tile's file is the model's tile byte for byte, and the tiles put
//! together are the model, node for node.

use std::fs;

use terrain_geoid::{Geoid, TileId};

#[test]
fn the_built_tiles_are_the_model_bit_for_bit() {
    let whole = Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").expect("the model")).expect("a model");
    let mut made = Geoid::empty(12);
    let mut bytes = 0;
    let mut largest = 0;
    for id in TileId::all() {
        let path = format!("assets/geoid/tiles/{}", id.name());
        let file = fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(file == whole.tile(id), "{path} is not the model's tile");
        assert_eq!(made.insert(&file), Ok(id), "{path}");
        bytes += file.len();
        largest = largest.max(file.len());
    }
    assert!(made.whole());
    assert!(made == whole, "the tiles together are not the model");
    // A start takes nine of them, or a few more from high up: each is
    // a few kilobytes.
    eprintln!("{} tiles, {bytes} bytes, the largest {largest}", TileId::all().count());
    assert!(largest < 16_000, "a tile of {largest} bytes");
    // The values asked for through the tiles are the model's.
    for (lat, lon) in [(37.4611, -122.1151), (-89.99, 0.0), (89.99, 179.99), (0.0, -180.0), (40.0, -120.0)] {
        assert_eq!(made.height(lat, lon).to_bits(), whole.height(lat, lon).to_bits(), "{lat}, {lon}");
    }
}
