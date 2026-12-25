//! The pause menu's map in the player's hands: it zooms and moves under the
//! pointer, a click marks a place, and its buttons take the flight there or
//! to a runway. Where a flight arrives and in what trim is
//! `//session:teleport_test`'s. Each case writes a picture of the menu.

mod raster;

use app::native::{hold_clock, skip_clock};
use headless::{Sim, flight, frames, key, loaded, menu, pad, press, step, steps_until, tap, until};
use raster::picture;
use serde_json::Value;

/// The Steam Deck's screen.
const DECK: (u32, u32) = (1280, 800);
const DAY: &str = "date=2026-04-20&time=19:00";

fn place(at: &str) -> String {
    format!("?{DAY}&stepped&{at}&{}&detail=0.01", headless::PLAIN)
}

fn paused(query: &str) -> Sim {
    let mut sim = loaded(query, DECK);
    pause(&mut sim);
    sim
}

fn pause(sim: &mut Sim) {
    if menu(sim) != "Paused" {
        key(sim, "Escape");
    }
    until(sim, 300, "the pause menu", |sim| menu(sim) == "Paused");
    // The airports' index, which a first move of the map asks for.
    press(sim, "Home", "Home");
    frames(sim, 3);
}

/// Four numbers or two, of the map's JSON.
fn numbers<const N: usize>(of: &Value) -> [f64; N] {
    std::array::from_fn(|i| of[i].as_f64().unwrap_or_else(|| panic!("{of}")))
}

fn marker(sim: &Sim) -> [f64; 2] {
    numbers(&sim.roam()["marker"])
}

/// A place on the map, its pixels, as the window's.
fn window(sim: &Sim, [x, y]: [f64; 2]) -> (f32, f32) {
    let [left, top, _, _] = numbers(&sim.roam()["rect"]);
    ((left + x) as f32, (top + y) as f32)
}

/// A click where no button of a marker is.
fn click(sim: &mut Sim, at: [f64; 2]) {
    if sim.roam()["marker"].is_array() {
        key(sim, "Escape");
    }
    push(sim, at);
}

fn push(sim: &mut Sim, at: [f64; 2]) {
    // Not the second of a double click.
    skip_clock(1000.0);
    let (x, y) = window(sim, at);
    assert!(sim.pointer(x, y), "the map did not take the click");
    sim.pointer_up();
}

fn wheel(sim: &mut Sim, at: [f64; 2], notches: f64) {
    let (x, y) = window(sim, at);
    sim.pointer_moved(x, y);
    sim.mouse_wheel(-100.0 * notches, 0);
}

fn buttons(sim: &Sim) -> Vec<String> {
    sim.roam()["buttons"].as_array().unwrap().iter().map(|b| b["name"].as_str().unwrap().to_string()).collect()
}

fn choose(sim: &mut Sim, name: &str) {
    let map = sim.roam();
    let button = map["buttons"].as_array().unwrap().iter().find(|b| b["name"] == name).unwrap_or_else(|| panic!("no {name}: {}", map));
    let [x, y, w, h] = numbers(&button["rect"]);
    push(sim, [x + 0.5 * w, y + 0.5 * h]);
}

/// How far apart two places are, m.
fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    let at = |[lat, lon]: [f64; 2]| sim::geodesy::to_ecef(sim::Geodetic::from_degrees(lat, lon, 0.0));
    at(a).distance(at(b))
}

