//! Holds the built roads to the real world: roads that are there, at
//! the class and about the width they have; places with no road; the
//! same road either side of a tile's edge and at every level of detail;
//! the Dumbarton Bridge's deck left to its model and met at both ends;
//! and the size of what a browser downloads.

use std::collections::BTreeMap;
use std::fs;

use built::{at, file, index, tile};
use landmark::bridge::Bridge;
use landmark::osm::Extract;
use road::tile::{metres_per_degree, tolerance};
use road::{Class, Line, RoadTile, Style, Surface};
use terrain::TileId;

/// Palo Alto's runway 13/31: its ends, as `session::airport::KPAO` has
/// them from OurAirports.
const RUNWAY: [(f64, f64); 2] = [(37.458_499_91, -122.111_999_5), (37.463_798_52, -122.117_996_2)];

/// One foot, m.
const FOOT: f64 = 0.3048;

/// The point `metres` from `from` on a true bearing given in degrees.
fn towards((lat, lon): (f64, f64), bearing: f64, metres: f64) -> (f64, f64) {
    let per_degree = metres_per_degree(lat);
    let (sin, cos) = bearing.to_radians().sin_cos();
    (lat + metres * cos / per_degree[1], lon + metres * sin / per_degree[0])
}

/// What one walks over from `from` on a bearing for `metres`, at a
/// level: each line whose pavement the walk crosses, with the distance
/// at which its middle is nearest. A line is told from the next by its
/// class, chain and width.
fn walk(level: u8, from: (f64, f64), bearing: f64, metres: f64) -> Vec<(f64, Line)> {
    let mut crossed: Vec<(f64, f64, Line)> = Vec::new();
    // The tile under the last step, read once for all the steps in it.
    let mut under: Option<(TileId, Option<Held>)> = None;
    for step in 0..=(metres / 0.5) as usize {
        let distance = step as f64 * 0.5;
        let (lat, lon) = towards(from, bearing, distance);
        let id = TileId::containing(level, lat, lon);
        if under.as_ref().is_none_or(|(held, _)| *held != id) {
            under = Some((id, built::tile(id).map(Held::new)));
        }
        let Some((_, Some(tile))) = &under else { continue };
        for (line, offset) in tile.near(lat, lon, 0.0) {
            let same = |known: &Line| (known.class, known.chain, known.width) == (line.class, line.chain, line.width);
            match crossed.iter_mut().find(|(_, at, known)| same(known) && distance - *at < 60.0) {
                Some(entry) => {
                    if offset.abs() < entry.0 {
                        (entry.0, entry.1) = (offset.abs(), distance);
                    }
                }
                None => crossed.push((offset.abs(), distance, line.clone())),
            }
        }
    }
    crossed.into_iter().map(|(_, distance, line)| (distance, line)).collect()
}

fn of_class(crossed: &[(f64, Line)], class: Class) -> Vec<&(f64, Line)> {
    crossed.iter().filter(|(_, line)| line.class == class).collect()
}

/// The two carriageways of a freeway among what a walk crossed, each
/// with `lanes` lanes: held to being one-way asphalt with California's
/// freeway paint and lanes of 12 ft between the Interstate standards'
/// shoulders, and to lying side by side.
fn freeway(crossed: &[(f64, Line)], lanes: std::ops::RangeInclusive<u8>, what: &str) {
    let carriageways = of_class(crossed, Class::Motorway);
    assert_eq!(carriageways.len(), 2, "{what}: {crossed:#?}");
    for (_, line) in &carriageways {
        assert!(line.one_way && lanes.contains(&line.lanes), "{what}: {line:?}");
        assert!(line.basis.lanes && !line.basis.width, "{what}: lanes from the map, the width by rule: {line:?}");
        assert_eq!((line.surface, line.style, line.min_level), (Surface::Asphalt, Style::UsCaHighway, 7), "{what}");
        let rule = line.lanes as f64 * 12.0 * FOOT + line.shoulders[0] as f64 + line.shoulders[1] as f64;
        assert!((line.width as f64 - rule).abs() < 0.06, "{what}: {line:?}");
    }
    let apart = (carriageways[1].0 - carriageways[0].0).abs();
    let widths = (carriageways[0].1.width + carriageways[1].1.width) as f64 / 2.0;
    // Side by side: where the map has them nearer than the rule makes
    // them wide, which a freeway with less than the standards' left
    // shoulders is, they overlap by the shoulders at most.
    assert!(apart >= 0.6 * widths && apart < widths + 40.0, "{what}: carriageways {apart} m apart, {widths} m wide");
}

