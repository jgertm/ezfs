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
