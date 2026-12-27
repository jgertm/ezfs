//! The fidelity's choice of rate on displays of 60, 90, 120 and 144 Hz, with and without display modes that the
//! program can set (`render::scale`, "Display modes"; app/src/fidelity.rs). The controller is fed (`fidelity=fed`):
//! the test gives the display's ticks and the frames of a modelled device, and sets the panel to the display that
//! the level asks for (`render::scale::State::wanted`) after `SWITCH`, where the panel has that mode.
//!
//! A frame of `ms` at full scale and full detail: half of it is the page's own time, and the GPU's is 15% fixed and
//! 85% with the pixels. Each rung of the detail ladder saves a fifth of the page's time and of the GPU's fixed part.

use serde_json::{Value, json};

/// The Deck's picture, so that the scale has room to move (`render::scale::bounds`).
const SIZE: (u32, u32) = (1280, 800);
/// How long a panel takes to change its rate, ms: gamescope's hysteresis is 600 ms.
const SWITCH: f64 = 600.0;
/// Simulated seconds of each flight.
const SECONDS: f64 = 60.0;
const QUERY: &str = "?agl=900&speed=60&heading=310&date=2026-04-20&time=17:30&fidelity=fed";

/// What the fidelity settled at: `data-fidelity` (`Fidelity::describe`), and the panel's rate at the end.
struct Flown {
    fidelity: Value,
    panel: f64,
}

impl Flown {
    fn rate(&self) -> f64 {
        self.fidelity["rate"].as_f64().expect("rate")
    }
    fn wanted(&self) -> f64 {
        self.fidelity["wanted"].as_f64().expect("wanted")
    }
    fn scale(&self) -> f64 {
        self.fidelity["scale"].as_f64().expect("scale")
    }
}

/// The frame's cost at the level `f`, ms: (page, GPU).
fn cost(ms: f64, f: &Value) -> (f64, f64) {
    let scale = f["scale"].as_f64().expect("scale") / f["most"].as_f64().expect("most");
    let rung = 0.8f64.powi(f["rung"].as_i64().expect("rung") as i32);
    (0.5 * ms * rung, 0.15 * ms * rung + 0.85 * ms * scale * scale)
}

/// Flies a device whose frame is `ms` at full scale on a panel of `hz` that the program can set to each of `modes`.
fn fly(sim: &mut headless::Sim, hz: f64, modes: &[f64], ms: f64) -> Flown {
    sim.set_scene(&format!("{QUERY}&{}", headless::PLAIN)).expect("the scene");
    let feed = |sim: &mut headless::Sim, inputs: Value| -> Value {
        let said = sim.feed_fidelity(&inputs.to_string()).expect("the flight has a fidelity, and the inputs are inputs");
        serde_json::from_str(&said).expect("data-fidelity is JSON")
    };
    let mut f = feed(sim, json!([{"modes": modes}]));
    let (mut panel, mut setting): (f64, Option<(f64, f64)>) = (hz, None);
    let (mut now, mut given, mut gpu_free, mut last_done) = (0.0, f64::NEG_INFINITY, 0.0f64, 0.0f64);
    while now < SECONDS * 1000.0 {
        if let Some((_, to)) = setting.filter(|(at, _)| *at <= now) {
            panel = to;
            setting = None;
        }
        let tick = 1000.0 / panel;
        let mut inputs = vec![json!({"tick": now})];
        let rate = f["rate"].as_f64().expect("rate");
        let (cpu, gpu) = cost(ms, &f);
        // A frame where one of the rate has passed, less half a tick, and the GPU is free by the next tick.
        if now - given >= 1000.0 / rate - tick / 2.0 && gpu_free <= now + tick && now - given >= cpu {
            let done = gpu_free.max(now + cpu) + gpu;
            inputs.push(json!({"frame": [done, done - last_done, cpu, gpu]}));
            (given, gpu_free, last_done) = (now, done, done);
        }
        f = feed(sim, Value::Array(inputs));
        let wanted = f["wanted"].as_f64().expect("wanted");
        if modes.iter().any(|m| (m - wanted).abs() < 0.5) && (wanted - panel).abs() > 0.5 && setting.is_none_or(|(_, to)| to != wanted) {
            setting = Some((now + SWITCH, wanted));
        }
        now += tick;
    }
    eprintln!("headless: {hz} Hz, modes {modes:?}, {ms} ms: rate {}, scale {}, rung {}, panel {panel} Hz", f["rate"], f["scale"], f["rung"]);
    Flown { fidelity: f, panel }
}