/// US 101, the Bayshore Freeway, south-west of Palo Alto's airport:
/// four lanes each way as the map counts them, 21 m of pavement to a
/// carriageway.
#[test]
fn us_101_is_beside_the_airport() {
    let middle = ((RUNWAY[0].0 + RUNWAY[1].0) / 2.0, (RUNWAY[0].1 + RUNWAY[1].1) / 2.0);
    let crossed = walk(13, middle, 221.0, 2200.0);
    freeway(&crossed, 4..=6, "US 101");
    for (_, line) in of_class(&crossed, Class::Motorway) {
        assert!((18.0..28.0).contains(&line.width), "US 101 is 20 to 25 m a carriageway: {line:?}");
    }
    let freeway_at = of_class(&crossed, Class::Motorway)[0].0;
    assert!((900.0..1700.0).contains(&freeway_at), "US 101 is a kilometre and more from the runway: {freeway_at}");
    // The same freeway from the coarsest tiles.
    freeway(&walk(7, middle, 221.0, 2200.0), 4..=6, "US 101 at level 7");
}

/// Interstate 280 in the hills behind Stanford: four lanes each way.
#[test]
fn interstate_280_is_behind_palo_alto() {
    // From the Stanford hills south-west across the freeway.
    let crossed = walk(13, (37.408, -122.165), 215.0, 5000.0);
    freeway(&crossed, 3..=5, "I-280");
}

