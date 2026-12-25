//! The first-flight tutorial with the keys: an address starts it at its
//! step, START and SKIP on the intro, and the Paused screen's rows
//! start it, move it and end it.

use headless::{Sim, act, choose, flight, focus_action, frames, json, key, menu, pause, resume, settled, until};

const DAY: &str = "scale=off&date=2026-04-20&time=17:30";

fn tutorial(sim: &Sim) -> serde_json::Value {
    sim.body("data-tutorial").map_or(serde_json::Value::Null, |_| json(sim, "data-tutorial"))
}

fn wait_step(sim: &mut Sim, name: &str) {
    until(sim, 3000, name, |sim| tutorial(sim)["name"] == name);
}

fn heading_near(sim: &mut Sim, degrees: f64) {
    until(sim, 3000, "the runway's heading", |sim| flight(sim)["heading"].as_f64().is_some_and(|h| (h - degrees).abs() < 5.0));
}

#[test]
fn the_intro_starts_or_skips_and_an_address_names_the_step() {
    let sim = &mut settled(&format!("?tutorial&wind=270,12&{DAY}&{}", headless::PLAIN), headless::SMALL);
    wait_step(sim, "intro");
    assert_eq!(tutorial(sim)["focus"], 0);
    key(sim, "ArrowDown");
    assert_eq!(tutorial(sim)["focus"], 1);
    key(sim, "ArrowUp");
    assert_eq!(tutorial(sim)["focus"], 0);
    key(sim, "Enter");
    wait_step(sim, "pitch");
    assert!(sim.address().contains("tutorial=pitch"), "{}", sim.address());

    // SKIP: no tutorial, and the address keeps all but `tutorial`.
    sim.set_scene(&format!("?tutorial&wind=270,12&{DAY}&{}", headless::PLAIN)).unwrap();
    wait_step(sim, "intro");
    key(sim, "ArrowDown");
    key(sim, "Enter");
    until(sim, 600, "no tutorial", |sim| sim.body("data-tutorial").is_none());
    let after = sim.address();
    assert!(!after.contains("tutorial"), "{after}");
    assert!(after.contains("wind=270"), "{after}");

    // An address that names a step starts there.
    sim.set_scene(&format!("?tutorial=climb&{DAY}&{}", headless::PLAIN)).unwrap();
    wait_step(sim, "climb");
}

#[test]
fn the_paused_screen_starts_moves_and_ends_the_tutorial() {
    let sim = &mut settled(&format!("?runway=13&{DAY}&{}", headless::PLAIN), headless::SMALL);
    key(sim, "Escape");
    assert_eq!(menu(sim), "Paused");
    act(sim, "row", "TUTORIAL");
    until(sim, 600, "the menu closed", |sim| menu(sim).is_empty());
    wait_step(sim, "intro");
    key(sim, "Enter");
    wait_step(sim, "pitch");
    // On runway 31, though the flight was on 13.
    heading_near(sim, 322.0);

    // Right on the step's row: the next step.
    key(sim, "Escape");
    assert_eq!(menu(sim), "Paused");
    focus_action(sim, "row", "TUTORIAL 1/13");
    key(sim, "ArrowRight");
    until(sim, 600, "the next step", |sim| tutorial(sim)["name"] == "tap");
    assert!(pause(sim)["rows"].as_array().unwrap().iter().any(|r| r.as_str().unwrap_or("").starts_with("TUTORIAL 2/13")), "{}", pause(sim));

    // END TUTORIAL: the flight the player had, on 13.
    act(sim, "row", "END TUTORIAL");
    until(sim, 600, "the tutorial ended", |sim| menu(sim).is_empty() && sim.body("data-tutorial").is_none());
    heading_near(sim, 142.0);
    assert!(!sim.address().contains("tutorial"));
}

fn paused(sim: &mut Sim) {
    key(sim, "Escape");
    assert_eq!(menu(sim), "Paused");
}

/// Started from another aircraft with loads of its own, the tutorial
/// flies the 172: the address says neither, and the 172 has its own.
#[test]
fn another_aircraft_s_loads_stay_out_of_the_tutorial() {
    let sim = &mut settled(&format!("?aircraft=pc21&load=125.5,0,675,25&tutorial=climb&{DAY}&{}", headless::PLAIN), headless::SMALL);
    wait_step(sim, "climb");
    paused(sim);
    resume(sim);
    let after = sim.address();
    assert!(!after.contains("load=") && !after.contains("pc21"), "{after}");
    let own = sim.address();
    sim.set_scene(&own).expect("its address opens");
}

/// Flown to its end from an address of another airport: the address is
/// then for the airport flown from, so that a reload resumes the flight.
#[test]
fn a_tutorial_ended_leaves_an_address_of_its_flight() {
    let sim = &mut settled(&format!("?airport=KSQL&runway=30&lat=37.51&lon=-122.25&wind=270,30&tutorial=menu&{DAY}&{}", headless::PLAIN), headless::SMALL);
    wait_step(sim, "menu");
    paused(sim);
    frames(sim, 2);
    // The wind in the address is not the tutorial's: a pause that changes
    // nothing leaves the air calm.
    resume(sim);
    assert_eq!(json(sim, "data-weather")["wind"], serde_json::json!([0.0, 0.0, 0.0]));
    until(sim, 600, "the end", |sim| tutorial(sim)["ended"] == true);
    frames(sim, 2);
    let after = sim.address();
    assert_eq!(flight(sim)["airport"], "KPAO");
    assert!(!after.contains("KSQL") && !after.contains("lat=") && !after.contains("runway=30") && after.contains("wind=270"), "{after}");
}

/// Air Combat and the Corsair chosen in the tutorial: it is over, and
/// the round begins.
#[test]
fn another_mode_and_aircraft_end_the_tutorial() {
    let sim = &mut settled(&format!("?{DAY}&{}", headless::PLAIN), headless::SMALL);
    paused(sim);
    act(sim, "row", "TUTORIAL");
    wait_step(sim, "intro");
    paused(sim);
    choose(sim, "Mode");
    assert_eq!(menu(sim), "Aircraft");
    act(sim, "aircraft", "f4u");
    until(sim, 900, "the Corsair's files", |sim| pause(sim)["busy"] != true);
    resume(sim);
    until(sim, 900, "the round", |sim| sim.body("data-combat").is_some_and(|_| json(sim, "data-combat")["ready"] == true));
    assert!(sim.body("data-tutorial").is_none(), "{}", tutorial(sim));
    let after = sim.address();
    assert!(after.contains("mode=combat") && !after.contains("tutorial"), "{after}");
}

/// Started in a flight away from Palo Alto, whose ground has not come:
/// the aircraft stands on the runway as it does with the ground there.
#[test]
fn the_tutorial_waits_for_its_ground() {
    let height = |sim: &Sim| flight(sim)["datum_height"].as_f64().unwrap();
    let sim = &mut settled(&format!("?airport=KSQL&{DAY}&{}", headless::PLAIN), headless::SMALL);
    let standing = height(sim);
    paused(sim);
    act(sim, "row", "TUTORIAL");
    wait_step(sim, "intro");
    key(sim, "Enter");
    wait_step(sim, "pitch");
    until(sim, 900, "a complete picture", |sim| sim.body("data-settled").as_deref() == Some("true"));
    assert_eq!(flight(sim)["crashed"], false, "{}", flight(sim));
    assert!((height(sim) - standing).abs() < 0.1, "{} m high, {standing} at San Carlos", height(sim));
}
