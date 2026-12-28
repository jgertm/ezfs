//! The shipped page in a browser, once: what only a browser can show of
//! the wiring between it and the simulator. A key, a touch, a gamepad
//! and a click each reach the simulator through the page's own
//! listeners; a link opens a tab; a setting applied is written to the
//! address; a reload starts from that address; the browser's storage
//! keeps a pad's layout; and a click
//! on the picture locks the pointer.
//!
//! What the simulator does with each of these is tested without a
//! browser (`headless_*.rs`). A browser test: the listeners, the
//! Gamepad API, `window.open`, the history, local storage and the
//! pointer lock are the browser's.

mod page;

use std::io;

use page::{flight, focus_row, frames, menu, pause, press};
use serde_json::{Value, json};

const PAD: &str = "
    window.fake = {
        id: 'remapped', index: 0, connected: true, mapping: '', timestamp: 1,
        axes: [0, 0, 0, 0],
        buttons: Array.from({length: 17}, () => ({pressed: false, touched: false, value: 0})),
    };
    window.hold = (button, value) => {
        fake.buttons[button] = {pressed: value > 0, touched: value > 0, value};
        fake.timestamp++;
    };
    navigator.getGamepads = () => [window.fake, null, null, null];
    true";

/// A layout as the page keeps one: Start on button 8, the rest as the
/// standard layout has them.
const LAYOUT: &str = "(() => {
    const buttons = Array.from({length: 17}, (_, i) => ({Button: i}));
    buttons[9] = {Button: 8};
    localStorage.setItem('ezfs.pad.v1:remapped', JSON.stringify({axes: [], buttons}));
    return true;
})()";

