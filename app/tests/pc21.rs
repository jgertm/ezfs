//! The Pilatus PC-21 in the real page, in the pinned headless Chrome:
//! chosen with `aircraft=pc21`, it stands on its wheels with the gear
//! shown down; from the keyboard it takes off on its turboprop, the gear
//! comes up with U (and only once it has left the ground), and it climbs
//! away.
//!
//! As the keyboard test, what happens is read off the page: controls
//! from the body's `data-controls`, the rest from the instrument
//! readouts. Under the software renderer Chrome draws on the CPU, so the
//! minute of flight takes minutes; on a GPU it runs in real time.

use std::path::Path;
use std::time::{Duration, Instant};
use std::{env, io};

use browser::Chrome;

fn readout(chrome: &mut Chrome, id: &str) -> io::Result<f64> {
    let value = chrome.evaluate(&format!("document.getElementById('{id}').textContent"))?;
    Ok(value.as_str().and_then(|text| text.replace('+', "").parse().ok()).unwrap_or(f64::NAN))
}

fn text(chrome: &mut Chrome, id: &str) -> io::Result<String> {
    let value = chrome.evaluate(&format!("document.getElementById('{id}').textContent"))?;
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

fn press(chrome: &mut Chrome, code: &str) -> io::Result<()> {
    chrome.key(code, true)?;
    chrome.key(code, false)
}

/// The simulation's clock, s.
fn clock(chrome: &mut Chrome) -> io::Result<f64> {
    let value = chrome.evaluate("JSON.parse(document.body.dataset.flight ?? '{}').utc")?;
    Ok(value.as_f64().unwrap_or(f64::NAN))
}

/// The true heading, degrees, to a hundredth: the instrument's whole
/// degrees are too coarse to tell how fast the nose is turning when the
/// test looks every few hundredths of a second, as it does on a GPU.
fn heading_now(chrome: &mut Chrome) -> io::Result<f64> {
    let value = chrome.evaluate("JSON.parse(document.body.dataset.flight ?? '{}').heading")?;
    Ok(value.as_f64().unwrap_or(f64::NAN))
}

/// How far off `heading` the nose was, and when.
#[derive(Clone, Copy)]
struct Off {
    degrees: f64,
    at: f64,
}

/// How far ahead of where the nose is the pilot looks, seconds of the
/// simulation: ten frames at the most the page gives a frame. In the
/// simulation's time and not in frames, as in the keyboard test, since
/// on a GPU there are many frames to each of the test's looks.
const LOOK_AHEAD: f64 = 1.0;

/// Rudder keys towards `heading`, looking `LOOK_AHEAD` ahead.
fn steer(chrome: &mut Chrome, heading: f64, before: Off) -> io::Result<Off> {
    let at = clock(chrome)?;
    let degrees = (heading_now(chrome)? - heading + 540.0).rem_euclid(360.0) - 180.0;
    let rate = if at > before.at { (degrees - before.degrees) / (at - before.at) } else { 0.0 };
    let ahead = degrees + LOOK_AHEAD * rate;
    chrome.key("KeyE", ahead < -1.0)?;
    chrome.key("KeyQ", ahead > 1.0)?;
    Ok(Off { degrees, at })
}

#[test]
fn the_pc21_takes_off_raises_its_gear_and_climbs() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(320, 180, browser::Graphics::WebGpu, browser::Renderer::of_test()?)?;
    chrome.open(&format!("http://localhost:{}/?still&stepped&aircraft=pc21", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", Duration::from_secs(900))?;
    let limit = Instant::now() + Duration::from_secs(2400);
    let flight = chrome.evaluate("JSON.parse(document.body.dataset.flight).aircraft")?;
    assert_eq!(flight, "Pilatus PC-21");

    // On its wheels, the gear down, the engine idling.
    until(chrome, "document.getElementById('rpm').textContent > 0", 600)?;
    let (field, runway) = (readout(chrome, "alt")?, heading_now(chrome)?);
    assert!(readout(chrome, "ias")? < 3.0, "moving before the throttle is touched");
    assert_eq!(text(chrome, "gear")?, "DOWN");
    assert_eq!(text(chrome, "warning")?, "");
    eprintln!("standing at {field} ft, gear down");

    // The gear lever up on the ground does nothing: weight on the wheels.
    press(chrome, "KeyU")?;
    for _ in 0..10 {
        frame(chrome)?;
    }
    assert_eq!(control(chrome, "gear")?, 1.0);
    assert_eq!(text(chrome, "gear")?, "DOWN", "the gear came up on the ground");
    press(chrome, "KeyU")?;

    // Power set in two stages, as on a turboprop: half to 40 knots, where
    // the rudder starts to bite, then full; down the runway to 100 knots.
    let mut off = Off { degrees: 0.0, at: clock(chrome)? };
    loop {
        assert!(Instant::now() < limit, "still at {} kt", readout(chrome, "ias")?);
        assert_eq!(text(chrome, "warning")?, "", "on the runway");
        off = steer(chrome, runway, off)?;
        assert!(off.degrees.abs() < 20.0, "swerved {} degrees off the runway", off.degrees);
        let ias = readout(chrome, "ias")?;
        if ias >= 100.0 {
            break;
        }
        let wanted = if ias < 40.0 { 0.5 } else { 1.0 };
        let short = control(chrome, "throttle")? < wanted;
        chrome.key("KeyR", short)?;
        frame(chrome)?;
    }
    chrome.key("KeyR", true)?;
    until(chrome, "JSON.parse(document.body.dataset.controls).throttle === 1", 600)?;
    chrome.key("KeyR", false)?;
    eprintln!("100 knots after {:?}", Instant::now() - (limit - Duration::from_secs(2400)));
    assert_eq!(control(chrome, "throttle")?, 1.0);
    assert!(readout(chrome, "rpm")? > 1900.0, "the propeller at {} RPM", readout(chrome, "rpm")?);

    // Rotate and climb, tapping the stick as in the keyboard test; the
    // gear up once 100 ft up and climbing.
    let mut raised = false;
    loop {
        assert!(Instant::now() < limit, "at {} ft", readout(chrome, "alt")? - field);
        assert!(!text(chrome, "warning")?.starts_with("CRASHED"), "crashed");
        off = steer(chrome, runway, off)?;
        let (height, climb, stick) = (readout(chrome, "alt")? - field, readout(chrome, "vs")?, control(chrome, "pitch")?);
        if !raised && height > 100.0 && climb > 500.0 {
            press(chrome, "KeyU")?;
            raised = true;
            eprintln!("gear up at {height} ft, climbing at {climb} ft/min");
        }
        if raised && text(chrome, "gear")? == "UP" && height > 500.0 {
            break;
        }
        chrome.key("KeyS", climb < 1500.0 && stick < 0.3)?;
        chrome.key("KeyW", climb > 3000.0 && stick > -0.3)?;
        frame(chrome)?;
    }
    assert!(readout(chrome, "vs")? > 0.0, "not climbing");
    assert!(readout(chrome, "ias")? > 110.0, "flying at {} kt", readout(chrome, "ias")?);
    for key in ["KeyS", "KeyW", "KeyE", "KeyQ"] {
        chrome.key(key, false)?;
    }
    // A picture of it, for whoever looks at the test's outputs.
    if let Ok(dir) = env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&dir).join("pc21_climbing.png"), chrome.screenshot()?)?;
    }

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
