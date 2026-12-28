//! The pause menu and the Aircraft Actions list worked by fingers alone,
//! with the touch controls laid out as on an iPhone SE on its side
//! (`Sim::show_touch`): rows tapped, a row's value stepped by its ◄ and
//! ►, a long list dragged; the list without what has a key, its rows
//! and their switches' ON and OFF tapped, and the trim keys still the trim's. The
//! fingers go in where the page passes them on (`Sim::touch_down`); the
//! keys the touch controls press go in as a pad's buttons, which are
//! theirs (`input::touch::Control::button`).

use headless::{Sim, flight, frames, json, menu, pause, until};
use serde_json::Value;

/// CSS pixels, and the device's pixels a CSS pixel.
const PHONE: (u32, u32) = (667, 375);
const RATIO: f32 = 2.0;

fn start() -> Sim {
    start_with("")
}

fn start_with(query: &str) -> Sim {
    let mut sim = headless::loaded(&format!("{query}still&{}", headless::PLAIN), headless::SMALL);
    sim.resize(PHONE.0 * RATIO as u32, PHONE.1 * RATIO as u32);
    sim.show_touch(Some((PHONE.0 as f64, PHONE.1 as f64)));
    frames(&mut sim, 2);
    sim
}

/// The rectangle's point at `(fx, fy)` of its width and height, window
/// pixels, of a CSS [left, top, right, bottom].
fn point(r: &Value, (fx, fy): (f32, f32)) -> (f32, f32) {
    let v: Vec<f32> = r.as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect();
    (RATIO * (v[0] + fx * (v[2] - v[0])), RATIO * (v[1] + fy * (v[3] - v[1])))
}

fn tap(sim: &mut Sim, (x, y): (f32, f32)) {
    assert!(sim.touch_down(1, x, y), "nothing at {x}, {y}");
    sim.touch_up(1);
    frames(sim, 2);
}

/// Where the menu's row `label` is drawn, if it is shown.
fn row(sim: &Sim, label: &str) -> Option<Value> {
    let label = lang::say(label);
    let drawn = sim.touch_drawn();
    let first = drawn["first"].as_u64().unwrap_or_else(|| panic!("{label}: no menu shown, {} in {drawn}", menu(sim))) as usize;
    let rows = pause(sim)["rows"].clone();
    let i = rows.as_array().unwrap().iter().position(|r| r.as_str().unwrap_or("").to_lowercase().starts_with(&label.to_lowercase()))?;
    drawn["rows"].get(i.checked_sub(first)?).cloned()
}

/// A drag of the rows up by one, from the last shown to the one above.
fn drag_up(sim: &mut Sim) {
    let rows = sim.touch_drawn()["rows"].as_array().unwrap().clone();
    let (x, y) = point(&rows[rows.len() - 1], (0.5, 0.5));
    let height = point(&rows[1], (0.5, 0.5)).1 - point(&rows[0], (0.5, 0.5)).1;
    assert!(sim.touch_down(2, x, y));
    sim.touch_move(2, x, y - height / 2.0);
    sim.touch_move(2, x, y - height);
    sim.touch_up(2);
    frames(sim, 2);
}

/// The rows dragged up until `label`'s is shown.
fn reveal(sim: &mut Sim, label: &str) {
    for _ in 0..pause(sim)["rows"].as_array().unwrap().len() {
        if row(sim, label).is_some() {
            return;
        }
        drag_up(sim);
    }
}

fn tap_row(sim: &mut Sim, label: &str, at: f32) {
    let r = row(sim, label).unwrap_or_else(|| panic!("no {label} shown in {}", pause(sim)["rows"]));
    tap(sim, point(&r, (at, 0.5)));
}

