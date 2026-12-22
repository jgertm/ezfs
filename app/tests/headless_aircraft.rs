//! The aircraft menu, without a browser and without a GPU
//! (`//app:headless`).
//!
//! With the build's list, `assets/aircraft/aircraft.json`, the menu offers what is
//! in it, with each aircraft's picture and speeds, and picking one
//! starts the flight again with it. With a list made for this test
//! (`manifest=`, `:test_aircraft` in the BUILD file), whose second
//! aircraft is the 172S's files under another name and at other paths,
//! picking it flies it, and the weight and balance menu follows it.
//!
//! That the page fetches the other aircraft's model and settles its
//! picture again is held in a browser (`aircraft.rs`).

use headless::{act, choose, discard, flight, focus_action, key, menu, pause, press, resume, settled, steps_until, until};
use serde_json::{Value, json};

const DAY: &str = "date=2026-04-20&time=17:30";

/// The ids and names on the menu's buttons, in order.
fn offered(sim: &headless::Sim) -> Value {
    pause(sim)["entries"].as_array().expect("the menu lists aircraft").iter().map(|e| json!([e["id"], e["name"]])).collect()
}

/// The list of aircraft as the site has it.
fn manifest(path: &str) -> Value {
    let list: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap();
    list.as_array().expect("a list").iter().map(|a| json!([a["id"], a["name"]])).collect()
}

/// Picks an aircraft in its menu, and resumes once its files are there.
fn pick(sim: &mut headless::Sim, id: &str) {
    act(sim, "aircraft", id);
    until(sim, 900, "the aircraft's files", |sim| pause(sim)["busy"] != true);
}

#[test]
fn the_menu_offers_the_build_list_and_picking_restarts() {
    let sim = &mut settled(&format!("?stepped&{DAY}&{}", headless::PLAIN), headless::SMALL);
    // Off on final, so that a start on the runway shows.
    key(sim, "Escape");
    choose(sim, "Restart on final");
    until(sim, 600, "the menu closed", |sim| menu(sim).is_empty());
    steps_until(sim, 100, "on final", |sim| flight(sim)["datum_height"].as_f64() > Some(100.0));

    press(sim, "KeyL", "l");
    assert_eq!(menu(sim), "Aircraft");
    let listed = manifest("assets/aircraft/aircraft.json");
    // The 172S is the default: the first of `//assets/aircraft:aircraft`.
    assert_eq!(listed[0], json!(["c172sp", "Cessna 172S Skyhawk SP"]));
    assert!(listed.as_array().unwrap().len() > 1, "{listed}");
    assert_eq!(offered(sim), listed);
    // The picture is fetched once the menu is open.
    until(sim, 900, "the first aircraft's picture", |sim| !pause(sim)["previews"]["0"].is_null());
    assert_eq!(pause(sim)["previews"]["0"], json!([240, 144]));

    // Beside the rows, the focused aircraft's type and speeds, as its
    // handbook or type certificate gives them (its airframe file's
    // [speeds]): each label, three spaces, its value and unit.
    focus_action(sim, "aircraft", "c172sp");
    let c172 = pause(sim)["side"].to_string();
    for text in ["C172", "Vr   55 KIAS", "Vy   74 KIAS", "cruise   124 KTAS 8500 FT", "163 KIAS"] {
        assert!(c172.contains(text), "missing {text}: {c172}");
    }
    focus_action(sim, "aircraft", "pc21");
    let pc21 = pause(sim)["side"].to_string();
    for text in ["PC21", "92 KIAS", "190 KIAS", "335 KTAS 10000 FT", "370 KEAS"] {
        assert!(pc21.contains(text), "missing {text}: {pc21}");
    }

    pick(sim, "c172sp");
    resume(sim);
    steps_until(sim, 600, "on the runway", |sim| flight(sim)["datum_height"].as_f64() < Some(5.0));
    assert_eq!(flight(sim)["aircraft"], "Cessna 172S Skyhawk SP");
    let address = sim.address();
    assert!(address.contains("aircraft=c172sp"), "{address}");
}

#[test]
fn picking_another_aircraft_flies_it() {
    const LIST: &str = "app/test_aircraft/aircraft.json";
    let sim = &mut settled(&format!("?stepped&manifest={LIST}&lights=off&{DAY}&{}", headless::PLAIN), headless::SMALL);
    assert_eq!(flight(sim)["aircraft"], "Cessna 172S Skyhawk SP");

    press(sim, "KeyL", "l");
    let listed = manifest(LIST);
    assert_eq!(listed, json!([["c172sp", "Cessna 172S Skyhawk SP"], ["test", "Test Skyhawk"]]));
    assert_eq!(offered(sim), listed);
    pick(sim, "test");
    // Staged, not flown, until the flight resumes.
    assert_eq!(flight(sim)["aircraft"], "Cessna 172S Skyhawk SP");
    resume(sim);
    steps_until(sim, 600, "the other aircraft", |sim| flight(sim)["aircraft"] == "Test Skyhawk");
    assert_eq!(menu(sim), "");

    // The weight and balance menu is the new aircraft's.
    press(sim, "KeyB", "b");
    let shown = pause(sim);
    assert_eq!(shown["entries"][shown["entry"].as_u64().expect("an aircraft") as usize]["name"], "Test Skyhawk");
    discard(sim);

    // And back.
    press(sim, "KeyL", "l");
    pick(sim, "c172sp");
    resume(sim);
    steps_until(sim, 600, "the first aircraft", |sim| flight(sim)["aircraft"] == "Cessna 172S Skyhawk SP");
}
