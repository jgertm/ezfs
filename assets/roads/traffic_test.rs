//! Holds the vehicles on the built roads to the slot rule, through the
//! same tables the terrain shader reads (`road::grid`): a vehicle on US
//! 101 moves at its class's speed between two times, and the tile it
//! comes into shows it where the tile it left would, at the same place
//! of the same slot. The WGSL twin of the rule is held to the Rust one
//! in `road/tests/traffic_wgsl.rs`.

use road::grid::{self, SIDE};
use road::tile::UNITS;
use road::{Class, RoadTile, traffic};
use terrain::TileId;

/// A place on US 101 beside Palo Alto's airport.
const ON_101: (f64, f64) = (37.4420, -122.1140);

/// The finest level, which the shader draws vehicles from.
const LEVEL: u8 = 13;

/// How far apart the walk samples the road, m.
const STEP: f64 = 0.25;

/// A tile with its shader table.
struct Held {
    tile: RoadTile,
    words: Vec<u32>,
    metres: [f32; 2],
}

impl Held {
    fn at(lat: f64, lon: f64) -> Held {
        let tile = built::at(LEVEL, lat, lon).expect("a tile of roads on US 101");
        let words = grid::build(&tile).words;
        let metres = grid::metres(&tile);
        Held { tile, words, metres }
    }

    /// The route under a place: its key and distance in `traffic::UNIT`.
    fn route(&self, lat: f64, lon: f64) -> Option<(u32, u32)> {
        let id = self.tile.id;
        let at = [((lon - id.west()) / id.size()) as f32 * SIDE, ((lat - id.south()) / id.size()) as f32 * SIDE];
        let hit = grid::sample(&self.words, at, 0.1, self.metres)?;
        hit.route.map(|route| (route.key, route.s))
    }
}

/// A tile's point as latitude and longitude.
fn degrees(id: TileId, point: [i32; 2]) -> (f64, f64) {
    (id.south() + point[1] as f64 / UNITS as f64 * id.size(), id.west() + point[0] as f64 / UNITS as f64 * id.size())
}

/// Metres between two places, flat.
fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    let m = road::tile::metres_per_degree(a.0);
    ((b.0 - a.0) * m[1]).hypot((b.1 - a.1) * m[0])
}

/// The signed difference of two distances in `traffic::UNIT` modulo
/// 2^32, m.
fn metres(from: u32, to: u32) -> f64 {
    to.wrapping_sub(from) as i32 as f64 / traffic::UNIT
}