#[test]
fn the_menu_by_taps_and_drags() {
    let mut sim = start();
    headless::key(&mut sim, "Escape");
    assert_eq!(menu(&sim), "Paused");

    // A row tapped opens its screen.
    tap_row(&mut sim, "Weather", 0.5);
    assert_eq!(menu(&sim), "Weather");
    // A value that steps: its ► and its ◄; its middle opens the field.
    let wind = |sim: &Sim| pause(sim)["fields"]["wind-speed"].as_str().unwrap().parse::<f64>().unwrap();
    let before = wind(&sim);
    tap_row(&mut sim, "Wind speed", 0.95);
    assert!(wind(&sim) > before, "► steps up: {} from {before}", wind(&sim));
    tap_row(&mut sim, "Wind speed", 0.05);
    assert_eq!(wind(&sim), before, "◄ steps down");
    let drawn = &pause(&sim)["drawn"]["text"];
    let ends = |label: &str| drawn.as_array().unwrap().iter().find(|t| t["lines"][0].as_str().unwrap_or("").to_lowercase().starts_with(&lang::say(label).to_lowercase())).map(|t| t["ends"].clone());
    assert_eq!(ends("Wind speed"), Some(Value::Bool(true)), "a value that steps has ◄ ►");
    assert_eq!(ends("Haze"), Some(Value::Bool(false)), "a screen's row has none");
    tap_row(&mut sim, "Wind speed", 0.5);
    assert_eq!(pause(&sim)["editing"]["id"], "wind-speed", "the middle types");

    // A long list dragged up three rows shows from its fourth, and
    // chooses nothing; a tap then does.
    for _ in 0..4 {
        if menu(&sim) == "Paused" {
            break;
        }
        headless::key(&mut sim, "Escape");
        frames(&mut sim, 2);
    }
    assert_eq!(menu(&sim), "Paused");
    // Credits, the last row, below the screen's: dragged up into view.
    reveal(&mut sim, "Credits");
    assert_eq!(menu(&sim), "Paused", "a drag chooses nothing");
    tap_row(&mut sim, "Credits", 0.5);
    reveal(&mut sim, "Rust crates");
    tap_row(&mut sim, "Rust crates", 0.5);
    assert_eq!(menu(&sim), "Rust crates");
    let drawn = sim.touch_drawn();
    assert_eq!(drawn["first"], 0);
    let rows = drawn["rows"].as_array().unwrap().clone();
    let (x, y) = point(&rows[rows.len() - 1], (0.5, 0.5));
    let height = point(&rows[1], (0.5, 0.5)).1 - point(&rows[0], (0.5, 0.5)).1;
    assert!(sim.touch_down(2, x, y));
    for k in 1..=6 {
        sim.touch_move(2, x, y - k as f32 * height / 2.0);
    }
    sim.touch_up(2);
    frames(&mut sim, 2);
    assert_eq!(sim.touch_drawn()["first"], 3, "dragged three rows");
    assert_eq!(menu(&sim), "Rust crates", "a drag chooses nothing");
    let focus = pause(&sim)["focus"].as_u64().unwrap();
    assert!((3..3 + rows.len() as u64).contains(&focus), "the focus on a row shown: {focus}");
}

