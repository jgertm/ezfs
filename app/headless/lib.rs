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

/// The index of the site's tars, which the build makes
/// (`//web:terrain_tars_index`).
const TARS: &str = "web/terrain_tars.index";

/// A window for a test that does not use the pointer: as wide as the
/// menus' rows need, and short. The scene's detail follows the
/// window's height, and a short window loads fewer tiles.
pub const SMALL: (u32, u32) = (640, 100);

/// A scene with little in it, for a test that looks at none of it:
/// the ground chosen as for a picture a quarter as tall, and no
/// landmarks, buildings, roads, lamps or shadows. The ground the
/// aircraft stands and flies on is the same. Its picture is complete
/// in a fraction of the frames.
pub const PLAIN: &str = "detail=0.25&landmarks=off&lamps=off&shadows=off&casters=off&buildings=none&roads=off";

/// Starts the simulator as the page with `query` as its address would
/// start, `width` by `height` pixels. The site is the test's runfiles.
pub fn start(query: &str, size: (u32, u32)) -> Sim {
    let began = Instant::now();
    let sim = try_start(query, size).unwrap_or_else(|e| panic!("the start with {query:?}: {e}"));
    eprintln!("headless: started {query:?} in {:.2} s", began.elapsed().as_secs_f64());
    sim
}

/// As `start`; an address the simulator cannot start with is the error
/// the page would show.
pub fn try_start(query: &str, size: (u32, u32)) -> Result<Sim, String> {
    try_start_without(query, size, "")
}

/// As `start`, the files of the directory `over` in the place of the site's.
pub fn start_over(query: &str, size: (u32, u32), over: PathBuf) -> Sim {
    start_site(query, size, site::Site { over: Some(over), ..open_site() }).unwrap_or_else(|e| panic!("the start with {query:?}: {e}"))
}

/// As `try_start`, from a site whose tars do not have the file `gone`.
pub fn try_start_without(query: &str, size: (u32, u32), gone: &str) -> Result<Sim, String> {
    let mut site = open_site();
    assert_eq!(site.tarred.remove(gone).is_some(), !gone.is_empty(), "{gone}: not in the site's tars");
    start_site(query, size, site)
}

/// The site in the test's runfiles.
fn open_site() -> site::Site {
    let root = PathBuf::from(".");
    let tars = std::fs::read_to_string(root.join(TARS)).unwrap_or_else(|e| panic!("{TARS}: {e}"));
    site::Site::open_indexed(&root, &tars).unwrap_or_else(|e| panic!("the site: {e}"))
}

