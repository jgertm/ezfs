//! Pictures of the first-flight tutorial over the flight, for its
//! design: each step's panel and brackets with the keys at a desktop's
//! size, with a pad at the Deck's, and with the touch controls on a
//! phone in landscape; a step with one way done, the tap step's bar,
//! TRY AGAIN after a wheel leaves the runway, and RESUME beside the Paused
//! screen. Nothing is checked of
//! the pictures beyond each step showing for the family: the test is
//! `manual`. Each case loads the page once; each step is a scene of its
//! own (`window.ezfsScene`). The pictures are in the outputs.

mod page;

use std::io;
use std::path::Path;

use browser::Chrome;
use serde_json::{Value, json};

const STEPS: [&str; 24] = ["intro", "pitch", "tap", "roll", "yaw", "brake", "power", "roll-out", "rotate", "climb", "turn", "level", "trim", "trade", "slow", "stall", "recover", "flaps", "hold", "menu", "join", "approach", "final", "land"];

/// A pad at rest, reported by `getGamepads` (as `app/tests/menu_fit.rs`).
const FAKE_PAD: &str = "
    window.fake = {
        id: 'Fake Pad (STANDARD GAMEPAD Vendor: 28de Product: 1205)',
        index: 0, connected: true, mapping: 'standard', timestamp: 0,
        axes: [0, 0, 0, 0],
        buttons: Array.from({length: 17}, () => ({pressed: false, touched: false, value: 0})),
    };
    window.press = (button, value) => {
        fake.buttons[button] = {pressed: value > 0, touched: value > 0, value};
        fake.timestamp = performance.now();
    };
    navigator.getGamepads = () => [window.fake, null, null, null];
    true";

fn tutorial(chrome: &mut Chrome) -> io::Result<Value> {
    let text = chrome.evaluate("document.body.dataset.tutorial ?? '{}'")?;
    Ok(serde_json::from_str(text.as_str().unwrap_or("{}")).unwrap_or_default())
}

fn query(step: &str) -> String {
    format!("tutorial={step}&{}&{}", page::SCALE, page::DAY)
}

fn save(chrome: &mut Chrome, case: &str, name: &str) -> io::Result<()> {
    page::present_ui(chrome)?;
    let picture = chrome.screenshot()?;
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&dir).join(format!("{case}-{name}.png")), picture)?;
    }
    Ok(())
}

/// The step `step`, shown for `family`; false where the family skips it.
fn show(chrome: &mut Chrome, step: &str, family: &str) -> io::Result<bool> {
    chrome.evaluate(&format!("window.ezfsScene('?{}')", query(step)))?;
    chrome.wait_for("document.body.dataset.tutorial !== undefined", chrome.patience())?;
    page::frames(chrome, 3)?;
    let t = tutorial(chrome)?;
    assert_eq!(t["family"], family, "{step}: {t}");
    Ok(t["name"] == step)
}

/// Every step for the family the page finds, then the extras.
fn steps(chrome: &mut Chrome, case: &str, family: &str) -> io::Result<()> {
    for (n, step) in STEPS.iter().enumerate() {
        if show(chrome, step, family)? {
            save(chrome, case, &format!("{n:02}-{step}"))?;
        } else {
            assert!(*step == "tap" && family != "keys", "{case}: {step} not shown");
        }
    }
    Ok(())
}

/// The autopilot's last step paused, then resumed: the way to San Carlos. `press` presses what
/// the family pauses and resumes with.
fn resuming(chrome: &mut Chrome, case: &str, family: &str, press: fn(&mut Chrome) -> io::Result<()>) -> io::Result<()> {
    show(chrome, "menu", family)?;
    press(chrome)?;
    chrome.wait_for("document.body.dataset.menu === 'Paused'", chrome.patience())?;
    page::frames(chrome, 3)?;
    save(chrome, case, "30-resume")?;
    press(chrome)?;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial ?? '{}').name === 'join'", chrome.patience())
}

fn open(width: u32, height: u32) -> io::Result<(gallery::Server, Chrome)> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = Chrome::launch(width, height)?;
    Ok((server, chrome))
}

fn load(chrome: &mut Chrome, server: &gallery::Server) -> io::Result<()> {
    let q = query("pitch");
    page::fixed(&q);
    chrome.open(&format!("http://localhost:{}/?{q}", server.port))?;
    chrome.wait_for("performance.getEntriesByName('ezfs:complete').length > 0", chrome.patience())?;
    Ok(())
}

