//! Starting at an airport, as a pilot does: by its four-letter code in
//! the page's address, typed in the airport menu (I), or picked from
//! Nearby Airports; kept across a reload; and set as a scene of the page
//! loaded. At each the aircraft stands on the runway's centreline, 30 m
//! from its end, displaced threshold or not, pointing down it, on its
//! parking brake. Its place is held to the runway's ends in the index
//! the page fetches (`assets/airports/airports.json`), worked out here
//! on the ellipsoid, not by the page's own `session::airport::Site`.
//! San Carlos is an airport the simulator models, its pavement drawn;
//! Half Moon Bay, San José and Oakland are not, and are wherever the
//! terrain puts them. A code that is no airport's changes nothing.

mod page;

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use page::{fill, flight, menu, press};
use serde_json::Value;
use session::index::Index;

/// A laptop's window, CSS pixels.
const WINDOW: (u32, u32) = (1280, 800);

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
fn assert_at(chrome: &mut Chrome, code: &str, runway: &str, when: &str) -> io::Result<()> {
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
    let shown = flight(chrome)?;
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
    Ok(())
}

/// Waits until the page says the flight is at `code`.
fn arrived(chrome: &mut Chrome, code: &str) -> io::Result<()> {
    chrome.wait_for(
        &format!("JSON.parse(document.body.dataset.flight ?? '{{}}').airport === '{code}'"),
        chrome.patience(),
    )?;
    Ok(())
}

/// Waits for a page just opened or reloaded to have its world complete:
/// the ground is in and the flight under way.
fn complete(chrome: &mut Chrome) -> io::Result<()> {
    chrome.wait_for(
        "performance.getEntriesByName('flightsim:complete').length > 0",
        chrome.patience(),
    )?;
    Ok(())
}

/// Opens the airport menu and types `code` into its field.
fn type_code(chrome: &mut Chrome, code: &str) -> io::Result<()> {
    press(chrome, "KeyI")?;
    assert_eq!(menu(chrome)?, "Airport / runway");
    fill(chrome, "airport-code", code)?;
    chrome.wait_for(
        "JSON.parse(document.body.dataset.pause).airports_ready",
        chrome.patience(),
    )?;
    page::pause_action(chrome, "lookup", "")
}

/// The airport the menu found, once it says.
fn found(chrome: &mut Chrome, name: &str) -> io::Result<()> {
    chrome.wait_for(
        &format!("JSON.parse(document.body.dataset.pause).airport?.name === {name:?}"),
        chrome.patience(),
    )?;
    Ok(())
}

/// Check the spherical distances independently with the haversine formula.
/// For these Bay Area airports, average the surveyed ends in latitude and longitude.
fn assert_nearby(chrome: &mut Chrome, closest: &str) -> io::Result<()> {
    assert_eq!(menu(chrome)?, "Nearby Airports");
    let shown = flight(chrome)?;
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

    let state = page::pause(chrome)?;
    let actions = state["actions"].as_array().unwrap();
    assert_eq!(actions.len(), expected.len() + 1, "all airports within 25 NM and Back");
    let (back, nearby) = actions.split_last().unwrap();
    assert_eq!(back["kind"], "back");
    for (action, (airport, distance)) in nearby.iter().zip(expected) {
        assert_eq!(action["kind"], "nearby-airport");
        assert_eq!(action["value"], airport.icao);
        let label = action["label"].as_str().unwrap();
        let (nm, name) = label
            .strip_prefix(&format!("{}  ", airport.icao))
            .and_then(|label| label.split_once(" NM  "))
            .unwrap_or_else(|| panic!("missing identifier or distance in {label}"));
        assert_eq!(name, airport.name);
        let nm: f64 = nm.parse().unwrap();
        assert!((nm - distance).abs() < 0.12, "{label}: expected {distance:.2} NM");
    }
    Ok(())
}

