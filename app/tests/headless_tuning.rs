//! A pad's tuning (`input::tuning`), without a browser and without a GPU
//! (`//app:headless`): given by the address, or kept for the pad by its
//! id, and felt in the controls at once; the Gamepad screen's live
//! readout; its rows, which tune the pad and the mouse yoke and write
//! the address.
//!
//! What is kept is in the simulator's own store (`Sim::set_layout`),
//! where the page uses the browser's storage.

use headless::{button, choose, control, focus_row, frames, json, key, menu, pad, pause, settled, tap, until};
use serde_json::Value;

type Sim = headless::Sim;

const ID: &str = "Fake Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)";
const QUERY: &str = "?still&date=2026-04-20&time=17:30";

/// The simulator with `query`, and what `kept` has for the pad `id`;
/// the pad woken by a press.
fn open(query: &str, id: &str, kept: &[(&str, &str)]) -> (Sim, input::Pad) {
    let mut sim = settled(&format!("{QUERY}&{}{query}", headless::PLAIN), headless::SMALL);
    for (key, value) in kept {
        sim.set_layout(key, value);
    }
    let mut p = pad(id, "standard");
    tap(&mut sim, &mut p, 2);
    (sim, p)
}

/// The pad as it is now, and the frames that take it.
fn give(sim: &mut Sim, pad: &mut input::Pad) {
    pad.timestamp += 1.0;
    sim.set_pads(vec![pad.clone()]);
    frames(sim, 4);
}