/// Clicks on a place, which three clicks about the middle say the pixel of.
fn mark(sim: &mut Sim, [lat, lon]: [f64; 2]) {
    let [_, _, w, h] = numbers(&sim.roam()["rect"]);
    let mut from = [0.4 * w, 0.4 * h];
    for _ in 0..6 {
        const ASIDE: f64 = 30.0;
        let [o, x, y] = [[0.0, 0.0], [ASIDE, 0.0], [0.0, ASIDE]].map(|[dx, dy]| {
            click(sim, [from[0] + dx, from[1] + dy]);
            marker(sim)
        });
        let (a, b) = ([x[0] - o[0], x[1] - o[1]], [y[0] - o[0], y[1] - o[1]]);
        let (to, d) = ([lat - o[0], lon - o[1]], a[0] * b[1] - a[1] * b[0]);
        let next = [from[0] + ASIDE * (to[0] * b[1] - to[1] * b[0]) / d, from[1] + ASIDE * (a[0] * to[1] - a[1] * to[0]) / d];
        let kept = [next[0].clamp(0.1 * w, 0.8 * w), next[1].clamp(0.1 * h, 0.6 * h)];
        if kept == next {
            click(sim, next);
            // A pixel of the map.
            let pixel = sim.roam()["width_nm"].as_f64().unwrap() * 1852.0 / w;
            assert!(apart(marker(sim), [lat, lon]) < 2.0 * pixel.max(1.0), "{:?} is not {lat}, {lon}", marker(sim));
            return;
        }
        // Off the map: dragged into it.
        let ((x0, y0), (x1, y1)) = (window(sim, kept), window(sim, from));
        sim.pointer(x0, y0);
        sim.pointer_moved(x1, y1);
        sim.pointer_up();
        from = [0.4 * w, 0.4 * h];
    }
    panic!("{lat}, {lon} is not on the map: {}", sim.roam());
}

/// Waits until the flight is in its new place and goes on.
fn arrive(sim: &mut Sim) {
    until(sim, 3000, "the menu closed", |sim| menu(sim).is_empty());
    // A step is flown only on ground that is there.
    let before = flight(sim)["utc"].as_f64().unwrap();
    step(sim);
    assert!(flight(sim)["utc"].as_f64().unwrap() > before);
}

fn number(sim: &Sim, name: &str) -> f64 {
    flight(sim)[name].as_f64().unwrap_or_else(|| panic!("{name}: {}", flight(sim)))
}

fn at(sim: &Sim) -> [f64; 2] {
    [number(sim, "lat"), number(sim, "lon")]
}

/// The place under the pointer stays there as the wheel zooms and as a drag
/// moves the map, near the poles and over the date line too; Home brings it
/// back. The aircraft does not move.
#[test]
fn a_place_stays_under_the_pointer() {
    let mut sim = paused(&place("lat=37.46&lon=-122.115&agl=600&heading=30"));
    for scene in ["lat=37.46&lon=-122.115&agl=600&heading=30", "lat=-16.8&lon=179.99&agl=900&heading=200", "lat=89.9&lon=20&agl=900&heading=90"] {
        if menu(&sim) == "Paused" {
            headless::resume(&mut sim);
        }
        sim.set_scene(&place(scene)).unwrap();
        frames(&mut sim, 2);
        until(&mut sim, 900, "the scene loaded", Sim::completed);
        pause(&mut sim);
        let home = (at(&sim), sim.roam()["width_nm"].as_f64().unwrap());
        for notches in [6.0, 3.0, -14.0] {
            let here = [180.0, 220.0];
            click(&mut sim, here);
            let place = marker(&sim);
            wheel(&mut sim, here, notches);
            click(&mut sim, here);
            let width = sim.roam()["width_nm"].as_f64().unwrap();
            assert!(apart(marker(&sim), place) < width * 0.01, "{scene}: {place:?} became {:?}", marker(&sim));
            // Dragged, it goes with the pointer.
            let (there, from) = ([260.0, 160.0], window(&sim, here));
            let to = window(&sim, there);
            sim.pointer(from.0, from.1);
            sim.pointer_moved(to.0 - 20.0, to.1);
            sim.pointer_moved(to.0, to.1);
            sim.pointer_up();
            click(&mut sim, there);
            assert!(apart(marker(&sim), place) < width * 0.01, "{scene}: {place:?} became {:?}", marker(&sim));
        }
        assert!(buttons(&sim).contains(&"home".to_string()));
        press(&mut sim, "Home", "Home");
        assert_eq!(sim.roam()["width_nm"].as_f64().unwrap(), home.1);
        assert!(apart(numbers(&sim.roam()["middle"]), home.0) < 0.2 * 1852.0 * home.1);
        assert!(!buttons(&sim).contains(&"home".to_string()));
        assert_eq!(at(&sim), home.0, "{scene}");
        // The keys and the buttons: closer, and as far again.
        press(&mut sim, "Equal", "+");
        assert!(sim.roam()["width_nm"].as_f64().unwrap() < home.1);
        choose(&mut sim, "farther");
        assert!((sim.roam()["width_nm"].as_f64().unwrap() - home.1).abs() < 1e-6);
        // Escape takes the marker away, then closes the menu.
        assert!(sim.roam()["marker"].is_array());
        key(&mut sim, "Escape");
        assert!(sim.roam()["marker"].is_null() && menu(&sim) == "Paused");
    }
}

