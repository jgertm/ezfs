//! The first-flight tutorial with the keys: an address starts it at its
//! step, START and SKIP on the intro, and the Paused screen's rows
//! start it, move it and end it.

use headless::{Sim, act, flight, focus_action, json, key, menu, pause, settled, until};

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
