//! A recorded flight replays exactly (record/README.md, "Replay").
//!
//! One simulator flies a scripted flight while it records: a pad's
//! stick moves, keys are held and let go, the camera changes. The
//! record is decoded, and a second simulator replays it from its first
//! key item. Each replayed frame puts the aircraft where the recorded
//! frame had it, and the flight at the end is the same, bit for bit.
//!
//! The simulators run one after the other on the test's thread: the
//! site and the clock are the thread's. The clock is held, so the time
//! steps are the test's and not the machine's.

use headless::Sim;
use record::{Item, Key};

/// The flight: over the bay, by day, in the air, with little drawn.
fn query() -> String {
    format!("?lat=37.55&lon=-122.2&agl=600&heading=300&date=2026-04-20&time=17:30&{}", headless::PLAIN)
}

/// A display at 60 Hz with one frame in five late, as a loaded GPU
/// gives them.
fn step_ms(n: usize) -> f64 {
    if n % 5 == 4 { 33.4 } else { 16.7 }
}

/// Flies `frames` frames while recording; returns the record's bytes
/// and the flight at the end as JSON.
fn fly_and_record(frames: usize) -> (Vec<u8>, String) {
    let mut sim = headless::loaded(&query(), headless::SMALL);
    app::native::hold_clock();
    sim.record();
    let mut pad = headless::pad("Test pad (STANDARD GAMEPAD Vendor: 045e Product: 028e)", "standard");
    let mut bytes = Vec::new();
    for n in 0..frames {
        app::native::skip_clock(step_ms(n));
        // The stick: a slow roll right and back, and a pull.
        let t = n as f64 / 60.0;
        pad.axes[0] = (0.4 * (t * 1.3).sin() * 64.0).round() / 64.0;
        pad.axes[1] = if (60..120).contains(&n) { -0.5 } else { 0.0 };
        pad.timestamp = app::native::now();
        sim.set_pads(vec![pad.clone()]);
        match n {
            30 => sim.key_down("KeyR", "r", false),
            70 => sim.key_up("KeyR"),
            90 => sim.key_down("KeyC", "c", false),
            91 => sim.key_up("KeyC"),
            _ => {}
        }
        sim.fly();
        if sim.tape_full() {
            bytes.extend(sim.swap_tape(Vec::new()).unwrap().0);
        }
    }
    bytes.extend(sim.swap_tape(Vec::new()).unwrap().0);
    (bytes, sim.flight_json())
}

/// Replays `items` from their first key item; returns the flight at the
/// end as JSON, and the largest distance (m) and angle (rad) between a
/// replayed frame's aircraft and the recorded one's.
fn replay(items: &[Item]) -> (String, f64, f64, usize) {
    let at = items.iter().position(|i| matches!(i, Item::Key(_))).expect("a key item");
    let Item::Key(key) = &items[at] else { unreachable!() };
    let key: &Key = key;
    let mut sim: Sim = headless::start(&format!("{}&fidelity=fed&sound=off", key.address), headless::SMALL);
    app::native::hold_clock();
    sim.replay_key(key).unwrap();
    let (mut distance, mut angle, mut frames) = (0.0f64, 0.0f64, 0);
    for item in &items[at + 1..] {
        match item {
            Item::Frame(frame) => {
                let mut waits = 0;
                while !sim.ground_ready() || (!sim.completed() && frame.flags & record::flags::COMPLETE != 0) {
                    sim.replay_wait();
                    waits += 1;
                    assert!(waits < 2000, "the ground never came: ground {}, completed {}, unready {:?}", sim.ground_ready(), sim.completed(), sim.body("data-unready"));
                }
                let (d, a) = sim.replay_frame(frame);
                distance = distance.max(d);
                angle = angle.max(a);
                frames += 1;
            }
            other => sim.replay_item(other),
        }
    }
    (sim.flight_json(), distance, angle, frames)
}

#[test]
fn a_recorded_flight_replays_exactly() {
    let (bytes, recorded) = fly_and_record(360);
    let (items, clean) = record::decode(&bytes);
    assert!(clean);
    let frames = items.iter().filter(|i| matches!(i, Item::Frame(_))).count();
    let keys = items.iter().filter(|i| matches!(i, Item::Key(_))).count();
    assert_eq!(frames, 360);
    assert!(keys >= 2, "a key item each {} ms: {keys}", record::KEY_EVERY);
    eprintln!("replay: {} bytes for {frames} frames, {:.0} bytes a frame before compression", bytes.len(), bytes.len() as f64 / frames as f64);
    let (replayed, distance, angle, flown) = replay(&items);
    eprintln!("replay: {flown} frames; largest distance {distance:e} m, angle {angle:e} rad");
    assert_eq!(flown, 359, "every frame after the first key item");
    // Each frame is where the recorded one was: the attitude as the
    // record keeps it, in f32.
    assert_eq!(distance, 0.0);
    assert!(angle < 1e-6, "{angle}");
    assert_eq!(replayed, recorded, "the flight at the end");
}
