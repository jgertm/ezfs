//! The landmarks' carves in the built tiles (tiler/src/carve.rs): the
//! carved set `bay_area` against the tiles as cut from the sources,
//! `bay_area_ground`; and the finer ground a carve asks for, the sets
//! `bay_area_fine_<x>_<y>` under its blocks (tiler/src/fine_main.rs).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use landmark::airport::Airport;
use terrain::{Carve, GRID, Surface, Tile, TileId, UNIT};

const BLOCK_LEVEL: u8 = 8;
const LEAF: u8 = 13;
const AIRPORTS: [&str; 5] = ["koak", "kpao", "ksfo", "ksjc", "ksql"];

fn carves() -> Vec<Carve> {
    let mut files: Vec<String> = AIRPORTS.iter().map(|a| format!("assets/airports/{a}_airport.carve.json")).collect();
    files.push("assets/landmarks/oakland_coliseum.carve.json".into());
    files.iter().map(|f| Carve::from_json(&fs::read_to_string(f).unwrap_or_else(|e| panic!("{f}: {e}"))).unwrap()).collect()
}

/// The bridges' carve of nodes (landmark/src/embankment.rs): each node
/// of the leaf's lattice and its height, m.
fn nodes() -> &'static Vec<(i64, i64, f64)> {
    static NODES: OnceLock<Vec<(i64, i64, f64)>> = OnceLock::new();
    NODES.get_or_init(|| {
        let path = "assets/bridges/bridges.carve.json";
        let carve = Carve::from_json(&fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap();
        let mut out = Vec::new();
        for area in &carve.areas {
            if let terrain::CarveSurface::Nodes { level, x, y, heights } = &area.surface {
                assert_eq!(*level, LEAF, "{path}: nodes of the leaf's lattice");
                out.extend(x.iter().zip(y).zip(heights).map(|((&x, &y), &mm)| (x, y, mm as f64 / 1000.0)));
            }
        }
        assert!(!out.is_empty(), "{path}: no nodes");
        out
    })
}

/// The leaf's lattice: degrees between its samples.
fn leaf_step() -> f64 {
    TileId::size_at(LEAF) / (GRID - 1) as f64
}

fn block_dir(set: &str, id: TileId) -> PathBuf {
    let up = id.level - BLOCK_LEVEL;
    PathBuf::from(format!("assets/terrain/{set}_{BLOCK_LEVEL}_{}_{}", id.x >> up, id.y >> up))
}