#[test]
fn a_vehicle_moves_at_its_speed_and_keeps_its_place_across_a_tile_edge() {
    let first = Held::at(ON_101.0, ON_101.1);
    let id = first.tile.id;
    // A segment of a carriageway on a route that goes from inside the
    // tile to its edge or past it: where the road goes on in the next
    // tile.
    let inside = |p: [i32; 2]| p[0] > 0 && p[1] > 0 && p[0] < UNITS && p[1] < UNITS;
    let (line, i) = first
        .tile
        .lines
        .iter()
        .filter(|line| line.class == Class::Motorway && line.route.is_some())
        .find_map(|line| {
            let i = line.points.windows(2).position(|pair| {
                inside(pair[0]) && !inside(pair[1]) && {
                    let a = degrees(id, pair[0]);
                    apart(a, degrees(id, pair[1])) > 60.0
                }
            })?;
            Some((line, i))
        })
        .expect("US 101 leaves the tile");
    let (from, to) = (degrees(id, line.points[i]), degrees(id, line.points[i + 1]));
    // Where the segment meets the tile's edge.
    let fraction = [(0, id.west(), id.west() + id.size()), (1, id.south(), id.south() + id.size())]
        .iter()
        .flat_map(|&(axis, low, high)| {
            let (a, b) = if axis == 0 { (from.1, to.1) } else { (from.0, to.0) };
            [low, high].map(|bound| (bound - a) / (b - a))
        })
        .filter(|f| f.is_finite() && *f > 0.0 && *f <= 1.0)
        .fold(1.0f64, f64::min);
    let edge = (from.0 + (to.0 - from.0) * fraction, from.1 + (to.1 - from.1) * fraction);
    assert!(apart(from, edge) > 30.0, "the segment runs 30 m in the tile before the edge");

    // Walk the carriageway's middle from 30 m short of the edge to 40 m
    // past it, in its direction of travel, reading the route from the
    // tile each step is in.
    let direction = ((edge.0 - from.0) / apart(from, edge), (edge.1 - from.1) / apart(from, edge));
    let start = (edge.0 - direction.0 * 30.0, edge.1 - direction.1 * 30.0);
    let second_id = {
        let past = (edge.0 + direction.0 * 1.0, edge.1 + direction.1 * 1.0);
        TileId::containing(LEVEL, past.0, past.1)
    };
    assert_ne!(second_id, id);
    let second = Held::at(second_id.south() + second_id.size() / 2.0, second_id.west() + second_id.size() / 2.0);
    let key = line.route.as_ref().unwrap().key;
    let mut walk: Vec<(f64, bool, u32)> = Vec::new();
    for step in 0..=(70.0 / STEP) as usize {
        let x = step as f64 * STEP;
        let (lat, lon) = (start.0 + direction.0 * x, start.1 + direction.1 * x);
        let held = if TileId::containing(LEVEL, lat, lon) == id { &first } else { &second };
        let (found, s) = held.route(lat, lon).unwrap_or_else(|| panic!("no route {x} m along the walk"));
        assert_eq!(found, key, "{x} m along the walk: one route either side of the edge");
        walk.push((x, std::ptr::eq(held, &second), s));
    }
    // The distance along the route grows as the walk does, on both
    // sides of the edge and over it: no jump where the tiles meet.
    let sign = metres(walk[0].2, walk.last().unwrap().2).signum();
    for pair in walk.windows(2) {
        let step = sign * metres(pair[0].2, pair[1].2);
        assert!((step - STEP).abs() < 0.05, "{} m along the walk: the route moves {step} m for a step of {STEP} m", pair[1].0);
    }
    let travel = sign as i32;

    // The route's speed class, and the lane next to the median.
    let speed_class = {
        let (lat, lon) = (start.0, start.1);
        let at = [((lon - id.west()) / id.size()) as f32 * SIDE, ((lat - id.south()) / id.size()) as f32 * SIDE];
        grid::sample(&first.words, at, 0.1, first.metres).unwrap().route.unwrap().speed
    };
    let class = traffic::lane_class(speed_class, 0);
    let speed = traffic::speed(class);
    assert!((25.0..35.0).contains(&speed), "US 101's middle lane at about 65 mph: {speed} m/s");
    let word = traffic::lane_word(0, travel, 0);

    // A vehicle 10 m short of the edge at some time: its slot, and where
    // in the slot it is.
    let at_edge = walk.iter().find(|(_, past, _)| *past).unwrap().2;
    let short = at_edge.wrapping_sub((travel as f64 * 10.0 * traffic::UNIT) as i32 as u32);
    let (t1, k, vehicle) = (0..10_000)
        .map(|n| 1_765_000_000.0 + n as f64 * 0.37)
        .find_map(|t| {
            let u = traffic::place(short, traffic::odometer(class, t), travel);
            let k = u >> traffic::SLOT_SHIFT;
            traffic::vehicle(key, word, k, 0.5, false).map(|v| (t, k, v))
        })
        .expect("a vehicle comes by");
    // Where the walk sees a vehicle's middle at a time: the step whose
    // place on the lane is in slot `k` at the vehicle's middle.
    let seen = |t: f64| -> f64 {
        let odometer = traffic::odometer(class, t);
        let found: Vec<f64> = walk
            .iter()
            .filter(|(_, _, s)| {
                let u = traffic::place(*s, odometer, travel);
                let within = (u & ((1 << traffic::SLOT_SHIFT) - 1)) as f64 / traffic::UNIT;
                u >> traffic::SLOT_SHIFT == k && (within - vehicle.middle as f64).abs() <= 0.5 * STEP + 0.01
            })
            .map(|(x, ..)| *x)
            .collect();
        assert!(!found.is_empty(), "the vehicle in slot {k} is on the walk at {t} s");
        found.iter().sum::<f64>() / found.len() as f64
    };
    let x1 = seen(t1);
    let dt = 1.0;
    let x2 = seen(t1 + dt);
    assert!(x1 < 30.0 && x2 > 30.0, "the vehicle crosses the edge, from {x1} m to {x2} m along the walk");
    assert!(((x2 - x1) - speed * dt).abs() < STEP + 0.05, "it moves {} m in {dt} s at {speed} m/s", x2 - x1);
    // Stopped in time, it is where it was.
    assert!((seen(t1) - x1).abs() < 1e-9);
}


/// Vehicles a day both ways on US 101 at Embarcadero Road and Oregon
/// Expressway (postmile SCL 52.17), the mean of the back and ahead legs'
/// annual average daily traffic, 212,000 and 206,000: Caltrans, "2024
/// AADT DATA",
/// https://dot.ca.gov/-/media/dot-media/programs/traffic-operations/documents/census/2024/2024-traffic-volumes-ca-a11y.xlsx.
const US_101_AT_EMBARCADERO: f64 = 209_000.0;