static ASIDE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Has other threads prepare the files and the meshes, as the native
/// program does: for a test in a program of its own, before its first start.
pub fn prepare_aside() {
    ASIDE.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn start_site(query: &str, (width, height): (u32, u32), site: site::Site) -> Result<Sim, String> {
    // A test's second target runs it in another language (`TRANSLATED`, app/BUILD.bazel).
    let language = std::env::var("HEADLESS_LANGUAGE").map_or(String::new(), |code| format!("&lang={code}"));
    Sim::start(options(site, (width, height)), &format!("{query}{language}"))
}

fn options(site: site::Site, size: (u32, u32)) -> app::native::Options {
    // As the page does: a count of frames is then the same on any machine.
    if !ASIDE.load(std::sync::atomic::Ordering::Relaxed) {
        app::native::prepare_inline();
    }
    app::native::Options { target: render::NativeTarget::Null, present: wgpu::PresentMode::Fifo, size, live: false, site }
}

/// A simulator that takes `told`, another's `Sim::hand_over` as JSON, up:
/// its place loaded, the flight held; and why it is a plain flight, if so.
pub fn take_up(told: &str, size: (u32, u32)) -> (Sim, app::native::Handover, Option<String>) {
    let told = app::native::Handover::parse(told).unwrap_or_else(|e| panic!("a handover: {e}"));
    let (mut sim, why) = Sim::take_up(options(open_site(), size), || Ok(options(open_site(), size)), &told).unwrap_or_else(|e| panic!("the take-up: {e}"));
    let loaded = (0..900).any(|_| sim.load(true));
    assert!(loaded, "the place taken up never loaded");
    (sim, told, why)
}

/// Frames of flight, as the display asks for them.
pub fn frames(sim: &mut Sim, n: usize) {
    for _ in 0..n {
        sim.fly();
    }
}

/// Frames until `done` says so; panics after `most` of them. A wait of
/// a second or more is reported. A clock that is held
/// (`app::native::hold_clock`) moves on by a frame of 60 Hz for each.
pub fn until(sim: &mut Sim, most: usize, what: &str, done: impl Fn(&Sim) -> bool) -> usize {
    let began = Instant::now();
    for n in 0..most {
        if done(sim) {
            let took = began.elapsed().as_secs_f64();
            if took >= 1.0 {
                eprintln!("headless: {what} after {n} frames, {took:.2} s");
            }
            return n;
        }
        if app::native::clock_held() {
            app::native::skip_clock(1000.0 / 60.0);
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

/// Focuses the first row whose label starts with `label`, which is in
/// English, and the menu is in the language that is set.
pub fn focus_row(sim: &mut Sim, label: &str) {
    let label = lang::say(label);
    focus(sim, &label, |row, _| row.starts_with(&*label));
}

/// Chooses the first row whose label starts with `label`: Enter on it.
pub fn choose(sim: &mut Sim, label: &str) {
    focus_row(sim, label);
    key(sim, "Enter");
}

/// Focuses the row of an action, by its kind and value.
pub fn focus_action(sim: &mut Sim, kind: &str, value: &str) {
    // A row that is no more than its label has that for its value.
    let value = if kind == "row" { lang::say(value) } else { value.into() };
    focus(sim, &format!("{kind} {value}"), |_, a| a["kind"] == kind && a["value"] == *value);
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
        if row["label"].as_str().unwrap_or("").to_lowercase().ends_with(&lang::say(value).to_lowercase()) {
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

/// Has a simulator started with `stepped` fly one more step, a tenth
/// of a second.
pub fn step(sim: &mut Sim) {
    sim.set_body("data-steps", "1");
    until(sim, 600, "a step of the flight", |sim| sim.body("data-steps").as_deref() == Some("0"));
}

/// Steps the flight until `done` says so; panics after `most` steps.
pub fn steps_until(sim: &mut Sim, most: usize, what: &str, done: impl Fn(&Sim) -> bool) {
    let began = Instant::now();
    for n in 0..most {
        if done(sim) {
            let took = began.elapsed().as_secs_f64();
            if took >= 1.0 {
                eprintln!("headless: {what} after {n} steps, {took:.2} s");
            }
            return;
        }
        step(sim);
    }
    panic!("{what}: not after {most} steps");
}

/// What the page says flies, and how: `data-flight`.
pub fn flight(sim: &Sim) -> Value {
    json(sim, "data-flight")
}

/// Where a control is: `data-controls`.
pub fn control(sim: &Sim, name: &str) -> f64 {
    json(sim, "data-controls")[name].as_f64().unwrap_or(f64::NAN)
}

/// A panel's or a readout's text, by its id; "" if it has none.
pub fn text(sim: &Sim, id: &str) -> String {
    sim.text(id).unwrap_or_default()
}

/// An instrument's readout, as a number.
pub fn readout(sim: &Sim, id: &str) -> f64 {
    text(sim, id).replace('+', "").parse().unwrap_or(f64::NAN)
}

/// Holds a key for `steps` of the flight and lets it go; where the
/// control `name` was with the key still down.
pub fn held(sim: &mut Sim, code: &str, key: &str, steps: usize, name: &str) -> f64 {
    sim.key_down(code, key, false);
    for _ in 0..steps {
        step(sim);
    }
    let moved = control(sim, name);
    sim.key_up(code);
    moved
}

/// Starts the simulator and flies it until its scene is loaded: enough
/// for a test that reads no settled state.
pub fn loaded(query: &str, size: (u32, u32)) -> Sim {
    let mut sim = start(query, size);
    until(&mut sim, 900, "the scene loaded", Sim::completed);
    sim
}

/// Starts the simulator and flies it to its first settled picture.
pub fn settled(query: &str, size: (u32, u32)) -> Sim {
    let mut sim = start(query, size);
    until(&mut sim, 900, "a complete picture", |sim| sim.body("data-settled").as_deref() == Some("true"));
    sim
}

/// Resumes the flight from the menu with its key, applying what is
/// staged.
pub fn resume(sim: &mut Sim) {
    press(sim, "KeyP", "p");
    until(sim, 600, "the menu closed", |sim| menu(sim).is_empty());
}

/// Works a row of Aircraft Actions in flight, by its action's name
/// (`actions_rows`), as Enter does, with the list opened for it and shut.
pub fn action(sim: &mut Sim, name: &str) {
    // What the flight shows is some frames old while it flies.
    key(sim, "Digit1");
    until(sim, 600, "the list open", |sim| flight(sim)["actions"] == true);
    let shown = flight(sim);
    let rows: Vec<&str> = shown["actions_rows"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let at = |name: &str| rows.iter().position(|r| *r == name).unwrap_or_else(|| panic!("no {name} in {rows:?}"));
    let down = (at(name) + rows.len() - at(shown["actions_row"].as_str().unwrap())) % rows.len();
    (0..down).for_each(|_| key(sim, "ArrowDown"));
    until(sim, 600, name, |sim| flight(sim)["actions_row"] == name);
    key(sim, "Enter");
    key(sim, "Digit1");
    until(sim, 600, "the list shut", |sim| flight(sim)["actions"] == false);
}

/// Drops what is staged in the menu and resumes the flight.
pub fn discard(sim: &mut Sim) {
    if menu(sim) != "Paused" {
        key(sim, "Escape");
    }
    // Discard is there only when something is staged.
    if pause(sim)["actions"].as_array().is_some_and(|a| a.iter().any(|a| a["kind"] == "discard")) {
        act(sim, "discard", "");
    }
    resume(sim);
}
