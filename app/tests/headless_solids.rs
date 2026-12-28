//! The aircraft strikes what the game draws, in the program as it flies: the
//! solids come by themselves on the way, and the Damage switch turns them
//! off. What is struck and what is missed is `//solids:city_test`'s.

use headless::{Sim, flight, frames, loaded, step};

const DAY: &str = "date=2026-04-20&time=17:30&stepped";

/// Steps the flight for `seconds` or until it crashes; the most solids that
/// were held.
fn fly(sim: &mut Sim, seconds: f64) -> u64 {
    let mut most = 0;
    for _ in 0..(seconds * 10.0) as usize {
        step(sim);
        // Their files come between the steps, as they do in a slower frame.
        frames(sim, 2);
        let now = flight(sim);
        most = most.max(now["solids"][0].as_u64().unwrap());
        if now["crashed"] == true {
            break;
        }
    }
    most
}

/// 150 m west of the Golden Gate Bridge, toward it, so many metres over the
/// water. Its deck is 80 m over it, and the flight comes some metres lower.
fn at_it(agl: f64) -> String {
    let plain = headless::PLAIN.replace("&landmarks=off", "").replace("&buildings=none", "");
    format!("?{DAY}&lat=37.8199&lon=-122.4803&heading=90&speed=60&agl={agl}&{plain}")
}

fn toward_it(agl: f64, more: &str) -> (u64, serde_json::Value) {
    let mut sim = loaded(&format!("{}{more}", at_it(agl)), headless::SMALL);
    let held = fly(&mut sim, 5.0);
    (held, flight(&sim))
}

#[test]
fn a_flight_into_a_bridge_ends_there_and_one_under_it_goes_on() {
    let (held, end) = toward_it(83.0, "");
    assert!(held > 0 && end["crashed"] == true, "{end}");
    assert_eq!(end["damage"]["fuselage"][0], 1.0, "{end}");
    for (agl, more) in [(50.0, ""), (83.0, "&damage=off")] {
        let (held, end) = toward_it(agl, more);
        assert!(held > 0);
        assert!(end["crashed"] == false && end["damage"].as_object().is_some_and(|d| d.is_empty()), "{end}");
        assert!(end["lon"].as_f64().unwrap() > -122.4775, "{end}");
    }
}

/// A film waits for each solid, so the flight in it is the same each time.
#[test]
fn a_film_holds_every_solid_on_its_way() {
    let plain = headless::PLAIN.replace("&landmarks=off", "").replace("&buildings=none", "");
    let query = format!("?date=2026-04-20&time=17:30&stepped=60&scale=1&sound=off&lat=37.8199&lon=-122.4803&heading=90&speed=60&agl=83&{plain}");
    let mut sim = headless::start(&query, headless::SMALL);
    let minute = std::time::Duration::from_secs(60);
    sim.film(&query, false).unwrap();
    sim.film_load(minute).unwrap();
    for _ in 0..240 {
        sim.film_frame();
        sim.film_load(minute).unwrap();
        assert_eq!(flight(&sim)["solids"][2], false);
    }
    assert_eq!(flight(&sim)["crashed"], true, "{}", flight(&sim));
}

/// Far past the speed never to be exceeded the controls flutter off and
/// fall behind, and not with the Damage switch off.
#[test]
fn too_fast_a_dive_breaks_the_aircraft_and_the_switch_turns_that_off() {
    for (more, breaks) in [("", true), ("&damage=off", false)] {
        let mut sim = loaded(&format!("?{DAY}&airport=KPAO&agl=1500&speed=125{more}&{}", headless::PLAIN), headless::SMALL);
        step(&mut sim);
        assert_eq!(headless::text(&sim, "warning"), "OVERSPEED");
        fly(&mut sim, 4.0);
        let end = flight(&sim);
        assert_eq!(end["damage"].get("left_aileron").is_some(), breaks, "{end}");
        assert_eq!(end["crashed"], false);
        assert_eq!(end["pieces"].as_u64() > Some(0), breaks, "{end}");
    }
}

/// A bridge's file that cannot be read: the flight goes on through the
/// bridge, and the program hears which file it was, and why.
#[test]
fn a_bridge_that_cannot_be_read_is_said() {
    app::native::record_asked();
    assert_eq!(toward_it(83.0, "").1["crashed"], true);
    let over = std::path::PathBuf::from(std::env::var("TEST_TMPDIR").expect("TEST_TMPDIR")).join("broken");
    let asked = app::native::asked();
    let tiles: Vec<&str> = asked.iter().map(|path| path.split('?').next().unwrap()).filter(|path| path.starts_with("assets/bridges/") && !path.ends_with(".json")).collect();
    assert!(!tiles.is_empty(), "{asked:#?}");
    for tile in &tiles {
        std::fs::create_dir_all(over.join(tile).parent().unwrap()).unwrap();
        std::fs::write(over.join(tile), b"not a bridge").unwrap();
    }
    let mut sim = headless::start_over(&at_it(83.0), headless::SMALL, over);
    headless::until(&mut sim, 900, "the scene loaded", Sim::completed);
    app::native::failures();
    fly(&mut sim, 5.0);
    assert_eq!(flight(&sim)["crashed"], false);
    let failures = app::native::failures();
    assert!(failures.iter().any(|f| tiles.iter().any(|tile| f.starts_with(tile))), "{failures:#?}");
}