/// The map around Palo Alto's airport, with its names: an extract of
/// the same OpenStreetMap file the tiles were cut from.
fn palo_alto() -> Extract {
    let path = "assets/roads/palo_alto_map.osm.json";
    Extract::from_json(&fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

/// Every road the map names or numbers so around the airport is in the
/// tiles where the map has it, as the class its tags make it: checked
/// at each of its nodes in the extract's box, bridges and tunnels
/// excepted. A node a bridge or tunnel way also has is the structure's
/// end: a deck may take it up, to the abutment line of the other
/// carriageway (`landmark::viaduct`). Returns how many nodes.
fn named(extract: &Extract, key: &str, value: &str, class: Class) -> usize {
    let structure = |way: &&landmark::osm::Way| ["bridge", "tunnel"].iter().any(|k| way.tags.get(*k).is_some_and(|v| v != "no"));
    let ends: std::collections::HashSet<i64> = extract.ways.iter().filter(structure).flat_map(|way| way.nodes.iter().copied()).collect();
    let mut nodes = 0;
    for way in extract.ways.iter().filter(|way| way.tags.get(key).is_some_and(|v| v.split(';').any(|part| part.trim() == value))) {
        let tag = |key: &str| way.tags.get(key).map(String::as_str);
        let Ok(Some(described)) = road::rules::describe(&tag, road::Jurisdiction::UsCa) else { continue };
        if described.class != class {
            continue;
        }
        for (&id, (lat, lon)) in way.nodes.iter().zip(extract.line(way).expect("an extract has its ways' nodes")) {
            if !extract.bounds.contains(lat, lon) || ends.contains(&id) {
                continue;
            }
            let tile = at(13, lat, lon).unwrap_or_else(|| panic!("no tile at {lat}, {lon}"));
            // A node may be left out of a line, which then passes
            // within the level's tolerance of it; and a lattice step.
            let slack = tolerance(13) + 0.2;
            let on = tile.at(lat, lon).into_iter().any(|(line, offset)| {
                line.class == class && (line.width as f64 - described.width).abs() < 0.05 && offset.abs() < slack
            });
            assert!(on, "{value}: way {} is not in the tiles at {lat}, {lon}: {:?}", way.id, tile.near(lat, lon, 5.0));
            nodes += 1;
        }
    }
    nodes
}

/// Embarcadero Road, which runs from US 101 past the airport's
/// terminal to the bay, and the freeway itself by its number.
#[test]
fn embarcadero_road_and_us_101_are_where_the_map_names_them() {
    let extract = palo_alto();
    let embarcadero: usize = [Class::Secondary, Class::Tertiary, Class::Street].map(|class| named(&extract, "name", "Embarcadero Road", class)).iter().sum();
    assert!(embarcadero >= 20, "{embarcadero} nodes of Embarcadero Road");
    let freeway = named(&extract, "ref", "US 101", Class::Motorway);
    assert!(freeway >= 20, "{freeway} nodes of US 101");
    // The road passes the runway's south-eastern end within 400 m of
    // it: the airport's own road.
    let near_runway = extract
        .ways
        .iter()
        .filter(|way| way.tags.get("name").is_some_and(|name| name == "Embarcadero Road"))
        .flat_map(|way| extract.line(way).unwrap())
        .map(|(lat, lon)| {
            let per_degree = metres_per_degree(lat);
            ((lon - RUNWAY[0].1) * per_degree[0]).hypot((lat - RUNWAY[0].0) * per_degree[1])
        })
        .fold(f64::INFINITY, f64::min);
    assert!(near_runway < 400.0, "Embarcadero Road comes within {near_runway} m of the runway");
}

fn bridge() -> Bridge {
    let path = "assets/landmarks/dumbarton_bridge.bridge.json";
    Bridge::from_json(&fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

/// Latitude and longitude of a point of the bridge's axes, degrees.
fn on_bridge(bridge: &Bridge, station: f64, offset: f64) -> (f64, f64) {
    let frame = bridge.frame(station);
    let g = geodesy::from_ecef(frame.position + frame.right * offset);
    (g.lat.to_degrees(), g.lon.to_degrees())
}

/// State Route 84 runs up to both ends of the Dumbarton Bridge's deck,
/// three lanes each way, and stops there: on the deck there is no road
/// of the network, at any level, because the bridge is a landmark with
/// its own.
#[test]
fn route_84_meets_the_dumbarton_bridge_at_both_ends_and_leaves_its_deck_alone() {
    let bridge = bridge();
    for level in [13, 10, 7] {
        for station in (20..bridge.length as i32 - 20).step_by(25) {
            for offset in [-9.0, -4.0, 0.0, 4.0, 9.0] {
                let (lat, lon) = on_bridge(&bridge, station as f64, offset);
                let roads = at(level, lat, lon).map_or(Vec::new(), |tile| tile.at(lat, lon).into_iter().map(|(line, _)| line.clone()).collect());
                assert!(roads.is_empty(), "level {level}, station {station}, offset {offset}: {roads:?}");
            }
        }
    }
    // 30 m before the deck and 30 m after it, across the road: both
    // carriageways.
    for (station, what) in [(-30.0, "SR 84 west of the bridge"), (bridge.length + 30.0, "SR 84 east of the bridge")] {
        let from = on_bridge(&bridge, station, -40.0);
        let to = on_bridge(&bridge, station, 40.0);
        let per_degree = metres_per_degree(from.0);
        let bearing = ((to.1 - from.1) * per_degree[0]).atan2((to.0 - from.0) * per_degree[1]).to_degrees();
        let crossed = walk(13, from, bearing, 80.0);
        freeway(&crossed, 3..=3, what);
    }
    // Each carriageway ends within a metre of where the deck does: the
    // nearest any of its points comes to the deck's first and last
    // stations.
    for (end, inside) in [(0.0, 1.0), (bridge.length, -1.0)] {
        let (lat, lon) = on_bridge(&bridge, end - inside * 5.0, 0.0);
        let tile = at(13, lat, lon).unwrap();
        let carriageways: Vec<&Line> = tile.near(lat, lon, 20.0).into_iter().map(|(line, _)| line).filter(|line| line.class == Class::Motorway).collect();
        assert_eq!(carriageways.len(), 2, "station {end}");
        for line in carriageways {
            let nearest = line
                .points
                .iter()
                .filter_map(|&point| {
                    let (lat, lon) = tile.position(point);
                    bridge.locate(geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, 0.0)), 60.0)
                })
                .map(|(station, ..)| (station - end).abs())
                .fold(f64::INFINITY, f64::min);
            assert!(nearest < 1.0, "a carriageway ends {nearest} m from the deck's end at station {end}");
        }
    }
}

/// No road in the middle of the bay, and none on Palo Alto's runway.
#[test]
fn open_water_and_the_runway_have_no_road() {
    // Between the Dumbarton and San Mateo bridges, 3 km from either
    // shore.
    let (lat, lon) = (37.545, -122.165);
    for level in 7..=13 {
        let roads = at(level, lat, lon).map_or(0, |tile| tile.near(lat, lon, 500.0).len());
        assert_eq!(roads, 0, "level {level}");
    }
    let per_degree = metres_per_degree(RUNWAY[0].0);
    let length = ((RUNWAY[1].1 - RUNWAY[0].1) * per_degree[0]).hypot((RUNWAY[1].0 - RUNWAY[0].0) * per_degree[1]);
    let bearing = ((RUNWAY[1].1 - RUNWAY[0].1) * per_degree[0]).atan2((RUNWAY[1].0 - RUNWAY[0].0) * per_degree[1]).to_degrees();
    for along in (0..=length as usize).step_by(5) {
        for across in [-9.0, 0.0, 9.0] {
            let (lat, lon) = towards(towards(RUNWAY[0], bearing, along as f64), bearing + 90.0, across);
            let roads: Vec<Line> = at(13, lat, lon).unwrap().at(lat, lon).into_iter().map(|(line, _)| line.clone()).collect();
            assert!(roads.is_empty(), "{along} m along the runway, {across} m across: {roads:?}");
        }
    }
}

/// The tiles of a level over Palo Alto, the bay shore and the hills
/// behind: a block of the level-10 tile there and its neighbours.
fn around_palo_alto(level: u8) -> Vec<Held> {
    let middle = TileId::containing(10, 37.44, -122.14);
    let mut tiles = Vec::new();
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            let block = TileId { level: 10, x: (middle.x as i32 + dx) as u32, y: (middle.y as i32 + dy) as u32 };
            if level < 10 {
                tiles.extend(tile(block.ancestor(level)));
            } else {
                tiles.extend(block.descendants(level).filter_map(tile));
            }
        }
    }
    tiles.sort_by_key(|tile| tile.id);
    tiles.dedup_by_key(|tile| tile.id);
    tiles.into_iter().map(Held::new).collect()
}