fn tile(set: &str, id: TileId) -> Option<Tile> {
    let path = block_dir(set, id).join(id.path());
    fs::read(&path).ok().map(|bytes| terrain::decode(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

/// The level the finer ground's roots are at, one below the leaf.
const FINE_ROOT: u8 = LEAF + 1;

/// The directory of the set of finer ground under a block.
fn fine_set(block: TileId) -> PathBuf {
    PathBuf::from(format!("assets/terrain/bay_area_fine_{}_{}", block.x, block.y))
}

/// A tile of the finer ground, level 14 or finer, if there is one.
fn fine_tile(id: TileId) -> Option<Tile> {
    let (block, root) = (id.ancestor(BLOCK_LEVEL), id.ancestor(FINE_ROOT));
    let path = fine_set(block).join(format!("bay_area_fine_{}_{}_{FINE_ROOT}_{}_{}", block.x, block.y, root.x, root.y)).join(id.path());
    fs::read(&path).ok().map(|bytes| terrain::decode(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

/// The roots of the finer ground under a block.
fn fine_roots(block: TileId) -> Vec<TileId> {
    let Ok(entries) = fs::read_dir(fine_set(block)) else { return vec![] };
    let mut roots: Vec<TileId> = entries
        .map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            let n: Vec<u32> = name.rsplitn(3, '_').take(2).map(|p| p.parse().unwrap()).collect();
            TileId { level: FINE_ROOT, x: n[1], y: n[0] }
        })
        .collect();
    roots.sort();
    roots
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
    // A carve reaches a level's sample within two of its samples (the 1,
    // 2, 1 blend at each level up, summed).
    let margin = |level: u8| 2.0 * TileId::size_at(level) / (GRID - 1) as f64;
    // The tiles each node of the bridges' carve reaches, at each level.
    let mut reached: HashSet<TileId> = HashSet::new();
    let step = leaf_step();
    for &(x, y, _) in nodes() {
        let (lat, lon) = (y as f64 * step - 90.0, x as f64 * step - 180.0);
        for level in BLOCK_LEVEL..=LEAF {
            let m = margin(level);
            for (dlat, dlon) in [(-m, -m), (-m, m), (m, -m), (m, m)] {
                reached.insert(TileId::containing(level, lat + dlat, lon + dlon));
            }
        }
    }
    for &t in carved() {
        let near = reached.contains(&t) || areas.iter().any(|&b| meets(t, margin(t.level), b));
        assert!(near, "tile {}/{}/{} differs, far from every carve", t.level, t.x, t.y);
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

/// Every sample of `level` a carve's outlines hold: (tile, column, row,
/// latitude, longitude), row by row along the lattice.
fn inside(area: &terrain::CarveArea, level: u8) -> Vec<(TileId, usize, usize, f64, f64)> {
    let [south, west, north, east] = area.bounds();
    let step = TileId::size_at(level) / (GRID - 1) as f64;
    let mut out = Vec::new();
    for y in ((south + 90.0) / step).floor() as i64..=((north + 90.0) / step).ceil() as i64 {
        let lat = y as f64 * step - 90.0;
        let spans = area.spans(lat);
        for x in ((west + 180.0) / step).floor() as i64..=((east + 180.0) / step).ceil() as i64 {
            let lon = x as f64 * step - 180.0;
            if !spans.iter().any(|s| s[0] <= lon && lon < s[1]) {
                continue;
            }
            let id = TileId { level, x: (x / (GRID as i64 - 1)) as u32, y: (y / (GRID as i64 - 1)) as u32 };
            out.push((id, (x % (GRID as i64 - 1)) as usize, (y % (GRID as i64 - 1)) as usize, lat, lon));
        }
    }
    out
}

#[test]
fn the_ground_inside_a_carve_is_the_carve() {
    // The bridges' carve comes after the others and has its own samples.
    let under_bridges: HashSet<(i64, i64)> = nodes().iter().map(|&(x, y, _)| (x, y)).collect();
    for carve in carves() {
        // The leaves hold the carve as their lattice draws it: a grid
        // finer than the leaf coarsened to it (`CarveArea::coarsened`).
        for area in carve.areas.iter().map(|a| a.coarsened(carve.level.saturating_sub(LEAF))) {
            let area = &area;
            let (mut tiles, mut ground): (HashMap<TileId, Tile>, HashMap<TileId, Tile>) = (HashMap::new(), HashMap::new());
            let (mut n, mut water, mut moved, mut sum2) = (0, 0, 0.0f64, 0.0);
            for (id, i, j, lat, lon) in inside(area, LEAF) {
                let t = tiles.entry(id).or_insert_with(|| tile("bay_area", id).unwrap());
                if t.water[j * GRID + i] > 0 {
                    water += 1;
                    continue;
                }
                if under_bridges.contains(&(id.x as i64 * (GRID as i64 - 1) + i as i64, id.y as i64 * (GRID as i64 - 1) + j as i64)) {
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
        // The finer ground, at the carve's own level, holds the carve as
        // it is.
        if carve.level <= LEAF {
            continue;
        }
        for area in &carve.areas {
            let mut tiles: HashMap<TileId, Tile> = HashMap::new();
            let mut n = 0;
            for (id, i, j, lat, lon) in inside(area, carve.level) {
                let t = tiles.entry(id).or_insert_with(|| fine_tile(id).unwrap_or_else(|| panic!("{}: no finer tile {}", carve.name, id.path())));
                if t.water[j * GRID + i] > 0 {
                    continue;
                }
                let Some(want) = area.surface.height(lat, lon) else { continue };
                let got = t.at(i, j);
                let held = 0.5 * t.step_metres() + 0.5 * UNIT;
                assert!((got - want).abs() <= held + 1e-6, "{} at level {}: {lat}, {lon}: {got} m, the carve {want}", carve.name, carve.level, );
                n += 1;
            }
            assert!(n > 0, "{}: nothing of the finer ground carved", carve.name);
            println!("{}: {n} samples of level {} on the carve to half a quantum", carve.name, carve.level);
        }
    }
}

/// The leaves hold the bridges' nodes: each sample a node names is at
/// its height, to half a step of its tile, but where it is water the
/// node does not raise, or where a landmark's carve, cut after it,
/// reaches (tiler/src/carve.rs).
#[test]
fn the_leaves_hold_the_bridges_nodes() {
    let step = leaf_step();
    let areas: Vec<[f64; 4]> = carves().iter().flat_map(|c| c.areas.iter().map(|a| a.bounds())).collect();
    let mut tiles: HashMap<TileId, Option<Tile>> = HashMap::new();
    let (mut n, mut water) = (0, 0);
    for &(x, y, want) in nodes().iter().step_by(12) {
        let (lat, lon) = (y as f64 * step - 90.0, x as f64 * step - 180.0);
        if areas.iter().any(|&[s, w, n, e]| lat >= s - step && lat <= n + step && lon >= w - step && lon <= e + step) {
            continue;
        }
        // The tile the sample is inside of, not on the edge of.
        let id = TileId::containing(LEAF, lat + step / 2.0, lon + step / 2.0);
        let Some(t) = tiles.entry(id).or_insert_with(|| tile("bay_area", id)).as_ref() else { continue };
        let (i, j) = (((lon - id.west()) / step).round() as usize, ((lat - id.south()) / step).round() as usize);
        if t.water[j * GRID + i] > 0 {
            water += 1;
            assert!(t.at(i, j) >= want - 0.5 * t.step_metres() - UNIT, "{lat}, {lon}: water at {} m over a node at {want} m", t.at(i, j));
            continue;
        }
        let got = t.at(i, j);
        assert!((got - want).abs() <= 0.5 * t.step_metres() + 0.5 * UNIT + 1e-9, "{lat}, {lon}: {got} m, the node {want} m");
        n += 1;
    }
    assert!(n > 10_000, "{n} nodes checked");
    println!("{n} of the bridges' nodes on the leaves to half a step, {water} left as water");
}

#[test]
fn the_finer_ground_meets_the_leaves_at_its_edges() {
    // Where the finer ground ends, its samples are on the triangles the
    // leaf beside it is drawn with, to the unit they are rounded to: no
    // carve reaches there, and the finer ground is the leaves' ground
    // between their samples (tiler/src/fine_main.rs).
    let mut pairs = 0;
    for block in blocks() {
        let roots: HashSet<TileId> = fine_roots(block).into_iter().collect();
        for &root in &roots {
            let t = fine_tile(root).unwrap();
            let neighbour = |dx: i64, dy: i64| roots.contains(&TileId { level: FINE_ROOT, x: (root.x as i64 + dx) as u32, y: (root.y as i64 + dy) as u32 });
            let last = GRID - 1;
            let edges: [(bool, Box<dyn Fn(usize) -> (usize, usize)>); 4] = [
                (neighbour(-1, 0), Box::new(|k| (0, k))),
                (neighbour(1, 0), Box::new(move |k| (last, k))),
                (neighbour(0, -1), Box::new(|k| (k, 0))),
                (neighbour(0, 1), Box::new(move |k| (k, last))),
            ];
            for (inner, at) in edges {
                if inner {
                    continue;
                }
                for k in 0..GRID {
                    let (i, j) = at(k);
                    let step = root.size() / (GRID - 1) as f64;
                    let (lat, lon) = (root.south() + j as f64 * step, root.west() + i as f64 * step);
                    let leaf = tile("bay_area", TileId::containing(LEAF, lat, lon)).unwrap();
                    let (got, want) = (t.at(i, j), leaf.height(lat, lon));
                    assert!((got - want).abs() <= 0.5 * UNIT + 1e-4, "{}: {lat}, {lon}: {got} m, the leaf {want} m", root.path());
                    pairs += 1;
                }
            }
        }
    }
    assert!(pairs > 0);
    println!("{pairs} samples of the finer ground's edges on the leaves");
}

/// The finest ground of a set where the wheels would stand: for the
/// carved set, its finer ground where there is any.
fn ground(set: &str, cache: &mut HashMap<(String, TileId), Tile>, lat: f64, lon: f64) -> f64 {
    if set == "bay_area" {
        for level in (FINE_ROOT..=15).rev() {
            let id = TileId::containing(level, lat, lon);
            let key = ("fine".to_string(), id);
            if !cache.contains_key(&key) {
                let Some(t) = fine_tile(id) else { continue };
                cache.insert(key.clone(), t);
            }
            return cache[&key].height(lat, lon);
        }
    }
    let id = TileId::containing(LEAF, lat, lon);
    cache.entry((set.into(), id)).or_insert_with(|| tile(set, id).unwrap()).height(lat, lon)
}

// Compare wheel heights on the runway centreline with independent lidar sections (`RunwaySection`).
// The carve averages the ground around each lattice sample. Runway crowns and grooves can fall between samples.
const TOLERANCE: f64 = 0.10;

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
// held to `PROFILE` at each surveyed station. The rise over 10 m must agree with the lidar within `STEP`.
const PROFILE: f64 = 0.10;
const STEP: f64 = 0.07;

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