#[test]
fn the_list_by_taps_and_the_trim_by_its_keys() {
    let mut sim = start();
    // The list opened by MORE: its X button, tapped.
    let mut pad = headless::pad("Xbox 360 Controller (STANDARD GAMEPAD Vendor: 045e Product: 028e)", "standard");
    // Woken by a press of its own first, as a pad is.
    headless::tap(&mut sim, &mut pad, 0);
    headless::tap(&mut sim, &mut pad, 2);
    until(&mut sim, 60, "the list open", |sim| flight(sim)["actions"] == true);
    // What has a key is not in it.
    let rows: Vec<String> = flight(&sim)["actions_rows"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().to_string()).collect();
    for keyed in ["Flaps", "PitchTrim", "LevelTrim"] {
        assert!(!rows.iter().any(|r| r == keyed), "{keyed} in {rows:?}");
    }
    let fuel = rows.iter().position(|r| r == "Fuel").unwrap();
    let cutoff = |sim: &Sim| json(sim, "data-controls")["cutoff"].as_bool().unwrap();
    let place = |sim: &Sim| sim.touch_drawn()["list_rows"][fuel].clone();
    assert!(!cutoff(&sim));
    // Its switch's OFF shuts the fuel off, its ON opens it, the rest of
    // the row toggles. The switch as `render::Frame::switch` draws it,
    // at the list's text size, inside the row's right margin.
    let ts = sim.touch_drawn()["sizes"][1].as_f64().unwrap() as f32;
    let r: Vec<f32> = place(&sim).as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    let scale = (r[3] - r[1]) / 28.0;
    let (advance, inner) = (7.0 * ts / 8.0, ts / 2.0);
    let right = r[2] - 16.0 * scale;
    let off = right - 3.0 * advance - 2.0 * inner;
    let on = off - 2.0 * advance - 2.0 * inner;
    let y = RATIO * (r[1] + r[3]) / 2.0;
    tap(&mut sim, (RATIO * (off + right) / 2.0, y));
    assert!(cutoff(&sim), "OFF: fuel off");
    assert_eq!(flight(&sim)["actions_row"], "Fuel", "the row tapped is chosen");
    tap(&mut sim, (RATIO * (on + off) / 2.0, y));
    assert!(!cutoff(&sim), "ON: fuel on");
    tap(&mut sim, (RATIO * (r[0] + 10.0), y));
    assert!(cutoff(&sim), "the row's label toggles");
    tap(&mut sim, (RATIO * (r[0] + 10.0), y));
    assert!(!cutoff(&sim), "and again");
    // TRIM DN, the d-pad's up, held: the trim's, the list open.
    let trim = |sim: &Sim| json(sim, "data-controls")["trim"].as_f64().unwrap();
    let before = trim(&sim);
    headless::button(&mut sim, &mut pad, 12, true);
    frames(&mut sim, 20);
    headless::button(&mut sim, &mut pad, 12, false);
    assert!(trim(&sim) < before, "TRIM DN with the list open: {} from {before}", trim(&sim));
    assert_eq!(flight(&sim)["actions"], true, "the list still open");
    assert_eq!(flight(&sim)["actions_row"], "Fuel", "the trim keys move nothing in it");
}

/// A number's row, the PC-21's aileron trim: its ► a step up, its ◄ a
/// step down, its middle nothing.
#[test]
fn a_numbers_row_by_its_ends() {
    let mut sim = start_with("aircraft=pc21&");
    let mut pad = headless::pad("Xbox 360 Controller (STANDARD GAMEPAD Vendor: 045e Product: 028e)", "standard");
    headless::tap(&mut sim, &mut pad, 0);
    headless::tap(&mut sim, &mut pad, 2);
    until(&mut sim, 60, "the list open", |sim| flight(sim)["actions"] == true);
    let rows = flight(&sim)["actions_rows"].clone();
    let i = rows.as_array().unwrap().iter().position(|r| r == "RollTrim").unwrap_or_else(|| panic!("no aileron trim in {rows}"));
    let trim = |sim: &Sim| json(sim, "data-controls")["roll_trim"].as_f64().unwrap();
    let place = |sim: &Sim| sim.touch_drawn()["list_rows"][i].clone();
    let before = trim(&sim);
    let at = point(&place(&sim), (0.95, 0.5));
    tap(&mut sim, at);
    assert!(trim(&sim) > before, "►: {} from {before}", trim(&sim));
    let at = point(&place(&sim), (0.5, 0.5));
    tap(&mut sim, at);
    let middle = trim(&sim);
    assert!(middle > before, "the middle: nothing");
    let at = point(&place(&sim), (0.05, 0.5));
    tap(&mut sim, at);
    assert!((trim(&sim) - before).abs() < 1e-9, "◄: back to {before}, not {}", trim(&sim));
}

