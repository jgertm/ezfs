//! The waves' tiles are what they were: their SHA-256, and the file's
//! texels are the crate's.

use render::waves::tiles::{self, Tiles};
use sha2::{Digest, Sha256};

/// The SHA-256 of assets/waves/tiles.bin.
const PINNED: &str = "22588c06284fad84edc875e9ee5e1ea1871e995ff5b7bd8c7df611bd925a561e";

#[test]
fn the_tiles_are_pinned() {
    let path = std::env::var("WAVE_TILES").expect("WAVE_TILES is set by the build");
    let bytes = std::fs::read(&path).expect("the file");
    let digest: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(digest, PINNED, "the waves' tiles have changed: look at them, then pin the new digest");
    // And it decodes, its texels the crate's.
    let file = Tiles::decode(&bytes).expect("the file decodes");
    let band = 5;
    let layers = tiles::layers(band);
    for (i, j) in [(0, 0), (17, 99), (255, 255)] {
        for layer in 0..tiles::LAYERS {
            let want = layers[j * tiles::SIDE + i][layer].map(|v| (tiles::quantize(v) as f64 / 127.0).max(-1.0) * tiles::SCALE);
            assert_eq!(file.texel(band, layer, i, j), want);
        }
    }
}

/// What the site ships, packed (`packed`), unpacks to the very file.
#[test]
fn the_packed_tiles_are_the_tiles() {
    let read = |name: &str| std::fs::read(std::env::var(name).expect("set by the build")).expect("the file");
    let (bytes, packed) = (read("WAVE_TILES"), read("WAVE_TILES_PACKED"));
    assert_eq!(packed::unpack(&packed).expect("it unpacks"), bytes);
    println!("waves' tiles: {} bytes, {} packed", bytes.len(), packed.len());
}