fn sim() -> headless::Sim {
    let mut sim = headless::start(&format!("{QUERY}&{}", headless::PLAIN), SIZE);
    headless::frames(&mut sim, 1);
    sim
}

/// A Steam Deck OLED's 90 Hz panel. A frame of 16.5 ms holds 60 where the panel can be set to 60, and 45 where it
/// cannot. A frame of 12 ms would hold 90 only at a smaller picture, and holds 60. A frame of 8 ms holds 90. A frame of
/// 26 ms holds 45, which only 90 Hz paces.
#[test]
fn a_ninety_hz_panel() {
    let mut sim = sim();
    let both = [90.0, 60.0];
    let flown = fly(&mut sim, 90.0, &both, 16.5);
    assert_eq!((flown.rate(), flown.wanted(), flown.panel), (60.0, 60.0, 60.0), "{}", flown.fidelity);
    let fixed = fly(&mut sim, 90.0, &[], 16.5);
    assert_eq!((fixed.rate(), fixed.wanted(), fixed.panel), (45.0, 90.0, 90.0), "{}", fixed.fidelity);
    // Gamescope's Xwayland lists one rate: the same as no modes.
    let one = fly(&mut sim, 90.0, &[90.0], 16.5);
    assert_eq!((one.rate(), one.panel), (45.0, 90.0), "{}", one.fidelity);
    let over = fly(&mut sim, 90.0, &both, 12.0);
    assert_eq!((over.rate(), over.panel, over.scale()), (60.0, 60.0, 1.0), "{}", over.fidelity);
    let light = fly(&mut sim, 90.0, &[], 8.0);
    assert_eq!((light.rate(), light.panel, light.scale()), (90.0, 90.0, 1.0), "{}", light.fidelity);
    let heavy = fly(&mut sim, 90.0, &both, 26.0);
    assert_eq!((heavy.rate(), heavy.panel), (45.0, 90.0), "{}", heavy.fidelity);
}

/// A 60 Hz panel holds 60 where its frame does, and 30 where it does not.
#[test]
fn a_sixty_hz_panel() {
    let mut sim = sim();
    let flown = fly(&mut sim, 60.0, &[60.0], 16.5);
    assert_eq!((flown.rate(), flown.panel), (60.0, 60.0), "{}", flown.fidelity);
    let heavy = fly(&mut sim, 60.0, &[60.0], 26.0);
    assert_eq!((heavy.rate(), heavy.panel), (30.0, 60.0), "{}", heavy.fidelity);
}

/// A 120 Hz panel paces 60 itself, and is not set to another rate for it. A 144 Hz panel is set to 120 for 60.
#[test]
fn panels_of_120_and_144_hz() {
    let mut sim = sim();
    let flown = fly(&mut sim, 120.0, &[120.0, 60.0], 16.5);
    assert_eq!((flown.rate(), flown.panel), (60.0, 120.0), "{}", flown.fidelity);
    // Where 120 Hz is a mode, 60 at full scale is held on it; where not, 48, for 72 would cost the picture's size.
    let flown = fly(&mut sim, 144.0, &[144.0, 120.0, 60.0], 16.5);
    assert_eq!((flown.rate(), flown.panel, flown.scale()), (60.0, 120.0, 1.0), "{}", flown.fidelity);
    let fixed = fly(&mut sim, 144.0, &[], 16.5);
    assert_eq!(fixed.panel, 144.0, "{}", fixed.fidelity);
    assert_eq!((fixed.rate(), fixed.scale()), (48.0, 1.0), "{}", fixed.fidelity);
}
