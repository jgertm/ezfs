//! The pause menu's settings are the page's address (`app/src/settings.rs`):
//! an address with every one of them set opens a session the menu shows;
//! each changed in the menu is written into the address in place, without
//! a reload or a step in the browser's history, the switches the player
//! did not set kept; the address opened again is the same session; and a
//! setting the page cannot have says so.
mod page;

use browser::Chrome;
use serde_json::Value;
use std::io;

/// Every setting, each away from its default.
const EVERY: &str = "aircraft=c172sp&airport=KSQL&runway=12&date=2026-04-20&time=17:30:15&wind=270,15&temperature=22.5\
    &pressure=1002&visibility=12&aerosol=maritime-clean&haze-height=600&clouds=SCT035CU+BKN080SC/095&marine=427,300\
    &load=170,120.5,0,10,40&sound=off";

/// Switches that are not settings, which the menu leaves as they are.
/// `fresh`: a reload starts from the address, not from the flight left.
const OTHERS: &str = "scale=off&pixels=320x200&fresh";

fn eval(c: &mut Chrome, expression: &str) -> io::Result<Value> {
    c.evaluate(expression)
}

fn search(c: &mut Chrome) -> io::Result<String> {
    Ok(eval(c, "location.search")?.as_str().unwrap_or("").to_string())
}

/// Opens a screen of the menu from its first, by the row's label.
fn screen(c: &mut Chrome, label: &str) -> io::Result<()> {
    if page::menu(c)?.is_empty() {
        page::press(c, "Escape")?;
    }
    while page::menu(c)? != "Paused" {
        page::press(c, "Escape")?;
    }
    page::pause_action(c, "row", label)
}

fn rows(c: &mut Chrome) -> io::Result<Vec<String>> {
    Ok(page::pause(c)?["rows"].as_array().into_iter().flatten().filter_map(|r| r.as_str().map(String::from)).collect())
}

/// What the session is, as the page says it: the weather flown in, the
/// aircraft, its mass and where its centre of gravity is, and the menu's
/// fields that are settings (the time's aside, which moves on), the
/// runway marked and the sound's row.
fn session(c: &mut Chrome) -> io::Result<Value> {
    let weather = eval(c, "JSON.parse(document.body.dataset.weather)")?;
    let flight = page::flight(c)?;
    screen(c, "Airport / runway")?;
    let p = page::pause(c)?;
    // The end chosen is the one marked.
    let runway: Vec<String> = p["actions"].as_array().into_iter().flatten()
        .filter(|a| a["kind"] == "runway" && a["staged"] == true)
        .map(|a| a["value"].as_str().unwrap().to_string()).collect();
    let mut fields = p["fields"].clone();
    for key in ["time", "start-air"] {
        fields.as_object_mut().unwrap().remove(key);
    }
    // The sound's row is on the first screen.
    page::press(c, "Escape")?;
    let sound: Vec<String> = rows(c)?.into_iter().filter(|r| r.starts_with("Sound: ")).collect();
    page::pause_discard(c)?;
    Ok(serde_json::json!({
        "weather": weather,
        "aircraft": flight["aircraft"],
        "mass": flight["mass"],
        "fields": fields,
        "entry": p["entries"][p["entry"].as_u64().unwrap() as usize]["id"],
        "runway": runway,
        "sound": sound,
    }))
}

