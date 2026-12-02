//! The land's colour as built, against the real world: README, "The
//! land's colour". Read the way the page reads it, through the index.

use std::fs;
use std::sync::OnceLock;

use land::LandTile;
use terrain::{Digest, Index, Page};

const ROOT: &str = "assets/land/land.json";

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| {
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
    })
}

/// The reflectance at a place in a month (1 to 12), linear sRGB, from
/// the finest tile there, as the page draws it.
fn at(lat: f64, lon: f64, month: usize) -> [f32; 3] {
    let id = index().finest(lat, lon).unwrap_or_else(|| panic!("no tile of the land at {lat}, {lon}"));
    let path = index().locate(id).unwrap();
    let tile = LandTile::decode(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(tile.id, id);
    tile.sample(month - 1, lat, lon)
}

/// A named place, and what it is.
struct Place {
    name: &'static str,
    lat: f64,
    lon: f64,
}

const fn place(name: &'static str, lat: f64, lon: f64) -> Place {
    Place { name, lat, lon }
}

const BAY_AREA: &[Place] = &[
    place("Mount Diablo's western grassland", 37.875, -121.955),
    place("the Diablo Range's grass east of San Jose", 37.40, -121.70),
    place("Big Basin's redwoods", 37.175, -122.225),
    place("the redwoods above La Honda", 37.33, -122.27),
    place("the Sunset district", 37.755, -122.485),
    place("downtown San Jose", 37.335, -121.89),
    place("the Central Valley's fields near Tracy", 37.70, -121.40),
    place("the salt ponds at Newark", 37.49, -122.06),
    place("the salt ponds at Alviso", 37.45, -121.98),
    place("Point Reyes's pasture", 38.07, -122.95),
    place("the Altamont hills' grass", 37.74, -121.65),
    place("the grass above Fremont", 37.53, -121.88),
    place("the grass of the Diablo foothills by Clayton", 37.92, -121.88),
    place("the Livermore Valley's hills south", 37.60, -121.75),
];

const WORLD: &[Place] = &[
    place("the Sahara's sand sea", 30.5, 7.5),
    place("the Rub' al Khali", 20.0, 50.0),
    place("the Amazon's forest", -3.5, -62.0),
    place("Greenland's ice", 72.5, -40.0),
];

/// Rec. 709's luminance of a reflectance in linear sRGB.
fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

#[test]
fn print_the_places() {
    for p in BAY_AREA.iter().chain(WORLD) {
        let id = index().finest(p.lat, p.lon).unwrap();
        println!("{} ({}/{}/{}):", p.name, id.level, id.x, id.y);
        for m in [1, 3, 4, 5, 8, 10] {
            let c = at(p.lat, p.lon, m);
            println!("  month {m:2}: {:.3} {:.3} {:.3}", c[0], c[1], c[2]);
        }
    }
}

fn find(name: &str) -> &'static Place {
    BAY_AREA.iter().chain(WORLD).find(|p| p.name == name).unwrap()
}

fn colour(name: &str, month: usize) -> [f32; 3] {
    let p = find(name);
    at(p.lat, p.lon, month)
}

/// The hills' grass is green in the wet winter and dries to gold by
/// late summer, as the annual grasses of a Mediterranean climate do,
/// growing with the rains and dying in the dry season: redder against
/// its green in August than in March, and brighter.
#[test]
fn the_hills_dry_from_green_to_gold() {
    for name in ["Mount Diablo's western grassland", "the Altamont hills' grass", "the grass of the Diablo foothills by Clayton"] {
        let (march, august) = (colour(name, 3), colour(name, 8));
        assert!(august[0] / august[1] > march[0] / march[1] + 0.15, "{name}: March {march:?}, August {august:?}");
        assert!(august[0] > august[1] && august[1] > august[2], "{name} in August is not a dry grass's: {august:?}");
        assert!(luminance(august) > 0.06, "{name} in August: {august:?}");
    }
}

/// Redwood forest is dark and green the year round: a closed conifer
/// canopy reflects a few percent of visible light, its green above its
/// red (Big Basin and the hills above La Honda are second-growth
/// redwood and Douglas fir).
#[test]
fn the_redwoods_are_dark_and_green_all_year() {
    let name = "Big Basin's redwoods";
    for m in 1..=12 {
        let c = colour(name, m);
        assert!(c.iter().all(|&v| v < 0.04), "{name} in month {m}: {c:?}");
        assert!(c[1] >= c[0] && c[1] > c[2], "{name} in month {m} is not green: {c:?}");
    }
    // And not the colour of the summer grass: a third as bright at most.
    let (forest, grass) = (colour(name, 8), colour("Mount Diablo's western grassland", 8));
    assert!(luminance(forest) < luminance(grass) / 3.0, "{forest:?} against {grass:?}");
}

/// A city is grey: its red, green and blue within a third of each other,
/// brighter than forest.
#[test]
fn the_cities_are_grey() {
    for name in ["the Sunset district", "downtown San Jose"] {
        for m in [1, 4, 7, 10] {
            let c = colour(name, m);
            let (lo, hi) = (c.iter().cloned().fold(f32::MAX, f32::min), c.iter().cloned().fold(0.0, f32::max));
            assert!(lo > hi / 3.0 && luminance(c) > 0.07, "{name} in month {m}: {c:?}");
        }
    }
}

