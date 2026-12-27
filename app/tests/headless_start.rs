//! Where the simulator starts a flight, without a browser and without a
//! GPU (`//app:headless`).
//!
//! The aircraft stands on the centreline of Palo Alto's runway 31, 30 m
//! from its end, pointing down it, its parking brake set and shown: when
//! the scene has loaded, five seconds later, after a restart on final
//! and back on the runway, and after each other aircraft is chosen that
//! has no airport of its own; one that has stands there. Its
//! place is held to the runway's ends in the build's record, worked out
//! here on the ellipsoid, not by `session::airport::Site`.

use headless::{act, choose, flight, key, menu, pause, press, resume, settled, step, steps_until, text, until};
use session::airport::Airport;

/// WGS 84's semi-major axis, m, and first eccentricity squared (NIMA
/// TR8350.2, table 3.1 and 3.3).
const A: f64 = 6_378_137.0;
const E2: f64 = 6.694_379_990_14e-3;

/// How far the flight starts down the runway from its end, m.
const DOWN_THE_RUNWAY: f64 = 30.0;

/// Palo Alto as the build has it: what the simulator reads.
fn record() -> Airport {
    let path = "assets/airports/kpao.runways.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Airport::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// North and east of `from` to `(lat, lon)`, m, degrees in: on the plane
/// that touches the ellipsoid there, by its radii of curvature, which
/// over a runway's length is right to well under a centimetre.
fn north_east(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let phi = from.0.to_radians();
    let w = (1.0 - E2 * phi.sin().powi(2)).sqrt();
    let meridian = A * (1.0 - E2) / w.powi(3);
    let normal = A / w;
    ((to.0 - from.0).to_radians() * meridian, (to.1 - from.1).to_radians() * normal * phi.cos())
}

/// Holds the aircraft to the start: on the centreline within a metre,
/// 30 m from the end of runway 31, pointing down it, standing, the
/// parking brake set and shown.
fn assert_at_the_start(sim: &headless::Sim, when: &str) {
    let airport = record();
    let runway = &airport.runways[0];
    let [end_13, end_31] = [&runway.ends[0], &runway.ends[1]];
    assert_eq!((end_13.id.as_str(), end_31.id.as_str()), ("13", "31"));
    let start = (end_31.lat, end_31.lon);
    let (n, e) = north_east(start, (end_13.lat, end_13.lon));
    let length = n.hypot(e);
    let (along_n, along_e) = (n / length, e / length);
    let shown = flight(sim);
    let number = |name: &str| shown[name].as_f64().unwrap_or(f64::NAN);
    let (n, e) = north_east(start, (number("lat"), number("lon")));
    let down = n * along_n + e * along_e;
    let right = e * along_n - n * along_e;
    let off = (number("heading") - along_e.atan2(along_n).to_degrees() + 540.0).rem_euclid(360.0) - 180.0;
    assert!(right.abs() < 1.0, "{when}: {right:.2} m right of the centreline ({shown})");
    assert!((down - DOWN_THE_RUNWAY).abs() < 1.0, "{when}: {down:.2} m down the runway ({shown})");
    assert!(off.abs() < 0.5, "{when}: pointing {off:.2}° off the runway ({shown})");
    assert!(number("ground_speed") < 0.1, "{when}: moving ({shown})");
    assert_eq!(shown["parking_brake"], true, "{when}: the parking brake is off");
    assert_eq!(text(sim, "brake"), "BRAKES", "{when}: the brakes are not shown");
}

/// Flies `seconds` of the flight's own time.
fn run_for(sim: &mut headless::Sim, seconds: f64) {
    for _ in 0..(seconds * 10.0).round() as usize {
        step(sim);
    }
}

/// Restarts from the Paused screen: on final, or on the runway.
fn restart(sim: &mut headless::Sim, row: &str) {
    key(sim, "Escape");
    assert_eq!(menu(sim), "Paused");
    choose(sim, row);
    until(sim, 600, "the menu closed", |sim| menu(sim).is_empty());
}

/// The id, the name and the own airport of each aircraft the build
/// offers, in its order.
fn listed() -> Vec<(String, String, Option<String>)> {
    let path = "assets/aircraft/aircraft.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let list: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
    let field = |entry: &serde_json::Value, key: &str| entry[key].as_str().unwrap_or_else(|| panic!("{path}: {key}")).to_string();
    list.as_array().expect("a list").iter().map(|entry| (field(entry, "id"), field(entry, "name"), entry["home"].as_str().map(String::from))).collect()
}

/// Chooses an aircraft from its menu and flies it.
fn choose_aircraft(sim: &mut headless::Sim, id: &str, name: &str) {
    press(sim, "KeyL", "l");
    act(sim, "aircraft", id);
    until(sim, 900, "the aircraft's files", |sim| pause(sim)["busy"] != true);
    resume(sim);
    steps_until(sim, 600, name, |sim| flight(sim)["aircraft"] == name);
}

#[test]
fn the_flight_starts_on_the_centreline_of_runway_31() {
    let sim = &mut settled(&format!("?stepped&date=2026-04-20&time=17:30&{}", headless::PLAIN), headless::SMALL);
    assert_eq!(flight(sim)["airport"], "KPAO");
    assert_eq!(text(sim, "camera"), "chase");
    assert_eq!(headless::control(sim, "brake"), 1.0);
    assert_at_the_start(sim, "loaded");
    run_for(sim, 5.0);
    assert_at_the_start(sim, "five seconds on");

    // Off on final, and back.
    restart(sim, "Restart on final");
    steps_until(sim, 100, "on final", |sim| flight(sim)["datum_height"].as_f64() > Some(100.0));
    restart(sim, "Restart on runway");
    steps_until(sim, 100, "on the runway", |sim| flight(sim)["datum_height"].as_f64() < Some(5.0));
    run_for(sim, 3.0);
    assert_at_the_start(sim, "after a restart on the runway");

    // Each other aircraft starts where the first did, or at its own airport.
    // The build's list, last to first: the first is flown already.
    for (id, name, home) in listed().iter().rev() {
        choose_aircraft(sim, id, name);
        run_for(sim, 3.0);
        let Some(home) = home else {
            assert_at_the_start(sim, &format!("switched to {id}"));
            continue;
        };
        let shown = flight(sim);
        assert_eq!(shown["airport"], home.as_str(), "switched to {id}");
        assert!(shown["ground_speed"].as_f64().is_some_and(|v| v < 0.1) && shown["parking_brake"] == true, "switched to {id}: {shown}");
    }
}

/// `chase` places the chase camera: its turn about the aircraft, and
/// its distance and lens for a long lens from far back.
#[test]
fn chase_places_the_chase_camera() {
    let query = "?stepped&date=2026-04-20&time=17:30&camera=chase&agl=100&chase=10,-5,80,32&landmarks=off&lamps=off&shadows=off&casters=off&buildings=none&roads=off";
    let sim = &mut settled(query, (640, 400));
    let shown = flight(sim);
    assert_eq!(shown["camera"], "Chase");
    let look = |n: usize| shown["look"][n].as_f64().unwrap();
    assert!((look(0) - 10f64.to_radians()).abs() < 1e-3 && (look(1) + 5f64.to_radians()).abs() < 1e-3, "{shown}");
    assert_eq!(shown["chase_lens"], serde_json::json!([80.0, 32.0]));
    // Where the aircraft is in the middle and fills nine tenths of the
    // picture: across it from ahead, up it from above.
    for (turn, across) in [("180,-15.3", true), ("0,74.7", false)] {
        let fit = &mut settled(&query.replace("10,-5,80,32", &format!("{turn},fit,17")), (640, 400));
        let shown = flight(fit);
        assert_eq!(shown["chase_fit"], 17.0);
        let [left, bottom, right, top] = [0, 1, 2, 3].map(|n| shown["chase_box"][n].as_f64().unwrap());
        let (filled, other) = if across { ((left, right), (bottom, top)) } else { ((bottom, top), (left, right)) };
        assert!((filled.0 + 0.9).abs() < 2e-3 && (filled.1 - 0.9).abs() < 2e-3, "{turn}: {shown}");
        assert!(other.0 > -0.9 && other.1 < 0.9, "{turn}: {shown}");
    }
    let plain = &mut settled("?stepped&date=2026-04-20&time=17:30&camera=chase&chase=10,-5&landmarks=off&lamps=off&shadows=off&casters=off&buildings=none&roads=off", (640, 400));
    assert_eq!(flight(plain)["chase_lens"], serde_json::Value::Null);
}

/// The geoid comes in tiles: a start on the ground has the nine about
/// it, a start at the edge of space those to its horizon, and the rest
/// of the model comes once the picture is first complete, while it flies.
#[test]
fn the_geoid_comes_in_tiles_about_the_start_and_the_rest_later() {
    let tiles = |sim: &headless::Sim| sim.body("data-geoid-tiles").and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    let day = "date=2026-04-20&time=17:30";

    // 100 km up the horizon is 10 degrees away: more than the nine.
    let mut high = headless::start(&format!("?still&lat=37.5&lon=-122.3&agl=100000&{day}&{}", headless::PLAIN), headless::SMALL);
    headless::frames(&mut high, 1);
    let from_high = tiles(&high);
    assert!((12..=40).contains(&from_high), "{from_high} tiles for a start 100 km up");

    let sim = &mut headless::start(&format!("?stepped=60&{day}&{}", headless::PLAIN), headless::SMALL);
    headless::frames(sim, 1);
    assert_eq!(tiles(sim), 9, "a start on the ground");
    assert!(!sim.completed());
    let mut most = 0;
    for _ in 0..3000 {
        if tiles(sim) == 648 {
            break;
        }
        let (before, complete) = (tiles(sim), sim.completed());
        sim.steps(1);
        sim.fly();
        assert!(complete || tiles(sim) == 9, "more tiles asked for before the picture was complete");
        // One a frame once the flight is flown.
        if sim.completed() {
            most = most.max(tiles(sim) - before);
        }
    }
    assert_eq!(tiles(sim), 648, "the whole model");
    assert!(most <= 1, "{most} tiles taken in one frame of the flight");
}

/// A tile of the geoid on the other side of the earth and the clouds'
/// noise that cannot be read, under a clear sky: the flight goes on
/// without them.
#[test]
fn a_file_that_the_flight_does_not_need_does_not_end_it() {
    let over = std::path::PathBuf::from(std::env::var("TEST_TMPDIR").expect("a directory")).join("over");
    for file in ["assets/geoid/tiles/02_25.geoid", "assets/clouds/noise.bin.fspk"] {
        let path = over.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"not it").unwrap();
    }
    let sim = &mut headless::start_over(&format!("?date=2026-04-20&time=17:30&{}", headless::PLAIN), headless::SMALL, over);
    headless::until(sim, 3000, "every tile but one", |sim| sim.body("data-geoid-tiles").as_deref() == Some("647"));
    let before = flight(sim)["utc"].as_f64().unwrap();
    headless::frames(sim, 30);
    assert!(flight(sim)["utc"].as_f64().unwrap() > before, "the flight goes on");
}

