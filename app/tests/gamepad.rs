//! Flies the real page with a gamepad, in the pinned headless Chrome.
//!
//! There is no pad on a build machine, so the page's
//! `navigator.getGamepads` is replaced with one that reports a pad made
//! up here, in the standard layout. Everything after that call is the
//! simulator's own: reading the pad, the bindings, the controls, the HUD.
//! The control positions are read from the body's `data-controls`.
//!
//! Chrome draws on the CPU, so the window is small and the test waits
//! for frames instead of counting time.

use std::path::Path;
use std::time::Duration;
use std::{env, io};

use browser::Chrome;
use serde_json::Value;

/// A pad at rest, and a `getGamepads` that reports it and three empty slots.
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

const PATIENCE: Duration = Duration::from_secs(300);

/// Runs statements in the page.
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

fn controls(chrome: &mut Chrome) -> io::Result<Value> {
    chrome.evaluate("JSON.parse(document.body.dataset.controls ?? '{}')")
}

fn text(chrome: &mut Chrome, id: &str) -> io::Result<String> {
    let value = chrome.evaluate(&format!("document.getElementById('{id}').textContent"))?;
    Ok(value.as_str().unwrap_or("").to_string())
}

/// How many cells the first row of the help panel has.
fn help_columns(chrome: &mut Chrome) -> io::Result<Value> {
    chrome.evaluate("document.querySelector('#help-rows tr')?.children.length ?? 0")
}

#[test]
fn a_gamepad_flies_the_page() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    // The test runs in its runfiles, where the site lies as the page asks for it.
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(480, 270, browser::Graphics::WebGpu)?;
    // `still`: no frames are drawn while the terrain loads.
    chrome.open(&format!("http://localhost:{}/?still", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", Duration::from_secs(900))?;

    // Without a pad: the keys alone in the help panel, no pad named.
    frames(chrome, 1)?;
    assert_eq!(help_columns(chrome)?, 2);
    assert_eq!(text(chrome, "pad")?, "");

    // A pad appears: named on the HUD, and its controls in the help panel.
    chrome.evaluate(FAKE_PAD)?;
    chrome.wait_for("document.getElementById('pad').textContent === 'Fake Pad'", PATIENCE)?;
    assert_eq!(help_columns(chrome)?, 3);
    let help = text(chrome, "help-rows")?;
    assert!(help.contains("left stick") && help.contains("R2 L2"), "{help}");

    // Stick back and to the left, right stick to the right, right trigger
    // held: the stick's position is the control's, the throttle opens.
    run(chrome, "push(1, 1); push(0, -1); push(2, 1); press(7, 1)")?;
    chrome.wait_for(
        "(c => c.pitch === 1 && c.roll === -1 && c.yaw === 1 && c.throttle > 0.05)\
         (JSON.parse(document.body.dataset.controls ?? '{}'))",
        PATIENCE,
    )?;
    assert_ne!(text(chrome, "thr")?, "0");

    // Everything let go of: the stick centres, the throttle stays.
    run(chrome, "push(1, 0); push(0, 0); push(2, 0); press(7, 0)")?;
    frames(chrome, 2)?;
    let left = controls(chrome)?;
    for axis in ["pitch", "roll", "yaw"] {
        assert_eq!(left[axis].as_f64(), Some(0.0), "{axis} in {left}");
    }
    let throttle = left["throttle"].as_f64().expect("a throttle");
    assert!(throttle > 0.05, "{left}");
    frames(chrome, 2)?;
    assert_eq!(controls(chrome)?["throttle"].as_f64(), Some(throttle));

    // The left trigger closes it again, a digital one as well.
    run(chrome, "press(6, 1)")?;
    chrome.wait_for("JSON.parse(document.body.dataset.controls).throttle === 0", PATIENCE)?;
    run(chrome, "press(6, 0)")?;

    // The bottom button holds the brakes; the d-pad trims, up for nose down.
    run(chrome, "press(0, 1); press(12, 1)")?;
    chrome.wait_for("document.getElementById('brake').textContent === 'BRAKES'", PATIENCE)?;
    chrome.wait_for("JSON.parse(document.body.dataset.controls).trim < 0", PATIENCE)?;
    run(chrome, "press(0, 0); press(12, 0)")?;
    chrome.wait_for("document.getElementById('brake').textContent === ''", PATIENCE)?;

    // Start pauses, once for as long as it is held, and again resumes.
    run(chrome, "press(9, 1)")?;
    chrome.wait_for("document.getElementById('warning').textContent === 'PAUSED'", PATIENCE)?;
    frames(chrome, 3)?;
    assert_eq!(text(chrome, "warning")?, "PAUSED");
    run(chrome, "press(9, 0)")?;
    frames(chrome, 2)?;
    assert_eq!(text(chrome, "warning")?, "PAUSED");
    run(chrome, "press(9, 1)")?;
    chrome.wait_for("document.getElementById('warning').textContent === ''", PATIENCE)?;
    run(chrome, "press(9, 0)")?;

    // A layout the browser does not know is guessed, and said to be.
    run(chrome, "fake.mapping = ''")?;
    chrome.wait_for(
        "document.getElementById('pad').textContent === 'Fake Pad · layout guessed'",
        PATIENCE,
    )?;

    // Unplugged: gone from the HUD and from the help panel.
    run(chrome, "navigator.getGamepads = () => [null, null, null, null]")?;
    chrome.wait_for("document.getElementById('pad').textContent === ''", PATIENCE)?;
    assert_eq!(help_columns(chrome)?, 2);

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
