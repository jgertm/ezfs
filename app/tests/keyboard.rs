//! Takes off in the real page from the keyboard, in the pinned headless
//! Chrome: the throttle key from the default start accelerates the
//! aircraft down the runway, and back stick lifts it off. The native
//! tests fly the flight model; this shows the page does.
//!
//! Keys are pressed through the DevTools protocol, as a keyboard would
//! press them, and what happens is read off the page: the control
//! positions from the body's `data-controls`, speed, altitude, heading
//! and engine speed from the instrument readouts.
//!
//! Chrome draws on the CPU, a frame in a good part of a second, and the
//! page gives the simulation at most a tenth of a second for each, so
//! the half minute of flight takes minutes.

use std::path::Path;
use std::time::{Duration, Instant};
use std::{env, io};

use browser::Chrome;

fn readout(chrome: &mut Chrome, id: &str) -> io::Result<f64> {
    let value = chrome.evaluate(&format!("document.getElementById('{id}').textContent"))?;
    Ok(value.as_str().and_then(|text| text.replace('+', "").parse().ok()).unwrap_or(f64::NAN))
}

fn warning(chrome: &mut Chrome) -> io::Result<String> {
    let value = chrome.evaluate("document.getElementById('warning').textContent")?;
    Ok(value.as_str().unwrap_or("").to_string())
}

fn control(chrome: &mut Chrome, name: &str) -> io::Result<f64> {
    let value = chrome.evaluate("JSON.parse(document.body.dataset.controls ?? '{}')")?;
    Ok(value[name].as_f64().unwrap_or(f64::NAN))
}

/// Lets the page draw one more frame.
fn frame(chrome: &mut Chrome) -> io::Result<()> {
    chrome.evaluate("new Promise(done => requestAnimationFrame(() => done(true)))").map(|_| ())
}

/// A pilot's feet, with keys for pedals: holds the key that turns the
/// nose towards `heading` (degrees), looking a few frames ahead at where
/// the nose is going, since a key is all or nothing. `before` is how far
/// off the nose was a frame ago; returns how far off it is now.
fn steer(chrome: &mut Chrome, heading: f64, before: f64) -> io::Result<f64> {
    let off = (readout(chrome, "hdg")? - heading + 540.0).rem_euclid(360.0) - 180.0;
    let ahead = off + 6.0 * (off - before);
    chrome.key("KeyE", ahead < -1.0)?;
    chrome.key("KeyQ", ahead > 1.0)?;
    Ok(off)
}

#[test]
fn the_keyboard_takes_off_from_the_default_start() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(320, 180, browser::Graphics::WebGpu, browser::Renderer::of_test()?)?;
    chrome.open(&format!("http://localhost:{}/?still", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", Duration::from_secs(900))?;
    let limit = Instant::now() + Duration::from_secs(1500);

    // Standing on the runway with the engine idling.
    chrome.wait_for("document.getElementById('rpm').textContent > 0", Duration::from_secs(300))?;
    let (field, runway) = (readout(chrome, "alt")?, readout(chrome, "hdg")?);
    assert!(readout(chrome, "ias")? < 3.0, "moving before the throttle is touched");
    assert!((400.0..1000.0).contains(&readout(chrome, "rpm")?), "idling at {} RPM", readout(chrome, "rpm")?);
    assert_eq!(readout(chrome, "flaps")?, 0.0);

    // A notch of flap, as for a short field: the lever moves at once and
    // the flaps follow.
    chrome.key("KeyX", true)?;
    chrome.key("KeyX", false)?;
    chrome.wait_for("JSON.parse(document.body.dataset.controls).flaps > 0.3", Duration::from_secs(300))?;

    // The throttle key held until it is wide open.
    chrome.key("KeyR", true)?;
    chrome.wait_for("JSON.parse(document.body.dataset.controls).throttle === 1", Duration::from_secs(600))?;
    chrome.key("KeyR", false)?;

    // Down the runway, steering with the rudder keys, to 55 knots.
    let mut fastest_rpm: f64 = 0.0;
    let mut off = 0.0;
    loop {
        assert!(Instant::now() < limit, "still at {} kt", readout(chrome, "ias")?);
        assert_eq!(warning(chrome)?, "", "on the runway");
        off = steer(chrome, runway, off)?;
        assert!(off.abs() < 20.0, "swerved {off} degrees off the runway");
        fastest_rpm = fastest_rpm.max(readout(chrome, "rpm")?);
        if readout(chrome, "ias")? >= 55.0 {
            break;
        }
        frame(chrome)?;
    }
    assert!(fastest_rpm > 2000.0, "the engine reached {fastest_rpm} RPM");
    assert!(readout(chrome, "alt")? < field + 20.0, "left the ground without the stick");
    assert!(readout(chrome, "flaps")? > 5.0, "the flaps did not come down");

    // Back stick: it rotates and leaves the ground. A key is all or
    // nothing and the stick follows it at a limited rate, so the pilot
    // taps: back while it is not yet climbing at 300 ft/min, forward if
    // it climbs at more than 700, and never far from the centre. Nobody
    // hauls a 172 off the runway with the stick on its stop.
    loop {
        assert!(Instant::now() < limit, "still on the runway at {} kt", readout(chrome, "ias")?);
        assert!(!warning(chrome)?.starts_with("CRASHED"), "crashed on take-off");
        off = steer(chrome, runway, off)?;
        if readout(chrome, "alt")? - field >= 50.0 {
            break;
        }
        let (climb, stick) = (readout(chrome, "vs")?, control(chrome, "pitch")?);
        chrome.key("KeyS", climb < 300.0 && stick < 0.2)?;
        chrome.key("KeyW", climb > 700.0 && stick > -0.2)?;
        frame(chrome)?;
    }
    assert!(readout(chrome, "vs")? > 0.0, "not climbing");
    assert!(readout(chrome, "ias")? > 40.0, "flying at {} kt", readout(chrome, "ias")?);
    for key in ["KeyS", "KeyW", "KeyE", "KeyQ"] {
        chrome.key(key, false)?;
    }

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
