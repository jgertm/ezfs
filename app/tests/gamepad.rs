//! Flies the real page with a gamepad, in the pinned headless Chrome.
//!
//! There is no pad on a build machine, so the page's
//! `navigator.getGamepads` is replaced with one that reports a pad made
//! up here: first one in the standard layout, then one that is not, which
//! the page's setup has to find the layout of. Everything after that
//! call is the simulator's own: reading the pad, the setup, the
//! bindings, the controls, the HUD.
//! The control positions are read from the body's `data-controls`.
//!
//! Chrome draws on the CPU, so the window is small and the test waits
//! for frames instead of counting time.

use std::path::Path;
use std::time::Duration;
use std::{env, io};

use browser::Chrome;

mod page;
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

const PATIENCE: Duration = Duration::from_secs(30);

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
    let chrome = &mut Chrome::launch(480, 270, browser::Renderer::of_test()?)?;
    // `still`: no frames are drawn while the terrain loads.
    chrome.open(&format!("http://localhost:{}/?still&{}", server.port, page::DAY))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;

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

    // Left stick flies, right stick looks, trigger yaws and bumper opens power.
    run(chrome, "push(1, 1); push(0, -1); push(2, 1); press(7, 1); press(5, 1)")?;
    chrome.wait_for(
        "(c => c.pitch === 1 && c.roll === -1 && c.yaw === 1 && c.throttle > 0.05)\
         (JSON.parse(document.body.dataset.controls ?? '{}'))",
        PATIENCE,
    )?;
    assert_ne!(text(chrome, "thr")?, "0");

    // Everything let go of: the stick centres, the throttle stays.
    run(chrome, "push(1, 0); push(0, 0); push(2, 0); press(7, 0); press(5, 0)")?;
    frames(chrome, 2)?;
    let left = controls(chrome)?;
    for axis in ["pitch", "roll", "yaw"] {
        assert_eq!(left[axis].as_f64(), Some(0.0), "{axis} in {left}");
    }
    let throttle = left["throttle"].as_f64().expect("a throttle");
    assert!(throttle > 0.05, "{left}");
    frames(chrome, 2)?;
    assert_eq!(controls(chrome)?["throttle"].as_f64(), Some(throttle));

    // The left bumper closes it again.
    run(chrome, "press(4, 1)")?;
    chrome.wait_for("JSON.parse(document.body.dataset.controls).throttle === 0", PATIENCE)?;
    run(chrome, "press(4, 0)")?;

    // The bottom button holds the brakes; the d-pad trims, up for nose down.
    run(chrome, "press(0, 1); press(12, 1)")?;
    chrome.wait_for("document.getElementById('brake').textContent === 'BRAKES'", PATIENCE)?;
    chrome.wait_for("JSON.parse(document.body.dataset.controls).trim < 0", PATIENCE)?;
    run(chrome, "press(0, 0); press(12, 0)")?;
    chrome.wait_for("document.getElementById('brake').textContent === ''", PATIENCE)?;

    the_right_stick_works_the_list(chrome)?;

    // Start pauses, once for as long as it is held, and again resumes.
    run(chrome, "press(9, 1)")?;
    chrome.wait_for("document.body.dataset.menu === 'Paused'", PATIENCE)?;
    frames(chrome, 3)?;
    assert_eq!(page::menu(chrome)?, "Paused");
    run(chrome, "press(9, 0)")?;
    frames(chrome, 2)?;
    assert_eq!(page::menu(chrome)?, "Paused");
    run(chrome, "press(9, 1)")?;
    chrome.wait_for("!document.body.dataset.menu", PATIENCE)?;
    run(chrome, "press(9, 0)")?;

    // Unplugged: gone from the HUD and from the help panel.
    run(chrome, "navigator.getGamepads = () => [null, null, null, null]")?;
    chrome.wait_for("document.getElementById('pad').textContent === ''", PATIENCE)?;
    assert_eq!(help_columns(chrome)?, 2);

    an_unknown_pad_is_set_up(chrome)?;

    // On a later visit the layout is still there, and `?pad` shows the
    // pad as the browser reports it.
    chrome.open(&format!("http://localhost:{}/?still&pad&{}", server.port, page::DAY))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    chrome.evaluate(ODD_PAD)?;
    run(chrome, "odd.axes[5] = 0.126; odd.buttons[7] = {pressed: true, touched: true, value: 1}")?;
    chrome.wait_for("document.getElementById('pad').textContent === 'Odd Pad · your layout'", PATIENCE)?;
    chrome.wait_for("document.getElementById('pad-raw').textContent.includes('7 (1.00)')", PATIENCE)?;
    let readout = text(chrome, "pad-raw")?;
    for part in [
        "pad 1: Odd Pad (Vendor: 1234 Product: abcd)",
        "mapping: \"\" · layout: set up here",
        "axes (10): 0:+0.00  1:+0.00  2:+0.00  3:-1.00  4:-1.00  5:+0.13  6:+0.00  7:+0.00  8:+0.00  9:+1.29",
        "buttons down, of 15: 7 (1.00)",
        "saved layout: {\"axes\":[{\"axis\":0,\"invert\":false},{\"axis\":1,\"invert\":true}",
    ] {
        assert!(readout.contains(part), "{part} is not in:\n{readout}");
    }

    // M and Backspace forget the layout, and the pad no longer flies.
    key(chrome, "KeyM")?;
    chrome.wait_for("document.getElementById('setup').textContent.includes('forgets the saved layout')", PATIENCE)?;
    key(chrome, "Backspace")?;
    chrome.wait_for("document.getElementById('pad').textContent.includes('layout unknown')", PATIENCE)?;
    assert_eq!(text(chrome, "setup")?, "");
    assert_eq!(chrome.evaluate(SAVED)?, Value::Null);

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}

