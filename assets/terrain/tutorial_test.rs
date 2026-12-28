//! The tutorial's flight over the built terrain, whose heading and altitude
//! are the learner's: a stall is recovered at any height from `FLOOR` above
//! the ground. Then the way to San Carlos, from wherever a step or a
//! go-around leaves the learner, clears the ground.
//!
//! In the steps about the autopilot it flies (`session::autopilot`: wings
//! level, altitude hold), and it does not steer.
//!
//! The hills west of the Bay rise to 2,800 ft within 16 km of the
//! runway. So a flight left on the autopilot towards them meets them.
//! This test finds how long that takes from every heading, at `FLOOR` and
//! at `HIGH`, from where the steps over the Bay start and from how far they
//! go on, and holds it to `LEAST` minutes.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs;

use session::airport::{Airport, Site};
use session::flight::Flight;
use session::pilot::{FRAME, Wanted, World, hands, see, turned};
use session::tutorial::{self, FLOOR, HIGH, Place};
use sim::{Aircraft, Earth};
use terrain::{Geoid, TileId, Tiles};

/// How long a flight is followed, s.
const FOLLOWED: f64 = 3.5 * 60.0;
/// The least time, minutes, from the autopilot's step to the ground
/// on the autopilot, from any heading at `ALTITUDES`: 2.3 at `FLOOR` towards
/// 172 degrees true, less a margin.
const LEAST: f64 = 2.0;
/// The altitudes of the autopilot's step, ft above sea level.
const ALTITUDES: [f64; 2] = [FLOOR, HIGH];
/// How long the steps over the Bay have flown straight on before that, s.
const AFTER: [f64; 2] = [0.0, 240.0];
/// The headings, degrees right of the runway's: every 15.
fn headings() -> impl Iterator<Item = f64> {
    (0..24).map(|n| n as f64 * 15.0 - 180.0)
}

/// The built terrain under `run`.
fn with_world<T>(run: impl FnOnce(&World) -> T) -> T {
    let geoid = Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap();
    let tiles = RefCell::new(Tiles::new(built::index().clone()));
    let known = RefCell::new(HashSet::new());
    // Loads every tile over a point once, the first time a point in its
    // finest tile is asked for.
    let ground = |lat: f64, lon: f64| {
        let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
        let mut tiles = tiles.borrow_mut();
        if known.borrow_mut().insert(TileId::containing(tiles.index.deepest(), lat, lon)) {
            for id in tiles.chain(lat, lon) {
                if !tiles.is_loaded(id) {
                    let path = tiles.index.locate(id).unwrap();
                    tiles.insert(terrain::decode(&fs::read(&path).unwrap()).unwrap());
                }
            }
        }
        tiles.height(lat, lon).unwrap()
    };
    let sea_level = |lat: f64, lon: f64| geoid.height(lat.to_degrees(), lon.to_degrees());
    let earth = Earth { ground: &ground, sea_level: &sea_level, ..Earth::SMOOTH };
    let ac = Aircraft::from_json(&fs::read_to_string("assets/aircraft/c172sp/flight.json").unwrap()).unwrap();
    let site = runway_31();
    run(&World { aircraft: &ac, earth: &earth, site: &site })
}

fn runway_30() -> Site {
    let text = fs::read_to_string("assets/airports/ksql.runways.json").unwrap();
    Airport::from_json(&text).unwrap().takeoff(tutorial::LANDS.1).unwrap()
}

fn runway_31() -> Site {
    let text = fs::read_to_string("assets/airports/kpao.runways.json").unwrap();
    Airport::from_json(&text).unwrap().site("31").unwrap()
}