/// The armament's row on the Aircraft screen, tapped: the next one.
#[test]
fn the_armament_by_a_tap() {
    let mut sim = start_with("aircraft=f4u&");
    headless::key(&mut sim, "Escape");
    tap_row(&mut sim, "Aircraft", 0.5);
    let armament = |sim: &Sim| pause(sim)["actions"].as_array().unwrap().iter().find(|a| a["kind"] == "armament").unwrap()["value"].clone();
    reveal(&mut sim, "Armament");
    assert_eq!(armament(&sim), "browning");
    tap_row(&mut sim, "Armament", 0.5);
    assert_eq!(armament(&sim), "cannon");
    tap_row(&mut sim, "Armament", 0.5);
    assert_eq!(armament(&sim), "browning");
}

/// Reset all on the Gamepad screen, by a finger held on its row; a tap
/// does nothing.
#[test]
fn a_finger_held_resets_the_pad() {
    let id = "Xbox 360 Controller (STANDARD GAMEPAD Vendor: 045e Product: 028e)";
    let mut sim = start();
    let mut pad = headless::pad(id, "standard");
    headless::tap(&mut sim, &mut pad, 0);
    headless::key(&mut sim, "Escape");
    headless::choose(&mut sim, "Controls");
    headless::choose(&mut sim, "Gamepad");
    headless::focus_row(&mut sim, "Dead zone");
    headless::key(&mut sim, "ArrowRight");
    let changed = |sim: &Sim| pause(sim)["rows"].to_string().contains(&format!("{}   13 %", lang::say("Dead zone")));
    assert!(changed(&sim), "{}", pause(&sim)["rows"]);
    reveal(&mut sim, "Reset all");
    tap_row(&mut sim, "Reset all", 0.5);
    frames(&mut sim, 200);
    assert!(changed(&sim), "a tap reset it");
    let r = row(&sim, "Reset all").unwrap();
    let (x, y) = point(&r, (0.5, 0.5));
    assert!(sim.touch_down(1, x, y));
    until(&mut sim, 3000, "the hold", |sim| pause(sim)["rows"].to_string().contains(&format!("{}   12 %", lang::say("Dead zone"))));
    sim.touch_up(1);
}

/// An iPhone in Safari, upright and on its side: each row of the menu that
/// has a screen opens it, wherever on the row the finger is.
#[test]
fn each_row_opens_its_screen_on_a_phone() {
    let mut sim = start();
    let mut wrong = Vec::new();
    for (w, h) in [(390.0, 699.0), (750.0, 365.0)] {
        sim.resize((w * RATIO) as u32, (h * RATIO) as u32);
        sim.show_touch(Some((w as f64, h as f64)));
        frames(&mut sim, 2);
        for label in ["Aircraft", "Airport", "Weather", "Time", "Weight & balance", "Controls", "Credits"] {
            for at in [0.1, 0.5, 0.9] {
                // Closed and opened again, the list is at its top. The flight
                // goes on once what the menu staged is ready.
                while sim.body("data-pause").is_some() {
                    headless::key(&mut sim, "Escape");
                    until(&mut sim, 600, "the menu idle", |sim| sim.body("data-pause").is_none() || pause(sim)["busy"] == false);
                }
                headless::key(&mut sim, "Escape");
                assert_eq!(menu(&sim), "Paused");
                reveal(&mut sim, label);
                let r = row(&sim, label).unwrap_or_else(|| panic!("{w} by {h}: no {label}: {}", sim.touch_drawn()));
                let (x, y) = point(&r, (at, 0.5));
                sim.touch_down(1, x, y);
                sim.touch_up(1);
                frames(&mut sim, 2);
                if menu(&sim) != label {
                    wrong.push(format!("{w} by {h}: {label} at {at}: {:?}", menu(&sim)));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
