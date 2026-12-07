//! The flight at the end of the tutorial, over the built terrain. After
//! step 09 the heading stays between runway 31's and `HILLS` degrees
//! left of it, at `LEVEL`. After the tutorial the autopilot flies
//! (`session::autopilot`: wings level, altitude hold, full power).
//! Along each heading in that range, and `MARGIN` degrees past it, the
//! flight must clear the ground by 500 ft for five minutes.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs;

use session::airport::Airport;
use session::flight::Flight;
use session::pilot::{FRAME, Wanted, World, hands, see, turned};
use session::tutorial::{self, HILLS, LEVEL, Place};
use sim::{Aircraft, Earth};
use terrain::{Geoid, TileId, Tiles};

const FOOT: f64 = 0.3048;
const CLEAR: f64 = 500.0;
const MINUTES: f64 = 5.0;
const MARGIN: f64 = 2.0;

/// The lowest height above the ground, ft, in `MINUTES` on the
/// autopilot after a turn to `left` degrees left of the runway from the
/// place of the last step.
fn least_height(left: f64) -> f64 {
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
    let text = fs::read_to_string("assets/airports/kpao.runways.json").unwrap();
    let site = Airport::from_json(&text).unwrap().site("31").unwrap();
    let world = &World { aircraft: &ac, earth: &earth, site: &site };
    let mut flight = tutorial::place(world, &Flight::on_runway(&ac, &earth, &site), Place::Level { feet: LEVEL }).unwrap();
    let (mut turning, mut least, mut time) = (true, f64::MAX, 0.0);
    while time < MINUTES * 60.0 {
        let seen = see(world, &flight);
        let t = &seen.telemetry;
        if turning && -turned(site.heading, t.heading) >= left.to_radians() {
            turning = false;
            flight = session::flight::apply(&ac, &earth, &site, &flight, input::Command::ToggleAutopilot);
            assert!(flight.autopilot.engaged, "the autopilot does not engage");
        }
        if !turning {
            time += FRAME;
            least = least.min(t.height / FOOT);
        }
        // A bank of 20 degrees to the left until the heading; then hands
        // off, and the autopilot flies.
        let roll = (2.0 * (-0.35 - t.roll) - 0.5 * seen.state.omega.x).clamp(-0.5, 0.5);
        let keys = if turning { hands(&Wanted { pitch: 0.0, roll, yaw: 0.0, throttle: 1.0, brake: false }, &flight.controls) } else { Default::default() };
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None };
        flight = session::flight::tick(&ac, &earth, &flight, &inputs, FRAME);
    }
    eprintln!("{left:.0} degrees left: the autopilot engaged at the end: {}", flight.autopilot.engaged);
    least
}

#[test]
fn the_tutorial_ends_clear_of_the_hills() {
    // The range, and a margin of 2 degrees past its end.
    let lefts = [0.0, HILLS / 2.0, HILLS, HILLS + MARGIN];
    let least: Vec<f64> = std::thread::scope(|s| {
        let runs: Vec<_> = lefts.iter().map(|&left| s.spawn(move || least_height(left))).collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    for (left, least) in lefts.iter().zip(&least) {
        println!("{left:.0} degrees left: {least:.0} ft above the ground at the lowest");
    }
    for (left, least) in lefts.iter().zip(least) {
        assert!(least >= CLEAR, "{left:.0} degrees left of the runway: {least:.0} ft above the ground");
    }
}