#[test]
fn keys_at_a_desktop() -> io::Result<()> {
    let (server, mut chrome) = open(1440, 900)?;
    let chrome = &mut chrome;
    load(chrome, &server)?;
    steps(chrome, "desktop", "keys")
}

/// The extras at a desktop: a case of its own, to keep each shard short.
#[test]
fn keys_at_a_desktop_in_between() -> io::Result<()> {
    let (server, mut chrome) = open(1440, 900)?;
    let chrome = &mut chrome;
    load(chrome, &server)?;
    // One way of the elevator done: the first square filled.
    show(chrome, "pitch", "keys")?;
    chrome.key("KeyS", true)?;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial).ways[0] === true", chrome.patience())?;
    chrome.key("KeyS", false)?;
    save(chrome, "desktop", "20-pitch-one-way")?;
    // The tap step's bar, the key held: past the mark.
    show(chrome, "tap", "keys")?;
    chrome.key("KeyS", true)?;
    page::frames(chrome, 20)?;
    save(chrome, "desktop", "21-tap-held")?;
    chrome.key("KeyS", false)?;
    // Off the side of the runway on the roll: TRY AGAIN.
    show(chrome, "roll-out", "keys")?;
    chrome.key("KeyE", true)?;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial).again === true", chrome.patience())?;
    chrome.key("KeyE", false)?;
    save(chrome, "desktop", "22-again")?;
    // The Paused screen with the tutorial's rows.
    show(chrome, "climb", "keys")?;
    page::press(chrome, "Escape")?;
    chrome.wait_for("document.body.dataset.menu === 'Paused'", chrome.patience())?;
    page::focus_row(chrome, "TUTORIAL")?;
    save(chrome, "desktop", "23-paused")?;
    page::press(chrome, "Escape")?;
    resuming(chrome, "desktop", "keys", |chrome| page::press(chrome, "Escape"))?;
    // The prompt, in a page that asks for it.
    let q = format!("offer&{}&{}", page::SCALE, page::DAY);
    chrome.open(&format!("http://localhost:{}/?{q}", server.port))?;
    chrome.wait_for("performance.getEntriesByName('ezfs:complete').length > 0", chrome.patience())?;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial ?? '{}').offer === true", chrome.patience())?;
    save(chrome, "desktop", "24-prompt")
}

#[test]
fn a_pad_at_the_decks_size() -> io::Result<()> {
    let (server, mut chrome) = open(1280, 800)?;
    let chrome = &mut chrome;
    load(chrome, &server)?;
    chrome.evaluate(FAKE_PAD)?;
    // A button pressed: the pad flies.
    chrome.evaluate("press(0, 1); true")?;
    page::frames(chrome, 3)?;
    chrome.evaluate("press(0, 0); true")?;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial ?? '{}').family === 'pad'", chrome.patience())?;
    steps(chrome, "deck", "pad")?;
    resuming(chrome, "deck", "pad", |chrome| {
        // Held until the menu opens or closes: a paused page may draw
        // no frame to see the press in.
        let was = chrome.evaluate("document.body.dataset.menu ?? ''")?;
        chrome.evaluate("press(9, 1); true")?;
        chrome.wait_for(&format!("(document.body.dataset.menu ?? '') !== {was}"), chrome.patience())?;
        chrome.evaluate("press(9, 0); true")?;
        Ok(())
    })
}

#[test]
fn touch_on_a_phone() -> io::Result<()> {
    let (width, height) = (844, 390);
    let (server, mut chrome) = open(width, height)?;
    let chrome = &mut chrome;
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({"width": width, "height": height, "deviceScaleFactor": 2, "mobile": true, "screenWidth": width, "screenHeight": height,
               "screenOrientation": {"type": "landscapePrimary", "angle": 90}}),
    )?;
    chrome.devtools("Emulation.setSafeAreaInsetsOverride", json!({"insets": {"left": 47, "top": 0, "right": 47, "bottom": 21}}))?;
    chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    load(chrome, &server)?;
    chrome.wait_for(&format!("innerWidth === {width}"), chrome.patience())?;
    // A tap in the sky: the controls show, and touch flies.
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchStart", "touchPoints": [{"id": 3, "x": width / 2, "y": height / 3}]}))?;
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchEnd", "touchPoints": []}))?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial ?? '{}').family === 'touch'", chrome.patience())?;
    steps(chrome, "phone", "touch")
}