/// The finest terrain ahead of a low flight cannot be read: the flight,
/// which must not go on without it, says so and does not wait for ever.
#[test]
#[should_panic(expected = "assets/terrain/bay_area_drawn_8_83_181/13/2681/5802.ter")]
fn a_flight_does_not_wait_for_ground_that_has_failed() {
    let over = std::path::PathBuf::from(std::env::var("TEST_TMPDIR").expect("a directory")).join("lost");
    let tile = over.join("assets/terrain/bay_area_drawn_8_83_181/13/2681/5802.ter");
    std::fs::create_dir_all(tile.parent().unwrap()).unwrap();
    std::fs::write(tile, b"not it").unwrap();
    // East over the San Joaquin Valley, from the tile before it.
    let query = format!("?lat=37.50&lon=-121.095&agl=150&heading=90&speed=100&carried&stepped&date=2026-04-20&time=17:30&{}", headless::PLAIN);
    let sim = &mut headless::start_over(&query, headless::SMALL, over);
    sim.steps(300);
    headless::frames(sim, 600);
}

/// What a steady light sends is kept between frames, and worked out
/// again once the eye has moved enough to tell (`TURN` in
/// `app/src/lights.rs`): carried at night past the lights of the
/// Peninsula, 0.6 m a step, as far as a flight at 36 m/s goes in a
/// frame. More than a third of the lights in view are kept ones. In every frame,
/// from the first, while the ground they stand on still comes, each light
/// sends exactly what its fixture does in a direction within a
/// milliradian of the eye's. How much that differs from what it would
/// send now has no bound: at the edge of a beam it is all of it.
#[test]
fn steady_lamps_are_kept_between_frames_and_send_what_they_would() {
    let query = "?stepped&date=2026-06-22&time=06:00&lat=37.60&lon=-122.38&agl=300&heading=0&speed=6&carried&detail=0.25&shadows=off&casters=off&buildings=none&roads=off";
    let sim = &mut headless::start(query, (640, 400));
    sim.draw_every_frame();
    let (mut all, mut held, mut turned) = (0, 0, 0.0f64);
    let mut look = |sim: &headless::Sim, when: &str| {
        let lights = sim.lamps_kept();
        // An eye a thousandth of the distance to the side has turned by
        // the arcsine of that, 2e-10 more.
        assert!(lights.turned <= 1e-3 + 1e-9, "{when}: {lights:?}");
        assert_eq!(lights.other, 0, "{when}: {lights:?}");
        (all, held, turned) = (all + lights.all, held + lights.held, turned.max(lights.turned));
        lights.all
    };
    let mut frames = 0;
    while sim.body("data-settled").as_deref() != Some("true") {
        assert!(frames < 900, "no complete picture");
        sim.fly();
        look(sim, &format!("frame {frames} of the start"));
        frames += 1;
    }
    let steady = look(sim, "the start");
    assert!(steady > 200, "{steady} steady lights: the scene has too few to tell");
    for n in 0..60 {
        step(sim);
        look(sim, &format!("step {n}"));
    }
    println!("{frames} frames of the start: {held} of {all} kept, turned {turned:e} rad at the most");
    assert!(held * 3 > all, "{held} of {all} steady lights were kept from an earlier frame");
}