/// A tile and its lines' bounds, for asking it of many points.
struct Held {
    tile: RoadTile,
    bounds: Vec<[i32; 4]>,
}

impl Held {
    fn new(tile: RoadTile) -> Held {
        Held { bounds: tile.bounds(), tile }
    }

    fn near(&self, lat: f64, lon: f64, margin: f64) -> Vec<(&Line, f64)> {
        self.tile.near_within(&self.bounds, lat, lon, margin)
    }
}

impl std::ops::Deref for Held {
    type Target = RoadTile;

    fn deref(&self) -> &RoadTile {
        &self.tile
    }
}

/// What is on the ground at a point according to a tile: each line's
/// class, width and offset, in a fixed order.
fn ground(tile: &Held, lat: f64, lon: f64) -> Vec<(Class, i64, i64)> {
    let mut found: Vec<(Class, i64, i64)> = tile
        .near(lat, lon, 1.0)
        .into_iter()
        .map(|(line, offset)| (line.class, (line.width * 20.0) as i64, (offset.abs() * 50.0).round() as i64))
        .collect();
    // A way that leaves a place and comes back is two lines where its
    // far side is out of a tile's reach and one where it is not: the
    // nearest of each class and width.
    found.sort();
    found.dedup_by_key(|entry| (entry.0, entry.1));
    found
}

/// A road that crosses from one tile into the next is the same road in
/// both: along every edge two tiles share, both say the same of every
/// point, to 2 cm.
#[test]
fn roads_run_on_across_the_edges_of_tiles() {
    for level in [13, 11, 9] {
        let tiles = around_palo_alto(level);
        let by_id: BTreeMap<TileId, &Held> = tiles.iter().map(|tile| (tile.id, tile)).collect();
        let (mut edges, mut on_road) = (0, 0);
        for west in &tiles {
            for (dx, dy) in [(1, 0), (0, 1)] {
                let Some(other) = by_id.get(&TileId { x: west.id.x + dx, y: west.id.y + dy, ..west.id }) else { continue };
                edges += 1;
                let size = west.id.size();
                for n in 0..500 {
                    let along = (n as f64 + 0.5) / 500.0 * size;
                    // On the edge itself: the eastern, or the northern.
                    let (lat, lon) = if dx == 1 { (west.id.south() + along, west.id.west() + size) } else { (west.id.south() + size, west.id.west() + along) };
                    let (here, there) = (ground(west, lat, lon), ground(other, lat, lon));
                    assert_eq!(here.len(), there.len(), "level {level}, {:?} and {:?} at {lat}, {lon}: {here:?} {there:?}\n{:#?}\n{:#?}", west.id, other.id, west.near(lat, lon, 1.0), other.near(lat, lon, 1.0));
                    for (a, b) in here.iter().zip(&there) {
                        assert!((a.0, a.1) == (b.0, b.1) && (a.2 - b.2).abs() <= 1, "level {level} at {lat}, {lon}: {here:?} {there:?}");
                    }
                    on_road += !here.is_empty() as usize;
                }
            }
        }
        assert!(edges >= 4 && on_road > 20, "level {level}: {edges} edges, {on_road} points on a road");
    }
}