/// Two fingers: the places under them stay there.
#[test]
fn two_fingers_zoom_and_one_drags() {
    use record::Phase::{Down, Lost, Move, Up};
    let mut sim = paused(&place("lat=37.46&lon=-122.115&agl=600&heading=30"));
    let (a, b) = ([150.0, 200.0], [250.0, 260.0]);
    let places = [a, b].map(|p| {
        click(&mut sim, p);
        marker(&sim)
    });
    let width = sim.roam()["width_nm"].as_f64().unwrap();
    let (a1, b1) = ([90.0, 180.0], [290.0, 300.0]);
    let mut finger = |id, phase, p| {
        let (x, y) = window(&sim, p);
        sim.finger(id, phase, x, y);
    };
    finger(1, Down, a);
    finger(2, Down, b);
    finger(1, Move, a1);
    finger(2, Move, b1);
    finger(2, Up, b1);
    finger(1, Lost, a1);
    let after = sim.roam()["width_nm"].as_f64().unwrap();
    assert!((after * 2.0 - width).abs() < 0.02 * width, "{width} became {after}");
    // The fingers turned no map: the middle between them holds.
    click(&mut sim, [190.0, 240.0]);
    let middle = [0, 1].map(|i| 0.5 * (places[0][i] + places[1][i]));
    assert!(apart(marker(&sim), middle) < 60.0, "{middle:?} became {:?}", marker(&sim));
    // A tap is a click.
    let (x, y) = window(&sim, [220.0, 150.0]);
    sim.finger(3, Down, x, y);
    sim.finger(3, Up, x, y);
    assert!(apart(marker(&sim), middle) > 200.0);
}

/// To a mountain, a city and the open sea: at the height it had, or clear of
/// what stands there, level, with the autopilot on if it was.
#[test]
fn a_click_takes_the_flight_there() {
    let stands = headless::PLAIN.replace("&landmarks=off", "").replace("&buildings=none", "");
    let mut sim = paused(&format!("?{DAY}&stepped&lat=37.66&lon=-122.2&agl=300&heading=300&speed=60&{stands}&detail=0.01"));
    // Mount Diablo's summit is 3,849 ft (USGS); the tallest building of San
    // Francisco, the Salesforce Tower, is 1,070 ft and stands at 37.7897,
    // -122.3972 (CTBUH).
    for (name, to, least, most) in [
        ("city", [37.7897, -122.3972], 1950.0, 2400.0),
        ("diablo", [37.8816, -121.9142], 4700.0, 5200.0),
        ("sea", [37.60, -122.60], 960.0, 5200.0),
    ] {
        if name == "diablo" {
            headless::resume(&mut sim);
            press(&mut sim, "Backslash", "\\");
            step(&mut sim);
            assert_eq!(flight(&sim)["autopilot"], true);
            pause(&mut sim);
        }
        let (heading, engaged, before) = (number(&sim, "heading"), flight(&sim)["autopilot"].clone(), number(&sim, "alt"));
        mark(&mut sim, to);
        picture(&sim, name);
        choose(&mut sim, "FLY HERE");
        arrive(&mut sim);
        let alt = number(&sim, "alt");
        eprintln!("{name}: {before} ft became {alt} ft, {} ft over the ground", number(&sim, "height"));
        assert!(apart(at(&sim), to) < 400.0, "{name}: {:?}", at(&sim));
        assert!(alt > least && alt < most, "{name}: {}", flight(&sim));
        assert!(before > alt || number(&sim, "height") > 990.0);
        assert!((number(&sim, "heading") - heading).abs() < 3.0, "{name}: {}", flight(&sim));
        assert_eq!(flight(&sim)["autopilot"], engaged);
        for _ in 0..50 {
            step(&mut sim);
        }
        let now = flight(&sim);
        assert!(now["crashed"] == false && now["bank"].as_f64().unwrap().abs() < 5.0 && (now["alt"].as_f64().unwrap() - alt).abs() < 100.0, "{name}: {now}");
        pause(&mut sim);
    }
}