/// A pad the browser does not report in the standard layout, in the
/// style of D-input: sticks on axes 0, 1, 2 and 5, with the left one's
/// second axis the other way up; analogue triggers on axes 3 and 4 that
/// rest at -1 and are buttons 8 and 9 too; the d-pad as a hat on axis 9,
/// with the values Chrome gives one.
const ODD_PAD: &str = "
    window.odd = {
        id: 'Odd Pad (Vendor: 1234 Product: abcd)',
        index: 1, connected: true, mapping: '', timestamp: 0,
        axes: [0, 0, 0, -1, -1, 0, 0, 0, 0, 9 / 7],
        buttons: Array.from({length: 15}, () => ({pressed: false, touched: false, value: 0})),
    };
    window.hold = (button, down) => {
        odd.buttons[button] = {pressed: down, touched: down, value: down ? 1 : 0};
    };
    navigator.getGamepads = () => [null, window.odd];
    true";

/// What the setup asks for, and how the odd pad answers: statements that
/// hold the control, and that let go of it.
const ANSWERS: &[(&str, &str, &str)] = &[
    ("Push the left stick to the right", "odd.axes[0] = 1", "odd.axes[0] = 0"),
    ("Pull the left stick back", "odd.axes[1] = -1", "odd.axes[1] = 0"),
    ("Push the right stick to the right", "odd.axes[2] = 1", "odd.axes[2] = 0"),
    ("Pull the right stick back", "odd.axes[5] = 1", "odd.axes[5] = 0"),
    ("Press the left trigger", "odd.axes[3] = 1; hold(8, true)", "odd.axes[3] = -1; hold(8, false)"),
    ("Press the right trigger", "odd.axes[4] = 1; hold(9, true)", "odd.axes[4] = -1; hold(9, false)"),
    ("Press the d-pad up", "odd.axes[9] = -1", "odd.axes[9] = 9 / 7"),
    ("Press the d-pad down", "odd.axes[9] = 1 / 7", "odd.axes[9] = 9 / 7"),
    ("Press the d-pad left", "odd.axes[9] = 5 / 7", "odd.axes[9] = 9 / 7"),
    ("Press the d-pad right", "odd.axes[9] = -3 / 7", "odd.axes[9] = 9 / 7"),
    ("Press the bottom face button", "hold(1, true)", "hold(1, false)"),
    ("Press the top face button", "hold(4, true)", "hold(4, false)"),
    ("Press the left face button", "hold(3, true)", "hold(3, false)"),
    ("Press start", "hold(11, true)", "hold(11, false)"),
    ("Press select", "hold(10, true)", "hold(10, false)"),
    ("Press the left shoulder button", "hold(6, true)", "hold(6, false)"),
    ("Press the right shoulder button", "hold(7, true)", "hold(7, false)"),
    ("Press the left stick in", "hold(13, true)", "hold(13, false)"),
    ("Press the right stick in", "hold(14, true)", "hold(14, false)"),
];

