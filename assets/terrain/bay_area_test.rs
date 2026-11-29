//! Checks the built Bay Area tiles against the real world.

use terrain::Surface;
use std::fs;

use built::index;
use terrain::{GRID, Geoid, Presence, Tile, TileId};

const ROOT_LEVEL: u8 = 8;
const LEAF_LEVEL: u8 = 13;

fn load(id: TileId) -> Tile {
    let path = index().locate(id).unwrap_or_else(|| panic!("no tile {id:?}"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let tile = terrain::decode(&bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
    assert_eq!(tile.id, id, "{path} holds a different tile");
    tile
}

fn sea_level() -> Geoid {
    Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap()
}

/// Height above the ellipsoid, as the tiles store it.
fn ellipsoid_height(level: u8, lat: f64, lon: f64) -> f64 {
    load(TileId::containing(level, lat, lon)).height(lat, lon)
}

/// Height above sea level, as maps and charts give it.
fn height(level: u8, lat: f64, lon: f64) -> f64 {
    ellipsoid_height(level, lat, lon) - sea_level().height(lat, lon)
}

/// The highest ground within about 300 m of a point, to find a summit
/// without knowing its position to the metre.
fn summit(lat: f64, lon: f64) -> f64 {
    (-10..=10)
        .flat_map(|i| (-10..=10).map(move |j| (i, j)))
        .map(|(i, j)| ellipsoid_height(LEAF_LEVEL, lat + i as f64 * 0.0003, lon + j as f64 * 0.0003))
        .fold(f64::MIN, f64::max)
        - sea_level().height(lat, lon)
}

#[test]
fn index_matches_the_files() {
    let index = index();
    let roots = TileId::containing(ROOT_LEVEL - 1, 37.6, -122.0)
        .ancestor(5)
        .descendants(ROOT_LEVEL)
        .filter(|&id| index.finest(id.south() + 0.1, id.west() + 0.1).is_some_and(|t| t.level == LEAF_LEVEL))
        .collect::<Vec<_>>();
    assert_eq!(roots.len(), 9);
    for root in roots {
        // Every tile the index promises is there; spot-check the corners
        // of each level instead of decoding twelve thousand files.
        for level in ROOT_LEVEL..=LEAF_LEVEL {
            let tiles: Vec<TileId> = root.descendants(level).collect();
            load(tiles[0]);
            load(tiles[tiles.len() - 1]);
        }
        // The world set holds the root's parent, so the quadtree is
        // unbroken from the top down.
        assert!(matches!(index.presence(root.ancestor(ROOT_LEVEL - 1)), Presence::Present(_)));
    }
    // The finest tile at Palo Alto's runway is of the finer ground its
    // carve asks for, a level below the leaves (tiler/src/fine_main.rs),
    // and nothing exists below it. Away from the region the world set is
    // all there is.
    let palo_alto = index.finest(37.4611, -122.1150).unwrap();
    assert_eq!(palo_alto.level, LEAF_LEVEL + 1);
    assert_eq!(index.presence(palo_alto.children()[0]), Presence::Absent);
    assert_eq!(index.finest(40.7, -74.0).map(|id| id.level), Some(ROOT_LEVEL - 1));
}

#[test]
fn the_region_meets_the_world_at_its_edges() {
    // East of the 3DEP files, and west of them out at sea, heights come
    // from the world's relief model. Land there is still land, and the
    // open sea is at sea level on both sides of the join.
    let valley = height(LEAF_LEVEL, 37.5, -120.96);
    assert!((10.0..80.0).contains(&valley), "the Central Valley is at {valley} m");
    for lon in [-123.03, -122.97] {
        let sea = height(LEAF_LEVEL, 36.7, lon);
        assert!(sea.abs() < 0.3, "the sea at {lon} is at {sea} m");
    }
}

#[test]
fn summits_are_where_they_should_be() {
    for (name, lat, lon, metres) in [
        ("Mount Diablo", 37.8816, -121.9142, 1173.0),
        ("Mount Hamilton", 37.3414, -121.6429, 1283.0),
        ("Mount Tamalpais", 37.9236, -122.5965, 784.0),
        ("Mount Umunhum", 37.1605, -121.8985, 1063.0),
        ("Loma Prieta", 37.1107, -121.8447, 1154.0),
    ] {
        let found = summit(lat, lon);
        assert!((found - metres).abs() < 20.0, "{name}: {found} m, expected {metres}");
    }
}

#[test]
fn water_is_at_sea_level() {
    for (name, lat, lon) in [
        ("San Francisco Bay", 37.70, -122.28),
        ("San Pablo Bay", 38.06, -122.38),
        ("Pacific off Half Moon Bay", 37.50, -122.90),
        ("Monterey Bay", 36.80, -121.95),
    ] {
        // The source has the sea at a height of exactly zero in the US
        // height datum, a metre from sea level here, or flattened at
        // the tide a survey met; the tiles put it at sea level.
        let found = height(LEAF_LEVEL, lat, lon);
        assert!(found.abs() < 0.3, "{name}: {found} m");
    }
}

#[test]
fn water_is_marked_as_water() {
    let water = |lat: f64, lon: f64| load(TileId::containing(LEAF_LEVEL, lat, lon)).water(lat, lon);
    for (name, lat, lon) in [
        ("San Francisco Bay", 37.70, -122.28),
        ("San Pablo Bay", 38.06, -122.38),
        ("Pacific off Half Moon Bay", 37.50, -122.90),
        ("Pacific beyond the 3DEP files", 36.7, -123.03),
        ("Monterey Bay", 36.80, -121.95),
    ] {
        assert!(water(lat, lon) > 0.99, "{name}: water {}", water(lat, lon));
    }
    for (name, lat, lon) in [
        ("Palo Alto airport", 37.4611, -122.1150),
        ("Mount Diablo", 37.8816, -121.9142),
        ("San Francisco, Twin Peaks", 37.7544, -122.4477),
        ("Central Valley beyond the 3DEP files", 37.5, -120.96),
        ("Angel Island", 37.862, -122.431),
        // Below sea level behind its levees, and dry.
        ("Delta island", 38.03, -121.62),
    ] {
        assert!(water(lat, lon) < 0.01, "{name}: water {}", water(lat, lon));
    }
}

#[test]
fn heights_are_above_the_ellipsoid() {
    // Sea level here is some 32 m below the WGS 84 ellipsoid, so the bay,
    // stored as a height above the ellipsoid, is well below zero.
    let bay = ellipsoid_height(LEAF_LEVEL, 37.70, -122.28);
    assert!((-34.5..-31.0).contains(&bay), "the bay is at {bay} m");
}

#[test]
fn airports_are_near_their_published_elevations() {
    for (name, lat, lon, metres) in [
        ("Palo Alto", 37.4611, -122.1150, 2.0),
        ("San Francisco", 37.6190, -122.3750, 4.0),
        ("Livermore", 37.6934, -121.8204, 122.0),
        ("Santa Rosa", 38.5090, -122.8128, 39.0),
    ] {
        let found = height(LEAF_LEVEL, lat, lon);
        // A published elevation is the field's highest point, and is
        // relative to the US height datum, a metre below sea level here.
        assert!((found - metres).abs() < 8.0, "{name}: {found} m, expected {metres}");
    }
}

#[test]
fn neighbours_agree_on_shared_edges() {
    // Leaf tiles either side of the boundaries between root tiles, which
    // were cut by separate build actions.
    let span = 1 << (LEAF_LEVEL - ROOT_LEVEL);
    for n in [3, 17, 30] {
        let east = TileId { level: LEAF_LEVEL, x: 82 * span, y: 181 * span + n };
        let west = load(TileId { x: east.x - 1, ..east });
        let east = load(east);
        let north = TileId { level: LEAF_LEVEL, x: 82 * span + n, y: 182 * span };
        let south = load(TileId { y: north.y - 1, ..north });
        let north = load(north);
        for k in 0..GRID {
            assert_eq!(west.heights[k * GRID + GRID - 1], east.heights[k * GRID], "west-east, row {k}");
            assert_eq!(south.heights[(GRID - 1) * GRID + k], north.heights[k], "south-north, column {k}");
        }
    }
    // And the root tiles themselves.
    let west = load(TileId { level: ROOT_LEVEL, x: 81, y: 181 });
    let east = load(TileId { level: ROOT_LEVEL, x: 82, y: 181 });
    for k in 0..GRID {
        assert_eq!(west.heights[k * GRID + GRID - 1], east.heights[k * GRID], "roots, row {k}");
    }
}

#[test]
fn coarser_levels_smooth_the_same_ground() {
    // Coarse tiles average the fine ones: flat water stays flat, and a
    // mountain keeps its bulk while losing its sharpest point.
    assert!(height(ROOT_LEVEL, 37.70, -122.28).abs() < 0.5);
    let (lat, lon) = (37.8816, -121.9142);
    let fine = summit(lat, lon);
    for level in ROOT_LEVEL..LEAF_LEVEL {
        let coarse = height(level, lat, lon);
        assert!(coarse < fine + 1.0, "level {level}: {coarse} m above the {fine} m summit");
        assert!(coarse > 700.0, "level {level}: Mount Diablo flattened to {coarse} m");
    }

    // The average height of a tile matches the average of its children.
    let mean = |tile: &Tile| tile.heights.iter().map(|&h| h as f64).sum::<f64>() / tile.heights.len() as f64;
    let parent = TileId::containing(10, lat, lon);
    let children = parent.children().map(|id| mean(&load(id)));
    let difference = (mean(&load(parent)) - children.iter().sum::<f64>() / 4.0) * terrain::UNIT;
    assert!(difference.abs() < 2.0, "parent and children differ by {difference} m on average");
}
