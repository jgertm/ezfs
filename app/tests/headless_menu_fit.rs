//! The pause menu's rows fit the screen, whole, in letters the font has:
//! on a phone upright and on its side and on a tablet, with the touch
//! controls laid out as the page lays them out (`Sim::show_touch`),
//! which narrow the menu to the column between them and are a pad of
//! their own (so the bindings have their pad column, the longest); then
//! without them, as a pad or a joystick hides them, on a Deck and a
//! phone upright.
//! Every menu's first screen, and the tables behind them: the keys, a
//! source's credit and the crates. Each screen's rows are checked
//! whole, scrolled into view or not.
//!
//! What is drawn is `data-pause`'s `drawn`, laid out by the function
//! that draws it (`pause::row_text`): a row wraps onto the lines it
//! needs. A phone's window is twice its CSS size, the device pixel
//! ratio of the phones and tablets (the font's pixel is two device
//! pixels). `app/tests/menu_fit.rs` holds the page's own drawing of
//! one size in the browser.

use headless::{Sim, choose, frames, key, menu, pause, until};
use serde_json::Value;

struct Size {
    name: &'static str,
    width: u32,
    height: u32,
}

/// CSS pixels, with the touch controls shown.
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

/// The pause menu's screens, by the rows that lead to them from Paused,
/// and their titles: OpenStreetMap's credit says the most.
const SCREENS: [&[(&str, &str)]; 11] = [
    &[("Aircraft", "Aircraft")],
    &[("Airport", "Airport")],
    &[("Weather", "Weather")],
    &[("Weather", "Weather"), ("Haze", "Haze")],
    &[("Time", "Time")],
    &[("Weight & balance", "Weight & balance")],
    &[("Controls", "Controls")],
    &[("Controls", "Controls"), ("Keys", "Keys")],
    &[("Credits", "Credits")],
    &[("Credits", "Credits"), ("OpenStreetMap", "Source")],
    &[("Credits", "Credits"), ("Rust crates", "Rust crates")],
];

/// Every screen at a size: what is wrong with it.
fn screens(sim: &mut Sim, size: &Size) -> Vec<String> {
    let began = std::time::Instant::now();
    let mut out = Vec::new();
    for path in SCREENS {
        while menu(sim) != "Paused" {
            key(sim, "Escape");
        }
        for (row, title) in path {
            choose(sim, row);
            until(sim, 300, title, |sim| menu(sim) == *title);
        }
        frames(sim, 1);
        out.extend(faults(sim, size));
    }
    eprintln!("menu fit: {} in {:.2} s", size.name, began.elapsed().as_secs_f64());
    out
}

/// What is wrong with the rows on the screen: a character the font
/// lacks, a row cut short, a line past the panel or the picture.
fn faults(sim: &Sim, size: &Size) -> Vec<String> {
    let state = pause(sim);
    let drawn = &state["drawn"];
    let screen = state["screen"].as_str().unwrap_or("?");
    let mut out = Vec::new();
    for m in drawn["missing"].as_array().into_iter().flatten() {
        out.push(format!("{}, {screen}: no glyph for {} in {}", size.name, m["missing"], m["label"]));
    }
    let right = drawn["panel"][1].as_f64().unwrap().min(drawn["width"].as_f64().unwrap());
    let labels = state["rows"].as_array().unwrap();
    let text = drawn["text"].as_array().unwrap();
    assert!(!text.is_empty(), "{}, {screen}: no rows drawn", size.name);
    for t in text {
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
    out
}

#[test]
fn rows_fit_and_every_character_is_drawn() {
    // The ground at the least detail: the windows here are up to 1668
    // pixels tall, and the ground of a picture that tall is what most of
    // the time would go to. The rows do not depend on it. The last
    // `detail` in a query is the one used.
    let mut sim = headless::loaded(&format!("still&{}&detail=0.01", headless::PLAIN), headless::SMALL);
    // A pad, as the touch controls are one of their own: the Keys
    // screen has its pad column, the longest.
    let mut pad = headless::pad("Xbox 360 Controller (STANDARD GAMEPAD Vendor: 045e Product: 028e)", "standard");
    pad.timestamp += 1.0;
    sim.set_pads(vec![pad]);
    frames(&mut sim, 2);
    key(&mut sim, "Escape");
    assert_eq!(menu(&sim), "Paused");
    let mut out = Vec::new();
    for size in &SIZES {
        sim.resize(2 * size.width, 2 * size.height);
        sim.show_touch(Some((size.width as f64, size.height as f64)));
        frames(&mut sim, 2);
        assert!(pause(&sim)["drawn"]["width"].as_f64() == Some(2.0 * size.width as f64), "{}: the window's size", size.name);
        out.extend(screens(&mut sim, size));
    }
    sim.show_touch(None);
    for size in &PADDED {
        sim.resize(size.width, size.height);
        frames(&mut sim, 2);
        out.extend(screens(&mut sim, size));
    }
    // A joystick's own names, and its keys at the foot.
    let stick = headless::pad("VKBsim Gladiator EVO R (Vendor: 231d Product: 0200)", "");
    sim.set_pads(vec![input::Pad { index: 1, axes: vec![0.0; 10], buttons: vec![0.0; 80], timestamp: 2.0, ..stick }]);
    for size in &PADDED {
        sim.resize(size.width, size.height);
        frames(&mut sim, 2);
        assert!(sim.text("help-rows").is_some_and(|help| help.contains(&*lang::say("TWIST"))), "the stick's names");
        out.extend(screens(&mut sim, size));
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}
