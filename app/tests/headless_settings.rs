//! The pause menu's settings are the address (`app/src/settings.rs`),
//! without a browser and without a GPU (`//app:headless`): an address
//! with every one of them set starts a session the menu shows; each
//! changed in the menu is written into the address in place, the
//! switches the player did not set kept; the address started again is
//! the same session; and a setting the simulator cannot have says so.
//!
//! That the browser's address changes with no reload and no step in its
//! history is the browser's smoke test's (`tests/smoke.rs`).

use headless::{PLAIN, act, action, choose, discard, fill, flight, json, key, menu, loaded, pause, press, resume, until};
use serde_json::{Value, json};

type Sim = headless::Sim;

/// Every setting, each away from its default.
const EVERY: &str = "aircraft=c172sp&airport=KSQL&runway=12&date=2026-04-20&time=17:30:15&wind=270,15&temperature=22.5\
    &pressure=1002&visibility=12&aerosol=maritime-clean&haze-height=600&clouds=SCT035CU+BKN080SC/095&marine=427,300&turbulence=light\
    &load=170,120.5,0,10,40&sound=off&auto-rudder=on";

/// Switches that are not settings, which the menu leaves as they are.
const OTHERS: &str = "scale=off&pixels=320x200&fresh";

/// Opens a screen of the menu from its first, by the row's label.
fn screen(sim: &mut Sim, label: &str) {
    if menu(sim).is_empty() {
        key(sim, "Escape");
    }
    while menu(sim) != "Paused" {
        key(sim, "Escape");
    }
    choose(sim, label);
}

fn rows(sim: &Sim) -> Vec<String> {
    pause(sim)["rows"].as_array().into_iter().flatten().filter_map(|r| r.as_str().map(String::from)).collect()
}

/// The aircraft's mass, kg.
fn mass(sim: &Sim) -> f64 {
    flight(sim)["mass"].as_f64().unwrap()
}

/// What the session is: the weather flown in, the aircraft, and the
/// menu's fields that are settings (the time's aside, which moves on), the
/// runway marked and the sound's row.
fn session(sim: &mut Sim) -> Value {
    let weather = json(sim, "data-weather");
    let flown = flight(sim);
    screen(sim, "Airport");
    let p = pause(sim);
    // The end chosen is the one marked.
    let runway: Vec<String> =
        p["actions"].as_array().into_iter().flatten().filter(|a| a["kind"] == "runway" && a["staged"] == true).map(|a| a["value"].as_str().unwrap().to_string()).collect();
    let mut fields = p["fields"].clone();
    for key in ["time", "start-air"] {
        fields.as_object_mut().unwrap().remove(key);
    }
    // The sound's row is on the first screen.
    key(sim, "Escape");
    let sound: Vec<String> = rows(sim).into_iter().filter(|r| r.starts_with("Sound   ")).collect();
    discard(sim);
    json!({
        "weather": weather,
        "aircraft": flown["aircraft"],
        "fields": fields,
        "entry": p["entries"][p["entry"].as_u64().unwrap() as usize]["id"],
        "runway": runway,
        "sound": sound,
    })
}

