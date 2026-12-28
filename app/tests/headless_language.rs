//! The player's texts in another language (`lang`, lang/README.md): the
//! address keeps it through all that the menus do, and no text or number
//! that the simulator works with depends on it.

use headless::{Sim, act, choose, json, key, menu, pause, until};

const QUERY: &str = "?lang=de&runway=13&date=2026-04-20&time=17:30&wind=270,10";

fn start(query: &str) -> Sim {
    headless::loaded(&format!("{query}&{}", headless::PLAIN), headless::SMALL)
}

fn keeps(sim: &Sim, what: &str) {
    assert!(sim.address().contains("lang=de"), "{what}: {}", sim.address());
    assert_eq!(lang::say("Aircraft"), "Flugzeug", "{what}");
}

#[test]
fn the_address_keeps_the_language() {
    let mut sim = start(QUERY);
    keeps(&sim, "the start");
    // The menu in German. What its rows do has no language.
    key(&mut sim, "Escape");
    assert_eq!(menu(&sim), "Paused");
    let rows = pause(&sim)["rows"].to_string();
    assert!(rows.contains("Flugzeug   C172") && !rows.contains("Aircraft"), "{rows}");
    choose(&mut sim, "About");
    assert_eq!(sim.take_links(), ["https://ezfs.fly/about/?lang=de"]);

    // The number of a licence is no decimal number.
    choose(&mut sim, "Credits");
    let rows = pause(&sim)["rows"].to_string();
    assert!(rows.contains("CC0 1.0") && rows.contains("SIL OFL 1.1"), "{rows}");
    key(&mut sim, "Escape");
    assert_eq!(menu(&sim), "Paused");

    // The tutorial, begun and ended.
    act(&mut sim, "row", "TUTORIAL");
    until(&mut sim, 600, "the tutorial", |sim| menu(sim).is_empty() && sim.body("data-tutorial").is_some());
    keeps(&sim, "the tutorial");
    key(&mut sim, "Escape");
    act(&mut sim, "row", "END TUTORIAL");
    until(&mut sim, 600, "the tutorial ended", |sim| menu(sim).is_empty() && sim.body("data-tutorial").is_none());
    keeps(&sim, "after the tutorial");

    // Another place.
    key(&mut sim, "Escape");
    choose(&mut sim, "Weather");
    headless::fill(&mut sim, "wind-speed", "7");
    // A decimal can have a comma. The value itself has none.
    headless::fill(&mut sim, "visibility", "5,5");
    assert_eq!(pause(&sim)["fields"]["visibility"], "5.5");
    key(&mut sim, "Escape");
    act(&mut sim, "resume", "");
    until(&mut sim, 900, "the change", |sim| menu(sim).is_empty());
    keeps(&sim, "a change in the menu");
    assert!(sim.address().contains("wind="), "{}", sim.address());
}

/// A round of Air Combat, and the next one.
#[test]
fn a_new_round_keeps_the_language() {
    let mut sim = start("?lang=de&mode=combat&aircraft=f4u&date=2026-04-20&time=17:30");
    let ready = |sim: &Sim| sim.body("data-combat").is_some() && json(sim, "data-combat")["ready"] == true;
    until(&mut sim, 900, "the round", ready);
    key(&mut sim, "Escape");
    choose(&mut sim, "New round");
    until(&mut sim, 900, "the next round", |sim| menu(sim).is_empty() && ready(sim));
    keeps(&sim, "a new round");
}

/// The same flight in both languages: the same state, to the bit.
#[test]
fn the_flight_does_not_depend_on_the_language() {
    let flown = |query: &str| {
        let mut sim = start(&format!("{query}&agl=600&stepped=30"));
        (0..20).for_each(|_| headless::step(&mut sim));
        json(&sim, "data-flight")
    };
    assert_eq!(flown("?date=2026-04-20&time=17:30&lang=de"), flown("?date=2026-04-20&time=17:30"));
}

#[test]
fn an_unknown_language_is_said() {
    let why = |query: &str| headless::try_start(query, headless::SMALL).err();
    assert_eq!(why("?lang=xx").as_deref(), Some("lang=xx: the simulator does not have this language"));
    assert_eq!(why("?lang=../x").as_deref(), Some("lang=../x: a language, as de"));
}