/// A road is where it is at every level of detail: each point of a
/// line in a tile is, in the tile above, within the two levels'
/// tolerances of a line of the same class and width, as long as the
/// level above holds the class at all. And a class is in no tile above
/// the level it is first held at.
#[test]
fn roads_stay_put_from_level_to_level() {
    let (mut checked, mut seen) = (0, 0);
    for level in (8..=13).rev() {
        for tile in around_palo_alto(level) {
            let above = Held::new(built::tile(tile.id.ancestor(level - 1)).expect("a tile exists if a tile below it does"));
            for line in &tile.lines {
                assert!(line.min_level <= level, "{:?} holds {line:?}", tile.id);
                if line.min_level > level - 1 {
                    continue;
                }
                // A lattice step of the level above, and both
                // simplifications.
                let slack = tolerance(level) + tolerance(level - 1) + road::tile::spacing(level - 1) / 64.0 + 0.05;
                // A piece shorter than that may have come to nothing
                // on the coarser lattice: its neighbours' ends cover it.
                let (first, last) = (tile.position(line.points[0]), tile.position(line.points[line.points.len() - 1]));
                let per_degree = metres_per_degree(first.0);
                if line.points.len() == 2 && ((last.1 - first.1) * per_degree[0]).hypot((last.0 - first.0) * per_degree[1]) < slack {
                    continue;
                }
                // Every fourth line, and of the coarse tiles, which
                // hold tens of thousands, every fortieth.
                seen += 1;
                if seen % if level <= 10 { 40 } else { 4 } != 0 {
                    continue;
                }
                for &point in &line.points {
                    // Points beyond the tile's edge are a neighbour's to answer for.
                    if point.iter().any(|&c| !(0..=road::tile::UNITS).contains(&c)) {
                        continue;
                    }
                    let (lat, lon) = tile.position(point);
                    let near = above.near(lat, lon, slack);
                    let same = near.iter().any(|(other, offset)| (other.class, other.width) == (line.class, line.width) && offset.abs() <= slack);
                    assert!(same, "level {level} {:?}: {line:?} at {lat}, {lon} is not in the tile above within {slack} m: {near:?}", tile.id);
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 20_000, "{checked}");
}

/// What a browser downloads and what the GPU holds: no tile over 600
/// kB, half of the finest under 12 kB, the whole set under 300 MB; and
/// no tile's table for the shader leaves a segment out or is over
/// 2 MiB, which the paver holds each to as it writes it. A tile carries that table, which is most of its size (the
/// set was 44 MB without): working it out in the browser took a third
/// of a second a tile, five seconds of a scene's loading and a hitch
/// in flight whenever a tile came in.
#[test]
fn tiles_are_held_to_their_budget() {
    let report: serde_json::Value = serde_json::from_str(&fs::read_to_string("assets/roads/roads.report.json").unwrap()).unwrap();
    let mut total = 0;
    for (level, count) in report["levels"].as_object().unwrap() {
        let number = |key: &str| count[key].as_u64().unwrap();
        assert!(number("largest") <= 600_000, "level {level}: a tile of {} bytes", number("largest"));
        total += number("bytes");
    }
    assert!(report["levels"]["13"]["median"].as_u64().unwrap() <= 12_000);
    assert!(total <= 300_000_000, "{total} bytes");
    // The report is of the files: the index has as many tiles, and the
    // largest is as large as it says.
    let ids: Vec<TileId> = index().tiles().map(|(id, _)| id).collect();
    let tiles: u64 = report["levels"].as_object().unwrap().values().map(|count| count["tiles"].as_u64().unwrap()).sum();
    assert_eq!(ids.len() as u64, tiles);
    // The paver holds every tile's table to the shader's limits as it
    // writes it, and reports the largest: here, that it did, and that
    // the files are the ones it counted.
    for (level, count) in report["levels"].as_object().unwrap() {
        let table = count["largest_table"].as_u64().unwrap();
        assert!(table > 0 && table <= road::grid::MOST_BYTES as u64, "level {level}: a table of {table} bytes");
    }
    let mut largest = (0, 0);
    let mut coarse: BTreeMap<u8, u64> = BTreeMap::new();
    for (n, id) in ids.iter().enumerate() {
        if id.level > 10 && n % 16 != 0 {
            continue;
        }
        let bytes = file(*id).unwrap();
        largest = largest.max((bytes.len(), 0));
        let (held, words) = RoadTile::cells(&bytes).unwrap();
        assert_eq!(held, *id);
        if id.level <= 10 {
            let most = coarse.entry(id.level).or_default();
            *most = (*most).max(words.len() as u64 * 4);
        }
    }
    // Of the coarse levels every tile was read: their largest tables
    // are the ones reported.
    for (level, most) in coarse {
        assert_eq!(report["levels"][level.to_string()]["largest_table"].as_u64(), Some(most), "level {level}");
    }
    let reported = report["levels"].as_object().unwrap().values().map(|count| count["largest"].as_u64().unwrap()).max().unwrap();
    assert_eq!(largest.0 as u64, reported);
}

/// What was left out, and why: the bridges and tunnels of the region,
/// by the thousand.
#[test]
fn bridges_and_tunnels_are_left_out_and_counted() {
    let report: serde_json::Value = serde_json::from_str(&fs::read_to_string("assets/roads/roads.report.json").unwrap()).unwrap();
    let ways = |why: &str| report["omitted"][why]["ways"].as_u64().unwrap();
    assert!(ways("bridge") > 15_000 && ways("tunnel") > 1_000, "{}", report["omitted"]);
    assert_eq!(report["attribution"], road::ATTRIBUTION);
    assert_eq!(report["jurisdiction"], "US-CA");
}

/// One step of a route's volume byte (`road::traffic::volume_byte`):
/// what rounding can add to a way's flow.
const STEP: f64 = 1.044_273_782_427_413_8;

/// Where a carriageway splits into parallel ways and joins again, the
/// ways share what arrives: at no node of such a bundle in the region
/// does more leave than arrives, past a step of the byte. The report
/// counts the bundles and the nodes over, before sharing and after.
#[test]
fn flow_is_kept_where_a_carriageway_splits_and_joins() {
    let report: serde_json::Value = serde_json::from_str(&fs::read_to_string("assets/roads/roads.report.json").unwrap()).unwrap();
    let flow = &report["flow"];
    let count = |key: &str| flow[key].as_u64().unwrap();
    println!("bundles {}, ways shared {}, nodes over {} before sharing, {} after", count("bundles"), count("shared_ways"), count("over_before"), count("over_after"));
    for (when, key) in [("before", "worst_before"), ("after", "worst_after")] {
        for excess in flow[key].as_array().unwrap() {
            let ratio = excess["leaving"].as_f64().unwrap() / excess["arriving"].as_f64().unwrap();
            println!("{when}: node {} at {:.5}, {:.5}: {ratio:.3}", excess["node"], excess["lat"].as_f64().unwrap(), excess["lon"].as_f64().unwrap());
        }
    }
    assert!(count("bundles") > 300 && count("shared_ways") > 1_000, "{flow}");
    // Without the rule, toll plazas and collectors put more vehicles on
    // their ways than arrive: the check finds them.
    assert!(count("over_before") > 500, "{flow}");
    assert_eq!(count("over_after"), 0);
    let worst = &flow["worst_after"][0];
    assert!(worst["leaving"].as_f64().unwrap() <= worst["arriving"].as_f64().unwrap() * STEP, "{worst}");
}

/// The one-way roads with traffic a walk across a road crosses, by the
/// way they run: vehicles a day over each direction, and the lines.
/// A line's offset is positive to its right (`RoadTile::at`): it falls
/// along the walk for a line that runs to the walk's right, the first,
/// and grows for one that runs to its left, the second.
fn flows(from: (f64, f64), bearing: f64, metres: f64) -> [(f64, Vec<String>); 2] {
    let mut crossed: Vec<(Line, f64, f64, f64)> = Vec::new();
    let mut under: Option<(TileId, Option<Held>)> = None;
    for step in 0..=(metres / 0.5) as usize {
        let distance = step as f64 * 0.5;
        let (lat, lon) = towards(from, bearing, distance);
        let id = TileId::containing(13, lat, lon);
        if under.as_ref().is_none_or(|(held, _)| *held != id) {
            under = Some((id, built::tile(id).map(Held::new)));
        }
        let Some((_, Some(tile))) = &under else { continue };
        for (line, offset) in tile.near(lat, lon, 0.0) {
            if !line.one_way || line.route.is_none() {
                continue;
            }
            let same = |known: &Line| (known.class, known.chain, known.width) == (line.class, line.chain, line.width);
            match crossed.iter_mut().find(|(known, _, _, at)| same(known) && distance - *at < 60.0) {
                Some(entry) => (entry.2, entry.3) = (offset, distance),
                None => crossed.push((line.clone(), offset, offset, distance)),
            }
        }
    }
    let mut ways: [(f64, Vec<String>); 2] = Default::default();
    for (line, first, last, _) in crossed {
        let route = line.route.as_ref().unwrap();
        let flow = line.lanes as f64 * road::traffic::volume_of(route.volume);
        let way = &mut ways[(last > first) as usize];
        way.0 += flow;
        way.1.push(format!("{:?} {} lanes, {:.0} a lane", line.class, line.lanes, road::traffic::volume_of(route.volume)));
    }
    ways
}

/// The San Mateo-Hayward Bridge's toll plaza on CA 92 westbound: four
/// lanes split into parallel booth ways and join again into three. One
/// booth way leaves from inside a way of the carriageway. The booths
/// together carry what the four lanes bring, not a lane's volume each:
/// no more, and less only by the narrow booths' own volume. The
/// eastbound carriageway beside them is not changed.
#[test]
fn a_toll_plazas_booths_share_what_arrives() {
    // Walking north-north-west, westbound runs to the left.
    let approach = flows((37.6195, -122.1436), 340.0, 250.0);
    let plaza = flows((37.6168, -122.1517), 340.0, 250.0);
    for way in 0..2 {
        let ratio = plaza[way].0 / approach[way].0;
        println!("CA 92, way {way}: {:.0} -> {:.0} ({ratio:.3})\n  {:?}\n  {:?}", approach[way].0, plaza[way].0, approach[way].1, plaza[way].1);
    }
    let (eastbound, westbound) = (0, 1);
    assert!(plaza[westbound].1.len() >= 3 && approach[westbound].1.len() == 1, "{approach:?} {plaza:?}");
    let ratio = plaza[westbound].0 / approach[westbound].0;
    assert!(ratio <= STEP && ratio > 0.85, "westbound: {ratio}");
    assert!((plaza[eastbound].0 / approach[eastbound].0 - 1.0).abs() < 0.01, "eastbound");
}

/// US 101 southbound at CA 92: a collector road leaves the freeway, takes
/// the interchange's ramps and joins it again. Where it leaves, the
/// freeway and the collector carry what the freeway brings.
#[test]
fn a_collector_and_its_freeway_share_what_arrives() {
    // Across both carriageways 500 m north of the split, and 90 m south.
    // Walking north-east, southbound runs to the right.
    let approach = flows(towards((37.5759, -122.3196), 227.0, 120.0), 47.0, 240.0);
    let split = flows(towards((37.5720, -122.3155), 227.0, 120.0), 47.0, 240.0);
    for way in 0..2 {
        let ratio = split[way].0 / approach[way].0;
        println!("US 101, way {way}: {:.0} -> {:.0} ({ratio:.3})\n  {:?}\n  {:?}", approach[way].0, split[way].0, approach[way].1, split[way].1);
    }
    let southbound = 0;
    assert!(split[southbound].1.iter().any(|line| line.starts_with("Ramp")) && split[southbound].1.len() == 2, "{split:?}");
    let ratio = split[southbound].0 / approach[southbound].0;
    assert!(ratio <= STEP && ratio > 1.0 / STEP / STEP, "US 101 southbound: {ratio}");
}

/// The colour-matching functions, CIE 1931 2°: wavelength, x̄, ȳ, z̄.
fn cmf() -> Vec<[f64; 4]> {
    let path = std::env::var("CIE").expect("CIE names the colour-matching functions");
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|line| {
            let v: Vec<f64> = line.split(',').map(|x| x.trim().parse().unwrap()).collect();
            [v[0], v[1], v[2], v[3]]
        })
        .collect()
}

/// The radiance in VIIRS's day/night band, W/m²/sr, of light of a
/// luminance of 1 cd/m² from a white LED of 3,000 K.
///
/// The LED is Ohno's model of a phosphor white ("Spectral design
/// considerations for white LED color rendering", Optical Engineering
/// 44(11), 2005): a blue die at 450 nm, 20 nm wide, under a broad
/// phosphor at 600 nm, 110 nm wide, each g(λ) = (exp(-x²) + 2 exp(-x⁵))
/// / 3 for x = (λ - peak) / width; their mix set so that its
/// chromaticity's x is the Planckian locus's at 3,000 K. The band is
/// taken as even from 500 to 900 nm (its relative response is near
/// flat there, with tails outside: Liao et al., "Suomi NPP VIIRS
/// day-night band on-orbit performance", JGR 118, 2013).
fn dnb_per_nit() -> f64 {
    let g = |l: f64, peak: f64, width: f64| {
        let x = ((l - peak) / width).abs();
        ((-x * x).exp() + 2.0 * (-x.powi(5)).exp()) / 3.0
    };
    let cmf = cmf();
    let spectrum = |blue: f64, l: f64| blue * g(l, 450.0, 20.0) + g(l, 600.0, 110.0);
    let chromaticity_x = |blue: f64| {
        let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
        for c in &cmf {
            let s = spectrum(blue, c[0]);
            x += s * c[1];
            y += s * c[2];
            z += s * c[3];
        }
        x / (x + y + z)
    };
    let target = lights::colour::planckian(3000.0)[0];
    // More blue, smaller x.
    let (mut low, mut high) = (0.0, 10.0);
    for _ in 0..60 {
        let mid = 0.5 * (low + high);
        if chromaticity_x(mid) > target { low = mid } else { high = mid }
    }
    let blue = 0.5 * (low + high);
    let luminance: f64 = 683.0 * cmf.iter().map(|c| spectrum(blue, c[0]) * c[2]).sum::<f64>();
    let band: f64 = (500..900).map(|l| spectrum(blue, l as f64)).sum();
    band / luminance
}

/// The land's light from space against VIIRS: what the built tiles send
/// up over Palo Alto's neighbourhoods and over downtown San Jose, as the
/// day/night band's radiance, against what the band reads over suburbs
/// and over dense city centres: 20 to 30 nW/cm²/sr and over 50
/// (Tondelli et al., "Outdoor light at night and neuropsychiatric
/// symptoms in dementia", GeroScience, 2026, from VIIRS annual means).
/// No VIIRS data is in the build: this checks the scale of the model,
/// the street lights by their fixture schedule and the rest by Kyba et al.'s
/// share, against the measured scale of real cities, within a factor of
/// two. The light is taken through the air straight up at 0.8 of it.
#[test]
fn the_land_is_as_bright_from_space_as_viirs_sees_cities() {
    let per_nit = dnb_per_nit();
    // In the pixel of a level 11 tile's 8 by 8 cells, about 600 m.
    let radiance = |(lat, lon): (f64, f64)| {
        let id = TileId::containing(11, lat, lon);
        let tile = tile(id).expect("a tile of roads there");
        let up = road::grid::upward(&road::grid::build(&tile).words, 3);
        let i = (((lon - id.west()) / id.size() * 8.0) as usize).min(7);
        let j = (((lat - id.south()) / id.size() * 8.0) as usize).min(7);
        // Exitance, lm/m², to luminance, cd/m², to the band's radiance,
        // W/m²/sr, to nW/cm²/sr.
        let words = road::grid::build(&tile).words;
        let roads: f32 = road::grid::far_lit(&words, 3, i, j).iter().sum();
        let land = road::grid::glow(&words, 3, i, j).unwrap_or([0.0; 2]);
        println!("  streets {:.2} lx, absent {:.2} lx, other {:.2} lm/m2", roads, land[0], land[1]);
        up[j * 8 + i] as f64 / std::f64::consts::PI * per_nit * 0.8 * 1e5
    };
    let mut suburbs = Vec::new();
    for (name, place) in [
        ("Palo Alto, Crescent Park", (37.452, -122.148)),
        ("Palo Alto, Midtown", (37.425, -122.125)),
        ("Los Altos", (37.370, -122.105)),
        ("Mountain View, Waverly Park", (37.375, -122.085)),
        ("San José, Willow Glen", (37.300, -121.895)),
    ] {
        let r = radiance(place);
        println!("{name}: {r:.1} nW/cm²/sr");
        suburbs.push(r);
    }
    let city = radiance((37.3355, -121.8885));
    println!("downtown San Jose: {city:.1} nW/cm²/sr");
    let mean = suburbs.iter().sum::<f64>() / suburbs.len() as f64;
    assert!((10.0..60.0).contains(&mean), "the suburbs send up {mean:.1} nW/cm²/sr; VIIRS sees 20 to 30");
    assert!((25.0..200.0).contains(&city), "downtown San Jose sends up {city:.1} nW/cm²/sr; VIIRS sees over 50");
    assert!(city > mean, "downtown {city:.1} is no brighter than the suburbs, {mean:.1}");
}
