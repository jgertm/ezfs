//! The landmarks' carves in the built tiles (tiler/src/carve.rs): the
//! carved set `bay_area` against the tiles as cut from the sources,
//! `bay_area_ground`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use landmark::airport::Airport;
use terrain::{Carve, GRID, Surface, Tile, TileId, UNIT};

const BLOCK_LEVEL: u8 = 8;
const LEAF: u8 = 13;
const AIRPORTS: [&str; 3] = ["kpao", "ksfo", "ksql"];

fn carves() -> Vec<Carve> {
    let mut files: Vec<String> = AIRPORTS.iter().map(|a| format!("assets/airports/{a}_airport.carve.json")).collect();
    files.push("assets/landmarks/oakland_coliseum.carve.json".into());
    files.iter().map(|f| Carve::from_json(&fs::read_to_string(f).unwrap_or_else(|e| panic!("{f}: {e}"))).unwrap()).collect()
}

fn block_dir(set: &str, id: TileId) -> PathBuf {
    let up = id.level - BLOCK_LEVEL;
    PathBuf::from(format!("assets/terrain/{set}_{BLOCK_LEVEL}_{}_{}", id.x >> up, id.y >> up))
}

fn tile(set: &str, id: TileId) -> Option<Tile> {
    let path = block_dir(set, id).join(id.path());
    fs::read(&path).ok().map(|bytes| terrain::decode(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

/// Each block's tiles by their digests in its page, which lists every
/// tile of the block (pages at level 8 alone: six levels, 8 to 13).
fn digests(set: &str, block: TileId) -> HashMap<TileId, terrain::Digest> {
    let path = block_dir(set, block).join(block.page_path());
    let page = terrain::Page::decode(&fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap();
    assert_eq!(page.levels, LEAF - BLOCK_LEVEL + 1, "{}: lists every level of the block", path.display());
    page.tiles().collect()
}

/// The Bay Area's nine blocks.
fn blocks() -> Vec<TileId> {
    (180..=182).flat_map(|y| (81..=83).map(move |x| TileId { level: BLOCK_LEVEL, x, y })).collect()
}

/// The tiles that differ from the tiles as cut, by their digests.
fn carved() -> &'static Vec<TileId> {
    static CARVED: OnceLock<Vec<TileId>> = OnceLock::new();
    CARVED.get_or_init(|| {
        let mut out = Vec::new();
        for block in blocks() {
            let (before, after) = (digests("bay_area_ground", block), digests("bay_area", block));
            assert_eq!(before.keys().collect::<HashSet<_>>(), after.keys().collect::<HashSet<_>>(), "block {}/{}: other tiles", block.x, block.y);
            out.extend(before.iter().filter(|(id, d)| after[*id] != **d).map(|(id, _)| *id));
        }
        out.sort();
        out
    })
}

/// Whether a tile's square, grown by `margin` degrees, meets a box.
fn meets(id: TileId, margin: f64, [south, west, north, east]: [f64; 4]) -> bool {
    id.south() - margin < north && id.south() + id.size() + margin > south && id.west() - margin < east && id.west() + id.size() + margin > west
}

#[test]
fn a_tile_no_carve_reaches_is_as_cut() {
    // Byte for byte: a tile's digest in its page is of its file.
    let areas: Vec<[f64; 4]> = carves().iter().flat_map(|c| c.areas.iter().map(|a| a.bounds())).collect();
    for &t in carved() {
        // A carve reaches a level's sample within two of its samples
        // (the 1, 2, 1 blend at each level up, summed).
        let margin = 2.0 * t.size() / (GRID - 1) as f64;
        assert!(areas.iter().any(|&b| meets(t, margin, b)), "tile {}/{}/{} differs, far from every carve", t.level, t.x, t.y);
    }
    println!("{} tiles carved of {}", carved().len(), blocks().iter().map(|&b| digests("bay_area", b).len()).sum::<usize>());
    assert!(!carved().is_empty());
}

#[test]
fn shared_edge_samples_agree_at_every_level() {
    // The tiles carved and their neighbours at their level; every other
    // pair is as cut.
    let mut tiles: HashMap<TileId, Option<Tile>> = HashMap::new();
    let mut get = |id: TileId| tiles.entry(id).or_insert_with(|| tile("bay_area", id)).clone();
    let mut pairs = 0;
    for &id in carved() {
        let t = get(id).unwrap();
        for other in [TileId { x: id.x + 1, ..id }, TileId { x: id.x - 1, ..id }, TileId { y: id.y + 1, ..id }, TileId { y: id.y - 1, ..id }] {
            let Some(o) = get(other) else { continue };
            for k in 0..GRID {
                let (mine, theirs) = match (other.x as i64 - id.x as i64, other.y as i64 - id.y as i64) {
                    (1, 0) => (t.heights[k * GRID + GRID - 1], o.heights[k * GRID]),
                    (-1, 0) => (t.heights[k * GRID], o.heights[k * GRID + GRID - 1]),
                    (0, 1) => (t.heights[(GRID - 1) * GRID + k], o.heights[k]),
                    _ => (t.heights[k], o.heights[(GRID - 1) * GRID + k]),
                };
                assert_eq!(mine, theirs, "{}/{}/{} and {}/{}/{}, sample {k}", id.level, id.x, id.y, other.level, other.x, other.y);
            }
            pairs += 1;
        }
    }
    println!("{pairs} shared edges of carved tiles");
}

/// Every leaf sample a carve's outlines hold: (tile, column, row,
/// latitude, longitude), row by row along the lattice.
fn inside(area: &terrain::CarveArea) -> Vec<(TileId, usize, usize, f64, f64)> {
    let [south, west, north, east] = area.bounds();
    let step = TileId::size_at(LEAF) / (GRID - 1) as f64;
    let mut out = Vec::new();
    for y in ((south + 90.0) / step).floor() as i64..=((north + 90.0) / step).ceil() as i64 {
        let lat = y as f64 * step - 90.0;
        let spans = area.spans(lat);
        for x in ((west + 180.0) / step).floor() as i64..=((east + 180.0) / step).ceil() as i64 {
            let lon = x as f64 * step - 180.0;
            if !spans.iter().any(|s| s[0] <= lon && lon < s[1]) {
                continue;
            }
            let id = TileId { level: LEAF, x: (x / (GRID as i64 - 1)) as u32, y: (y / (GRID as i64 - 1)) as u32 };
            out.push((id, (x % (GRID as i64 - 1)) as usize, (y % (GRID as i64 - 1)) as usize, lat, lon));
        }
    }
    out
}

#[test]
fn the_ground_inside_a_carve_is_the_carve() {
    for carve in carves() {
        for area in &carve.areas {
            let (mut tiles, mut ground): (HashMap<TileId, Tile>, HashMap<TileId, Tile>) = (HashMap::new(), HashMap::new());
            let (mut n, mut water, mut moved, mut sum2) = (0, 0, 0.0f64, 0.0);
            for (id, i, j, lat, lon) in inside(area) {
                let t = tiles.entry(id).or_insert_with(|| tile("bay_area", id).unwrap());
                if t.water[j * GRID + i] > 0 {
                    water += 1;
                    continue;
                }
                let Some(want) = area.surface.height(lat, lon) else { continue };
                let got = t.at(i, j);
                // To half a step of its tile, and half a UNIT more on its
                // way there.
                let held = 0.5 * t.step_metres() + 0.5 * UNIT;
                assert!((got - want).abs() <= held + 1e-9, "{}: {lat}, {lon}: {got} m, the carve {want}", carve.name);
                let before = ground.entry(id).or_insert_with(|| tile("bay_area_ground", id).unwrap()).at(i, j);
                moved = moved.max((got - before).abs());
                sum2 += (got - before).powi(2);
                n += 1;
            }
            assert!(n > 0, "{}: nothing carved", carve.name);
            println!("{}: {n} samples on the carve to half a quantum, {water} of water left; moved by {:.2} m rms, {moved:.2} m at most", carve.name, (sum2 / n as f64).sqrt());
        }
    }
}

/// The finest ground of a set where the wheels would stand.
fn ground(set: &str, cache: &mut HashMap<(String, TileId), Tile>, lat: f64, lon: f64) -> f64 {
    let id = TileId::containing(LEAF, lat, lon);
    cache.entry((set.into(), id)).or_insert_with(|| tile(set, id).unwrap()).height(lat, lon)
}

// The wheels on each runway's centreline against the lidar's ground on
// it, which the survey took apart from the carve (`RunwaySection`, the
// returns within its own reach of the line): the terrain's heights are
// in steps of 12.5 cm and its samples 7.6 by 9.5 m apart, the carve's
// heights the mean of the ground about each sample, so a runway's
// crown and its grooving are between them. TOLERANCE is what that
// leaves: the worst of the three airports' sections, measured, rounded
// up.
const TOLERANCE: f64 = 0.14;

#[test]
fn the_wheels_follow_the_surveyed_profile() {
    let mut cache = HashMap::new();
    for name in AIRPORTS {
        let airport = Airport::from_json(&fs::read_to_string(format!("assets/airports/{name}_airport.airport.json")).unwrap()).unwrap();
        for runway in &airport.runways {
            let line = runway.line();
            let Some(survey) = &runway.surveyed else { continue };
            let (mut worst, mut before_worst, mut sum2, mut before2, mut n) = (0.0f64, 0.0f64, 0.0, 0.0, 0);
            for section in survey.sections.iter().filter(|s| (0.0..=line.length).contains(&s.station)) {
                let Some(lidar) = section.height else { continue };
                let at = geodesy::from_ecef(airport.plan.on_ellipsoid(line.at(section.station, 0.0), 0.0));
                let (lat, lon) = (at.lat.to_degrees(), at.lon.to_degrees());
                let (after, before) = (ground("bay_area", &mut cache, lat, lon) - lidar, ground("bay_area_ground", &mut cache, lat, lon) - lidar);
                worst = worst.max(after.abs());
                before_worst = before_worst.max(before.abs());
                sum2 += after * after;
                before2 += before * before;
                n += 1;
            }
            assert!(n > 0);
            println!(
                "{name} {}: {n} sections, the wheels {:.3} m rms and {worst:.3} m at most from the lidar; uncarved {:.3} m rms and {before_worst:.3} at most",
                runway.id,
                (sum2 / n as f64).sqrt(),
                (before2 / n as f64).sqrt()
            );
            assert!(worst <= TOLERANCE, "{name} {}: the wheels {worst:.3} m from the lidar", runway.id);
        }
    }
}

// The runways' profiles in the wheels' ground, against the lidar's:
// held to `PROFILE` at every surveyed station, and over every 10 m to
// `STEP` of the lidar's own rise. The terrain's steps are 3.9 mm a sample
// at this latitude (terrain::GRADE). What is left is what a lattice of
// 7.6 by 9.5 m cannot hold of a runway: its crown, and at Palo Alto its
// embankment, 21 m wide and half a metre above the ground beside it,
// running across the lattice, so that the triangles under its centreline
// are of the ridge and of its flank in turn. Measured, rounded up: 0.130
// m and 0.075 m at worst (2026-11-29). Before the tiles' steps followed
// their spacing, a step was 12.5 cm.
const PROFILE: f64 = 0.14;
const STEP: f64 = 0.08;

#[test]
fn the_runways_profiles_have_no_steps() {
    let mut cache = HashMap::new();
    let (mut worst, mut worst_step) = (0.0f64, 0.0f64);
    for name in AIRPORTS {
        let airport = Airport::from_json(&fs::read_to_string(format!("assets/airports/{name}_airport.airport.json")).unwrap()).unwrap();
        for runway in &airport.runways {
            let line = runway.line();
            let Some(survey) = &runway.surveyed else { continue };
            let lidar: Vec<(f64, f64)> = survey.sections.iter().filter(|s| (0.0..=line.length).contains(&s.station)).filter_map(|s| Some((s.station, s.height?))).collect();
            let ground = |station: f64, cache: &mut HashMap<(String, TileId), Tile>| {
                let at = geodesy::from_ecef(airport.plan.on_ellipsoid(line.at(station, 0.0), 0.0));
                self::ground("bay_area", cache, at.lat.to_degrees(), at.lon.to_degrees())
            };
            let (mut here, mut step) = (0.0f64, 0.0f64);
            for &(s, h) in &lidar {
                here = here.max((ground(s, &mut cache) - h).abs());
            }
            for pair in lidar.windows(3) {
                // Two sections apart, 10 m of a survey's 5 m step.
                let ((a, ha), (b, hb)) = (pair[0], pair[2]);
                let rise = ground(b, &mut cache) - ground(a, &mut cache);
                step = step.max((rise - (hb - ha)).abs());
            }
            println!("{name} {}: the wheels within {here:.3} m of the lidar, their rise over 10 m within {step:.3} m of its", runway.id);
            worst = worst.max(here);
            worst_step = worst_step.max(step);
        }
    }
    assert!(worst <= PROFILE, "{worst}");
    assert!(worst_step <= STEP, "{worst_step}");
}