/// The odd pad's layout as the page has saved it, or null.
const SAVED: &str = "localStorage.getItem('ezfs.pad.v1:Odd Pad (Vendor: 1234 Product: abcd)')";

/// Presses and lets go of a key.
fn key(chrome: &mut Chrome, code: &str) -> io::Result<()> {
    run(
        chrome,
        &format!(
            "window.dispatchEvent(new KeyboardEvent('keydown', {{code: '{code}'}})); \
             window.dispatchEvent(new KeyboardEvent('keyup', {{code: '{code}'}}))"
        ),
    )
}

/// A pad of unknown layout does not fly; the page's setup finds its
/// layout by asking, and then it does.
fn an_unknown_pad_is_set_up(chrome: &mut Chrome) -> io::Result<()> {
    chrome.evaluate(ODD_PAD)?;
    chrome.wait_for(
        "document.getElementById('pad').textContent === 'Odd Pad: layout unknown · M sets it up'",
        PATIENCE,
    )?;
    // Stirred, it moves nothing and commands nothing.
    let before = controls(chrome)?;
    run(chrome, "odd.axes.fill(1); for (let b = 0; b < 15; b++) hold(b, true)")?;
    frames(chrome, 3)?;
    run(chrome, "odd.axes = [0, 0, 0, -1, -1, 0, 0, 0, 0, 9 / 7]; for (let b = 0; b < 15; b++) hold(b, false)")?;
    frames(chrome, 2)?;
    assert_eq!(controls(chrome)?, before);
    assert_eq!(text(chrome, "warning")?, "");
    assert_eq!(help_columns(chrome)?, 2);

    // The setup asks for each control the bindings use; the pad answers,
    // except for one that is skipped.
    key(chrome, "KeyM")?;
    chrome.wait_for("document.getElementById('setup').textContent.startsWith('Setting up Odd Pad · 1 of 20')", PATIENCE)?;
    let mut asked = 0;
    loop {
        let question = text(chrome, "setup")?;
        if question.is_empty() {
            break;
        }
        asked += 1;
        assert!(asked <= 20, "the setup does not end: {question}");
        if question.contains("Press the right face button") {
            key(chrome, "Enter")?;
        } else {
            let (_, hold, release) = ANSWERS
                .iter()
                .find(|(ask, _, _)| question.contains(ask))
                .unwrap_or_else(|| panic!("no answer to: {question}"));
            run(chrome, hold)?;
            frames(chrome, 2)?;
            run(chrome, release)?;
        }
        let next = format!("document.getElementById('setup').textContent !== {}", Value::from(question));
        chrome.wait_for(&next, PATIENCE)?;
    }
    assert_eq!(asked, 20);
    chrome.wait_for("document.getElementById('pad').textContent === 'Odd Pad · your layout'", PATIENCE)?;
    assert_eq!(help_columns(chrome)?, 3);
    assert_ne!(chrome.evaluate(SAVED)?, Value::Null);

    // And now it flies: stick back and left, the right trigger about
    // half way. Not at exactly 0, which is what a browser reports for
    // an axis it has not seen move, and is read as a trigger at rest.
    run(chrome, "odd.axes[1] = -1; odd.axes[0] = -1; odd.axes[4] = 0.1; hold(7, true)")?;
    chrome.wait_for(
        "(c => c.pitch === 1 && c.roll === -1 && c.yaw > 0.25 && c.yaw < 0.35 && c.throttle > 0.02)\
         (JSON.parse(document.body.dataset.controls))",
        PATIENCE,
    )?;
    // The trigger at its rest of -1 is let go of; its button is not the throttle.
    run(chrome, "odd.axes[1] = 0; odd.axes[0] = 0; odd.axes[4] = -1; hold(7, false)")?;
    frames(chrome, 2)?;
    let throttle = controls(chrome)?["throttle"].as_f64().expect("a throttle");
    frames(chrome, 2)?;
    let left = controls(chrome)?;
    assert_eq!(left["throttle"].as_f64(), Some(throttle));
    assert_eq!((left["pitch"].as_f64(), left["roll"].as_f64()), (Some(0.0), Some(0.0)));
    // The hat trims, up for nose down, and at rest does nothing; a button brakes.
    let trim = left["trim"].as_f64().expect("a trim");
    run(chrome, "odd.axes[9] = -1; hold(1, true)")?;
    chrome.wait_for(&format!("JSON.parse(document.body.dataset.controls).trim < {trim}"), PATIENCE)?;
    chrome.wait_for("document.getElementById('brake').textContent === 'BRAKES'", PATIENCE)?;
    run(chrome, "odd.axes[9] = 9 / 7; hold(1, false)")?;
    frames(chrome, 2)?;
    let trim = controls(chrome)?["trim"].as_f64();
    frames(chrome, 2)?;
    assert_eq!(controls(chrome)?["trim"].as_f64(), trim);
    // R3 recenters the camera and leaves the flight's trims alone.
    let roll_trim = controls(chrome)?["roll_trim"].as_f64();
    run(chrome, "hold(14, true)")?;
    frames(chrome, 2)?;
    assert_eq!(controls(chrome)?["roll_trim"].as_f64(), roll_trim);
    run(chrome, "hold(14, false)")?;
    // Start, where this pad has it, pauses.
    run(chrome, "hold(11, true)")?;
    chrome.wait_for("document.body.dataset.menu === 'Paused'", PATIENCE)?;
    run(chrome, "hold(11, false)")?;
    Ok(())
}