#[test]
fn the_address_is_the_session() -> io::Result<()> {
    let (server, mut c) = page::open(&format!("{OTHERS}&{EVERY}"))?;
    // Opening the page writes nothing.
    assert_eq!(search(&mut c)?, format!("?{OTHERS}&{EVERY}"));
    let history = eval(&mut c, "history.length")?;

    // The menu shows each setting as the address says it.
    let before = session(&mut c)?;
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
        ("load-0", "170"),
        ("load-1", "120.5"),
        ("load-2", "0"),
        ("load-3", "10"),
        ("load-4", "40"),
    ] {
        assert_eq!(f[key], value, "{key}: {before}");
    }
    assert_eq!(before["entry"], "c172sp");
    assert_eq!(before["runway"], serde_json::json!(["12"]));
    assert_eq!(before["sound"], serde_json::json!(["Sound: off"]));
    // And the flight is in it: 22.5 °C is ISA + 7.5, 1002 hPa.
    let w = &before["weather"];
    assert!((w["temperature_offset"].as_f64().unwrap() - 7.5).abs() < 1e-9, "{w}");
    assert_eq!(w["sea_level_pressure"], 100200.0);
    let utc = page::flight(&mut c)?["utc"].as_f64().unwrap();
    // 2026-04-20 17:30:15 UTC, and what has been flown since.
    assert!((0.0..120.0).contains(&(utc - 1_776_706_215.0)), "utc {utc}");

    // Another aircraft: its id is written, and the loading, the other
    // aircraft's, goes.
    page::press(&mut c, "KeyL")?;
    page::pause_aircraft(&mut c, "pc21")?;
    let address = search(&mut c)?;
    assert!(address.contains("aircraft=pc21") && !address.contains("load="), "{address}");

    // Each of the others changed in the menu.
    screen(&mut c, "Weather")?;
    for (key, value) in [
        ("wind-from", "200"),
        ("wind-speed", "8"),
        ("temperature", "10"),
        ("pressure", "1020"),
        ("visibility", "40"),
        ("clouds", "FEW030"),
        ("marine", "none"),
    ] {
        page::fill(&mut c, key, value)?;
    }
    // The haze, behind a row of its own.
    page::pause_action(&mut c, "row", "Haze")?;
    page::fill(&mut c, "haze-height", "1500")?;
    page::pause_action(&mut c, "field", "aerosol")?;
    let aerosol = page::pause(&mut c)?["fields"]["aerosol"].as_str().unwrap().to_string();
    assert_ne!(aerosol, "maritime-clean");
    screen(&mut c, "Time of day")?;
    page::fill(&mut c, "date", "2026-05-01")?;
    page::fill(&mut c, "time", "06:00")?;
    screen(&mut c, "Weight & balance")?;
    page::fill(&mut c, "load-0", "80")?;
    let stations = page::pause(&mut c)?["loading"]["stations"].as_array().unwrap().len();
    let loads: Vec<String> = (0..stations)
        .map(|i| page::pause(&mut c).map(|p| p["fields"][format!("load-{i}")].as_str().unwrap().to_string()))
        .collect::<io::Result<_>>()?;
    screen(&mut c, "Airport / runway")?;
    page::fill(&mut c, "airport-code", "KHAF")?;
    c.wait_for("JSON.parse(document.body.dataset.pause).airport?.code === 'KHAF'", c.patience())?;
    page::pause_action(&mut c, "runway", "30")?;
    // The sound, at once: it is not staged.
    screen(&mut c, "Sound: off")?;
    assert!(rows(&mut c)?.contains(&"Sound: on".to_string()));
    page::pause_resume(&mut c)?;
    c.wait_for("JSON.parse(document.body.dataset.flight).datum_height < 5", c.patience())?;

    // The address says it all, in place of what it said, the other
    // switches as they were, the defaults (no marine layer, the sound
    // on) left out; and the browser's history has no more steps.
    let expected = format!(
        "?{OTHERS}&aircraft=pc21&airport=KHAF&runway=30&date=2026-05-01&time=06:00&wind=200,8&temperature=10&pressure=1020\
         &visibility=40&aerosol={aerosol}&haze-height=1500&clouds=FEW030&load={}",
        loads.join(",")
    );
    assert_eq!(search(&mut c)?, expected);
    assert_eq!(eval(&mut c, "history.length")?, history);
    let changed = session(&mut c)?;
    // A visit to the menu that changes nothing writes nothing.
    assert_eq!(search(&mut c)?, expected);
    assert_eq!(changed["sound"], serde_json::json!(["Sound: on"]));
    assert_eq!(changed["runway"], serde_json::json!(["30"]));

    // Opened again, the address is the same session.
    c.open(&format!("http://localhost:{}/{expected}", server.port))?;
    c.wait_for("document.body?.dataset.settled === 'true'", c.patience())?;
    assert_eq!(search(&mut c)?, expected);
    let again = session(&mut c)?;
    assert_eq!(again, changed);
    let utc = page::flight(&mut c)?["utc"].as_f64().unwrap();
    // 2026-05-01 06:00 UTC.
    assert!((0.0..120.0).contains(&(utc - 1_777_615_200.0)), "utc {utc}");
    let problems = gallery::problems(&mut c);
    assert!(problems.is_empty(), "{problems:#?}");

    // A setting the page cannot have stops it, saying which.
    c.open(&format!("http://localhost:{}/?{OTHERS}&{}&load=170,170", server.port, page::DAY))?;
    c.wait_for("document.querySelector('#status.fatal') !== null", c.patience())?;
    let said = eval(&mut c, "document.querySelector('#status').textContent")?;
    assert!(said.as_str().unwrap_or("").contains("load=170,170: 5 loads"), "{said}");
    Ok(())
}
