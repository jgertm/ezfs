//! The autopilot engaged and disconnected on the real page, in the
//! pinned headless Chrome, on a phone in the air: by a long press of the
//! touch controls' Actions key, its key on the keyboard, and a long press
//! of a made-up pad's Actions button (the left face button); a short
//! press of either opens the list instead, and never both. The page
//! publishes the autopilot in `data-flight` (`autopilot`, and
//! `autopilot_amber` for its annunciation amber).

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use serde_json::{Value, json};

mod page;

/// A 4.7-inch phone in landscape, CSS pixels.
const PHONE: (u32, u32) = (667, 375);

/// A pad at rest, and a `getGamepads` that reports it.
const FAKE_PAD: &str = "
    window.fake = {
        id: 'Fake Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)',
        index: 0, connected: true, mapping: 'standard', timestamp: 0,
        axes: [0, 0, 0, 0],
        buttons: Array.from({length: 17}, () => ({pressed: false, touched: false, value: 0})),
    };
    window.press = (button, value) => {
        fake.buttons[button] = {pressed: value > 0, touched: value > 0, value};
        fake.timestamp = performance.now();
    };
    window.push = (axis, value) => {
        fake.axes[axis] = value;
        fake.timestamp = performance.now();
    };
    navigator.getGamepads = () => [window.fake, null, null, null];
    true";

fn flight(chrome: &mut Chrome) -> io::Result<Value> {
    page::flight(chrome)
}

fn run(chrome: &mut Chrome, statements: &str) -> io::Result<()> {
    chrome.evaluate(&format!("{statements}; true")).map(|_| ())
}

/// Lets the page draw `count` more frames.
fn frames(chrome: &mut Chrome, count: u32) -> io::Result<()> {
    let wait = "new Promise(done => { \
        const step = left => left ? requestAnimationFrame(() => step(left - 1)) : done(true); \
        step(COUNT); })";
    chrome.evaluate(&wait.replace("COUNT", &count.to_string())).map(|_| ())
}

/// Waits for the flight to say `what` (a JavaScript expression of `f`,
/// the flight).
fn until(chrome: &mut Chrome, what: &str) -> io::Result<()> {
    chrome.wait_for(&format!("(f => {what})(JSON.parse(document.body.dataset.flight ?? '{{}}'))"), chrome.patience()).map(|_| ())
}

/// A thumb on the screen, by id.
fn touch(chrome: &mut Chrome, kind: &str, down: &BTreeMap<u32, (f64, f64)>) -> io::Result<()> {
    let points: Vec<Value> = down.iter().map(|(&id, &(x, y))| json!({"id": id, "x": x, "y": y})).collect();
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": kind, "touchPoints": points})).map(|_| ())
}

/// The middle of the right side's Actions key.
fn actions_key(chrome: &mut Chrome) -> io::Result<(f64, f64)> {
    let selector = "#touch .tc[data-side=right][data-control=actions]";
    let shown = format!("(() => {{ const e = document.querySelector({selector:?}); return !!e && !e.hidden && !e.hasAttribute('data-unplaced'); }})()");
    chrome.wait_for(&shown, Duration::from_secs(5))?;
    let r = chrome.evaluate(&format!("(r => [r.x + r.width / 2, r.y + r.height / 2])(document.querySelector({selector:?}).getBoundingClientRect())"))?;
    Ok((r[0].as_f64().unwrap_or(f64::NAN), r[1].as_f64().unwrap_or(f64::NAN)))
}

/// Holds a thumb on the Actions key for `frames_held` frames and lifts it.
fn hold_actions(chrome: &mut Chrome, frames_held: u32) -> io::Result<()> {
    let point = actions_key(chrome)?;
    touch(chrome, "touchStart", &BTreeMap::from([(1, point)]))?;
    frames(chrome, frames_held)?;
    touch(chrome, "touchEnd", &BTreeMap::new())
}

#[test]
fn a_long_press_engages_it_on_touch_keys_and_a_pad() -> io::Result<()> {
    let query = format!("agl=900&speed=60&heading=310&{}&{}", page::DAY, page::SCALE);
    page::fixed(&query);
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(PHONE.0, PHONE.1, browser::Renderer::of_test()?)?;
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": PHONE.0, "height": PHONE.1, "deviceScaleFactor": 1, "mobile": true,
            "screenWidth": PHONE.0, "screenHeight": PHONE.1,
            "screenOrientation": {"type": "landscapePrimary", "angle": 90},
        }),
    )?;
    chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    until(chrome, "f.autopilot === false && f.actions === false")?;

    // Touch: a tap on the Actions key opens the list, and another
    // closes it; the autopilot stays off.
    hold_actions(chrome, 2)?;
    until(chrome, "f.actions === true")?;
    assert_eq!(flight(chrome)?["autopilot"], false, "a tap engaged it");
    hold_actions(chrome, 2)?;
    until(chrome, "f.actions === false")?;
    // Held: it engages while the thumb is still down, and the list never
    // opens, then or as the thumb lifts.
    let point = actions_key(chrome)?;
    touch(chrome, "touchStart", &BTreeMap::from([(1, point)]))?;
    for _ in 0..200 {
        let f = flight(chrome)?;
        assert_eq!(f["actions"], false, "the list opened on a long press");
        if f["autopilot"] == true {
            break;
        }
        frames(chrome, 1)?;
    }
    assert_eq!(flight(chrome)?["autopilot"], true, "a long press did not engage it");
    touch(chrome, "touchEnd", &BTreeMap::new())?;
    frames(chrome, 5)?;
    let f = flight(chrome)?;
    assert_eq!((f["autopilot"].clone(), f["actions"].clone()), (json!(true), json!(false)));
    // Full throttle, as the POWER slider shows.
    chrome.wait_for("JSON.parse(document.body.dataset.controls).throttle === 1", chrome.patience())?;
    // Held again: off, amber for a moment.
    hold_actions(chrome, 60)?;
    until(chrome, "f.autopilot === false && f.autopilot_amber === true && f.actions === false")?;

    // The keyboard: its key toggles it at once.
    chrome.key("Backslash", true)?;
    chrome.key("Backslash", false)?;
    until(chrome, "f.autopilot === true")?;
    chrome.key("Backslash", true)?;
    chrome.key("Backslash", false)?;
    until(chrome, "f.autopilot === false")?;

    // A pad: a tap of X opens the list as X comes up, held it engages.
    chrome.evaluate(FAKE_PAD)?;
    run(chrome, "press(0, 1)")?;
    frames(chrome, 2)?;
    run(chrome, "press(0, 0)")?;
    frames(chrome, 2)?;
    run(chrome, "press(2, 1)")?;
    frames(chrome, 2)?;
    assert_eq!(flight(chrome)?["actions"], false, "the list opened before X came up");
    run(chrome, "press(2, 0)")?;
    until(chrome, "f.actions === true && f.autopilot === false")?;
    run(chrome, "press(2, 1)")?;
    frames(chrome, 2)?;
    run(chrome, "press(2, 0)")?;
    until(chrome, "f.actions === false")?;
    run(chrome, "press(2, 1)")?;
    until(chrome, "f.autopilot === true")?;
    assert_eq!(flight(chrome)?["actions"], false, "the list opened on a long press");
    run(chrome, "press(2, 0)")?;
    frames(chrome, 5)?;
    assert_eq!(flight(chrome)?["actions"], false, "the list opened as X came up");
    // The left stick past its deadzone disconnects it.
    run(chrome, "push(0, 0.5)")?;
    until(chrome, "f.autopilot === false && f.autopilot_amber === true")?;
    run(chrome, "push(0, 0)")?;

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
