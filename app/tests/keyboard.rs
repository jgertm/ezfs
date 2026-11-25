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
//! Under the software renderer Chrome draws a frame in a good part of a
//! second, and the page gives the simulation at most a tenth of a second
//! for each, so the half minute of flight takes minutes; on a GPU it
//! runs in real time, many frames to each of the test's looks at the
//! page. So the test reckons in the simulation's time, the page's
//! `data-flight` clock, not in frames.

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

/// Has the page fly one more step, a tenth of a second, and waits for it
/// to have drawn it. The page is opened with `stepped`, so the
/// simulation moves only when asked: every look the test takes at the
/// page is then one step apart, whatever draws it and however busy the
/// machine is.
fn frame(chrome: &mut Chrome) -> io::Result<()> {
    chrome
        .evaluate(
            "new Promise(done => { document.body.dataset.steps = '1'; \
             const wait = () => document.body.dataset.steps === '0' ? done(true) : requestAnimationFrame(wait); \
             requestAnimationFrame(wait); })",
        )
        .map(|_| ())
}

/// Steps the flight until `expression` holds, for at most `steps`.
fn until(chrome: &mut Chrome, expression: &str, steps: usize) -> io::Result<()> {
    for _ in 0..steps {
        let value = chrome.evaluate(expression)?;
        if value.as_bool() == Some(true) {
            return Ok(());
        }
        frame(chrome)?;
    }
    Err(io::Error::other(format!("{expression} still not true after {steps} steps")))
}

/// The simulation's clock, s.
fn clock(chrome: &mut Chrome) -> io::Result<f64> {
    let value = chrome.evaluate("JSON.parse(document.body.dataset.flight ?? '{}').utc")?;
    Ok(value.as_f64().unwrap_or(f64::NAN))
}

/// How far off `heading` the nose was, and when.
#[derive(Clone, Copy)]
struct Off {
    degrees: f64,
    at: f64,
}

/// How far ahead of where the nose is the pilot looks, seconds of the
/// simulation: six frames at the most the page gives a frame.
const LOOK_AHEAD: f64 = 0.6;

/// A pilot's feet, with keys for pedals: holds the key that turns the
/// nose towards `heading` (degrees), looking `LOOK_AHEAD` ahead at where
/// the nose is going, since a key is all or nothing. `before` is how far
/// off the nose was at the last look; returns how far off it is now.
fn steer(chrome: &mut Chrome, heading: f64, before: Off) -> io::Result<Off> {
    let at = clock(chrome)?;
    let degrees = (readout(chrome, "hdg")? - heading + 540.0).rem_euclid(360.0) - 180.0;
    let rate = if at > before.at { (degrees - before.degrees) / (at - before.at) } else { 0.0 };
    let ahead = degrees + LOOK_AHEAD * rate;
    chrome.key("KeyE", ahead < -1.0)?;
    chrome.key("KeyQ", ahead > 1.0)?;
    Ok(Off { degrees, at })
}

#[test]
fn the_keyboard_takes_off_from_the_default_start() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(320, 180, browser::Graphics::WebGpu, browser::Renderer::of_test()?)?;
    chrome.open(&format!("http://localhost:{}/?still&stepped", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", Duration::from_secs(900))?;
    let limit = Instant::now() + Duration::from_secs(1500);

    // Standing on the runway with the engine idling.
    until(chrome, "document.getElementById('rpm').textContent > 0", 600)?;
    let (field, runway) = (readout(chrome, "alt")?, readout(chrome, "hdg")?);
    assert!(readout(chrome, "ias")? < 3.0, "moving before the throttle is touched");
    assert!((400.0..1000.0).contains(&readout(chrome, "rpm")?), "idling at {} RPM", readout(chrome, "rpm")?);
    assert_eq!(readout(chrome, "flaps")?, 0.0);

    // A notch of flap, as for a short field: the lever moves at once and
    // the flaps follow.
    chrome.key("KeyX", true)?;
    chrome.key("KeyX", false)?;
    until(chrome, "JSON.parse(document.body.dataset.controls).flaps > 0.3", 600)?;

    // The throttle key held until it is wide open.
    chrome.key("KeyR", true)?;
    until(chrome, "JSON.parse(document.body.dataset.controls).throttle === 1", 600)?;
    chrome.key("KeyR", false)?;

    // Down the runway, steering with the rudder keys, to 55 knots.
    let mut fastest_rpm: f64 = 0.0;
    let mut off = Off { degrees: 0.0, at: clock(chrome)? };
    loop {
        assert!(Instant::now() < limit, "still at {} kt", readout(chrome, "ias")?);
        assert_eq!(warning(chrome)?, "", "on the runway");
        off = steer(chrome, runway, off)?;
        assert!(off.degrees.abs() < 20.0, "swerved {} degrees off the runway", off.degrees);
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