/// A crash at speed burns, slides on, lies still and smokes, and one key puts
/// a whole aircraft on the runway. Until it breaks it leaves no smoke.
#[test]
fn a_crash_burns_slides_on_and_one_key_starts_afresh() {
    let query = format!("?{DAY}&airport=KPAO&agl=40&speed=60&{}", headless::PLAIN);
    let mut sim = loaded(&query, headless::SMALL);
    step(&mut sim);
    assert_eq!(flight(&sim)["smoke"], 0, "{}", flight(&sim));
    // The stick all the way forward.
    sim.key_down("ArrowUp", "ArrowUp", false);
    fly(&mut sim, 10.0);
    sim.key_up("ArrowUp");
    let hit = flight(&sim);
    assert!(hit["crashed"] == true && hit["smoke"].as_u64() > Some(0), "{hit}");
    assert_eq!(headless::text(&sim, "warning"), "PRESS ENTER TO FLY AGAIN");
    let mut speeds = Vec::new();
    // Time runs at a fifth of its pace.
    for _ in 0..2000 {
        step(&mut sim);
        speeds.push(flight(&sim)["ground_speed"].as_f64().unwrap());
    }
    println!("{hit}\n{:?}", speeds.iter().step_by(20).collect::<Vec<_>>());
    assert!(speeds[0] > 5.0 && speeds[1999] == 0.0, "{speeds:?}");
    let end = flight(&sim);
    assert!(end["pieces"].as_u64() > Some(0), "they lie by the wreck: {end}");
    assert!(end["smoke"].as_u64() > Some(0) && end["damage"].as_object().is_some_and(|d| !d.is_empty()), "{end}");
    headless::key(&mut sim, "Enter");
    headless::frames(&mut sim, 5);
    step(&mut sim);
    let new = flight(&sim);
    assert!(new["crashed"] == false && new["smoke"] == 0 && new["pieces"] == 0 && new["damage"].as_object().is_some_and(|d| d.is_empty()), "{new}");
}

/// Low among the towers of San Francisco, where the ground observer's planned
/// places and the chase camera's are in buildings: neither camera is, once
/// the solids have come, with the Damage switch off as well.
#[test]
fn no_camera_is_in_a_building() {
    let plain = headless::PLAIN.replace("&buildings=none", "");
    // The second flies between the towers with a camera 60 m to its side.
    for (camera, agl, heading) in [("observer", 250.0, 220.0), ("chase&chase=90,0,60,40", 70.0, 130.0)] {
        let query = format!("?{DAY}&lat=37.7935&lon=-122.4010&agl={agl}&heading={heading}&speed=110&camera={camera}&damage=off&{plain}");
        let mut sim = loaded(&query, headless::SMALL);
        let (mut held, mut within) = (0, Vec::new());
        for n in 0..60 {
            step(&mut sim);
            frames(&mut sim, 2);
            let now = flight(&sim);
            held += u32::from(now["solids"][0].as_u64() > Some(0));
            if now["camera_within"] == true {
                within.push(n);
            }
        }
        println!("{camera}: solids in {held} of 60 steps, within one in {within:?}");
        assert!(held > 50 && within.is_empty(), "{camera}: {held} {within:?}");
    }
}

/// Down into the Bay: the wreck throws up spray, sinks until none of it is
/// seen, and stops smoking; and the cameras stay over the water.
#[test]
fn a_wreck_in_the_bay_sinks_out_of_sight() {
    for camera in ["chase", "cockpit"] {
        let mut sim = loaded(&format!("?{DAY}&lat=37.70&lon=-122.28&agl=20&heading=0&speed=60&camera={camera}&{}", headless::PLAIN), headless::SMALL);
        sim.key_down("ArrowUp", "ArrowUp", false);
        fly(&mut sim, 10.0);
        sim.key_up("ArrowUp");
        let hit = flight(&sim);
        assert!(hit["crashed"] == true && hit["smoke"].as_u64() > Some(0), "{hit}");
        let mut end = hit;
        for _ in 0..2250 {
            step(&mut sim);
            end = flight(&sim);
            assert!(end["camera_height"].as_f64().unwrap() > 0.2, "{end}");
        }
        assert!(end["height"].as_f64().unwrap() < -20.0 && end["ground_speed"] == 0.0 && end["smoke"] == 0 && end["pieces"] == 0, "{end}");
    }
}
