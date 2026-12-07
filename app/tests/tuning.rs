//! A pad's tuning (`input::tuning`) in the real page: given by the
//! address, or stored in the browser for the pad by its id, and felt in
//! the controls at once. The pad is made up here, as in `gamepad.rs`.

use std::path::Path;
use std::{env, io};

use browser::Chrome;

mod page;

const ID: &str = "Fake Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)";

/// A pad at rest, reported by `getGamepads`, under `id`.
fn fake(id: &str) -> String {
    format!(
        "window.fake = {{ id: {id:?}, index: 0, connected: true, mapping: 'standard', timestamp: 0, axes: [0, 0, 0, 0], \
           buttons: Array.from({{length: 17}}, () => ({{pressed: false, touched: false, value: 0}})) }};
         window.press = (b, v) => {{ fake.buttons[b] = {{pressed: v > 0, touched: v > 0, value: v}}; fake.timestamp = performance.now(); }};
         window.push = (a, v) => {{ fake.axes[a] = v; fake.timestamp = performance.now(); }};
         navigator.getGamepads = () => [window.fake, null, null, null];
         true"
    )
}

/// Opens the page with `query`, and a pad that has been woken by a press.
fn open(chrome: &mut Chrome, port: u16, query: &str, id: &str) -> io::Result<()> {
    chrome.open(&format!("http://localhost:{port}/?still&{}{query}", page::DAY))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    chrome.evaluate(&fake(id))?;
    chrome.evaluate("press(2, 1); true")?;
    page::frames(chrome, 3)?;
    chrome.evaluate("press(2, 0); true")?;
    page::frames(chrome, 3)?;
    Ok(())
}

fn readout(chrome: &mut Chrome) -> io::Result<serde_json::Value> {
    chrome.evaluate("JSON.parse(document.body.dataset.readout ?? 'null')")
}

/// Opens Controls › Gamepad from the pause menu with the keys.
fn gamepad_screen(chrome: &mut Chrome) -> io::Result<()> {
    page::press(chrome, "Escape")?;
    chrome.wait_for("document.body.dataset.menu === 'Paused'", chrome.patience())?;
    page::pause_action(chrome, "row", "Controls")?;
    chrome.wait_for("document.body.dataset.menu === 'Controls'", chrome.patience())?;
    page::pause_action(chrome, "row", "Gamepad")?;
    chrome.wait_for("document.body.dataset.menu === 'Gamepad'", chrome.patience())?;
    Ok(())
}

/// The Gamepad screen's row that starts with `label`, as the page tells.
fn row(chrome: &mut Chrome, label: &str) -> io::Result<String> {
    let rows = page::pause(chrome)?["rows"].clone();
    Ok(rows
        .as_array()
        .and_then(|r| r.iter().filter_map(|r| r.as_str()).find(|r| r.starts_with(label)))
        .unwrap_or("")
        .to_string())
}

fn search(chrome: &mut Chrome) -> io::Result<String> {
    Ok(chrome.evaluate("location.search")?.as_str().unwrap_or("").to_string())
}

/// A thumb as Chrome's touch emulation gives one: down, along, up.
fn thumb(chrome: &mut Chrome, kind: &str, at: Option<(f64, f64)>) -> io::Result<()> {
    let points = at.map_or(serde_json::json!([]), |(x, y)| serde_json::json!([{"id": 1, "x": x, "y": y}]));
    chrome.devtools("Input.dispatchTouchEvent", serde_json::json!({"type": kind, "touchPoints": points}))?;
    page::frames(chrome, 3)
}

/// On a phone: the Gamepad screen keeps the touch controls flying, the
/// touch stick is read out, and its size is the touch controls' row.
#[test]
fn the_touch_stick_is_tried_and_sized_on_the_gamepad_screen() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let (w, h) = (844u32, 390u32);
    let chrome = &mut Chrome::launch(w, h, browser::Renderer::of_test()?)?;
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        serde_json::json!({"width": w, "height": h, "deviceScaleFactor": 1, "mobile": true, "screenWidth": w, "screenHeight": h,
                           "screenOrientation": {"type": "landscapePrimary", "angle": 90}}),
    )?;
    chrome.devtools("Emulation.setTouchEmulationEnabled", serde_json::json!({"enabled": true, "maxTouchPoints": 5}))?;
    chrome.open(&format!("http://localhost:{}/?still&{}", server.port, page::DAY))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    thumb(chrome, "touchStart", Some((w as f64 / 2.0, 40.0)))?;
    thumb(chrome, "touchEnd", None)?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    gamepad_screen(chrome)?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'flight'", chrome.patience())?;
    assert_eq!(row(chrome, "Stick size")?, "Stick size   12 mm");
    assert_eq!(row(chrome, "Trigger dead zone")?, "", "a touch screen has no triggers");

    let mm = chrome.evaluate("JSON.parse(document.body.dataset.touch).mm")?.as_f64().unwrap();
    let centre = chrome.evaluate(
        "(() => { const r = document.querySelector('#touch .tpad[data-side=left]').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()",
    )?;
    let (cx, cy) = (centre[0].as_f64().unwrap(), centre[1].as_f64().unwrap());
    // Six millimetres right: half the stick's 12.
    let push = |chrome: &mut Chrome| -> io::Result<f64> {
        thumb(chrome, "touchStart", Some((cx, cy)))?;
        thumb(chrome, "touchMove", Some((cx + 6.0 * mm, cy)))?;
        let r = readout(chrome)?;
        thumb(chrome, "touchEnd", None)?;
        assert_eq!(r["name"], "touch", "{r}");
        Ok(r["pad"]["left"]["raw"][0].as_f64().unwrap())
    };
    let half = push(chrome)?;
    assert!((half - 0.5).abs() < 0.02, "{half}");

    // A larger stick: the same thumb goes less far along it.
    page::focus_row(chrome, "Stick size")?;
    page::press(chrome, "ArrowRight")?;
    assert_eq!(row(chrome, "Stick size")?, "Stick size   13 mm");
    assert!(search(chrome)?.contains("touch=13"), "{}", search(chrome)?);
    let less = push(chrome)?;
    assert!((less - 6.0 / 13.0).abs() < 0.02, "{less}");
    Ok(())
}