/// A place on US 101's carriageways just south-east of the interchange
/// at Embarcadero Road, and the freeway's bearing there, degrees true.
const AT_EMBARCADERO: (f64, f64) = (37.4430, -122.1160);
const BEARING_101: f64 = 306.0;

#[test]
fn the_volume_on_us_101_is_near_its_count() {
    let tile = built::at(LEVEL, AT_EMBARCADERO.0, AT_EMBARCADERO.1).expect("a tile of roads at Embarcadero Road");
    // Across the freeway, 100 m either side: each carriageway once.
    let across = (BEARING_101 + 90.0).to_radians();
    let per_degree = road::tile::metres_per_degree(AT_EMBARCADERO.0);
    let mut carriageways: Vec<(u32, u8, u8)> = Vec::new();
    for step in -400..=400 {
        let x = step as f64 * 0.25;
        let (lat, lon) = (AT_EMBARCADERO.0 + x * across.cos() / per_degree[1], AT_EMBARCADERO.1 + x * across.sin() / per_degree[0]);
        for (line, _) in tile.at(lat, lon) {
            let Some(route) = &line.route else { continue };
            if line.class != Class::Motorway {
                continue;
            }
            let key = (line.chain, line.lanes, route.volume);
            if !carriageways.contains(&key) {
                carriageways.push(key);
            }
        }
    }
    assert_eq!(carriageways.len(), 2, "US 101's two carriageways: {carriageways:?}");
    let modelled: f64 = carriageways.iter().map(|&(_, lanes, volume)| lanes as f64 * traffic::volume_of(volume)).sum();
    let ratio = modelled / US_101_AT_EMBARCADERO;
    eprintln!("US 101 at Embarcadero Road: lanes {:?}, modelled {modelled:.0} vehicles a day, counted {US_101_AT_EMBARCADERO}, ratio {ratio:.2}", carriageways.iter().map(|c| c.1).collect::<Vec<_>>());
    // The model is the national mean of urban Interstates, not this
    // freeway's count: held to within a factor of two of it.
    assert!((0.5..2.0).contains(&ratio), "modelled {modelled} against counted {US_101_AT_EMBARCADERO}");
}


/// A place between the portals of the Caldecott Tunnel, State Route 24
/// under the Berkeley Hills.
const CALDECOTT: (f64, f64) = (37.8570, -122.2040);

/// The gaps in the drawn pieces of the motorway routes round a place:
/// two ends of one route, `shortest` to `longest` m apart along it, with
/// no drawn piece of the route between them, and ends within `reach` m
/// of the place. Each is the route's key, its distance at both ends, m,
/// and the ends apart, m.
fn gaps(place: (f64, f64), reach: f64, shortest: f64, longest: f64) -> Vec<(u32, f64, f64, f64)> {
    // The tiles round the place.
    let middle = TileId::containing(LEVEL, place.0, place.1);
    let size = middle.size();
    let tiles: Vec<RoadTile> = (-1..=1)
        .flat_map(|i| (-1..=1).map(move |j| (i, j)))
        .filter_map(|(i, j)| built::at(LEVEL, middle.south() + (j as f64 + 0.5) * size, middle.west() + (i as f64 + 0.5) * size))
        .collect();
    // Each end of each drawn piece of a motorway route: its key, its
    // distance along the route, m, and its place.
    let mut ends: Vec<(u32, f64, (f64, f64))> = Vec::new();
    for tile in &tiles {
        for line in tile.lines.iter().filter(|line| line.class == Class::Motorway) {
            let Some(route) = &line.route else { continue };
            for i in [0, line.points.len() - 1] {
                ends.push((route.key, route.along[i] as f64 / road::tile::ROUTE_UNIT, degrees(tile.id, line.points[i])));
            }
        }
    }
    let covered = |key: u32, low: f64, high: f64| {
        tiles.iter().flat_map(|tile| &tile.lines).filter_map(|line| line.route.as_ref()).filter(|route| route.key == key).any(|route| {
            let (a, b) = (route.along[0] as f64 / road::tile::ROUTE_UNIT, *route.along.last().unwrap() as f64 / road::tile::ROUTE_UNIT);
            a.min(b) < high - 1.0 && a.max(b) > low + 1.0
        })
    };
    let mut gaps: Vec<(u32, f64, f64, f64)> = Vec::new();
    for a in &ends {
        for b in &ends {
            let gap = b.1 - a.1;
            if a.0 == b.0 && (shortest..longest).contains(&gap) && apart(a.2, place) < reach && !covered(a.0, a.1, b.1) {
                gaps.push((a.0, a.1, b.1, apart(a.2, b.2)));
            }
        }
    }
    gaps.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    gaps.dedup_by(|a, b| a.0 == b.0 && (a.1 - b.1).abs() < 1.0);
    gaps
}

