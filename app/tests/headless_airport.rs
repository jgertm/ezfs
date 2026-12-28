//! Starting at an airport, as a pilot does: by its four-letter code in
//! the address, typed in the airport menu (I), or picked from Nearby
//! Airports; kept by the address for the next start; and set as a scene
//! of the simulator running. At each the aircraft stands on the
//! runway's centreline, 30 m from its end, displaced threshold or not,
//! pointing down it, on its parking brake. Its place is held to the
//! runway's ends in the index (`assets/airports/airports.json`), worked
//! out here on the ellipsoid, not by `session::airport::Site`. San
//! Carlos is an airport the simulator models; Half Moon Bay, San José
//! and Oakland are not, and are wherever the terrain puts them. A code
//! that is no airport's changes nothing.

use headless::{Sim, act, discard, fill, flight, key, menu, pause, press, resume, tap, until};
use serde_json::Value;
use session::index::Index;

const DAY: &str = "scale=off&date=2026-04-20&time=17:30";

/// A laptop's window, pixels.
const WINDOW: (u32, u32) = headless::SMALL;

/// WGS 84's semi-major axis, m, and first eccentricity squared (NIMA
/// TR8350.2, tables 3.1 and 3.3).
const A: f64 = 6_378_137.0;
const E2: f64 = 6.694_379_990_14e-3;

/// How far down the runway from its end a flight starts, m.
const DOWN_THE_RUNWAY: f64 = 30.0;

