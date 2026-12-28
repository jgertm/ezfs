//! A recorded flight is flown: a trace file of a flight that is made up,
//! as a receiver writes it, opened as the native program opens one.

use app::native::Asked;
use headless::{Sim, flight, key, menu, press, step, text};
use serde_json::{Value, json};

/// 2026-06-21 17:00 UTC, when it leaves the ground.
const OFF: f64 = 1_782_061_200.0;
const FOOT: f64 = 0.3048;

/// Where it is `t` seconds after, s: degrees, m above the ellipsoid, and
/// the track, degrees. At 40 m/s it climbs at 2.5 m/s from Palo Alto to
/// 900 m, and from 200 s turns right through 90 degrees at 1.5 a second.
fn truth(t: f64) -> (f64, f64, f64, f64) {
    let track = |t: f64| 310.0 + (1.5 * (t - 200.0)).clamp(0.0, 90.0);
    let (north, east) = (0..(t * 10.0).round() as usize).fold((0.0, 0.0), |(n, e), i| {
        let way = track(i as f64 / 10.0).to_radians();
        (n + 4.0 * way.cos(), e + 4.0 * way.sin())
    });
    let lat = 37.4611 + north / 110_990.0;
    (lat, -122.1150 + east / (111_320.0 * 37.47f64.to_radians().cos()), (2.5 * t).min(900.0) - 25.0, track(t).rem_euclid(360.0))
}

/// The file, of an aircraft of a type. It says each 4 s where it is.
fn trace(icao_type: &str) -> Vec<u8> {
    trace_at(icao_type, |height, _| height)
}

/// `trace` at other heights: `at` makes one of that and the time.
fn trace_at(icao_type: &str, at: impl Fn(f64, f64) -> f64) -> Vec<u8> {
    let ground = json!([0.0, 37.4611, -122.1150, "ground", 5.0, 310.0, 2]);
    let air = (1..150).map(|n| {
        let t = 4.0 * n as f64;
        let (lat, lon, height, track) = truth(t);
        let feet = (at(height, t) / FOOT / 25.0).round() * 25.0;
        json!([t, (lat * 1e6).round() / 1e6, (lon * 1e6).round() / 1e6, feet + 80.0, 77.8, track, 0, null, null, "adsb_icao", feet])
    });
    json!({"icao": "abcdef", "t": icao_type, "timestamp": OFF, "trace": std::iter::once(ground).chain(air).collect::<Vec<_>>()}).to_string().into_bytes()
}

/// The simulator with a recording, and its address.
fn open(file: Vec<u8>, more: &str) -> Result<Sim, String> {
    let name = app::native::hold_recording(file)?;
    headless::try_start(&format!("?stepped&wind=300,12&{}&trace={name}{more}", headless::PLAIN), headless::SMALL)
}

fn number(flight: &Value, key: &str) -> f64 {
    flight[key].as_f64().unwrap_or_else(|| panic!("{key} in {flight}"))
}

/// How far the aircraft is from where the recorded one was, m: along the
/// ground, and in height.
fn off(sim: &Sim) -> (f64, f64) {
    let f = flight(sim);
    let (lat, lon, height, _) = truth(number(&f, "utc") - OFF);
    let east = (number(&f, "lon") - lon) * 111_320.0 * lat.to_radians().cos();
    // The geoid is 32 m below the ellipsoid here.
    let above = number(&f, "alt") * FOOT - 32.4 - height;
    (((number(&f, "lat") - lat) * 110_990.0).hypot(east), above.abs())
}

fn fly(sim: &mut Sim, seconds: usize) {
    for _ in 0..10 * seconds {
        step(sim);
    }
}