/// Places far from any region built, from the world's tiles, which are
/// the Blue Marble's 8 km images through the same converter: the
/// Sahara's and Arabia's sand seas are bright and red-yellow (their
/// visible albedo is 0.3 and more: Tsvetsinskaya et al., "Relating MODIS-derived surface albedo to
/// soils and rock types over Northern Africa and the Arabian peninsula",
/// GRL 29(9), 2002), the Amazon's
/// forest dark and green, Greenland's ice in summer bright and white.
#[test]
fn the_world_far_off() {
    for m in [1, 7] {
        for name in ["the Sahara's sand sea", "the Rub' al Khali"] {
            let sand = colour(name, m);
            assert!(luminance(sand) > 0.18 && sand[0] > sand[1] && sand[1] > sand[2], "{name} in month {m}: {sand:?}");
        }
        let forest = colour("the Amazon's forest", m);
        assert!(luminance(forest) < 0.06 && forest[1] > forest[0] && forest[1] > forest[2], "forest in month {m}: {forest:?}");
    }
    let ice = colour("Greenland's ice", 7);
    assert!(ice.iter().all(|&v| v > 0.6), "ice: {ice:?}");
    let (lo, hi) = (ice.iter().cloned().fold(f32::MAX, f32::min), ice.iter().cloned().fold(0.0, f32::max));
    assert!(lo > 0.85 * hi, "ice is not white: {ice:?}");
}

/// The Blue Marble lies where the terrain does, once registered. Its
/// 500 m tile shows the Bay Area about 2 pixels (900 m) west of where it
/// is; the build finds how far by its land and water against the
/// terrain's near the shore in July and moves it by whole pixels
/// (`alignment` in land/src/main.rs). Checked against a place it was not
/// found by: Southeast Farallon Island, 37.698 N, 123.002 W (USGS GNIS),
/// a bright speck of land 45 km out in the dark sea, whose brightness,
/// in the window as cut and moved as the build moved it, must be centred
/// within two thirds of a pixel of it. The 8 km images are not moved.
#[test]
fn the_source_lies_where_the_terrain_does() {
    let json = |report: &str| -> serde_json::Value {
        let text = fs::read_to_string(report).unwrap_or_else(|e| panic!("{report}: {e}"));
        serde_json::from_str(&text).unwrap()
    };
    let moved = |json: &serde_json::Value| -> (f64, f64) {
        let m = json["registration"]["moved"].as_array().unwrap();
        (m[0].as_f64().unwrap(), m[1].as_f64().unwrap())
    };
    assert_eq!(moved(&json("assets/land/world.report.json")), (0.0, 0.0));
    let (dx, dy) = moved(&json("assets/land/bay_area.report.json"));

    let bytes = fs::read("assets/land/bay_area.window").unwrap();
    let f = |n: usize| f64::from_le_bytes(bytes[8 + 8 * n..16 + 8 * n].try_into().unwrap());
    let u = |n: usize| u64::from_le_bytes(bytes[8 + 8 * n..16 + 8 * n].try_into().unwrap()) as usize;
    let (west, north, step, width) = (f(0), f(1), f(2), u(3));
    let plane = width * u(4) * 3;
    let (lat, lon) = (37.698, -123.002);
    // The island's place in pixels of the window, centres at whole
    // numbers, as the build moved the source.
    let (x, y) = ((lon - west) / step - 0.5 + dx, (north - lat) / step - 0.5 - dy);
    for month in [0, 3, 6, 9] {
        // The brightness above the sea's about it, weighted by place.
        let at = |c: usize, r: usize| bytes[56 + month * plane + (r * width + c) * 3 + 1] as f64;
        let (c0, r0) = (x.round() as usize, y.round() as usize);
        let (mut sum, mut sx, mut sy) = (0.0, 0.0, 0.0);
        for r in r0 - 4..=r0 + 4 {
            for c in c0 - 4..=c0 + 4 {
                let v = (at(c, r) - 12.0).max(0.0);
                sum += v;
                sx += v * c as f64;
                sy += v * r as f64;
            }
        }
        let (cx, cy) = (sx / sum, sy / sum);
        assert!((cx - x).hypot(cy - y) < 0.67, "month {}: the island's brightness is centred at ({cx:.2}, {cy:.2}), the island at ({x:.2}, {y:.2})", month + 1);
    }
}

/// Mapped sand must survive the real build, at the same positions read
/// by the page. The rocky headland keeps the coarse satellite background.
#[test]
fn coastal_sand_is_resolved_without_painting_rocky_headlands() {
    for (name, lat, lon, minimum) in [
        ("Ocean Beach", 37.760, -122.5105, 0.30),
        // Narrower than two colour samples: its filtered sand is mixed
        // with the background, but remains twice the local reflectance.
        ("Stinson Beach", 37.895, -122.640, 0.15),
    ] {
        let id = index().finest(lat, lon).unwrap();
        let color = at(lat, lon, 7);
        println!("{name}: level {}, reflectance {color:?}", id.level);
        assert_eq!(id.level, 13, "{name} needs sand detail");
        assert!(color[0] > minimum && color[1] > minimum * 0.8 && color[0] > color[2] * 1.25, "{name}: {color:?}");
    }
    let (lat, lon) = (37.819, -122.532);
    let color = at(lat, lon, 7);
    println!("Marin headland: {color:?}");
    assert!(color[0] < 0.25, "rocky headland acquired sand: {color:?}");
}

#[test]
fn finer_sand_tiles_preserve_the_surrounding_background() {
    // Inland of Ocean Beach, still inside its fine colour tile.
    let (lat, lon) = (37.760, -122.498);
    let fine = index().finest(lat, lon).unwrap();
    assert_eq!(fine.level, 13);
    let coarse = fine.ancestor(10);
    let path = index().locate(coarse).unwrap();
    let tile = LandTile::decode(&fs::read(path).unwrap()).unwrap();
    for month in [1, 4, 7, 10] {
        let expected = tile.sample(month - 1, lat, lon);
        let actual = at(lat, lon, month);
        for c in 0..3 {
            assert!((expected[c] - actual[c]).abs() < 0.005, "month {month}: background {expected:?} became {actual:?}");
        }
    }
}