fn index() -> Index {
    let path = "assets/airports/airports.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Index::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// North and east of `from` to `to`, m, degrees in: on the plane that
/// touches the ellipsoid there, by its radii of curvature.
fn north_east(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let phi = from.0.to_radians();
    let w = (1.0 - E2 * phi.sin().powi(2)).sqrt();
    let meridian = A * (1.0 - E2) / w.powi(3);
    let normal = A / w;
    (
        (to.0 - from.0).to_radians() * meridian,
        (to.1 - from.1).to_radians() * normal * phi.cos(),
    )
}

/// Holds the aircraft to the start of `runway` at `code`: on the
/// centreline within a metre, `DOWN_THE_RUNWAY` past the threshold,
/// pointing down it, standing on its parking brake, and the page saying
/// where it is.
fn assert_at(sim: &Sim, code: &str, runway: &str, when: &str) {
    let index = index();
    let entry = index
        .entry(code)
        .unwrap_or_else(|| panic!("{code} is not in the index"));
    let (end, other) = entry
        .runways
        .iter()
        .find_map(|r| match (&r.ends[0], &r.ends[1]) {
            (a, b) if a.id == runway => Some((a, b)),
            (a, b) if b.id == runway => Some((b, a)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{code} has no runway {runway}"));
    let start = (end.lat, end.lon);
    let (n, e) = north_east(start, (other.lat, other.lon));
    let length = n.hypot(e);
    let (along_n, along_e) = (n / length, e / length);
    let shown = flight(sim);
    assert_eq!(
        (shown["airport"].as_str(), shown["runway"].as_str()),
        (Some(code), Some(runway)),
        "{when}: {shown}"
    );
    let at = (
        shown["lat"].as_f64().unwrap_or(f64::NAN),
        shown["lon"].as_f64().unwrap_or(f64::NAN),
    );
    let (n, e) = north_east(start, at);
    let down = n * along_n + e * along_e;
    let right = e * along_n - n * along_e;
    let heading = along_e.atan2(along_n).to_degrees();
    let off =
        (shown["heading"].as_f64().unwrap_or(f64::NAN) - heading + 540.0).rem_euclid(360.0) - 180.0;
    // From the end, not a displaced threshold: a take-off may use the
    // pavement before one.
    let expected = DOWN_THE_RUNWAY;
    assert!(
        right.abs() < 1.0,
        "{when}: {right:.2} m right of the centreline ({shown})"
    );
    assert!(
        (down - expected).abs() < 1.0,
        "{when}: {down:.2} m down the runway, not {expected:.2} ({shown})"
    );
    assert!(
        off.abs() < 0.5,
        "{when}: pointing {off:.2}° off the runway ({shown})"
    );
    assert!(
        shown["ground_speed"].as_f64().unwrap_or(f64::NAN) < 0.1,
        "{when}: moving ({shown})"
    );
    assert_eq!(
        shown["parking_brake"],
        Value::Bool(true),
        "{when}: the parking brake is off"
    );
}

/// Flies until the flight is at `code`, on the ground that has come.
fn arrived(sim: &mut Sim, code: &str) {
    until(sim, 3000, code, |sim| flight(sim)["airport"] == code && flight(sim)["ground_speed"].as_f64().is_some_and(|v| v < 0.1) && headless::text(sim, "warning").is_empty());
}

/// Opens the airport menu and types `code` into its field.
fn type_code(sim: &mut Sim, code: &str) {
    press(sim, "KeyI", "i");
    assert_eq!(menu(sim), "Airport");
    fill(sim, "airport-code", code);
    until(sim, 600, "the airports' index", |sim| pause(sim)["airports_ready"] == true);
}

/// The airport the menu found, once it says.
fn found(sim: &mut Sim, name: &str) {
    until(sim, 600, name, |sim| pause(sim)["airport"]["name"] == name);
}

/// Check the spherical distances independently with the haversine formula.
/// For these Bay Area airports, average the surveyed ends in latitude and longitude.
fn assert_nearby(sim: &Sim, closest: &str) {
    assert_eq!(menu(sim), "Nearby");
    let shown = flight(sim);
    let from = (shown["lat"].as_f64().unwrap(), shown["lon"].as_f64().unwrap());
    let catalog = index();
    let mut expected = catalog
        .airports
        .iter()
        .filter(|airport| !airport.runways.is_empty())
        .map(|airport| {
            let count = (2 * airport.runways.len()) as f64;
            let (lat, lon) = airport.runways.iter().flat_map(|r| &r.ends)
                .fold((0.0, 0.0), |(lat, lon), end| (lat + end.lat, lon + end.lon));
            let phi = from.0.to_radians();
            let target = (lat / count).to_radians();
            let half_lon = 0.5 * (lon / count - from.1).to_radians();
            let hav = ((target - phi) * 0.5).sin().powi(2)
                + phi.cos() * target.cos() * half_lon.sin().powi(2);
            let nm = 2.0 * 6_371_008.8 / 1852.0 * hav.sqrt().min(1.0).asin();
            (airport, nm)
        })
        .filter(|(_, nm)| *nm <= 25.0)
        .collect::<Vec<_>>();
    expected.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert_eq!(expected[0].0.icao, closest);

    let state = pause(sim);
    let actions = state["actions"].as_array().unwrap();
    assert_eq!(actions.len(), expected.len(), "all airports within 25 NM, and no Back row");
    let nearby = actions;
    for (action, (airport, distance)) in nearby.iter().zip(expected) {
        assert_eq!(action["kind"], "nearby-airport");
        assert_eq!(action["value"], airport.icao);
        let label = action["label"].as_str().unwrap();
        let (nm, name) = label
            .strip_prefix(&format!("{}  ", airport.icao))
            .and_then(|label| label.split_once("  "))
            .unwrap_or_else(|| panic!("missing identifier or distance in {label}"));
        assert_eq!(name, airport.name);
        let nm: f64 = nm.parse().unwrap();
        assert!((nm - distance).abs() < 0.12, "{label}: expected {distance:.2} NM");
    }
}

#[test]
fn a_flight_starts_at_the_airport_asked_for() {
    let into_wind = |code: &str| {
        // The default wind, 5 kt from 300 (`settings::DEFAULT_WIND`).
        let wind = sim::atmosphere::Weather::wind_from(300f64.to_radians(), 5.0 * 1852.0 / 3600.0);
        index().airport(code).and_then(|a| a.into_wind(wind).map(|e| e.id.clone())).expect("a runway")
    };

    // In the address, in small letters: San José, on the runway most
    // into the wind.
    let sim = &mut headless::settled(&format!("?airport=ksjc&{DAY}"), WINDOW);
    arrived(sim, "KSJC");
    assert_at(sim, "KSJC", &into_wind("KSJC"), "opened at ksjc");

    // Typed into the menu, in small letters, and applied: San Carlos,
    // its runway into the wind, 30.
    type_code(sim, "ksql");
    found(sim, "SAN CARLOS");
    assert_eq!(pause(sim)["airport"]["runway"], "30");
    assert_eq!(into_wind("KSQL"), "30");
    assert_eq!(flight(sim)["airport"], "KSJC");
    resume(sim);
    arrived(sim, "KSQL");
    assert_at(sim, "KSQL", "30", "typed KSQL");

    // A runway picked: Half Moon Bay's 12, downwind, whose threshold is
    // displaced 229 m: the flight starts at the pavement's end all the
    // same.
    type_code(sim, "KHAF");
    found(sim, "HALF MOON BAY");
    act(sim, "runway", "12");
    assert_eq!(flight(sim)["airport"], "KSQL");
    resume(sim);
    arrived(sim, "KHAF");
    assert_at(sim, "KHAF", "12", "picked KHAF 12");
    let address = sim.address();
    assert!(address.contains("airport=KHAF") && address.contains("runway=12"), "{address}");

    // Codes that are no airport's, and one that is not a code, change
    // nothing, and the menu says so.
    let before = flight(sim);
    for (code, note) in [("KZZZ", "does not have this airport"), ("KSQ", "four letters"), ("K5QL", "four letters")] {
        type_code(sim, code);
        until(sim, 600, note, |sim| pause(sim)["note"].as_str().is_some_and(|n| n.contains(note)));
        assert_eq!(menu(sim), "Airport", "{code}: the menu closed");
        discard(sim);
        let after = flight(sim);
        for part in ["airport", "runway", "lat", "lon"] {
            assert_eq!(after[part], before[part], "{code}: {part}");
        }
    }

    // A scene of the simulator running: Oakland, from 28L.
    sim.set_scene(&format!("?airport=KOAK&runway=28L&{DAY}")).unwrap();
    arrived(sim, "KOAK");
    assert_at(sim, "KOAK", "28L", "a scene at KOAK 28L");

    // The keyboard shortcut, submenu entry, and both ways of going back.
    press(sim, "KeyI", "i");
    act(sim, "row", "Nearby");
    assert_nearby(sim, "KOAK");
    key(sim, "Escape");
    assert_eq!(menu(sim), "Airport");
    key(sim, "Enter"); // Focus returns to Nearby.
    assert_eq!(menu(sim), "Nearby");
    key(sim, "Escape");
    assert_eq!(menu(sim), "Airport");
    resume(sim);

    // The aircraft near San Carlos while its start airport is Palo
    // Alto, and the same menu worked by a pad alone.
    sim.set_scene(&format!("?lat=37.512&lon=-122.25&agl=750&paused&{DAY}")).unwrap();
    until(sim, 3000, "KPAO", |sim| flight(sim)["airport"] == "KPAO");
    let pad = &mut headless::pad("test", "standard");
    headless::button(sim, pad, 9, false);
    tap(sim, pad, 9); // Start
    assert_eq!(menu(sim), "Paused");
    // D-pad down, past the mode and the aircraft.
    tap(sim, pad, 13);
    tap(sim, pad, 13);
    tap(sim, pad, 13);
    tap(sim, pad, 0); // A
    assert_eq!(menu(sim), "Airport");
    // Down from the code to Nearby (no Find row between them).
    tap(sim, pad, 13);
    tap(sim, pad, 0);
    assert_nearby(sim, "KSQL");
    tap(sim, pad, 1); // B
    assert_eq!(menu(sim), "Airport");
    tap(sim, pad, 0);
    tap(sim, pad, 13);
    assert_eq!(pause(sim)["focus"], 1);
    tap(sim, pad, 12); // D-pad up
    tap(sim, pad, 0);
    assert_eq!(menu(sim), "Airport");
    found(sim, "SAN CARLOS");
    assert_eq!(pause(sim)["fields"]["airport-code"], "KSQL");
    assert_eq!(flight(sim)["airport"], "KPAO");
    tap(sim, pad, 9);
    arrived(sim, "KSQL");
    assert_eq!(menu(sim), "");
    assert_at(sim, "KSQL", &into_wind("KSQL"), "picked nearby KSQL");
}

/// The address kept: the next start with it is where the menu last
/// started.
#[test]
fn the_address_starts_where_the_menu_last_started() {
    let sim = &mut headless::settled(&format!("?{DAY}"), WINDOW);
    arrived(sim, "KPAO");
    type_code(sim, "KHAF");
    found(sim, "HALF MOON BAY");
    act(sim, "runway", "12");
    resume(sim);
    arrived(sim, "KHAF");
    let address = sim.address();
    let again = &mut headless::settled(&address, WINDOW);
    arrived(again, "KHAF");
    assert_at(again, "KHAF", "12", "started again");
}
