//! The flight at the end of the tutorial, over the built terrain. The
//! tutorial leaves the heading and the altitude to the learner: the
//! level step ends at any height from `SENSIBLE` above the runway. After
//! the tutorial the autopilot flies (`session::autopilot`: wings level,
//! altitude hold, full power). It does not steer, and the end's line
//! says so and how to take control.
//!
//! The hills west of the Bay rise to 2,800 ft within 16 km of the
//! runway. So a flight left on the autopilot towards them meets them.
//! This test finds how long that takes from every heading, at the
//! lowest altitude a learner is likely to leave it at and at `LEVEL`,
//! and holds it to `LEAST` minutes. It also measures what a climb that
//! clears every hill would cost (`a_climb_over_every_hill_costs`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs;

use session::airport::{Airport, Site};
use session::flight::Flight;
use session::pilot::{FRAME, Wanted, World, hands, see, turned};
use session::tutorial::{self, LEVEL, Place};
use sim::{Aircraft, Earth};
use terrain::{Geoid, TileId, Tiles};

const FOOT: f64 = 0.3048;
/// How long a flight is followed, s.
const FOLLOWED: f64 = 5.0 * 60.0;
/// The least time, minutes, from the end of the tutorial to the ground
/// on the autopilot, from any heading at `ALTITUDES`: 1.7 at 600 ft
/// towards 202 degrees true, less a margin.
const LEAST: f64 = 1.5;
/// The altitudes the tutorial is left at, ft above sea level: the
/// lowest a sloppy learner levels at, and `LEVEL`.
const ALTITUDES: [f64; 2] = [600.0, LEVEL];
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
    let earth = Earth { ground: &ground, sea_level: &sea_level, weather: sim::atmosphere::Weather::STANDARD, obstacles: &[] };
    let ac = Aircraft::from_json(&fs::read_to_string("assets/aircraft/c172sp/flight.json").unwrap()).unwrap();
    let site = runway_31();
    run(&World { aircraft: &ac, earth: &earth, site: &site })
}

fn runway_31() -> Site {
    let text = fs::read_to_string("assets/airports/kpao.runways.json").unwrap();
    Airport::from_json(&text).unwrap().site("31").unwrap()
}

/// The time, s, from the autopilot's engagement to the ground, or None
/// in `FOLLOWED`: level at `feet`, turned at a bank of 20 degrees to
/// `right` degrees right of the runway, and then hands off.
fn to_the_ground(feet: f64, right: f64) -> Option<f64> {
    with_world(|world| {
        let (ac, earth, site) = (world.aircraft, world.earth, world.site);
        let mut flight = tutorial::place(world, &Flight::on_runway(ac, earth, site), Place::Level { feet }).unwrap();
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
fn the_autopilot_after_the_tutorial_meets_no_hill_for_a_minute_and_a_half() {
    let runs: Vec<(f64, f64)> = ALTITUDES.iter().flat_map(|&a| headings().map(move |h| (a, h))).collect();
    let times: Vec<Option<f64>> = std::thread::scope(|s| {
        let handles: Vec<_> = runs.iter().map(|&(feet, right)| s.spawn(move || to_the_ground(feet, right))).collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let site = runway_31();
    for (&(feet, right), time) in runs.iter().zip(&times) {
        let heading = (site.heading.to_degrees() + right).rem_euclid(360.0);
        match time {
            Some(t) => println!("{feet:.0} ft, heading {heading:.0}: the ground after {:.1} min", t / 60.0),
            None => println!("{feet:.0} ft, heading {heading:.0}: clear for {:.0} min", FOLLOWED / 60.0),
        }
    }
    for (&(feet, right), time) in runs.iter().zip(&times) {
        if let Some(t) = time {
            assert!(*t >= LEAST * 60.0, "{feet:.0} ft, {right:.0} degrees right of the runway: the ground after {:.1} min", t / 60.0);
        }
    }
}

/// What a climb to clear every hill in five minutes would cost: the
/// time from `LEVEL` to 3,300 ft at the tutorial's climb, printed. It
/// was 3.5 minutes, more than the rest of the tutorial.
#[test]
fn a_climb_over_every_hill_costs() {
    with_world(|world| {
        let start = Flight::on_runway(world.aircraft, world.earth, world.site);
        let low = tutorial::place(world, &start, Place::Climbing { feet: LEVEL - tutorial::field(world) / FOOT }).unwrap();
        // The tutorial's climb: 70 kt (`tutorial::CLIMB`).
        let high = session::pilot::climb(world, low, world.site.heading, 70.0 * 1852.0 / 3600.0, 3300.0 * FOOT, 900.0).unwrap();
        let minutes = (high.state.time - low.state.time) / 60.0;
        println!("from {LEVEL:.0} ft to 3300 ft: {minutes:.1} min");
        assert!(minutes > 0.0);
    });
}