#[test]
fn the_address_is_the_session() {
    let sim = &mut loaded(&format!("?{OTHERS}&{PLAIN}&{EVERY}"), headless::SMALL);
    // Starting writes nothing.
    assert_eq!(sim.address(), format!("?{OTHERS}&{PLAIN}&{EVERY}"));

    // The menu shows each setting as the address says it.
    let before = session(sim);
    let f = &before["fields"];
    for (key, value) in [
        ("airport-code", "KSQL"),
        ("date", "2026-04-20"),
        ("wind-from", "270"),
        ("wind-speed", "15"),
        ("temperature", "22.5"),
        ("pressure", "1002"),
        ("visibility", "12"),
        ("aerosol", "maritime-clean"),
        ("haze-height", "600"),
        // With their tops, which the address leaves to the kind.
        ("clouds", "SCT035CU/085 BKN080SC/095"),
        ("marine", "427,300"),
        ("turbulence", "light"),
        ("load-0", "170"),
        ("load-1", "120.5"),
        ("load-2", "0"),
        ("load-3", "10"),
        // From an address of before the tanks had a station each.
        ("load-4", "20"),
        ("load-5", "20"),
    ] {
        assert_eq!(f[key], value, "{key}: {before}");
    }
    assert_eq!(before["entry"], "c172sp");
    assert_eq!(before["runway"], json!(["12"]));
    assert_eq!(before["sound"], json!(["Sound   off"]));
    // And the flight is in it: 22.5 °C is ISA + 7.5, 1002 hPa.
    let w = &before["weather"];
    assert!((w["temperature_offset"].as_f64().unwrap() - 7.5).abs() < 1e-9, "{w}");
    assert_eq!(w["sea_level_pressure"], 100200.0);
    let utc = flight(sim)["utc"].as_f64().unwrap();
    // 2026-04-20 17:30:15 UTC, and what has been flown since.
    assert!((0.0..120.0).contains(&(utc - 1_776_706_215.0)), "utc {utc}");

    // Another aircraft: its id is written, and the loading, the other
    // aircraft's, goes.
    press(sim, "KeyL", "l");
    act(sim, "aircraft", "pc21");
    until(sim, 900, "the aircraft's files", |sim| pause(sim)["busy"] != true);
    resume(sim);
    let address = sim.address();
    assert!(address.contains("aircraft=pc21") && !address.contains("load="), "{address}");

    // Each of the others changed in the menu.
    screen(sim, "Weather");
    for (key, value) in
        [("wind-from", "200"), ("wind-speed", "8"), ("temperature", "10"), ("pressure", "1020"), ("visibility", "40"), ("clouds", "FEW030"), ("marine", "none")]
    {
        fill(sim, key, value);
    }
    act(sim, "field", "turbulence");
    // The haze, behind a row of its own.
    choose(sim, "Haze");
    fill(sim, "haze-height", "1500");
    act(sim, "field", "aerosol");
    let aerosol = pause(sim)["fields"]["aerosol"].as_str().unwrap().to_string();
    assert_ne!(aerosol, "maritime-clean");
    screen(sim, "Time");
    fill(sim, "date", "2026-05-01");
    fill(sim, "time", "06:00");
    screen(sim, "Weight & balance");
    fill(sim, "load-0", "80");
    let p = pause(sim);
    let stations = p["loading"]["stations"].as_array().unwrap().len();
    let loads: Vec<String> = (0..stations).map(|i| p["fields"][format!("load-{i}")].as_str().unwrap().to_string()).collect();
    screen(sim, "Airport");
    fill(sim, "airport-code", "KHAF");
    until(sim, 3000, "Half Moon Bay", |sim| pause(sim)["airport"]["code"] == "KHAF");
    act(sim, "runway", "30");
    // The sound, at once: it is not staged.
    screen(sim, "Sound");
    assert!(rows(sim).contains(&"Sound   on".to_string()));
    resume(sim);
    until(sim, 3000, "on the runway", |sim| flight(sim)["datum_height"].as_f64() < Some(5.0));
    // And the automatic rudder, in flight: once the new start is placed,
    // from when its clock runs.
    let placed = flight(sim)["utc"].as_f64();
    until(sim, 3000, "the flight under way", |sim| flight(sim)["utc"].as_f64() > placed);
    assert!(sim.address().contains("&auto-rudder=on"));
    action(sim, "AutoRudder");

    // The address says it all, in place of what it said, the other
    // switches as they were, the defaults (no marine layer, the sound
    // on) left out.
    let expected = format!(
        "?{OTHERS}&{PLAIN}&aircraft=pc21&airport=KHAF&runway=30&date=2026-05-01&time=06:00&wind=200,8&temperature=10&pressure=1020\
         &visibility=40&aerosol={aerosol}&haze-height=1500&clouds=FEW030&turbulence=moderate&load={}",
        loads.join(",")
    );
    assert_eq!(sim.address(), expected);
    let changed = session(sim);
    let loaded_mass = mass(sim);
    // A visit to the menu that changes nothing writes nothing.
    assert_eq!(sim.address(), expected);
    assert_eq!(changed["sound"], json!(["Sound   on"]));
    assert_eq!(changed["runway"], json!(["30"]));

    // Opened again, the address is the same session.
    sim.set_scene(&expected).expect("the scene");
    until(sim, 900, "the scene loaded", Sim::completed);
    assert_eq!(sim.address(), expected);
    assert_eq!(session(sim), changed);
    // But for the fuel that the engine burns meanwhile: the loads count in
    // steps of more.
    assert!((mass(sim) - loaded_mass).abs() < 2.0, "{} kg, and {loaded_mass} kg before", mass(sim));
    let utc = flight(sim)["utc"].as_f64().unwrap();
    // 2026-05-01 06:00 UTC.
    assert!((0.0..120.0).contains(&(utc - 1_777_615_200.0)), "utc {utc}");

    // A setting the simulator cannot have stops it, saying which.
    let said = headless::try_start(&format!("?{OTHERS}&{PLAIN}&date=2026-04-20&time=17:30&load=170,170"), headless::SMALL).err().unwrap_or_default();
    assert!(said.contains("load=170,170: use 6 loads"), "{said}");
}

/// An address as a site shares it, its commas encoded and the site's own
/// keys added, is the address shared.
#[test]
fn an_address_shared_by_a_site_is_the_same_start() {
    let start = |more: &str| {
        let sim = &mut headless::start(&format!("?{PLAIN}&date=2026-04-20&time=17:30&{more}"), headless::SMALL);
        headless::frames(sim, 1);
        (json(sim, "data-weather"), flight(sim)["airport"].clone())
    };
    assert_eq!(start("wind=270%2C15&airport=KSQL&fbclid=IwAR2x&utm_source=x"), start("wind=270,15&airport=KSQL"));
}
