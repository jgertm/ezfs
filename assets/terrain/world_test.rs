//! Checks the built world tiles against the real world.

use std::fs;

use terrain::{GRID, Geoid, Index, Tile, TileId};

const LEAF_LEVEL: u8 = 7;

fn index() -> Index {
    Index::from_json(&fs::read_to_string("assets/terrain/terrain.json").unwrap()).unwrap()
}

fn load(id: TileId) -> Tile {
    let path = index().locate(id).unwrap_or_else(|| panic!("no tile {id:?}"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let tile = terrain::decode(&bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
    assert_eq!(tile.id, id, "{path} holds a different tile");
    tile
}

/// Fraction of water at the world set's finest level.
fn water(lat: f64, lon: f64) -> f64 {
    load(TileId::containing(LEAF_LEVEL, lat, lon)).water(lat, lon)
}

/// Height above sea level at the world set's finest level.
fn height(lat: f64, lon: f64) -> f64 {
    let sea_level = Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap();
    load(TileId::containing(LEAF_LEVEL, lat, lon)).height(lat, lon) - sea_level.height(lat, lon)
}

#[test]
fn the_whole_earth_is_covered() {
    let index = index();
    let mut top = index.entry_tiles();
    top.sort();
    assert_eq!(
        top,
        vec![TileId { level: 0, x: 0, y: 0 }, TileId { level: 0, x: 1, y: 0 }]
    );
    for root in top {
        for level in 0..=LEAF_LEVEL {
            let tiles: Vec<TileId> = root.descendants(level).collect();
            load(tiles[0]);
            load(tiles[tiles.len() / 2]);
            load(tiles[tiles.len() - 1]);
        }
    }
}

#[test]
fn oceans_and_connected_seas_are_at_sea_level() {
    for (name, lat, lon) in [
        ("mid Pacific", 0.0, -150.0),
        ("Mariana Trench", 11.35, 142.2),
        ("North Atlantic", 40.0, -40.0),
        ("Mediterranean", 35.0, 18.0),
        ("Black Sea", 43.0, 34.0),
        ("Baltic", 58.0, 20.0),
        ("Red Sea", 20.0, 38.5),
        ("Persian Gulf", 27.0, 51.5),
        ("Hudson Bay", 60.0, -85.0),
        ("Sea of Japan", 40.0, 135.0),
        ("Arctic Ocean", 88.0, 40.0),
        ("Ross Sea", -75.0, -175.0),
    ] {
        let found = height(lat, lon);
        assert!(found.abs() < 0.3, "{name}: {found} m");
    }
}

#[test]
fn land_below_sea_level_stays_dry() {
    for (name, lat, lon, below) in [
        ("Dead Sea shore", 31.75, 35.50, -350.0),
        ("Death Valley", 36.24, -116.83, -50.0),
        ("Turpan Depression", 42.67, 89.25, -100.0),
        ("Qattara Depression", 30.0, 27.5, -50.0),
    ] {
        let found = height(lat, lon);
        assert!(found < below, "{name}: {found} m");
    }
}

#[test]
fn mountains_and_ice_are_high() {
    for (name, lat, lon, low, high) in [
        ("Mount Everest", 27.988, 86.925, 7800.0, 8850.0),
        ("Aconcagua", -32.653, -70.011, 5800.0, 6965.0),
        ("Denali", 63.069, -151.007, 5000.0, 6195.0),
        ("Mont Blanc", 45.833, 6.865, 4000.0, 4810.0),
        ("Kilimanjaro", -3.076, 37.353, 5200.0, 5900.0),
        ("Antarctic plateau", -80.0, 90.0, 3000.0, 4200.0),
        ("Greenland ice sheet", 72.0, -38.0, 2800.0, 3400.0),
        ("Tibetan plateau", 33.0, 88.0, 4500.0, 5500.0),
    ] {
        let found = height(lat, lon);
        assert!((low..high).contains(&found), "{name}: {found} m");
    }
}

#[test]
fn lakes_are_at_their_surfaces() {
    for (name, lat, lon, surface) in [
        // Lakes the relief model has at their surface.
        ("Lake Tanganyika", -6.0, 29.5, 773.0),
        ("Lake Victoria", -1.0, 33.0, 1134.0),
        ("Lake Titicaca", -15.8, -69.4, 3812.0),
        ("Great Salt Lake", 41.2, -112.6, 1280.0),
        ("Great Slave Lake", 61.5, -114.0, 156.0),
        ("Lake Ladoga", 60.8, 31.5, 5.0),
        // Lakes whose beds it has, raised to their surfaces by the table
        // of lake surfaces.
        ("Lake Superior", 47.7, -87.5, 183.0),
        ("Lake Superior, deepest", 47.3, -86.0, 183.0),
        ("Lake Michigan", 44.0, -87.0, 176.5),
        ("Lake Huron", 44.8, -82.4, 176.5),
        ("Georgian Bay", 45.3, -80.8, 176.5),
        ("Lake Erie", 42.2, -81.2, 174.0),
        ("Lake Ontario", 43.6, -77.8, 75.0),
        ("Lake Baikal, south", 51.8, 104.8, 455.5),
        ("Lake Baikal, north", 54.5, 108.9, 455.5),
        ("Caspian Sea, north", 45.0, 50.0, -28.0),
        ("Caspian Sea, south", 38.5, 51.5, -28.0),
        ("Lagoa Mirim", -32.8, -52.9, 0.0),
    ] {
        let found = height(lat, lon);
        // Lake levels move by a metre or more with the seasons and years.
        assert!((found - surface).abs() < 5.0, "{name}: {found} m, expected {surface}");
    }
}

#[test]
fn water_is_marked_as_water() {
    for (name, lat, lon) in [
        ("mid Pacific", 0.0, -150.0),
        ("Black Sea", 43.0, 34.0),
        ("Arctic Ocean", 88.0, 40.0),
        ("Lake Superior", 47.7, -87.5),
        ("Lake Baikal", 53.5, 108.0),
        ("Caspian Sea", 42.0, 51.0),
        ("Lagoa Mirim", -32.8, -52.9),
    ] {
        assert!(water(lat, lon) > 0.99, "{name}: water {}", water(lat, lon));
    }
    for (name, lat, lon) in [
        ("Sahara", 23.0, 12.0),
        ("Death Valley", 36.24, -116.83),
        ("Dead Sea shore", 31.75, 35.50),
        ("Tibetan plateau", 33.0, 88.0),
        ("Antarctic plateau", -80.0, 90.0),
        ("Isle Royale, in Lake Superior", 48.0, -88.8),
        ("Olkhon Island, in Lake Baikal", 53.15, 107.4),
        ("Kansas", 38.5, -98.0),
    ] {
        assert!(water(lat, lon) < 0.01, "{name}: water {}", water(lat, lon));
    }
    // Lakes the relief model has at their surface are not marked: nothing
    // in it says they are water. See the README.
    assert!(water(-1.0, 33.0) < 0.01, "Lake Victoria");

    // Coarse levels keep the oceans and blur the coasts.
    for level in 0..LEAF_LEVEL {
        let tile = load(TileId::containing(level, 0.0, -150.0));
        assert!(tile.water(0.0, -150.0) > 0.99, "level {level}: the Pacific");
        let tile = load(TileId::containing(level, 23.0, 12.0));
        assert!(tile.water(23.0, 12.0) < 0.01, "level {level}: the Sahara");
    }
}

#[test]
fn shores_stay_above_their_lakes() {
    // Filling a basin raises what is under water and nothing else.
    for (name, lat, lon, above) in [
        ("Isle Royale, in Lake Superior", 48.0, -88.8, 190.0),
        ("Olkhon Island, in Lake Baikal", 53.15, 107.4, 500.0),
        ("Baku, on the Caspian", 40.45, 49.75, -27.0),
        ("Volga delta, north of the Caspian", 46.5, 48.0, -29.0),
        ("Chicago, on Lake Michigan", 41.85, -87.75, 177.0),
    ] {
        let found = height(lat, lon);
        assert!(found > above, "{name}: {found} m");
    }
}

#[test]
fn the_antimeridian_and_poles_are_seamless() {
    // The tile at the world's east edge and the one at its west edge
    // share that edge.
    let columns = 2u32 << LEAF_LEVEL;
    for y in [20, 60, 100] {
        let east = load(TileId { level: LEAF_LEVEL, x: columns - 1, y });
        let west = load(TileId { level: LEAF_LEVEL, x: 0, y });
        for row in 0..GRID {
            assert_eq!(east.heights[row * GRID + GRID - 1], west.heights[row * GRID], "row {row} of {y}");
        }
    }
    // Each pole is one place: every sample along a tile's polar edge is
    // the same.
    let rows = 1u32 << LEAF_LEVEL;
    for (y, row) in [(rows - 1, GRID - 1), (0, 0)] {
        let tile = load(TileId { level: LEAF_LEVEL, x: 77, y });
        let edge = &tile.heights[row * GRID..(row + 1) * GRID];
        let spread = edge.iter().max().unwrap() - edge.iter().min().unwrap();
        assert!(spread as f64 * terrain::QUANTUM < 0.5, "pole edge varies by {spread} steps");
    }
}

#[test]
fn coarse_levels_show_the_same_world() {
    let sea_level = Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap();
    // Tibet from the very top of the pyramid: high, though smoothed.
    for level in 0..LEAF_LEVEL {
        let tibet = load(TileId::containing(level, 33.0, 88.0)).height(33.0, 88.0)
            - sea_level.height(33.0, 88.0);
        assert!((3000.0..5600.0).contains(&tibet), "level {level}: Tibet at {tibet} m");
        let pacific = load(TileId::containing(level, 0.0, -150.0)).height(0.0, -150.0)
            - sea_level.height(0.0, -150.0);
        assert!(pacific.abs() < 1.0, "level {level}: the Pacific at {pacific} m");
    }
}