/// In a film, each frame of which waits for all that it needs.
#[test]
fn a_film_goes_there_too() {
    let stands = headless::PLAIN.replace("&landmarks=off", "").replace("&buildings=none", "");
    let query = format!("?{DAY}&stepped=10&scale=1&sound=off&lat=37.70&lon=-122.38&agl=300&heading=0&speed=60&{stands}&detail=0.01");
    let mut sim = headless::start(&query, DECK);
    let minute = std::time::Duration::from_secs(60);
    sim.film(&query, false).unwrap();
    sim.film_load(minute).unwrap();
    pause(&mut sim);
    let to = [37.7897, -122.3972];
    mark(&mut sim, to);
    choose(&mut sim, "FLY HERE");
    for _ in 0..20 {
        sim.film_frame();
        sim.film_load(minute).unwrap();
    }
    let now = flight(&sim);
    assert!(now["crashed"] == false && apart(at(&sim), to) < 400.0 && number(&sim, "alt") > 1950.0, "{now}");
}

/// From the runway and from a wreck, by a double click; and to the start of
/// a runway, on whose end it was clicked.
#[test]
fn from_the_ground_from_a_wreck_and_to_a_runway() {
    let mut sim = paused(&place("airport=KPAO"));
    assert_eq!(flight(&sim)["on_ground"], true);
    let there = [37.50, -122.20];
    mark(&mut sim, there);
    choose(&mut sim, "FLY HERE");
    arrive(&mut sim);
    let now = flight(&sim);
    assert!(now["on_ground"] == false && now["parking_brake"] == false && number(&sim, "ias") > 55.0 && number(&sim, "height") > 990.0, "{now}");

    // Into the ground, and away from there whole, with a double click.
    sim.set_scene(&place("lat=37.40&lon=-122.25&agl=20&heading=270&pitch=-60&speed=50")).unwrap();
    frames(&mut sim, 2);
    until(&mut sim, 900, "the scene loaded", Sim::completed);
    steps_until(&mut sim, 200, "the crash", |sim| flight(sim)["crashed"] == true);
    pause(&mut sim);
    let (x, y) = window(&sim, [200.0, 200.0]);
    skip_clock(1000.0);
    for _ in 0..2 {
        assert!(sim.pointer(x, y));
        sim.pointer_up();
        skip_clock(100.0);
    }
    arrive(&mut sim);
    let now = flight(&sim);
    assert!(now["crashed"] == false && now["on_ground"] == false && now["damage"].as_object().unwrap().is_empty(), "{now}");

    // San Carlos's runway 12-30: its north-west end, close up, is 12's.
    pause(&mut sim);
    until(&mut sim, 300, "the airports", |sim| sim.map()["marks"].as_array().is_some_and(|m| !m.is_empty()));
    mark(&mut sim, [37.5119, -122.2495]);
    let middle = marker(&sim);
    for _ in 0..6 {
        press(&mut sim, "Equal", "+");
    }
    frames(&mut sim, 3);
    for (end, name) in [([37.5149, -122.2529], "KSQL RWY 12"), ([37.5089, -122.2461], "KSQL RWY 30")] {
        mark(&mut sim, end);
        assert!(buttons(&sim).contains(&name.to_string()), "{middle:?}: {:?}", buttons(&sim));
    }
    picture(&sim, "runway");
    choose(&mut sim, "KSQL RWY 30");
    arrive(&mut sim);
    let now = flight(&sim);
    assert!(now["on_ground"] == true && now["airport"] == "KSQL" && now["runway"] == "30", "{now}");
    assert!((number(&sim, "heading") - 318.0).abs() < 12.0, "{now}");
}