#[test]
fn a_flight_starts_at_the_airport_asked_for() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let _server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(WINDOW.0, WINDOW.1, browser::Renderer::of_test()?)?;
    let into_wind = |code: &str| {
        // The page's wind, 5 kt from 300 (`start::DEFAULT_WIND`).
        let wind = sim::atmosphere::Weather::wind_from(300f64.to_radians(), 5.0 * 1852.0 / 3600.0);
        index()
            .airport(code)
            .and_then(|a| a.into_wind(wind).map(|e| e.id.clone()))
            .expect("a runway")
    };

    // In the address, in small letters: San José, on the runway most
    // into the wind.
    chrome.open(&format!(
        "http://localhost:{}/?airport=ksjc&{}&{}",
        _server.port,
        page::SCALE,
        page::DAY
    ))?;
    complete(chrome)?;
    assert_at(chrome, "KSJC", &into_wind("KSJC"), "opened at ksjc")?;

    // Typed into the menu, in small letters, and applied with Enter: San
    // Carlos, its runway into the wind, 30.
    type_code(chrome, "ksql")?;
    found(chrome, "SAN CARLOS")?;
    // The menu as a pilot sees it, kept with the test's outputs
    // (bazel-testlogs/app/airport_test/test.outputs) to look at.
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(
            Path::new(&dir).join("airport_menu.png"),
            chrome.screenshot()?,
        )?;
    }
    let chosen = chrome.evaluate("JSON.parse(document.body.dataset.pause).airport?.runway")?;
    assert_eq!(chosen, "30");
    assert_eq!(into_wind("KSQL"), "30");
    assert_eq!(flight(chrome)?["airport"], "KSJC");
    page::pause_resume(chrome)?;
    arrived(chrome, "KSQL")?;
    assert_eq!(menu(chrome)?, "");
    assert_at(chrome, "KSQL", "30", "typed KSQL")?;

    // A runway picked: Half Moon Bay's 12, downwind, whose threshold is
    // displaced 229 m: the flight starts at the pavement's end all the
    // same.
    type_code(chrome, "KHAF")?;
    found(chrome, "HALF MOON BAY")?;
    page::pause_action(chrome, "runway", "12")?;
    assert_eq!(flight(chrome)?["airport"], "KSQL");
    page::pause_resume(chrome)?;
    arrived(chrome, "KHAF")?;
    assert_at(chrome, "KHAF", "12", "picked KHAF 12")?;
    // An airport the simulator does not model, from the chase camera,
    // once its ground is in: the runway is the terrain's.
    complete(chrome)?;
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&dir).join("khaf_12.png"), chrome.screenshot()?)?;
    }
    let search = chrome.evaluate("location.search")?;
    assert!(
        search
            .as_str()
            .is_some_and(|s| s.contains("airport=KHAF") && s.contains("runway=12")),
        "{search}"
    );

    // Codes that are no airport's, and one that is not a code, change
    // nothing, and the menu says so.
    let before = flight(chrome)?;
    for (code, note) in [
        ("KZZZ", "Unknown"),
        ("KSQ", "four letters"),
        ("K5QL", "four letters"),
    ] {
        type_code(chrome, code)?;
        chrome.wait_for(
            &format!("JSON.parse(document.body.dataset.pause).note.includes({note:?})"),
            Duration::from_secs(30),
        )?;
        assert_eq!(menu(chrome)?, "Airport / runway", "{code}: the menu closed");
        page::pause_discard(chrome)?;
        let after = flight(chrome)?;
        assert_eq!(
            (
                &after["airport"],
                &after["runway"],
                &after["lat"],
                &after["lon"]
            ),
            (
                &before["airport"],
                &before["runway"],
                &before["lat"],
                &before["lon"]
            ),
            "{code}"
        );
    }

    // A reload starts where the menu last started. The page is opened
    // again at its own address, which returns once the new page is
    // there, and only then waited on: an evaluation in flight in a page
    // as it reloads fails ("Inspected target navigated or closed"),
    // which a reload from inside the page while waiting on it raced.
    let address = chrome.evaluate("location.href")?;
    chrome.open(address.as_str().expect("the page's address"))?;
    complete(chrome)?;
    assert_at(chrome, "KHAF", "12", "reloaded")?;

    // A scene of the page loaded: Oakland, from 28L.
    chrome.evaluate(&format!(
        "window.flightsimScene('?airport=KOAK&runway=28L&{}&{}')",
        page::SCALE,
        page::DAY
    ))?;
    arrived(chrome, "KOAK")?;
    assert_at(chrome, "KOAK", "28L", "a scene at KOAK 28L")?;

    // The keyboard shortcut, submenu entry, and both ways of going back.
    press(chrome, "KeyI")?;
    page::pause_action(chrome, "row", "Nearby Airports")?;
    assert_nearby(chrome, "KOAK")?;
    page::pause_action(chrome, "back", "")?;
    assert_eq!(menu(chrome)?, "Airport / runway");
    press(chrome, "Enter")?; // Focus returns to Nearby Airports.
    assert_eq!(menu(chrome)?, "Nearby Airports");
    press(chrome, "Escape")?;
    assert_eq!(menu(chrome)?, "Airport / runway");
    page::pause_resume(chrome)?;

    // Move the aircraft near San Carlos while its start airport is Palo
    // Alto. Drive the same menu entirely through the standard pad path.
    chrome.evaluate(&format!(
        "window.flightsimScene('?lat=37.512&lon=-122.25&agl=750&paused&{}&{}')",
        page::SCALE,
        page::DAY
    ))?;
    arrived(chrome, "KPAO")?;
    chrome.evaluate("window.pad={id:'test',index:0,connected:true,mapping:'standard',timestamp:1,axes:[0,0,0,0],buttons:Array.from({length:17},()=>({value:0,pressed:false}))}; navigator.getGamepads=()=>[pad]; true")?;
    let tap = |chrome: &mut Chrome, button| -> io::Result<()> {
        for (value, pressed) in [(1, true), (0, false)] {
            chrome.evaluate(&format!(
                "pad.buttons[{button}]={{value:{value},pressed:{pressed}}}; pad.timestamp++; new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done(true))))"
            ))?;
        }
        Ok(())
    };
    tap(chrome, 9)?; // Start
    assert_eq!(menu(chrome)?, "Paused");
    tap(chrome, 13)?; // D-pad down
    tap(chrome, 13)?;
    tap(chrome, 0)?; // A
    assert_eq!(menu(chrome)?, "Airport / runway");
    tap(chrome, 13)?;
    tap(chrome, 13)?;
    tap(chrome, 0)?;
    assert_nearby(chrome, "KSQL")?;
    tap(chrome, 1)?; // B
    assert_eq!(menu(chrome)?, "Airport / runway");
    tap(chrome, 0)?;
    tap(chrome, 13)?;
    assert_eq!(page::pause(chrome)?["focus"], 1);
    tap(chrome, 12)?; // D-pad up
    tap(chrome, 0)?;
    assert_eq!(menu(chrome)?, "Airport / runway");
    found(chrome, "SAN CARLOS")?;
    assert_eq!(page::pause(chrome)?["fields"]["airport-code"], "KSQL");
    assert_eq!(flight(chrome)?["airport"], "KPAO");
    tap(chrome, 9)?;
    arrived(chrome, "KSQL")?;
    assert_eq!(menu(chrome)?, "");
    assert_at(chrome, "KSQL", &into_wind("KSQL"), "picked nearby KSQL")?;

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