#[test]
fn the_aircraft_of_the_type_flies_the_recorded_path() {
    let sim = &mut open(trace("C172"), "").unwrap();
    step(sim);
    let f = flight(sim);
    assert!(f["aircraft"].as_str().unwrap().contains("172"), "{f}");
    // In the air a minute after the ground, near Palo Alto.
    assert!((number(&f, "utc") - OFF - 64.0).abs() < 1.0, "{f}");
    assert_eq!((f["airport"].as_str(), f["on_ground"].as_bool()), (Some("KPAO"), Some(false)));
    // It climbs, turns and goes on, all the while where the other was.
    for at in [1, 30, 60, 60, 60, 60, 60] {
        fly(sim, at);
        let (along, height) = off(sim);
        assert!(along < 40.0 && height < 10.0, "{along:.0} m off, {height:.0} m in height at {}", flight(sim));
    }

    // The player moves the stick, and has the aircraft.
    sim.key_down("KeyA", "a", false);
    fly(sim, 3);
    sim.key_up("KeyA");
    assert_eq!(flight(sim)["autopilot"], false);
    fly(sim, 20);
    assert!(off(sim).0 > 150.0);
    assert!(sim.address().contains("trace=abcdef-1782061200"), "{}", sim.address());

    // A start on the runway is a flight of its own.
    key(sim, "Escape");
    assert_ne!(menu(sim), "");
    headless::choose(sim, "Restart on runway");
    fly(sim, 5);
    assert_eq!(flight(sim)["on_ground"], true);
    assert!(!sim.address().contains("trace") && sim.address().contains("airport=KPAO"), "{}", sim.address());
    assert_eq!(text(sim, "warning"), "");
}

#[test]
fn the_address_says_the_moment_and_the_aircraft() {
    let sim = &mut open(trace("A319"), "&aircraft=pc21&date=2026-06-21&time=17:06:40").unwrap();
    step(sim);
    assert_eq!(flight(sim)["aircraft"], "Pilatus PC-21");
    assert!((number(&flight(sim), "utc") - OFF - 400.0).abs() < 1.0);
    assert!(off(sim).0 < 30.0, "{:?}", off(sim));
    // The sound's key writes the address: the same flight, and all of it.
    press(sim, "KeyJ", "j");
    let address = sim.address();
    for part in ["trace=abcdef", "aircraft=pc21", "date=2026-06-21", "time=17:06:40", "airport=", "wind=300,12", "sound=off"] {
        assert!(address.contains(part), "{part} in {address}");
    }
}

/// A recording can be of an accident: the FMS does not follow it into the
/// ground. A crash of the player is one as in any flight.
#[test]
fn only_the_player_crashes() {
    // From 200 s on, at 500 m, it sinks at so many m/s, to below the ground.
    let sinks = |rate: f64| trace_at("C172", move |height, t| if t < 200.0 { height } else { (475.0 - rate * (t - 200.0)).max(-200.0) });
    for rate in [5.0, 60.0] {
        let sim = &mut open(sinks(rate), "&date=2026-06-21&time=17:03:20").unwrap();
        fly(sim, 120);
        let f = flight(sim);
        assert_eq!((f["crashed"].as_bool(), f["on_ground"].as_bool(), &f["cause"]), (Some(false), Some(false), &Value::Null), "{f}");
    }

    let sim = &mut open(sinks(5.0), "").unwrap();
    fly(sim, 1);
    sim.key_down("KeyA", "a", false);
    fly(sim, 3);
    assert_eq!(flight(sim)["autopilot"], false);
    for _ in 0..90 {
        if flight(sim)["crashed"] == true {
            break;
        }
        fly(sim, 1);
    }
    fly(sim, 5);
    assert!(flight(sim)["crashed"] == true && !flight(sim)["cause"].is_null(), "{}", flight(sim));
}

/// The reports of two airports: the nearer says no pressure.
const REPORTS: &str = "station,valid,elevation,metar\n\
    PAO,2026-06-21 16:47,2.0,KPAO 211647Z 01003KT 10SM 19/12\n\
    SFO,2026-06-21 16:56,2.0,KSFO 211656Z 28014KT 6SM HZ SCT012 18/11 A2992\n";