/// The time, s, from the autopilot's engagement to the ground, or None
/// in `FOLLOWED`: level at `feet` for `after` seconds, turned at a bank of 20
/// degrees to `right` degrees right of the runway, and then hands off.
fn to_the_ground(feet: f64, after: f64, right: f64) -> Option<f64> {
    with_world(|world| {
        let (ac, earth, site) = (world.aircraft, world.earth, world.site);
        let mut flight = tutorial::place(world, &runway_30(), &Flight::on_runway(ac, earth, site), Place::Cruise { feet, off: 0.0 }).unwrap();
        flight = session::pilot::wait(world, session::flight::apply(ac, earth, site, &flight, input::Command::ToggleAutopilot), after);
        flight = session::flight::apply(ac, earth, site, &flight, input::Command::ToggleAutopilot);
        assert!(!flight.state.crashed, "{feet:.0} ft: a hill in {after:.0} s");
        let to = site.heading + right.to_radians();
        let (mut turning, mut time) = (true, 0.0);
        while time < FOLLOWED {
            let seen = see(world, &flight);
            let t = &seen.telemetry;
            if flight.state.crashed || t.on_ground {
                return Some(time);
            }
            let left = turned(t.heading, to);
            if turning && left.abs() < 2f64.to_radians() {
                turning = false;
                flight = session::flight::apply(ac, earth, site, &flight, input::Command::ToggleAutopilot);
                assert!(flight.autopilot.engaged, "the autopilot does not engage");
            }
            if !turning {
                time += FRAME;
            }
            let bank = 0.35 * left.signum();
            let roll = (2.0 * (bank - t.roll) - 0.5 * seen.state.omega.x).clamp(-0.5, 0.5);
            let keys = if turning { hands(&Wanted { pitch: 0.0, roll, yaw: 0.0, throttle: 1.0, brake: false }, &flight.controls) } else { Default::default() };
            let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
            flight = session::flight::tick(ac, earth, &flight, &inputs, FRAME);
        }
        None
    })
}

#[test]
fn the_autopilot_in_the_tutorial_meets_no_hill_for_two_minutes() {
    let runs: Vec<(f64, f64, f64)> = ALTITUDES.iter().flat_map(|&a| AFTER.iter().flat_map(move |&s| headings().map(move |h| (a, s, h)))).collect();
    let times: Vec<Option<f64>> = std::thread::scope(|s| {
        let handles: Vec<_> = runs.iter().map(|&(feet, after, right)| s.spawn(move || to_the_ground(feet, after, right))).collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let site = runway_31();
    for (&(feet, after, right), time) in runs.iter().zip(&times) {
        let heading = (site.heading.to_degrees() + right).rem_euclid(360.0);
        match time {
            Some(t) => println!("{feet:.0} ft after {after:.0} s, heading {heading:.0}: the ground after {:.1} min", t / 60.0),
            None => println!("{feet:.0} ft after {after:.0} s, heading {heading:.0}: clear for {:.0} min", FOLLOWED / 60.0),
        }
    }
    for (&(feet, after, right), time) in runs.iter().zip(&times) {
        if let Some(t) = time {
            assert!(*t >= LEAST * 60.0, "{feet:.0} ft after {after:.0} s, {right:.0} degrees right of the runway: the ground after {:.1} min", t / 60.0);
        }
    }
}

/// The way as it is drawn from the practice area at both altitudes, from
/// round about it, and round the traffic pattern from a go-around: 60 m above the
/// ground at least until the last 1,500 m, and above it on those.
#[test]
fn the_way_to_san_carlos_clears_the_ground() {
    with_world(|world| {
        let way = tutorial::arrival(world, &runway_30());
        println!("the runway is {:.1} m above sea level", way.field);
        assert!((way.field - 1.7).abs() < 1.5, "{:.1} m: the FAA has 5.5 ft", way.field);
        let start = tutorial::place(world, &runway_30(), &Flight::on_runway(world.aircraft, world.earth, world.site), Place::Inbound).unwrap();
        let starts = [(12_000.0, 9000.0), (9000.0, 12_000.0), (16_000.0, 6000.0), (12_000.0, 3000.0), (-1500.0, 0.0), (-3000.0, 800.0), (-900.0, -200.0)];
        for (at, feet) in starts.iter().flat_map(|&at| if at.0 > 0.0 { vec![(at, FLOOR), (at, HIGH)] } else { vec![(at, 500.0)] }) {
            // A go-around flies along the runway.
            let (sin, cos) = way.site.heading.sin_cos();
            let vel = if at.0 > 0.0 { start.state.vel } else { way.site.frame * glam::DVec3::new(cos, sin, 0.0) * 40.0 };
            let state = sim::State { pos: way.place(world.earth, at, feet * 0.3048), vel, ..start.state };
            let mut least = f64::INFINITY;
            for pos in way.drawn(world.earth, &state, &Default::default()) {
                let (g, (out, _)) = (sim::geodesy::from_ecef(pos), way.over(pos));
                let clear = g.height - (world.earth.ground)(g.lat, g.lon);
                assert!(clear > if (-200.0..1500.0).contains(&out) { 3.0 } else { 60.0 }, "from {at:?}, {feet} ft: {clear:.0} m over the ground {out:.0} m out");
                least = least.min(if out > 1500.0 { clear } else { f64::INFINITY });
            }
            println!("from {at:?} at {feet} ft: {least:.0} m over the ground at the least");
        }
    });
}