/// US 101's deck over San Francisquito Creek: both carriageways on one
/// deck, its ends at the abutment lines of the structure (NBI 35 0348).
const SAN_FRANCISQUITO: (f64, f64) = (37.4528, -122.1277);

/// A deck takes a road off the ground; its route carries on across it.
/// Each carriageway's drawn pieces either side of the deck are one
/// route, and the route's distance grows by the deck's length, so that
/// a vehicle keeps its slot from one end to the other.
#[test]
fn a_route_carries_on_across_a_deck() {
    let decks = gaps(SAN_FRANCISQUITO, 80.0, 5.0, 200.0);
    eprintln!("San Francisquito Creek: route, distance at the deck's ends, m, and the ends apart, m: {decks:?}");
    assert!(decks.len() >= 2, "a gap of one route for each carriageway: {decks:?}");
    for &(key, entry, exit, straight) in &decks {
        let length = exit - entry;
        assert!((length - straight).abs() < 1.0 + 0.02 * length, "route {key}: ends {straight} m apart for {length} m along");
    }
}

#[test]
fn a_vehicle_is_hidden_in_a_tunnel_and_comes_out_in_its_slot() {
    let tunnels = gaps(CALDECOTT, 1500.0, 500.0, f64::INFINITY);
    eprintln!("Caldecott: route, distance at the portals, m, and the portals apart, m: {tunnels:?}");
    assert!(tunnels.len() >= 2, "the tunnel's bores, each a route with a gap in its drawn pieces: {tunnels:?}");
    for &(key, entry, exit, straight) in &tunnels {
        let length = exit - entry;
        // The route counts the bore's length: the vehicles keep their
        // places through it. The bores bend a little at their portals.
        assert!((900.0..1300.0).contains(&length), "route {key}: a bore of {length} m");
        assert!(straight <= length + 1.0 && straight > 0.95 * length, "route {key}: portals {straight} m apart for {length} m along");
        // A vehicle in a slot at the entry portal at some time is at the
        // exit portal, in the same slot, after the bore's length at its
        // speed. In between it is on no drawn road.
        let class = traffic::lane_class(20, 0);
        let speed = traffic::speed(class);
        let at = |metres: f64| (metres * traffic::UNIT) as i64 as u32;
        for n in 0..50 {
            let t = 1_765_000_000.0 + n as f64 * 3.1;
            let slot = |s: f64, t: f64| traffic::place(at(s), traffic::odometer(class, t), 1) >> traffic::SLOT_SHIFT;
            assert_eq!(slot(entry, t), slot(exit, t + length / speed), "route {key} at {t} s: one slot at both portals");
        }
    }
}

/// The segments of a cell that the shader walks for vehicles
/// (roads.wgsl, `road_vehicles`): those its word 3 marks below 31, and
/// all from 31 on where its bit 31 is set.
fn walked(routed: u32, count: usize) -> Vec<usize> {
    let marked = (0..31.min(count)).filter(|&n| routed >> n & 1 == 1);
    let rest = if routed >> 31 == 1 { 31..count } else { 0..0 };
    marked.chain(rest).collect()
}

#[test]
fn the_vehicles_walk_finds_every_segment_on_a_route_in_each_cell() {
    let held = Held::at(ON_101.0, ON_101.1);
    let words = &held.words;
    let entry = |reference: u32| words[words[3] as usize + (reference & 0xffff) as usize * grid::SEGMENT_WORDS + 7] >> 16 & 0x7fff;
    let mut cells_with_routes = 0;
    for index in 0..words[9] as usize {
        let listed = grid::listed(words, index);
        let routed = words[words[1] as usize + index * grid::CELL_WORDS + 3];
        let on_routes: Vec<usize> = (0..listed.len()).filter(|&n| entry(listed[n]) > 0).collect();
        let found: Vec<usize> = walked(routed, listed.len()).into_iter().filter(|&n| entry(listed[n]) > 0).collect();
        assert_eq!(found, on_routes, "cell {index}: the walk misses a segment on a route");
        // A segment below 31 that is marked is on a route.
        assert!((0..31.min(listed.len())).all(|n| routed >> n & 1 == 0 || entry(listed[n]) > 0), "cell {index}: a marked segment is on no route");
        cells_with_routes += usize::from(!on_routes.is_empty());
    }
    assert!(cells_with_routes > 0, "no cell beside US 101 lists a segment on a route");
}