/// The Aircraft Actions list, opened by the left face button, worked by
/// the right stick while the left stick flies: the stick moves the row,
/// R3 applies it, and the view moves neither then nor after the list is
/// closed with the stick still over, until the stick is let go.
fn the_right_stick_works_the_list(chrome: &mut Chrome) -> io::Result<()> {
    let flight = |chrome: &mut Chrome| page::flight(chrome);
    // A tap: the list opens as the button comes up (held, the button
    // is the autopilot's).
    run(chrome, "press(2, 1)")?;
    frames(chrome, 2)?;
    run(chrome, "press(2, 0)")?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight).actions === true", PATIENCE)?;
    let view = flight(chrome)?["look"].clone();
    // The left stick held over: it flies the whole time.
    run(chrome, "push(0, -1)")?;
    chrome.wait_for("JSON.parse(document.body.dataset.controls).roll === -1", PATIENCE)?;
    // Down a row at a time to the fuel's, the stick pushed and let go.
    let fuel = "Fuel";
    for _ in 0..10 {
        let row = flight(chrome)?["actions_row"].as_str().expect("a row").to_owned();
        if row == fuel {
            break;
        }
        run(chrome, "push(3, 1)")?;
        chrome.wait_for(&format!("JSON.parse(document.body.dataset.flight).actions_row !== {row:?}"), PATIENCE)?;
        run(chrome, "push(3, 0)")?;
        frames(chrome, 2)?;
    }
    assert_eq!(flight(chrome)?["actions_row"].as_str(), Some(fuel));
    assert_eq!(controls(chrome)?["roll"].as_f64(), Some(-1.0));
    // R3 on it: the fuel off.
    assert_eq!(controls(chrome)?["cutoff"].as_bool(), Some(false));
    run(chrome, "press(11, 1)")?;
    chrome.wait_for("JSON.parse(document.body.dataset.controls).cutoff === true", PATIENCE)?;
    run(chrome, "press(11, 0)")?;
    // Right, on a switch: on, as it says.
    run(chrome, "push(2, 1)")?;
    chrome.wait_for("JSON.parse(document.body.dataset.controls).cutoff === false", PATIENCE)?;
    assert_eq!(flight(chrome)?["look"], view, "the view moved with the list open");
    // B closes it with the stick still over: the view waits.
    run(chrome, "press(1, 1)")?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight).actions === false", PATIENCE)?;
    run(chrome, "press(1, 0)")?;
    frames(chrome, 5)?;
    assert_eq!(flight(chrome)?["look"], view, "the view jumped as the list closed");
    // Let go and pushed again, it looks.
    run(chrome, "push(2, 0); push(0, 0)")?;
    frames(chrome, 2)?;
    run(chrome, "push(2, 1)")?;
    chrome.wait_for(&format!("JSON.parse(document.body.dataset.flight).look[0] > {}", view[0]), PATIENCE)?;
    run(chrome, "push(2, 0)")?;
    frames(chrome, 2)?;
    Ok(())
}