/// A gamepad: the right stick moves a cross-hair, the trigger zooms, A marks
/// and chooses, B goes back.
#[test]
fn a_gamepad_goes_there() {
    let mut sim = paused(&place("lat=37.50&lon=-122.20&agl=700&heading=0&speed=60"));
    let mut pad = pad("Xbox 360 Controller (XInput STANDARD GAMEPAD)", "standard");
    // How far the stick and the trigger go is the test's, not the machine's.
    hold_clock();
    sim.fly();
    tap(&mut sim, &mut pad, 6);
    let hold = |sim: &mut Sim, pad: &mut input::Pad, stick: f64, trigger: f64, frames: usize| {
        (pad.axes[2], pad.buttons[7], pad.timestamp) = (stick, trigger, pad.timestamp + 1.0);
        sim.set_pads(vec![pad.clone()]);
        for _ in 0..frames {
            skip_clock(16.7);
            sim.fly();
        }
    };
    let wide = sim.roam()["width_nm"].as_f64().unwrap();
    hold(&mut sim, &mut pad, 1.0, 0.0, 20);
    hold(&mut sim, &mut pad, 0.0, 1.0, 20);
    hold(&mut sim, &mut pad, 0.0, 0.0, 2);
    let map = sim.roam();
    let [_, _, w, h] = numbers(&map["rect"]);
    let cross: [f64; 2] = numbers(&map["cross"]);
    assert!(cross[0] > 0.55 * w && (cross[1] - 0.5 * h).abs() < 2.0, "{map}");
    assert!(map["width_nm"].as_f64().unwrap() < 0.9 * wide);
    picture(&sim, "cross");
    // Held on, it moves the map.
    hold(&mut sim, &mut pad, 1.0, 0.0, 120);
    hold(&mut sim, &mut pad, 0.0, 0.0, 2);
    assert!(sim.roam()["cross"][0].as_f64().unwrap() < 0.9 * w && buttons(&sim).contains(&"home".to_string()));
    tap(&mut sim, &mut pad, 0);
    let there = marker(&sim);
    tap(&mut sim, &mut pad, 1);
    assert!(sim.roam()["marker"].is_null() && menu(&sim) == "Paused");
    tap(&mut sim, &mut pad, 0);
    assert_eq!(marker(&sim), there);
    tap(&mut sim, &mut pad, 0);
    arrive(&mut sim);
    assert!(apart(at(&sim), there) < 100.0, "{:?} is not {there:?}", at(&sim));
    // B again, twice: off the marker, off the map, out of the menu.
    pause(&mut sim);
    hold(&mut sim, &mut pad, 1.0, 0.0, 5);
    hold(&mut sim, &mut pad, 0.0, 0.0, 2);
    tap(&mut sim, &mut pad, 1);
    assert!(sim.roam()["cross"].is_null() && menu(&sim) == "Paused");
    tap(&mut sim, &mut pad, 1);
    assert_eq!(menu(&sim), "");
}

/// Air Combat has its place: the map moves there, and marks nothing.
#[test]
fn a_round_of_air_combat_stays_where_it_is() {
    let mut sim = paused(&format!("?aircraft=f4u&mode=combat&{DAY}&stepped&{}&detail=0.01", headless::PLAIN));
    click(&mut sim, [200.0, 200.0]);
    assert!(sim.roam()["marker"].is_null());
    wheel(&mut sim, [200.0, 200.0], 3.0);
    assert_eq!(buttons(&sim), ["closer", "farther", "home"]);
}