/// The pitch the stick held back `back` of its travel gives.
fn pitch(sim: &mut Sim, pad: &mut input::Pad, back: f64) -> f64 {
    pad.axes[1] = back;
    give(sim, pad);
    let p = control(sim, "pitch");
    pad.axes[1] = 0.0;
    give(sim, pad);
    p
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The standard shaping: a 12 % dead zone and 30 % of cubic.
fn standard(back: f64) -> f64 {
    let r: f64 = (back - 0.12) / 0.88;
    0.3 * r.powi(3) + 0.7 * r
}

/// Sets the scene again with `query`, as an address opened, and wakes
/// the pad.
fn again(sim: &mut Sim, pad: &mut input::Pad, query: &str) {
    sim.set_pads(vec![]);
    frames(sim, 2);
    sim.set_scene(&format!("{QUERY}&{}{query}", headless::PLAIN)).expect("the scene");
    until(sim, 900, "a complete picture", |sim| sim.body("data-settled").as_deref() == Some("true"));
    tap(sim, pad, 2);
}

#[test]
fn a_tuning_is_felt_and_kept_by_the_pad() {
    // Nothing set: the standard shaping.
    let (mut sim, mut p) = open("", ID, &[]);
    let sim = &mut sim;
    let felt = pitch(sim, &mut p, 0.5);
    assert!(close(felt, standard(0.5)), "{felt}");

    // The address's preset: linear past a 6 % dead zone.
    again(sim, &mut p, "&stick=direct");
    let felt = pitch(sim, &mut p, 0.5);
    assert!(close(felt, (0.5 - 0.06) / 0.94), "{felt}");

    // The address's numbers, and pitch turned round.
    again(sim, &mut p, "&stick=20,0,7&invert=pitch");
    let felt = pitch(sim, &mut p, 0.6);
    assert!(close(felt, -(0.6 - 0.2) / 0.8), "{felt}");

    // Kept for this pad, and for this pad alone.
    let key = format!("tune:{ID}");
    let kept = [(key.as_str(), r#"{"deadzone": 0.06, "curve": 0, "snap": 3}"#)];
    let (mut sim, mut p) = open("", ID, &kept);
    let sim = &mut sim;
    let felt = pitch(sim, &mut p, 0.5);
    assert!(close(felt, (0.5 - 0.06) / 0.94), "kept: {felt}");
    let mut other = pad("Other Pad (STANDARD GAMEPAD Vendor: 045e Product: 0b13)", "standard");
    again(sim, &mut other, "");
    let felt = pitch(sim, &mut other, 0.5);
    assert!(close(felt, standard(0.5)), "another pad: {felt}");
}

fn readout(sim: &Sim) -> Value {
    json(sim, "data-readout")
}

/// Opens Controls › Gamepad from the pause menu with the keys.
fn gamepad_screen(sim: &mut Sim) {
    key(sim, "Escape");
    until(sim, 600, "Paused", |sim| menu(sim) == "Paused");
    choose(sim, "Controls");
    until(sim, 600, "Controls", |sim| menu(sim) == "Controls");
    choose(sim, "Gamepad");
    until(sim, 600, "Gamepad", |sim| menu(sim) == "Gamepad");
}

#[test]
fn the_gamepad_screen_reads_the_pad_out_live() {
    let (mut sim, mut p) = open("&invert=roll", ID, &[]);
    let sim = &mut sim;
    gamepad_screen(sim);
    let focus = pause(sim)["focus"].clone();

    // The left stick back and right, R2 half in, X held: raw beside out.
    p.axes[0] = 0.35;
    p.axes[1] = 0.6;
    p.buttons[7] = 0.5;
    p.buttons[2] = 1.0;
    give(sim, &mut p);
    let r = readout(sim);
    let shown = &r["pad"];
    assert_eq!((shown["left"]["raw"][0].as_f64(), shown["left"]["raw"][1].as_f64()), (Some(0.35), Some(0.6)), "{r}");
    let out = |i: usize| shown["left"]["out"][i].as_f64().unwrap();
    // Roll turned round: out the other way; pitch as it comes, shaped.
    assert!(out(0) < 0.0 && out(1) > 0.0 && out(1) < 0.6, "{r}");
    assert_eq!(shown["triggers"][1]["raw"].as_f64(), Some(0.5));
    assert!(close(shown["triggers"][1]["out"].as_f64().unwrap(), (0.5 - 0.12) / 0.88), "{r}");
    assert_eq!(shown["held"][2], true, "{r}");
    // What the aircraft takes: the pitch out, the rudder from R2.
    assert!(close(r["controls"]["pitch"].as_f64().unwrap(), out(1)), "{r}");
    assert!(r["controls"]["yaw"].as_f64().unwrap() > 0.0, "{r}");
    // The sticks, the triggers and X work nothing in the menu.
    assert_eq!(pause(sim)["focus"], focus);
    assert_eq!(menu(sim), "Gamepad");

    // Let go: centred.
    p.axes = vec![0.0; 4];
    p.buttons[7] = 0.0;
    p.buttons[2] = 0.0;
    give(sim, &mut p);
    let r = readout(sim);
    let out = &r["pad"]["left"]["out"];
    assert_eq!((out[0].as_f64(), out[1].as_f64()), (Some(0.0), Some(0.0)), "{r}");
}

/// The screen's row that starts with `label`.
fn row(sim: &Sim, label: &str) -> String {
    let rows = pause(sim)["rows"].clone();
    rows.as_array().and_then(|r| r.iter().filter_map(|r| r.as_str()).find(|r| r.starts_with(label))).unwrap_or("").to_string()
}

#[test]
fn the_gamepad_screen_tunes_the_pad() {
    let key_of = format!("tune:{ID}");
    let (mut sim, mut p) = open("", ID, &[]);
    let sim = &mut sim;
    gamepad_screen(sim);
    // Good to go: every row at its default.
    assert_eq!(row(sim, "Feel"), "Feel   Standard");
    assert_eq!(row(sim, "Dead zone"), "Dead zone   12 %");
    assert_eq!(row(sim, "Invert pitch"), "Invert pitch   off");

    // A preset writes its numbers into the rows, felt at once, kept in
    // the address and for the pad.
    focus_row(sim, "Feel");
    key(sim, "ArrowLeft");
    assert_eq!(row(sim, "Feel"), "Feel   Relaxed");
    assert_eq!(row(sim, "Dead zone"), "Dead zone   18 %");
    assert_eq!(row(sim, "Curve"), "Curve   50 %");
    assert_eq!(row(sim, "Snap"), "Snap   10 °");
    assert!(sim.address().contains("stick=relaxed"), "{}", sim.address());
    assert!(sim.layout(&key_of).is_some_and(|s| s.contains("0.18")), "{:?}", sim.layout(&key_of));
    p.axes[1] = 0.15;
    give(sim, &mut p);
    assert_eq!(readout(sim)["pad"]["left"]["out"][1].as_f64(), Some(0.0), "inside relaxed's dead zone");
    p.axes[1] = 0.0;
    give(sim, &mut p);

    // A number changed: the feel is custom; Enter puts it back.
    focus_row(sim, "Curve");
    key(sim, "ArrowRight");
    assert_eq!(row(sim, "Curve"), "Curve   55 %");
    assert_eq!(row(sim, "Feel"), "Feel   Custom");
    assert!(sim.address().contains("stick=18,55,10"), "{}", sim.address());
    key(sim, "Enter");
    assert_eq!(row(sim, "Curve"), "Curve   30 %");

    // Pitch turned round, felt in the aircraft's controls.
    focus_row(sim, "Invert pitch");
    key(sim, "Enter");
    assert_eq!(row(sim, "Invert pitch"), "Invert pitch   on");
    assert!(sim.address().contains("invert=pitch"), "{}", sim.address());
    p.axes[1] = 0.6;
    give(sim, &mut p);
    let felt = readout(sim)["controls"]["pitch"].as_f64().unwrap();
    assert!(felt < 0.0, "{felt}");
    p.axes[1] = 0.0;
    give(sim, &mut p);

    // Kept for the pad: a simulator without the address has it.
    let kept = sim.layout(&key_of).expect("a tuning kept");
    let (mut sim, mut p) = open("", ID, &[(key_of.as_str(), kept.as_str())]);
    let sim = &mut sim;
    gamepad_screen(sim);
    assert_eq!(row(sim, "Invert pitch"), "Invert pitch   on");
    assert_eq!(row(sim, "Dead zone"), "Dead zone   18 %");

    // RESET ALL: a press does nothing; held, everything is the default.
    focus_row(sim, "Reset all");
    button(sim, &mut p, 0, true);
    assert_eq!(row(sim, "Dead zone"), "Dead zone   18 %", "not yet");
    until(sim, 3000, "the hold", |sim| row(sim, "Dead zone") == "Dead zone   12 %");
    button(sim, &mut p, 0, false);
    assert_eq!(row(sim, "Invert pitch"), "Invert pitch   off");
    let address = sim.address();
    assert!(!address.contains("stick=") && !address.contains("invert="), "{address}");
    assert_eq!(sim.layout(&key_of), None);
}

/// With the mouse flying: its travel and its wheel's way are rows, kept
/// in the address's `mouse=` and in the store.
#[test]
fn the_mouse_yoke_is_tuned_on_the_gamepad_screen() {
    let sim = &mut settled(&format!("{QUERY}&{}&mouse=600", headless::PLAIN), headless::SMALL);
    // A click on the picture flies by mouse; a move makes it the pad.
    assert!(sim.mouse_may_capture());
    sim.mouse_captured();
    sim.mouse_moved(60.0, 0.0);
    frames(sim, 3);
    // The first Escape lets go of the mouse; the screen's helper pauses.
    key(sim, "Escape");
    frames(sim, 2);
    gamepad_screen(sim);
    assert_eq!(readout(sim)["name"], "mouse");
    assert_eq!(row(sim, "Travel"), "Travel   600 px");
    assert_eq!(row(sim, "Reverse wheel"), "Reverse wheel   off");
    assert_eq!(row(sim, "Trigger dead zone"), "", "a mouse has no triggers");

    focus_row(sim, "Travel");
    key(sim, "ArrowRight");
    assert_eq!(row(sim, "Travel"), "Travel   650 px");
    focus_row(sim, "Reverse wheel");
    key(sim, "Enter");
    assert_eq!(row(sim, "Reverse wheel"), "Reverse wheel   on");
    assert!(sim.address().contains("mouse=650,8,-40"), "{}", sim.address());
    assert_eq!(sim.layout("mouse").as_deref(), Some("650,8,-40"));
    // Enter on Travel: back to its default.
    focus_row(sim, "Travel");
    key(sim, "Enter");
    assert_eq!(row(sim, "Travel"), "Travel   400 px");
}

/// Set up gamepad with a pad there: its questions are the rows of the
/// screen it was chosen on, until Escape.
#[test]
fn the_setup_asks_on_the_gamepad_screen() {
    let (mut sim, _) = open("", ID, &[]);
    let sim = &mut sim;
    gamepad_screen(sim);
    choose(sim, "Set up gamepad");
    frames(sim, 2);
    let rows = |sim: &Sim| pause(sim)["rows"].to_string();
    assert!(rows(sim).contains("Setting up"), "{}", rows(sim));
    key(sim, "Escape");
    until(sim, 60, "the tuning's rows", |sim| rows(sim).contains("Dead zone"));
}
