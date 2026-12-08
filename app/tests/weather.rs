//! The picture after a change of time in the menu, in the pinned
//! headless Chrome: the night preset leaves the picture in the dark,
//! settled again at the exposure of a page opened at night, and not at
//! the noon's it was at.
//!
//! A browser test: the exposure is metered from the picture drawn. The
//! menus, the wind and the clock are held without a browser
//! (`tests/headless_weather.rs`).

use crate::page;

use std::io;
use std::time::Duration;

use page::{brightness, fill, flight, frames, menu, open};

/// What the page shows in an element.
fn text(chrome: &mut browser::Chrome, id: &str) -> io::Result<String> {
    let value = chrome.evaluate(&format!("document.getElementById({id:?}).textContent"))?;
    Ok(value.as_str().unwrap_or("").to_string())
}

/// A pixel to read, for the exposure the picture settled at.
const PROBE: &str = "320,240";

/// The exposure the picture has settled at, EV100, once it has.
fn exposure(chrome: &mut browser::Chrome) -> io::Result<f64> {
    chrome.wait_for(
        "document.body.dataset.settled === 'true' && document.body.dataset.probe !== undefined",
        chrome.patience(),
    )?;
    page::number(chrome, "JSON.parse(document.body.dataset.probe).ev100")
}

// The aircraft's own lights are off (`lights=off`) in what follows:
// what it measures is the sky's light, and the aircraft's lights, which
// the eye adapts to, light the runway and glare by how the aircraft
// sits in the wind and where in its strobes' flash the picture is taken
// (render/shaders/meter.wgsl, lights.wgsl).

#[test]
fn wind_and_time_of_day() -> io::Result<()> {
    // Noon at Palo Alto on the June solstice is 20:10 UTC.
    let (_server, mut page) = open(&format!(
        "still&probe={PROBE}&date=2026-06-21&time=20:10&lights=off"
    ))?;
    let chrome = &mut page;
    eprintln!("noon scene ready");
    let heading: f64 = text(chrome, "hdg")?.parse().unwrap();
    // The page's default breeze, 5 kt from 300 (app/src/start.rs,
    // DEFAULT_WIND), nearly on the nose of an aircraft lined up on runway
    // 31: the airspeed indicator reads most of it standing still.
    let ias: f64 = text(chrome, "ias")?.parse().unwrap();
    assert!(
        (3.0..=6.0).contains(&ias),
        "{ias} kt standing still in the default breeze"
    );
    let day = brightness(chrome)?;

    // O opens it; 20 kt straight down the runway, on the nose.
    page::press(chrome, "KeyO")?;
    assert_eq!(menu(chrome)?, "Weather");
    let noon = page::number(
        chrome,
        "JSON.parse(document.body.dataset.pause).sun_elevation",
    )?;
    assert!(
        (noon - 76.0).abs() < 1.0,
        "the sun {noon} degrees up at noon"
    );
    fill(chrome, "wind-from", &heading.to_string())?;
    fill(chrome, "wind-speed", "20")?;
    page::pause_resume(chrome)?;
    eprintln!("wind resumed");
    assert_eq!(menu(chrome)?, "");
    // Standing still, the airspeed indicator reads the wind: about 20 kt
    // (the field is a few feet up, so a little less), and the speed over
    // the ground stays near nothing, the brakes off and the engine idling.
    chrome.wait_for(
        "Number(document.getElementById('ias').textContent) >= 18",
        Duration::from_secs(300),
    )?;
    let (ias, gs): (f64, f64) = (
        text(chrome, "ias")?.parse().unwrap(),
        text(chrome, "gs")?.parse().unwrap(),
    );
    assert!(
        ias <= 22.0 && gs <= 3.0,
        "{ias} kt through the air, {gs} over the ground"
    );

    // Night, from its preset: the sun at its lowest, the date and time
    // the menu's, and the picture dark.
    page::press(chrome, "KeyO")?;
    page::press(chrome, "Escape")?;
    page::pause_action(chrome, "row", "Time")?;
    page::pause_action(chrome, "preset", "night")?;
    let fields = chrome.evaluate(
        "(p => [p.fields.date,p.fields.time])(JSON.parse(document.body.dataset.pause))",
    )?;
    // That night's midnight is 08:10 UTC the next day.
    assert_eq!(
        fields,
        serde_json::json!(["2026-06-22", "08:10"]),
        "{fields}"
    );
    let night = page::number(
        chrome,
        "JSON.parse(document.body.dataset.pause).sun_elevation",
    )?;
    assert!(
        (night + (90.0 - 37.46 - 23.44)).abs() < 1.0,
        "the sun {night} degrees up at midnight"
    );
    eprintln!("night staged, waiting for noon exposure");
    let noon_ev = exposure(chrome)?;
    eprintln!("noon exposure {noon_ev}");
    page::pause_resume(chrome)?;
    // A new time is a new picture: the page says at once that it is not
    // settled, and settles again at the night's own exposure, the one a
    // page opened at that time settles at, not the noon's it was at.
    assert_eq!(
        chrome.evaluate("document.body.dataset.settled")?,
        serde_json::json!("false")
    );
    frames(chrome, 1)?;
    let utc = flight(chrome)?["utc"].as_f64().unwrap();
    assert!((utc - 1_782_115_800.0).abs() < 60.0, "the clock says {utc}");
    eprintln!("night applied, waiting for exposure");
    let night_ev = exposure(chrome)?;
    eprintln!("night exposure {night_ev}");
    let dark = brightness(chrome)?;
    // The exposure follows the light as an eye does, so night is not as
    // much darker on the screen as it is in lux; but it is darker.
    assert!(
        dark < 0.75 * day,
        "the picture is {dark} at night against {day} at noon"
    );
    // The wind is kept.
    assert!(text(chrome, "ias")?.parse::<f64>().unwrap() >= 15.0);
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    // A page opened at night, once this one has gone: the action says
    // what its pages hold of the GPU's memory side by side (`gpu_mib`).
    drop(page);
    let (_night_server, fresh) = &mut open(&format!(
        "still&probe={PROBE}&date=2026-06-22&time=08:10&lights=off"
    ))?;
    eprintln!("fresh night scene ready");
    let fresh_ev = exposure(fresh)?;
    assert!(
        night_ev < noon_ev - 5.0,
        "exposed at EV {night_ev} at night against {noon_ev} at noon"
    );
    assert!(
        (night_ev - fresh_ev).abs() < 0.05,
        "exposed at EV {night_ev} after the change, {fresh_ev} when opened at night"
    );
    let problems = gallery::problems(fresh);
    assert!(
        problems.is_empty(),
        "the page opened at night reported: {problems:#?}"
    );
    Ok(())
}
