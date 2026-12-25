//! An aircraft starts at its own airport (`home` in the list of aircraft):
//! an airliner at San Francisco, the others at Palo Alto. An airport or a
//! runway that the player chooses always wins, also over the next aircraft.
//! After a crash an airliner starts again at its own airport.

use headless::{Sim, act, flight, key, pause, press, resume, steps_until, until};

const DAY: &str = "scale=off&date=2026-04-20&time=17:30";

fn started(query: &str) -> Sim {
    headless::loaded(&format!("?{query}{DAY}&{}", headless::PLAIN), headless::SMALL)
}

/// Picks an aircraft in its menu and flies it.
fn fly(sim: &mut Sim, id: &str, name: &str) {
    press(sim, "KeyL", "l");
    act(sim, "aircraft", id);
    until(sim, 900, "the aircraft's files", |sim| pause(sim)["busy"] != true);
    resume(sim);
    until(sim, 900, name, |sim| flight(sim)["aircraft"].as_str().is_some_and(|n| n.contains(name)));
}

fn airport(sim: &Sim) -> String {
    flight(sim)["airport"].as_str().unwrap_or_default().into()
}

#[test]
fn each_starts_at_its_own() {
    for (query, code) in [("", "KPAO"), ("aircraft=b738&", "KSFO"), ("aircraft=crj7&", "KSFO")] {
        assert_eq!(airport(&started(query)), code, "{query}");
    }
}

#[test]
fn an_address_that_chooses_wins() {
    for (query, code) in [("aircraft=b738&airport=KOAK&", "KOAK"), ("aircraft=b738&airport=KPAO&", "KPAO"), ("aircraft=crj7&runway=13&", "KPAO")] {
        assert_eq!(airport(&started(query)), code, "{query}");
    }
}

#[test]
fn another_aircraft_goes_to_its_own() {
    let sim = &mut started("");
    fly(sim, "b738", "737");
    assert_eq!(airport(sim), "KSFO");
    // The address keeps no choice that nobody made.
    assert!(!sim.address().contains("airport="), "{}", sim.address());
    fly(sim, "crj7", "CRJ");
    assert_eq!(airport(sim), "KSFO");
    fly(sim, "c172sp", "Cessna");
    assert_eq!(airport(sim), "KPAO");
    assert_eq!(flight(sim)["runway"], "31");
}

#[test]
fn a_choice_in_the_menu_stays() {
    let sim = &mut started("");
    press(sim, "KeyI", "i");
    until(sim, 900, "the index of airports", |sim| pause(sim)["busy"] != true);
    act(sim, "runway", "13");
    resume(sim);
    until(sim, 900, "the runway", |sim| flight(sim)["runway"] == "13");
    fly(sim, "b738", "737");
    assert_eq!(airport(sim), "KPAO");
}

/// A 737 that starts at a place crashes, is seen whole from outside, and
/// starts again at its own airport, or at the one chosen.
#[test]
fn an_airliner_starts_again_at_its_own() {
    for (asked, code) in [("", "KSFO"), ("airport=KOAK&", "KOAK")] {
        let sim = &mut headless::settled(&format!("?stepped&aircraft=b738&{asked}lat=37.55&lon=-122.2&agl=60&pitch=-20&speed=90&camera=cockpit&{DAY}&{}", headless::PLAIN), headless::SMALL);
        steps_until(sim, 200, "the crash", |sim| flight(sim)["crashed"] == true);
        steps_until(sim, 200, "the cause", |sim| !flight(sim)["cause"].is_null());
        let end = flight(sim);
        assert!(end["cause"] == "CFIT" && end["camera"] == "Chase", "{end}");
        assert!(end["camera_height"].as_f64() > Some(3.0), "{end}");
        key(sim, "Enter");
        steps_until(sim, 3000, "a new flight", |sim| flight(sim)["crashed"] == false && headless::text(sim, "warning").is_empty());
        let again = flight(sim);
        assert!(again["airport"] == code && again["camera"] == "Cockpit" && again["parking_brake"] == true, "{again}");
        assert!(again["ground_speed"].as_f64() < Some(0.1), "{again}");
    }
}

/// A flight that starts at a place stays there with another aircraft, whose
/// own airport is for the next start on a runway.
#[test]
fn a_place_stays_for_another_aircraft() {
    let sim = &mut headless::settled(&format!("?stepped&lat=37.55&lon=-122.2&agl=900&{DAY}&{}", headless::PLAIN), headless::SMALL);
    fly(sim, "b738", "737");
    let there = flight(sim);
    assert!(there["airport"] == "KSFO" && there["datum_height"].as_f64() > Some(500.0), "{there}");
    assert!((there["lat"].as_f64().unwrap() - 37.55).abs() < 0.05, "{there}");
    key(sim, "Escape");
    headless::choose(sim, "Restart on runway");
    steps_until(sim, 3000, "the runway", |sim| flight(sim)["datum_height"].as_f64() < Some(8.0) && headless::text(sim, "warning").is_empty());
    assert!((flight(sim)["lat"].as_f64().unwrap() - 37.62).abs() < 0.03, "{}", flight(sim));
}