/// A link to a map opens the recording asked for, in the weather of its
/// hour, and leaves an address that opens the same flight.
#[test]
fn a_link_opens_the_recording_and_its_weather() {
    let asked = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let source = |icao_type: &'static str, reports: Result<&'static str, String>| {
        let asked = asked.clone();
        app::native::set_recordings(std::sync::Arc::new(move |what| {
            asked.lock().unwrap().push(what.clone());
            match what {
                Asked::Trace { .. } => Ok(trace(icao_type)),
                Asked::Reports { .. } => reports.clone().map(|r| r.as_bytes().to_vec()),
            }
        }));
    };
    let link = "https%3A%2F%2Fglobe.example.org%2F%3Ficao%3Dabcdef%26showTrace%3D2026-06-21%26timestamp%3D1782061500";
    let start = |query: &str| headless::try_start(query, headless::SMALL);
    source("C172", Ok(REPORTS));
    let sim = &mut start(&format!("?stepped&{}&adsb={link}", headless::PLAIN)).unwrap();
    step(sim);
    assert!((number(&flight(sim), "utc") - OFF - 300.0).abs() < 1.0);
    let day = OFF - 17.0 * 3600.0;
    let what = std::mem::take(&mut *asked.lock().unwrap());
    assert_eq!(what[0], Asked::Trace { icao: "abcdef".into(), day: Some(day) });
    assert!(matches!(&what[1], Asked::Reports { stations, hour } if stations.contains(&"KPAO".into()) && stations.contains(&"KSFO".into()) && *hour == OFF), "{what:?}");
    let address = sim.address();
    for part in ["trace=abcdef-1782061500", "wind=280,14", "temperature=18", "visibility=9.7", "clouds=SCT012", "date=2026-06-21", "time=17:05"] {
        assert!(address.contains(part), "{part} in {address}");
    }
    assert!(!address.contains("adsb="), "{address}");
    assert_eq!(text(sim, "setup"), "");
    fly(sim, 60);
    let (along, height) = off(sim);
    assert!(along < 40.0 && height < 10.0, "{along:.0} m off, {height:.0} m in height");

    // For another person: the address alone. Its weather is not asked for.
    let again = &mut start(&address).unwrap();
    step(again);
    assert!((number(&flight(again), "utc") - OFF - 300.0).abs() < 1.0);
    assert!(off(again).0 < 30.0);
    assert_eq!(std::mem::take(&mut *asked.lock().unwrap()), [Asked::Trace { icao: "abcdef".into(), day: Some(day) }]);

    // A near relative flies, and is said to be one, for a while. So is an
    // hour that nobody reported.
    source("B38M", Err("none".into()));
    let sim = &mut start(&format!("?stepped&{}&adsb={link}", headless::PLAIN)).unwrap();
    step(sim);
    assert_eq!(flight(sim)["aircraft"], "Boeing 737-800");
    let told = text(sim, "setup");
    assert!(told.contains("B38M") && told.contains("737-800") && told.contains("no weather report"), "{told}");
    fly(sim, 13);
    assert_eq!(text(sim, "setup"), "");

    let source = |why: &'static str| app::native::set_recordings(std::sync::Arc::new(move |_| Err(why.into())));
    source("No recordings of that day");
    let why = start(&format!("?{}&adsb={link}", headless::PLAIN)).err().expect("no flight");
    assert!(why.contains("No recordings of that day"), "{why}");
    let why = start(&format!("?{}&adsb=https%3A%2F%2Fexample.org", headless::PLAIN)).err().expect("no flight");
    assert!(why.contains("does not give an aircraft"), "{why}");
}

/// Where nobody fetches recordings, a file flies without the weather of
/// its hour, and the address of a flight that was fetched says so.
#[test]
fn nothing_is_fetched_by_default() {
    let name = app::native::hold_recording(trace("C172")).unwrap();
    let start = |query: String| headless::try_start(&query, headless::SMALL);
    let sim = &mut start(format!("?stepped&{}&trace={name}", headless::PLAIN)).unwrap();
    step(sim);
    assert_eq!((flight(sim)["autopilot"].as_bool(), text(sim, "setup").as_str()), (Some(true), "The weather is not from that hour."));
    for key in ["trace=71be20-1720081992", "adsb=https%3A%2F%2Fglobe.example.org%2F%3Ficao%3D71be20"] {
        let why = start(format!("?{}&{key}&date=2024-07-04&time=08:33:12&wind=280,14", headless::PLAIN)).err().expect("no flight");
        assert!(why.contains("This device does not have the recording"), "{why}");
    }
}

#[test]
fn what_cannot_be_flown_is_said() {
    let why = |file: Vec<u8>, more: &str| open(file, more).err().expect("no flight");
    assert!(why(trace("A319"), "").contains("does not have the aircraft type A319"));
    assert!(why(b"{}".to_vec(), "").contains("not a recorded flight"));
    let _ = app::native::hold_recording(trace("C172")).unwrap();
    let other = headless::try_start(&format!("?{}&trace=123456-0", headless::PLAIN), headless::SMALL).err().expect("no flight");
    assert!(other.contains("This device does not have the recording"), "{other}");
}
