//! The pause menu's rows fit the screen, whole, in letters the font has,
//! in the pinned headless Chrome: on a phone upright and on its side and
//! a tablet with the touch controls shown, which narrow the menu to the
//! column between them and are a pad of their own (so the bindings have
//! their pad column, the longest); then with a made-up pad picked up,
//! which hides them, on a Deck and a phone upright. Every page of
//! "Controls" and the first screen of every other menu.
//!
//! Before 2026-12-07 a phone held upright cut each binding's row off at
//! the right edge ("R F   R1 L1 (TAP/HOLD; DOUBLE TAP FULL/" and no
//! more), and the sticks' sideways axis was drawn "LEFT STICK ? ROLL",
//! for a ↔ the font does not have. A row now wraps onto the lines it
//! needs (`pause::row_text`); what is drawn is the page's `data-pause`
//! `drawn`, laid out by the same function that draws it. The page is
//! `stepped`: a `still` holds its exposure to a picture that does not
//! change size.

mod page;

use std::io;

use browser::Chrome;
use page::{menu, pause, pause_action, press};
use serde_json::{Value, json};

struct Size {
    name: &'static str,
    width: u32,
    height: u32,
}

const SIZES: [Size; 5] = [
    Size { name: "iPhone upright", width: 390, height: 844 },
    Size { name: "iPhone SE upright", width: 375, height: 667 },
    Size { name: "iPhone on its side", width: 844, height: 390 },
    Size { name: "iPhone SE on its side", width: 667, height: 375 },
    Size { name: "tablet", width: 1210, height: 834 },
];

/// With a pad picked up, which hides the touch controls.
const PADDED: [Size; 2] = [
    Size { name: "Steam Deck", width: 1280, height: 800 },
    Size { name: "iPhone upright with a pad", width: 390, height: 844 },
];

/// The pause menu's screens, by their rows on the first.
const SCREENS: [&str; 7] = [
    "Aircraft",
    "Airport / runway",
    "Weather",
    "Time of day",
    "Weight & balance",
    "Controls",
    "Credits",
];

const PAD: &str = "
    window.fake = {
        id: 'Microsoft X-Box 360 pad 0 (STANDARD GAMEPAD Vendor: 28de Product: 11ff)',
        index: 0, connected: true, mapping: 'standard', timestamp: 0,
        axes: [0, 0, 0, 0],
        buttons: Array.from({length: 17}, () => ({pressed: false, touched: false, value: 0})),
    };
    navigator.getGamepads = () => [window.fake, null, null, null];
    true";

fn emulate(chrome: &mut Chrome, size: &Size, touch: bool) -> io::Result<()> {
    let (angle, kind) = if size.width > size.height { (90, "landscapePrimary") } else { (0, "portraitPrimary") };
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": size.width, "height": size.height, "deviceScaleFactor": 2, "mobile": true,
            "screenWidth": size.width, "screenHeight": size.height,
            "screenOrientation": {"type": kind, "angle": angle},
        }),
    )?;
    if chrome.evaluate("document.body?.dataset.settled === 'true'")? != json!(true) {
        // Not loaded yet: only the screen's size is set.
        return Ok(());
    }
    chrome.wait_for(&format!("innerWidth === {} && innerHeight === {}", size.width, size.height), chrome.patience())?;
    if touch {
        // A touch shows the touch controls.
        for kind in ["touchStart", "touchEnd"] {
            let points = if kind == "touchStart" { json!([{"id": 9, "x": size.width / 2, "y": 40}]) } else { json!([]) };
            chrome.devtools("Input.dispatchTouchEvent", json!({"type": kind, "touchPoints": points}))?;
        }
        chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    }
    page::frames(chrome, 2)
}

/// A pad picked up: its bottom face button pressed and let go.
fn pick_up_pad(chrome: &mut Chrome) -> io::Result<()> {
    chrome.evaluate(PAD)?;
    for value in [1, 0] {
        chrome.evaluate(&format!(
            "fake.buttons[0] = {{pressed: {value} > 0, touched: {value} > 0, value: {value}}}; fake.timestamp = performance.now(); true"
        ))?;
        page::frames(chrome, 3)?;
    }
    chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === false", chrome.patience())?;
    Ok(())
}

