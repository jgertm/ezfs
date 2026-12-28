//! A flight carried across a reload of the page (`session::snapshot`):
//! resumed exactly, flying on as it would have; resumed from a snapshot
//! of an older build, with fewer fields; and not resumed where the page
//! would start another flight: other settings, another aircraft or one
//! of another shape, or an airport whose runway has moved.

use session::airport::{Airport, End, Runway};
use session::flight::Flight;
use session::snapshot::{Page, Refused, restore, save, settings};
use sim::{Aircraft, Earth};

fn aircraft(id: &str) -> Aircraft {
    let path = format!("assets/aircraft/{id}/flight.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Aircraft::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Palo Alto as the build has it, from the FAA's record.
fn faa() -> Airport {
    let path = "assets/airports/kpao.runways.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Airport::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Palo Alto as the page had it before, from OurAirports: the end of 31
/// some 40 m east of the FAA's.
fn ourairports() -> Airport {
    let end = |id: &str, lat, lon| End { id: id.into(), lat, lon, displaced: 0.0 };
    Airport {
        runways: vec![Runway {
            width: 21.0,
            ends: [end("13", 37.463_798_52, -122.117_996_2), end("31", 37.458_499_91, -122.111_999_5)],
        }],
        ..faa()
    }
}

/// The page's keys that define a flight, as `app/src/start.rs` has them
/// (`DEFINING`), for these tests: a few of them.
const DEFINING: &[&str] = &["airport", "aircraft", "date", "time", "wind"];

fn page<'a>(airport: &'a Airport, ac: &'a Aircraft, settings: &'a str, id: &'a str) -> Page<'a> {
    Page { settings, aircraft: id, strips: ac.strips.len(), contacts: ac.contacts.len(), airport, loading: ac.description.loading.as_ref() }
}

fn started_at(ac: &Aircraft, airport: &Airport) -> Flight {
    Flight::on_runway(ac, &Earth::SMOOTH, &airport.site("31").expect("runway 31"))
}

/// A flight as JSON: two flights the same to the bit write the same.
fn exact(flight: &Flight) -> String {
    serde_json::to_string(flight).expect("a flight writes")
}

/// Flies `frames` frames of `dt`, the keys `held` down.
fn fly(ac: &Aircraft, flight: Flight, frames: usize, dt: f64, held: &[&str]) -> Flight {
    let keys: input::Keys = held.iter().map(|k| k.to_string()).collect();
    let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
    (0..frames).fold(flight, |flight, _| session::flight::tick(ac, &Earth::SMOOTH, &flight, &inputs, dt))
}

/// In the air in a turn, the flaps and the gear on their way down, and
/// resumed from a snapshot: the next seconds are the same to the bit as
/// those flown without one. The step is deterministic and the snapshot's
/// numbers read back exactly, the time left over between steps among
/// them.
#[test]
fn a_flight_resumed_flies_on_as_it_would_have() {
    let ac = aircraft("pc21");
    let airport = faa();
    let site = airport.site("31").expect("runway 31");
    let mut flight = Flight::in_air(&ac, &Earth::SMOOTH, &site);
    // The flaps' lever to full, and the gear's to down from up.
    flight.state.gear = 1.0;
    flight.controls.gear = 0.0;
    flight.controls.flaps = 1.0;
    flight.controls.throttle = 0.6;
    // Frames of an uneven length, as a browser gives them.
    let dt = 1.0 / 59.7;
    let flight = fly(&ac, flight, 90, dt, &["KeyA"]);
    assert!(flight.state.flap > 0.05 && flight.state.flap < 0.95, "the flaps are not on their way: {}", flight.state.flap);
    assert!(flight.state.gear > 0.05 && flight.state.gear < 0.95, "the gear is not on its way: {}", flight.state.gear);
    assert!(flight.leftover > 0.0, "nothing left over between steps to carry");
    // The view locked on a target, the head turned.
    let flight = Flight { look: session::look::Look { cockpit: session::look::Offset { yaw: 1.0, pitch: 0.4 }, ..flight.look }.locked(), ..flight };
    let on = page(&airport, &ac, "aircraft=pc21", "pc21");
    let json = save(&flight, None, &on).expect("saved");
    let resumed = restore(&json, &on).expect("resumed").0;
    assert_eq!(exact(&resumed), exact(&flight));
    let flown = fly(&ac, flight, 240, dt, &["KeyA", "KeyR"]);
    let carried = fly(&ac, resumed, 240, dt, &["KeyA", "KeyR"]);
    assert_eq!(exact(&carried), exact(&flown));
    assert!(!flown.state.crashed && flown.state.vel.length() > 30.0, "{flown:?}");
}

#[test]
fn a_flight_is_carried_across_a_reload_at_the_same_airport() {
    let ac = aircraft("c172sp");
    let flight = started_at(&ac, &faa());
    let airport = faa();
    let on = page(&airport, &ac, "", "c172sp");
    let restored = restore(&save(&flight, None, &on).expect("saved"), &on).expect("restored").0;
    assert_eq!(restored.state.pos, flight.state.pos);
    assert!(restored.parking_brake);
}

#[test]
fn a_flight_started_at_a_runway_since_moved_is_not() {
    let ac = aircraft("c172sp");
    let old = started_at(&ac, &ourairports());
    let new = started_at(&ac, &faa());
    // The two starts are as far apart as the user's screenshot showed.
    let apart = (old.state.pos - new.state.pos).length();
    assert!((30.0..50.0).contains(&apart), "{apart} m apart");
    let (before, now) = (ourairports(), faa());
    let saved = save(&old, None, &page(&before, &ac, "", "c172sp")).expect("saved");
    assert_eq!(restore(&saved, &page(&now, &ac, "", "c172sp")).err(), Some(Refused::Airport));
}

/// A reload with the same flight's settings resumes it, whatever else the
/// address says; an address with another airport, aircraft, time or
/// weather is another flight.
#[test]
fn another_flight_is_not_resumed() {
    let (c172, pc21) = (aircraft("c172sp"), aircraft("pc21"));
    let airport = faa();
    let query = settings("?airport=KPAO&telemetry&date=2026-04-20&time=17:30&samples=4", DEFINING);
    assert_eq!(query, "airport=KPAO&date=2026-04-20&time=17:30");
    assert_eq!(settings("?time=17:30&opt&airport=KPAO&date=2026-04-20", DEFINING), query, "the order the address has them in");
    let flight = started_at(&c172, &airport);
    let saved = save(&flight, None, &page(&airport, &c172, &query, "c172sp")).expect("saved");
    assert!(restore(&saved, &page(&airport, &c172, &query, "c172sp")).is_ok());
    let later = settings("?airport=KPAO&date=2026-04-20&time=18:30", DEFINING);
    assert_eq!(restore(&saved, &page(&airport, &c172, &later, "c172sp")).err(), Some(Refused::Settings));
    assert_eq!(restore(&saved, &page(&airport, &c172, &query, "pc21")).err(), Some(Refused::Aircraft));
    // The same aircraft's data with another number of strips.
    let reshaped = Page { strips: c172.strips.len() + 1, ..page(&airport, &c172, &query, "c172sp") };
    assert_eq!(restore(&saved, &reshaped).err(), Some(Refused::Shape));
    let _ = pc21;
}

/// A round of Air Combat saved in format 8 resumes with its flight, its
/// targets and its points, and its guns fire.
#[test]
fn a_round_of_format_8_resumes() {
    let ac = aircraft("f4u").armed(Some(0));
    let airport = faa();
    let on = page(&airport, &ac, "", "f4u");
    let flight = started_at(&ac, &airport);
    let at = airport.site("31").unwrap().start();
    let begun = combat::begin(&ac, &Earth::SMOOTH, &combat::field::Place { lat: at.lat, lon: at.lon, heading: 0.0 });
    // There were no aircraft among the targets.
    let targets = begun.targets.iter().filter(|t| t.kind != combat::Kind::Enemy).copied().collect();
    let begun = combat::Combat { targets, enemies: Vec::new(), ..begun };
    let flown = combat::Flown { before: &flight.state, after: &flight.state };
    let round = combat::Combat { score: 300, ..combat::tick(begun, &ac, &Earth::SMOOTH, flown, true, 200) };
    assert!(round.fired > 0 && !round.shots.is_empty(), "{round:?}");
    let mut old: serde_json::Value = serde_json::from_str(&save(&flight, Some(&round), &on).expect("saved")).unwrap();
    old["format"] = 8.into();
    let saved = &mut old["combat"];
    for field in ["armament", "recent", "enemies", "wave", "next", "gates", "posts", "utc", "peace", "mended", "wounds", "taken", "hurt", "health", "series", "fired_at", "recent_at", "shooter", "wrecked"] {
        saved.as_object_mut().unwrap().remove(field).expect(field);
    }
    for (list, fields) in [("guns", &["last", "held"][..]), ("shots", &["armament", "theirs"]), ("targets", &["vel", "acc"])] {
        for item in saved[list].as_array_mut().unwrap() {
            fields.iter().for_each(|field| assert!(item.as_object_mut().unwrap().remove(*field).is_some(), "{field}"));
        }
    }
    let (resumed, combat) = restore(&old.to_string(), &on).expect("a round of format 8 resumes");
    let combat = combat.expect("the round");
    assert_eq!(exact(&resumed), exact(&flight));
    assert_eq!((combat.steps, combat.score, combat.fired, &combat.targets), (round.steps, 300, round.fired, &round.targets));
    let on = combat::tick(combat, &ac, &Earth::SMOOTH, flown, true, 200);
    assert!(on.fired > round.fired && on.steps == round.steps + 200, "{on:?}");
}

/// A snapshot of a build before some fields were added, to the flight
/// and to the aircraft's state, resumes, with their defaults; one of
/// another format, or not a snapshot at all, is dropped.
#[test]
fn a_snapshot_of_an_older_build_resumes_and_another_format_does_not() {
    let ac = aircraft("c172sp");
    let airport = faa();
    let on = page(&airport, &ac, "", "c172sp");
    let flight = started_at(&ac, &airport);
    let mut older: serde_json::Value = serde_json::from_str(&save(&flight, None, &on).expect("saved")).unwrap();
    let old_eye = sim::geodesy::to_ecef(airport.site("31").unwrap().start()).to_array();
    older["flight"]["camera"] = "Observer".into();
    older["flight"]["observer"] = serde_json::json!({
        "eye": old_eye, "along": [1.0, 0.0, 0.0], "since": 0.0
    });
    for field in ["lights", "parking_brake", "loads", "turn", "carried", "idle_released", "eyes"] {
        older["flight"].as_object_mut().unwrap().remove(field).expect(field);
    }
    older["flight"]["look"].as_object_mut().unwrap().remove("lock").expect("lock");
    for field in ["aileron", "rudder", "gear", "airbrake", "core", "blade_pitch", "yaw_lasting", "autobrake", "around", "rotors"] {
        older["flight"]["state"].as_object_mut().unwrap().remove(field).expect(field);
    }
    for field in ["damper_off", "reverse", "spoilers_armed", "autobrake", "governor_off", "grip"] {
        older["flight"]["controls"].as_object_mut().unwrap().remove(field).expect(field);
    }
    for jet in older["flight"]["state"]["jets"].as_array_mut().unwrap() {
        jet.as_object_mut().unwrap().remove("reverse").expect("reverse");
    }
    // A part of the flight that is no longer there.
    older["flight"]["flaps_up"] = serde_json::json!({"on": true, "faster": 1.0, "excess": 0.1, "slope": 0.0});
    let resumed = restore(&older.to_string(), &on).expect("an older snapshot resumes").0;
    assert!(!resumed.controls.damper_off);
    assert_eq!(resumed.state.pos, flight.state.pos);
    let shot = resumed.observer.unwrap();
    assert_eq!(shot.eye, old_eye);
    assert_eq!(shot.shot, session::observer::Shot::Crossing);
    assert!(!resumed.parking_brake && resumed.lights.exterior, "the fields' defaults");
    // Format 7: the airport and the flight, nothing else.
    let seven = serde_json::json!({"airport": older["airport"], "flight": older["flight"]}).to_string();
    assert_eq!(restore(&seven, &on).err(), Some(Refused::Format));
    older["format"] = 11.into();
    assert_eq!(restore(&older.to_string(), &on).err(), Some(Refused::Format));
    assert_eq!(restore("not a snapshot", &on).err(), Some(Refused::Unreadable));
}

/// The automatics carry on across a reload to the bit, and a flight saved
/// with the autopilot on, before it had more than an altitude and a heading
/// and before the autothrottle and the FMS, flies on as it did.
#[test]
fn the_automatics_of_a_saved_flight_fly_on() {
    let ac = aircraft("pc21");
    let airport = faa();
    let on = page(&airport, &ac, "aircraft=pc21", "pc21");
    let start = Flight::in_air(&ac, &Earth::SMOOTH, &airport.site("31").expect("runway 31"));
    let mut flight = session::flight::apply(&ac, &Earth::SMOOTH, &airport.site("31").unwrap(), &start, input::Command::ToggleAutopilot);
    flight.actions.autothrottle = true;
    let flight = fly(&ac, flight, 100, 0.02, &[]);
    assert!(flight.autopilot.engaged && flight.autothrottle.engaged());
    let saved = save(&flight, None, &on).expect("saved");
    let resumed = restore(&saved, &on).expect("resumed").0;
    assert_eq!(exact(&fly(&ac, resumed, 200, 0.02, &[])), exact(&fly(&ac, flight, 200, 0.02, &[])));

    let mut older: serde_json::Value = serde_json::from_str(&saved).unwrap();
    for field in ["autothrottle", "fms"] {
        older["flight"].as_object_mut().unwrap().remove(field).expect(field);
    }
    for field in ["levelling", "changing", "armed", "capture", "selected", "bug", "rate", "speed", "now", "path", "asked", "spare", "airspeed", "range"] {
        older["flight"]["autopilot"].as_object_mut().unwrap().remove(field).expect(field);
    }
    let resumed = restore(&older.to_string(), &on).expect("an older flight resumes").0;
    assert!(resumed.autopilot.engaged && !resumed.autothrottle.engaged() && !resumed.fms.engaged);
    let flown = fly(&ac, resumed, 500, 0.02, &[]);
    let altitude = |f: &Flight| sim::telemetry(&ac, &Earth::SMOOTH, &f.state).altitude;
    assert!(flown.autopilot.engaged && (altitude(&flown) - resumed.autopilot.altitude.unwrap()).abs() < 30.0);
}

/// A loaded flight saved in format 9 had one station for both tanks and
/// said nothing of what they had used. It opens with the two halves, full.
#[test]
fn a_loading_of_format_9_opens_with_its_fuel_in_both_tanks() {
    let ac = aircraft("c172sp");
    let airport = faa();
    let on = page(&airport, &ac, "", "c172sp");
    let burnt = Flight { loads: Some(sim::loading::loads(&[77.0, 0.0, 10.0, 0.0, 60.0])), ..fly(&ac, started_at(&ac, &airport), 60, 0.02, &[]) };
    let saved: serde_json::Value = serde_json::from_str(&save(&burnt, None, &on).expect("saved")).unwrap();
    let mut older = saved.clone();
    older["format"] = 9.into();
    assert!(older["flight"]["state"].as_object_mut().unwrap().remove("used").is_some());
    let resumed = restore(&older.to_string(), &on).expect("resumed").0;
    assert_eq!(resumed.loads, Some(sim::loading::loads(&[77.0, 0.0, 10.0, 0.0, 30.0, 30.0])));
    let flown = ac.load(&resumed.loads.unwrap()).unwrap();
    assert_eq!(sim::fuel::left(&flown, &resumed.state)[..2], [30.0, 30.0]);
    // One of today keeps what is used.
    let today = restore(&saved.to_string(), &on).expect("resumed").0;
    assert!(today.state.used[0] > 0.0 && exact(&today) == exact(&burnt));
}
