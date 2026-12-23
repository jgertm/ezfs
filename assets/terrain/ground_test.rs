//! What covers the ground in the built tiles, at places whose ground is
//! known, and that the covers change nothing else of a tile.

use std::path::Path;

use terrain::{GRID, GROUND_STEPS, Tile, TileId};

const BLOCK: u8 = 8;
const LEAF: u8 = 13;

fn tile(set: &str, id: TileId) -> Tile {
    let block = id.ancestor(BLOCK);
    let path = Path::new("assets/terrain").join(format!("{set}_{BLOCK}_{}_{}", block.x, block.y)).join(id.path());
    terrain::decode(&std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap()
}

/// The mean cover over `side` samples about a place, from 0 to 3: the
/// land as it is, garden, asphalt, concrete.
fn cover(level: u8, lat: f64, lon: f64, side: usize) -> f64 {
    let id = TileId::containing(level, lat, lon);
    let tile = tile("bay_area_drawn", id);
    if tile.ground.is_empty() {
        return 0.0;
    }
    let at = |v: f64, from: f64| ((v - from) / id.size() * (GRID - 1) as f64).round() as usize;
    let first = |n: usize| n.saturating_sub(side / 2).min(GRID - side);
    let (i, j) = (first(at(lon, id.west())), first(at(lat, id.south())));
    let sum: u32 = (0..side * side).map(|n| tile.ground[(j + n / side) * GRID + i + n % side] as u32).sum();
    sum as f64 / (side * side) as f64 / GROUND_STEPS as f64 * 3.0
}

#[test]
fn places_have_the_covers_they_have() {
    for (what, level, lat, lon, side, range) in [
        ("the Polo Field, Golden Gate Park", LEAF, 37.7682, -122.4927, 5, 0.6..1.3),
        ("the car park south of the Oakland Coliseum", LEAF, 37.7490, -122.1995, 5, 1.6..2.4),
        ("the slopes of Mount Diablo", LEAF, 37.8900, -121.9300, 9, 0.0..0.1),
        ("the hills of Point Reyes", LEAF, 38.0500, -122.8700, 9, 0.0..0.1),
        ("blocks of the Mission, San Francisco", LEAF, 37.7560, -122.4160, 41, 1.2..2.4),
        ("homes in Sunnyvale from afar", 10, 37.3600, -122.0300, 9, 1.0..2.4),
        ("the Diablo Range from afar", 10, 37.4000, -121.5500, 9, 0.0..0.1),
    ] {
        let is = cover(level, lat, lon, side);
        assert!(range.contains(&is), "{what}: {is:.2}, not in {range:?}");
        println!("{what}: {is:.2}");
    }
}

#[test]
fn the_covers_change_nothing_else() {
    let mut covered = 0;
    for level in [10, LEAF] {
        for (lat, lon) in [(37.77, -122.42), (37.80, -122.40), (37.62, -122.38), (37.34, -121.89), (37.89, -121.93), (38.44, -122.71)] {
            let id = TileId::containing(level, lat, lon);
            let (before, after) = (tile("bay_area", id), tile("bay_area_drawn", id));
            assert_eq!(before.heights, after.heights);
            assert_eq!(before.water, after.water);
            assert!(after.ground.iter().zip(&after.water).all(|(&g, &w)| g == 0 || w == 0), "a cover on water in {id:?}");
            covered += !after.ground.is_empty() as usize;
        }
    }
    assert!(covered >= 10, "{covered}");
}

/// Where tiles meet, whichever block they are of, they have the same
/// ground.
#[test]
fn tiles_that_meet_agree() {
    // The western edges of two blocks, through Richmond, and through
    // Morgan Hill and Antioch.
    let mut held = 0;
    for (block, lat) in [(82, 37.94), (82, 37.96), (83, 37.13), (83, 37.99)] {
        let edge = block as f64 * TileId::size_at(BLOCK) - 180.0;
        for level in [10, 12, LEAF] {
            let east = TileId::containing(level, lat, edge + 1e-9);
            let west = TileId { x: east.x - 1, ..east };
            let (east, west) = (tile("bay_area_drawn", east), tile("bay_area_drawn", west));
            let at = |tile: &Tile, n: usize| tile.ground.get(n).copied().unwrap_or(0);
            for j in 0..GRID {
                assert_eq!(at(&west, j * GRID + GRID - 1), at(&east, j * GRID), "{:?} row {j}", east.id);
                held += (at(&east, j * GRID) > 0) as usize;
            }
        }
    }
    assert!(held > 100, "{held}");
}
