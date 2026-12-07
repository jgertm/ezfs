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

/// The pitch the stick held back `back` of its travel gives.
fn pitch(chrome: &mut Chrome, back: f64) -> io::Result<f64> {
    chrome.evaluate(&format!("push(1, {back}); true"))?;
    page::frames(chrome, 4)?;
    let p = page::control(chrome, "pitch")?;
    chrome.evaluate("push(1, 0); true")?;
    page::frames(chrome, 2)?;
    Ok(p)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn a_tuning_is_felt_and_kept_by_the_pad() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(480, 270, browser::Renderer::of_test()?)?;
    let standard = |back: f64| {
        let r: f64 = (back - 0.12) / 0.88;
        0.3 * r.powi(3) + 0.7 * r
    };

    // Nothing set: the standard shaping.
    open(chrome, server.port, "", ID)?;
    let p = pitch(chrome, 0.5)?;
    assert!(close(p, standard(0.5)), "{p}");

    // The address's preset: linear past a 6 % dead zone.
    open(chrome, server.port, "&stick=direct", ID)?;
    let p = pitch(chrome, 0.5)?;
    assert!(close(p, (0.5 - 0.06) / 0.94), "{p}");

    // The address's numbers, and pitch turned round.
    open(chrome, server.port, "&stick=20,0,7&invert=pitch", ID)?;
    let p = pitch(chrome, 0.6)?;
    assert!(close(p, -(0.6 - 0.2) / 0.8), "{p}");

    // Stored for this pad: kept over a reload, for this pad alone.
    chrome.evaluate(&format!(
        "localStorage.setItem({:?}, JSON.stringify({{deadzone: 0.06, curve: 0, snap: 3}})); true",
        format!("ezfs.tune.v1:{ID}")
    ))?;
    open(chrome, server.port, "", ID)?;
    let p = pitch(chrome, 0.5)?;
    assert!(close(p, (0.5 - 0.06) / 0.94), "stored: {p}");
    open(chrome, server.port, "", "Other Pad (STANDARD GAMEPAD Vendor: 045e Product: 0b13)")?;
    let p = pitch(chrome, 0.5)?;
    assert!(close(p, standard(0.5)), "another pad: {p}");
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

#[test]
fn the_gamepad_screen_reads_the_pad_out_live() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(1280, 800, browser::Renderer::of_test()?)?;
    open(chrome, server.port, "&invert=roll", ID)?;
    gamepad_screen(chrome)?;
    let focus = page::pause(chrome)?["focus"].clone();

    // The left stick back and right, R2 half in, X held: raw beside out.
    chrome.evaluate("push(0, 0.35); push(1, 0.6); press(7, 0.5); press(2, 1); true")?;
    page::frames(chrome, 4)?;
    let r = readout(chrome)?;
    let pad = &r["pad"];
    assert_eq!((pad["left"]["raw"][0].as_f64(), pad["left"]["raw"][1].as_f64()), (Some(0.35), Some(0.6)), "{r}");
    let out = |i: usize| pad["left"]["out"][i].as_f64().unwrap();
    // Roll turned round: out the other way; pitch as it comes, shaped.
    assert!(out(0) < 0.0 && out(1) > 0.0 && out(1) < 0.6, "{r}");
    assert_eq!(pad["triggers"][1]["raw"].as_f64(), Some(0.5));
    assert!(close(pad["triggers"][1]["out"].as_f64().unwrap(), (0.5 - 0.12) / 0.88), "{r}");
    assert_eq!(pad["held"][2], true, "{r}");
    // What the aircraft takes: the pitch out, the rudder from R2.
    assert!(close(r["controls"]["pitch"].as_f64().unwrap(), out(1)), "{r}");
    assert!(r["controls"]["yaw"].as_f64().unwrap() > 0.0, "{r}");
    // The sticks, the triggers and X work nothing in the menu.
    assert_eq!(page::pause(chrome)?["focus"], focus);
    assert_eq!(page::menu(chrome)?, "Gamepad");

    // Let go: centred, the flight held where it was.
    chrome.evaluate("push(0, 0); push(1, 0); press(7, 0); press(2, 0); true")?;
    page::frames(chrome, 3)?;
    let r = readout(chrome)?;
    let out = &r["pad"]["left"]["out"];
    assert_eq!((out[0].as_f64(), out[1].as_f64()), (Some(0.0), Some(0.0)), "{r}");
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

#[test]
fn the_gamepad_screen_tunes_the_pad() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(1280, 800, browser::Renderer::of_test()?)?;
    open(chrome, server.port, "", ID)?;
    gamepad_screen(chrome)?;
    // Good to go: every row at its default.
    assert_eq!(row(chrome, "Feel")?, "Feel   Standard");
    assert_eq!(row(chrome, "Dead zone")?, "Dead zone   12 %");
    assert_eq!(row(chrome, "Invert pitch")?, "Invert pitch   off");

    // A preset writes its numbers into the rows, felt at once, kept in
    // the address and for the pad.
    page::focus_row(chrome, "Feel")?;
    page::press(chrome, "ArrowLeft")?;
    assert_eq!(row(chrome, "Feel")?, "Feel   Relaxed");
    assert_eq!(row(chrome, "Dead zone")?, "Dead zone   18 %");
    assert_eq!(row(chrome, "Curve")?, "Curve   50 %");
    assert_eq!(row(chrome, "Snap")?, "Snap   10 °");
    assert!(search(chrome)?.contains("stick=relaxed"), "{}", search(chrome)?);
    let stored = chrome.evaluate(&format!("localStorage.getItem({:?})", format!("ezfs.tune.v1:{ID}")))?;
    assert!(stored.as_str().is_some_and(|s| s.contains("0.18")), "{stored}");
    chrome.evaluate("push(1, 0.15); true")?;
    page::frames(chrome, 3)?;
    let out = readout(chrome)?["pad"]["left"]["out"][1].as_f64();
    assert_eq!(out, Some(0.0), "inside relaxed's dead zone");
    chrome.evaluate("push(1, 0); true")?;

    // A number changed: the feel is custom; Enter puts it back.
    page::focus_row(chrome, "Curve")?;
    page::press(chrome, "ArrowRight")?;
    assert_eq!(row(chrome, "Curve")?, "Curve   55 %");
    assert_eq!(row(chrome, "Feel")?, "Feel   Custom");
    assert!(search(chrome)?.contains("stick=18,55,10"), "{}", search(chrome)?);
    page::press(chrome, "Enter")?;
    assert_eq!(row(chrome, "Curve")?, "Curve   30 %");

    // Pitch turned round, felt in the aircraft's controls.
    page::focus_row(chrome, "Invert pitch")?;
    page::press(chrome, "Enter")?;
    assert_eq!(row(chrome, "Invert pitch")?, "Invert pitch   on");
    assert!(search(chrome)?.contains("invert=pitch"), "{}", search(chrome)?);
    chrome.evaluate("push(1, 0.6); true")?;
    page::frames(chrome, 3)?;
    let pitch = readout(chrome)?["controls"]["pitch"].as_f64().unwrap();
    assert!(pitch < 0.0, "{pitch}");
    chrome.evaluate("push(1, 0); true")?;

    // Kept for the pad: a page without the address has it.
    open(chrome, server.port, "", ID)?;
    gamepad_screen(chrome)?;
    assert_eq!(row(chrome, "Invert pitch")?, "Invert pitch   on");
    assert_eq!(row(chrome, "Dead zone")?, "Dead zone   18 %");

    // RESET ALL: a press does nothing; held, everything is the default.
    page::focus_row(chrome, "Reset all")?;
    chrome.evaluate("press(0, 1); true")?;
    page::frames(chrome, 2)?;
    assert_eq!(row(chrome, "Dead zone")?, "Dead zone   18 %", "not yet");
    chrome.wait_for(
        "JSON.parse(document.body.dataset.pause).rows.includes('Dead zone   12 %')",
        chrome.patience(),
    )?;
    chrome.evaluate("press(0, 0); true")?;
    page::frames(chrome, 2)?;
    assert_eq!(row(chrome, "Invert pitch")?, "Invert pitch   off");
    let s = search(chrome)?;
    assert!(!s.contains("stick=") && !s.contains("invert="), "{s}");
    let stored = chrome.evaluate(&format!("localStorage.getItem({:?})", format!("ezfs.tune.v1:{ID}")))?;
    assert!(stored.is_null(), "{stored}");
    Ok(())
}