#[test]
fn the_page_takes_keys_touch_a_pad_and_clicks_and_keeps_its_address() -> io::Result<()> {
    let query = format!("offer&wind=0,0&{}&{}", page::SCALE, page::DAY);
    let (server, mut chrome) = page::open(&query)?;
    let c = &mut chrome;
    let patience = c.patience();

    // The credit OpenStreetMap's licence prescribes stands on the page
    // before anything is touched.
    let notice = c.evaluate("document.querySelector('#credits-notices a[href=\"https://www.openstreetmap.org/copyright\"]')?.textContent")?;
    assert_eq!(notice, "© OpenStreetMap contributors");
    let history = c.evaluate("history.length")?;

    // The tutorial is not completed: its prompt shows.
    c.wait_for("JSON.parse(document.body.dataset.tutorial ?? '{}').offer === true", patience)?;

    // A key: the flap lever.
    press(c, "KeyX")?;
    c.wait_for("JSON.parse(document.body.dataset.controls).flaps > 0.5", patience)?;

    // A touch: the touch controls show.
    c.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    for (kind, points) in [("touchStart", json!([{"id": 9, "x": 320, "y": 40}])), ("touchEnd", json!([]))] {
        c.devtools("Input.dispatchTouchEvent", json!({"type": kind, "touchPoints": points}))?;
    }
    c.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", patience)?;
    c.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": false}))?;

    // A gamepad, by a layout kept in the browser's storage: its Start,
    // where that layout has it, opens the menu, and the touch controls go.
    c.evaluate(LAYOUT)?;
    c.evaluate(PAD)?;
    frames(c, 2)?;
    c.evaluate("hold(8, 1)")?;
    c.wait_for("document.body.dataset.menu === 'Paused'", patience)?;
    c.wait_for("document.getElementById('pad').textContent.includes('your layout')", patience)?;
    c.evaluate("hold(8, 0)")?;
    // A trigger half pulled reads as half, on the Gamepad screen.
    focus_row(c, "Controls")?;
    press(c, "Enter")?;
    focus_row(c, "Gamepad")?;
    press(c, "Enter")?;
    c.wait_for("document.body.dataset.menu === 'Gamepad'", patience)?;
    c.evaluate("hold(7, 0.5)")?;
    c.wait_for("JSON.parse(document.body.dataset.readout ?? '{}').pad?.triggers?.[1]?.raw === 0.5", patience)?;
    c.evaluate("hold(7, 0)")?;
    press(c, "Escape")?;
    press(c, "Escape")?;
    c.wait_for("document.body.dataset.menu === 'Paused'", patience)?;
    c.wait_for("JSON.parse(document.body.dataset.touch).shown === false", patience)?;

    // A link: a tab of its own, the flight staying in this one.
    c.evaluate("window.opened = []; window.open = (url, target) => { opened.push([url, target]); return null }; true")?;
    focus_row(c, "About")?;
    press(c, "Enter")?;
    frames(c, 2)?;
    assert_eq!(c.evaluate("opened")?, json!([["/about/", "_blank"]]));
    assert_eq!(menu(c)?, "Paused");

    // A click: the crumb at the upper left goes back.
    focus_row(c, "Time")?;
    press(c, "Enter")?;
    c.wait_for("document.body.dataset.menu === 'Time'", patience)?;
    c.click(20.0, 20.0)?;
    c.wait_for("document.body.dataset.menu === 'Paused'", patience)?;

    // The mouse on the menu's map: the wheel, which the browser does not get,
    // a drag, and a click. What they do is headless_teleport.rs's; that the
    // page's events come to it only a browser can say.
    let [x, y] = [470.0, 200.0];
    c.evaluate("addEventListener('wheel', e => window.kept = e.defaultPrevented); true")?;
    let mouse = |c: &mut browser::Chrome, kind: &str, x: f64, more: Value| {
        let mut event = json!({"type": kind, "x": x, "y": y});
        event.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        c.devtools("Input.dispatchMouseEvent", event)
    };
    let held = json!({"button": "left", "buttons": 1, "clickCount": 1});
    mouse(c, "mouseMoved", x, json!({}))?;
    mouse(c, "mouseWheel", x, json!({"deltaX": 0, "deltaY": -200}))?;
    c.wait_for("JSON.parse(document.body.dataset.map ?? '{}').width_nm < 19 && window.kept === true", patience)?;
    let zoomed = c.evaluate("document.body.dataset.map")?;
    mouse(c, "mousePressed", x, held.clone())?;
    mouse(c, "mouseMoved", x + 40.0, held.clone())?;
    mouse(c, "mouseReleased", x + 40.0, held)?;
    c.wait_for(&format!("document.body.dataset.map !== {zoomed} && JSON.parse(document.body.dataset.map).marker === null"), patience)?;
    c.click(x, y)?;
    c.wait_for("JSON.parse(document.body.dataset.map).marker !== null", patience)?;
    press(c, "Escape")?;

    // A setting applied: the address says it, with no reload.
    let before = c.evaluate("location.search")?;
    let clock = flight(c)?["utc"].as_f64().expect("a clock");
    focus_row(c, "Time")?;
    press(c, "Enter")?;
    focus_row(c, "Noon")?;
    press(c, "Enter")?;
    press(c, "Escape")?;
    assert_eq!(pause(c)?["rows"][0], "Apply changes and resume");
    focus_row(c, "Apply changes and resume")?;
    press(c, "Enter")?;
    c.wait_for("!document.body.dataset.menu", patience)?;
    let address = c.evaluate("location.search")?;
    assert_ne!(address, before);
    assert_eq!(c.evaluate("history.length")?, history, "a step in the browser's history");
    // The flight takes the new time in the frame after the menu closes.
    c.wait_for(&format!("Math.abs(JSON.parse(document.body.dataset.flight).utc - {clock}) > 600"), patience)?;
    let utc = flight(c)?["utc"].as_f64().expect("a clock");

    // A reload: the page starts from its address, at the time set. An
    // address that says when it is has no prompt, completed or not.
    let href = c.evaluate("location.href")?;
    c.open(href.as_str().expect("an address"))?;
    c.wait_for("document.body?.dataset.settled === 'true'", patience)?;
    assert_eq!(c.evaluate("location.search")?, address);
    let again = flight(c)?["utc"].as_f64().expect("a clock");
    assert!((again - utc).abs() < 600.0, "the clock at {again}, set to {utc}");
    frames(c, 5)?;
    assert_eq!(c.evaluate("document.body.dataset.tutorial ?? null")?, Value::Null);

    // A click on the picture: the browser locks the pointer to it, and
    // Escape lets it go.
    c.click(320.0, 240.0)?;
    c.wait_for("document.pointerLockElement?.id === 'view' && JSON.parse(document.body.dataset.mouse ?? '{}').captured === true", patience)?;
    press(c, "Escape")?;
    c.wait_for("document.pointerLockElement === null && JSON.parse(document.body.dataset.mouse).captured === false", patience)?;
    assert_eq!(menu(c)?, "");

    // What every browser engine passes (engines.rs): the picture, the
    // flight, the pause menu, and a console with no error.
    page::starts(c)?;
    let _ = server;
    Ok(())
}
