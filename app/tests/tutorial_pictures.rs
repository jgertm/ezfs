//! Pictures of the first-flight tutorial over the flight, for its
//! design: each step's panel at a desktop's size with the keys, a step
//! with one way done, and TRY AGAIN after a wheel leaves the runway.
//! Nothing is checked of the pictures beyond each step showing: the
//! test is `manual`. The page loads once; each step is a scene of its
//! own (`window.ezfsScene`). The pictures are in the outputs.

mod page;

use std::io;
use std::path::Path;

use browser::Chrome;

/// The step the page shows, by its name in the address, or "".
fn shown(chrome: &mut Chrome) -> io::Result<String> {
    let text = chrome.evaluate("document.body.dataset.tutorial ?? '{}'")?;
    let value: serde_json::Value = serde_json::from_str(text.as_str().unwrap_or("{}")).unwrap_or_default();
    Ok(value["name"].as_str().unwrap_or("").to_string())
}

fn save(chrome: &mut Chrome, name: &str) -> io::Result<()> {
    page::present_ui(chrome)?;
    let picture = chrome.screenshot()?;
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&dir).join(format!("{name}.png")), picture)?;
    }
    Ok(())
}

#[test]
fn every_step_over_the_flight() -> io::Result<()> {
    let query = |step: &str| format!("tutorial={step}&{}&{}", page::SCALE, page::DAY);
    let (_server, mut chrome) = page::open(&query(""))?;
    chrome.devtools("Emulation.setDeviceMetricsOverride", serde_json::json!({"width": 1440, "height": 900, "deviceScaleFactor": 1, "mobile": false}))?;
    let steps = ["intro", "pitch", "tap", "roll", "yaw", "brake", "power", "roll-out", "rotate", "climb", "turn", "level", "menu"];
    for (n, step) in steps.iter().enumerate() {
        chrome.evaluate(&format!("window.ezfsScene('?{}')", query(step)))?;
        chrome.wait_for(&format!("(JSON.parse(document.body.dataset.tutorial ?? '{{}}').name) === '{step}'"), chrome.patience())?;
        assert_eq!(shown(&mut chrome)?, *step);
        save(&mut chrome, &format!("{n:02}-{step}"))?;
    }
    // One way of the elevator done: the first square filled.
    chrome.evaluate(&format!("window.ezfsScene('?{}')", query("pitch")))?;
    chrome.wait_for("(JSON.parse(document.body.dataset.tutorial ?? '{}').name) === 'pitch'", chrome.patience())?;
    chrome.key("KeyS", true)?;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial).ways[0] === true", chrome.patience())?;
    chrome.key("KeyS", false)?;
    save(&mut chrome, "20-pitch-one-way")?;
    // The tap step's bar, the key held: past the mark.
    chrome.evaluate(&format!("window.ezfsScene('?{}')", query("tap")))?;
    chrome.wait_for("(JSON.parse(document.body.dataset.tutorial ?? '{}').name) === 'tap'", chrome.patience())?;
    chrome.key("KeyS", true)?;
    page::frames(&mut chrome, 20)?;
    save(&mut chrome, "21-tap-held")?;
    chrome.key("KeyS", false)?;
    // Off the side of the runway on the roll: TRY AGAIN.
    chrome.evaluate(&format!("window.ezfsScene('?{}')", query("roll-out")))?;
    chrome.wait_for("(JSON.parse(document.body.dataset.tutorial ?? '{}').name) === 'roll-out'", chrome.patience())?;
    chrome.key("KeyE", true)?;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial).again === true", chrome.patience())?;
    chrome.key("KeyE", false)?;
    save(&mut chrome, "22-again")?;
    Ok(())
}