/// Every screen at a size: what is wrong with it.
fn screens(chrome: &mut Chrome, size: &Size) -> io::Result<Vec<String>> {
    let mut out = Vec::new();
    for title in SCREENS {
        open_screen(chrome, title)?;
        if title == "Controls" {
            out.extend(help_pages(chrome, size)?);
        } else {
            out.extend(faults(chrome, size)?);
        }
    }
    while !menu(chrome)?.is_empty() {
        if menu(chrome)? == "Paused" {
            page::pause_resume(chrome)?;
        } else {
            press(chrome, "Escape")?;
        }
    }
    Ok(out)
}

/// What is wrong with the rows on the screen: a character the font
/// lacks, a row cut short, a line past the panel or the picture.
fn faults(chrome: &mut Chrome, size: &Size) -> io::Result<Vec<String>> {
    page::frames(chrome, 1)?;
    let state = pause(chrome)?;
    let drawn = &state["drawn"];
    let screen = state["screen"].as_str().unwrap_or("?");
    let mut out = Vec::new();
    for m in drawn["missing"].as_array().into_iter().flatten() {
        out.push(format!("{}, {screen}: no glyph for {} in {}", size.name, m["missing"], m["label"]));
    }
    let right = drawn["panel"][1].as_f64().unwrap().min(drawn["width"].as_f64().unwrap());
    let labels = state["rows"].as_array().unwrap();
    for t in drawn["text"].as_array().unwrap() {
        let lines: Vec<&str> = t["lines"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        let label = labels[t["row"].as_u64().unwrap() as usize].as_str().unwrap();
        // A line may break within a word, an address's.
        let letters = |s: &str| s.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_uppercase).collect::<String>();
        // The value and its unit are drawn at the row's right.
        let shown = format!("{}{}{}", lines.concat(), t["value"].as_str().unwrap_or(""), t["unit"].as_str().unwrap_or(""));
        if letters(&shown) != letters(label) || lines.iter().any(|l| l.ends_with('…')) {
            out.push(format!("{}, {screen}: {label:?} drawn as {lines:?}", size.name));
        }
        let end = t["right"].as_f64().unwrap();
        if end > right + 0.5 {
            out.push(format!("{}, {screen}: {lines:?} ends at {end:.0}, past {right:.0}", size.name));
        }
    }
    Ok(out)
}

fn open_screen(chrome: &mut Chrome, title: &str) -> io::Result<()> {
    if menu(chrome)?.is_empty() {
        press(chrome, "Escape")?;
    }
    while menu(chrome)? != "Paused" {
        press(chrome, "Escape")?;
    }
    pause_action(chrome, "row", title)?;
    chrome.wait_for(&format!("document.body.dataset.menu === {title:?}"), chrome.patience())?;
    Ok(())
}

/// Every page of the bindings, by their "Next page" row, until it comes
/// round to the first.
fn help_pages(chrome: &mut Chrome, size: &Size) -> io::Result<Vec<String>> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    loop {
        let rows = pause(chrome)?["rows"].clone();
        let next = rows.as_array().unwrap().iter().filter_map(Value::as_str).find(|r| r.contains("Next page")).unwrap().to_string();
        if seen.contains(&next) {
            break;
        }
        out.extend(faults(chrome, size)?);
        seen.push(next.clone());
        pause_action(chrome, "row", &next)?;
    }
    assert!(seen.len() > 1, "{seen:?}");
    Ok(out)
}

#[test]
fn rows_fit_and_every_character_is_drawn() -> io::Result<()> {
    let query = format!("stepped&{}&{}", page::SCALE, page::DAY);
    page::fixed(&query);
    let server = gallery::serve(std::path::Path::new(&std::env::var("SERVER").expect("SERVER is set by the build")), &[])?;
    let chrome = &mut Chrome::launch(SIZES[0].width, SIZES[0].height, browser::Renderer::of_test()?)?;
    chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    emulate(chrome, &SIZES[0], true)?;
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    let mut out = Vec::new();
    for size in &SIZES {
        emulate(chrome, size, true)?;
        out.extend(screens(chrome, size)?);
    }
    pick_up_pad(chrome)?;
    for size in &PADDED {
        emulate(chrome, size, false)?;
        out.extend(screens(chrome, size)?);
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
    Ok(())
}
