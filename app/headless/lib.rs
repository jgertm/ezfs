//! The simulator without a browser and without a GPU, for tests of what
//! it does: `app::native::Sim`, the page's own start and frames, on
//! wgpu's no-op device (`render::NativeTarget::Null`). Keys, pads, the
//! pointer and the mouse go in as the native program gives them; what
//! the page would publish in its `<body>` (`data-flight`,
//! `data-controls`, `data-pause`) is read back.
//!
//! Nothing is drawn: a test of the picture is a `browser_test`.

use std::path::PathBuf;
use std::time::Instant;

pub use app::native::Sim;
use serde_json::Value;

/// The site's tars, as the build lists them (`:site_tars`).
const TARS: &str = "app/headless/site_tars.txt";

/// Starts the simulator as the page with `query` as its address would
/// start, `width` by `height` pixels. The site is the test's runfiles.
pub fn start(query: &str, (width, height): (u32, u32)) -> Sim {
    let root = PathBuf::from(".");
    let tars = std::fs::read_to_string(root.join(TARS)).unwrap_or_else(|e| panic!("{TARS}: {e}"));
    let site = site::Site::open(&root, &tars).unwrap_or_else(|e| panic!("the site: {e}"));
    let options = app::native::Options { target: render::NativeTarget::Null, present: wgpu::PresentMode::Fifo, size: (width, height), site };
    let began = Instant::now();
    let sim = Sim::start(options, query).unwrap_or_else(|e| panic!("the start with {query:?}: {e}"));
    eprintln!("headless: started {query:?} in {:.2} s", began.elapsed().as_secs_f64());
    sim
}

/// Frames of flight, as the display asks for them.
pub fn frames(sim: &mut Sim, n: usize) {
    for _ in 0..n {
        sim.fly();
    }
}

/// Frames until `done` says so; panics after `most` of them.
pub fn until(sim: &mut Sim, most: usize, what: &str, done: impl Fn(&Sim) -> bool) -> usize {
    for n in 0..most {
        if done(sim) {
            return n;
        }
        sim.fly();
    }
    panic!("{what}: not after {most} frames");
}

/// An attribute of the page's `<body>` that holds JSON, parsed.
pub fn json(sim: &Sim, name: &str) -> Value {
    let text = sim.body(name).unwrap_or_else(|| panic!("the page has no {name}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}: {text}"))
}

/// A key pressed and let go, by its `KeyboardEvent.code` and `.key`,
/// and the frame that shows what it did.
pub fn press(sim: &mut Sim, code: &str, key: &str) {
    sim.key_down(code, key, false);
    sim.key_up(code);
    sim.fly();
}

/// A key whose `.key` is its `.code`: Escape, Enter, the arrows.
pub fn key(sim: &mut Sim, code: &str) {
    press(sim, code, code);
}

/// The menu that is open, by its title, or "".
pub fn menu(sim: &Sim) -> String {
    sim.body("data-menu").unwrap_or_default()
}

/// What the pause menu shows: the page's `data-pause`.
pub fn pause(sim: &Sim) -> Value {
    json(sim, "data-pause")
}

/// Moves the menu's focus with the arrows to the first row `is` says,
/// of its label and its action.
fn focus(sim: &mut Sim, what: &str, is: impl Fn(&str, &Value) -> bool) {
    let state = pause(sim);
    let rows = state["rows"].as_array().unwrap_or_else(|| panic!("no menu is open for {what}"));
    let target = rows.iter().zip(state["actions"].as_array().expect("a row has an action")).position(|(r, a)| is(r.as_str().unwrap_or(""), a));
    let target = target.unwrap_or_else(|| panic!("no {what} in {state}"));
    for _ in 0..=rows.len() {
        let at = pause(sim)["focus"].as_u64().expect("a focus") as usize;
        if at == target {
            return;
        }
        key(sim, if target > at { "ArrowDown" } else { "ArrowUp" });
    }
    panic!("the focus did not come to {what}");
}

/// Focuses the first row whose label starts with `label`.
pub fn focus_row(sim: &mut Sim, label: &str) {
    focus(sim, label, |row, _| row.starts_with(label));
}

/// Chooses the first row whose label starts with `label`: Enter on it.
pub fn choose(sim: &mut Sim, label: &str) {
    focus_row(sim, label);
    key(sim, "Enter");
}

/// Focuses the row of an action, by its kind and value.
pub fn focus_action(sim: &mut Sim, kind: &str, value: &str) {
    focus(sim, &format!("{kind} {value}"), |_, a| a["kind"] == kind && a["value"] == value);
}

/// Chooses the row of an action, by its kind and value.
pub fn act(sim: &mut Sim, kind: &str, value: &str) {
    focus_action(sim, kind, value);
    key(sim, "Enter");
}

/// Turns a picker, the field `id`'s row, with → until its row says
/// `value`.
pub fn pick(sim: &mut Sim, id: &str, value: &str) {
    focus_action(sim, "field", id);
    for _ in 0..16 {
        let state = pause(sim);
        let row = state["actions"].as_array().and_then(|a| a.iter().find(|a| a["kind"] == "field" && a["value"] == id)).expect("the field's row");
        if row["label"].as_str().unwrap_or("").to_lowercase().ends_with(&value.to_lowercase()) {
            return;
        }
        key(sim, "ArrowRight");
    }
    panic!("{id} never came to {value}");
}

/// Types `text` into the field `id` in place of what it has.
pub fn fill(sim: &mut Sim, id: &str, text: &str) {
    act(sim, "field", id);
    for _ in pause(sim)["editing"]["value"].as_str().unwrap_or("").chars() {
        key(sim, "Backspace");
    }
    for c in text.chars() {
        press(sim, "Unidentified", &c.to_string());
    }
    key(sim, "Enter");
}

/// A gamepad in the browser's standard layout, nothing pressed.
pub fn pad(id: &str, mapping: &str) -> input::Pad {
    input::Pad { index: 0, id: id.into(), mapping: mapping.into(), timestamp: 1.0, axes: vec![0.0; 4], buttons: vec![0.0; 17], ..Default::default() }
}

/// A pad's button pressed or let go, and the frames that take it.
pub fn button(sim: &mut Sim, pad: &mut input::Pad, button: usize, down: bool) {
    pad.buttons[button] = if down { 1.0 } else { 0.0 };
    pad.timestamp += 1.0;
    sim.set_pads(vec![pad.clone()]);
    frames(sim, 2);
}

/// A pad's button pressed and let go.
pub fn tap(sim: &mut Sim, pad: &mut input::Pad, b: usize) {
    button(sim, pad, b, true);
    button(sim, pad, b, false);
}
