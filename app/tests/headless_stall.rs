//! The frame loop never spins or stops without bound (native/src/window.rs).
//! The tests run the simulator headless and give it what Steam's overlay, a hidden window, or a sleep can give:
//! a clock that jumps minutes, a surface that gives no texture, a pad that disappears with a button held,
//! a button held with no release, and the home button.

use std::time::{Duration, Instant};

use app::native::{Pad, skip_clock};

/// In the air, above the height where the flight waits for terrain, by day.
const QUERY: &str = "?agl=900&speed=60&heading=310&date=2026-04-20&time=17:30";

/// The simulation's clock, s.
fn utc(sim: &headless::Sim) -> f64 {
    headless::json(sim, "data-flight")["utc"].as_f64().expect("data-flight has utc")
}

/// A standard-layout pad with the buttons `held` down and the sticks centred.
fn pad(held: &[usize]) -> Pad {
    let mut buttons = vec![0.0; 17];
    for &b in held {
        buttons[b] = 1.0;
    }
    Pad { index: 0, id: "Test pad (STANDARD GAMEPAD Vendor: 045e Product: 028e)".into(), mapping: "standard".into(), timestamp: app::native::now(), axes: vec![0.0; 4], buttons, ..Default::default() }
}

/// Starts in the air and flies until the flight moves.
fn airborne() -> headless::Sim {
    flown(headless::start(&format!("{QUERY}&{}", headless::PLAIN), headless::SMALL))
}

/// Flies `sim` until the flight moves.
fn flown(mut sim: headless::Sim) -> headless::Sim {
    let before = { headless::frames(&mut sim, 1); utc(&sim) };
    headless::until(&mut sim, 600, "the flight moves", |sim| utc(sim) > before);
    assert!(sim.body("data-pause").is_none(), "no menu holds the flight at the start: {:?}", sim.body("data-pause"));
    sim
}

/// Frames of `step` seconds each on the clock: a frame rate the test sets, independent of the machine.
fn frames_of(sim: &mut headless::Sim, frames: usize, step: f64) {
    for _ in 0..frames {
        skip_clock(step * 1000.0);
        sim.fly();
    }
}

/// A gap of ten minutes between two frames (a stopped process, a sleep, a hidden tab) moves the flight
/// by the longest frame (`MAX_FRAME`, 0.1 s), in one frame of bounded time: no catch-up of the steps missed.
#[test]
fn a_long_gap_moves_the_flight_by_one_frame_at_most() {
    let mut sim = airborne();
    let before = utc(&sim);
    skip_clock(600_000.0);
    let began = Instant::now();
    sim.fly();
    let took = began.elapsed();
    let moved = utc(&sim) - before;
    eprintln!("headless: a 600 s gap moved the flight {moved:.3} s in a frame of {:.1} ms", took.as_secs_f64() * 1000.0);
    assert!(moved > 0.0 && moved <= 0.1 + 0.05, "{moved} s");
    assert!(took < Duration::from_secs(2), "{took:?}");
    let flight = headless::json(&sim, "data-flight");
    assert_eq!(flight["crashed"], false, "{flight}");
}

/// A surface that gives no texture (Steam's overlay over a hidden window, a minimised window) does not pace the loop.
/// The loop then waits as `Sim::wait` says: after eight such frames, a quarter of a second between frames.
/// The flight goes on. A picture again ends the waits. A surface lost for three frames is to be made again.
#[test]
fn a_surface_that_gives_no_texture_makes_the_loop_wait() {
    // Each frame asks the surface for its texture, and comes a
    // twentieth of a second after the last: a frame sooner than the
    // display's rate allows is not drawn.
    let mut sim = headless::start(&format!("{QUERY}&{}", headless::PLAIN), headless::SMALL);
    sim.draw_every_frame();
    let mut sim = flown(sim);
    for said in ["timeout", "occluded", "outdated", "validation"] {
        sim.renderer_mut().refuse_surface(Some(said));
        let before = utc(&sim);
        let mut waits = Vec::new();
        for _ in 0..8 {
            frames_of(&mut sim, 1, 0.05);
            waits.push(sim.wait().as_millis());
        }
        eprintln!("headless: surface {said}: waits {waits:?} ms");
        assert_eq!(sim.surface_said(), said);
        assert_eq!(waits, [4, 8, 16, 32, 64, 128, 250, 250], "{said}");
        assert!(utc(&sim) > before, "{said}: the flight goes on");
        assert!(!sim.surface_lost());
        sim.renderer_mut().refuse_surface(None);
        frames_of(&mut sim, 1, 0.05);
        assert_eq!(sim.wait(), Duration::ZERO, "{said}: a picture ends the waits");
    }
    sim.renderer_mut().refuse_surface(Some("lost"));
    frames_of(&mut sim, 2, 0.05);
    assert!(!sim.surface_lost());
    frames_of(&mut sim, 1, 0.05);
    assert!(sim.surface_lost(), "lost for three frames");
    sim.renderer_mut().refuse_surface(None);
    frames_of(&mut sim, 1, 0.05);
    assert!(!sim.surface_lost());
}

/// The display's ticks are the monitor's, not the loop's calls. Told the monitor's rate (`Sim::set_display`), the
/// fidelity's controller has that rate as the display's whatever the time between calls: 0.5 ms (a loop that
/// spins), 4 ms, a tick, 46 ms (a GPU slower than the display). Calls taken as ticks would make calls 4 ms
/// apart a display of 240 Hz, and the rate held a seventh of it. A call that gives no frame waits until the next frame
/// is due: a loop that waits as `Sim::wait` says makes two calls a tick at most, not one each half millisecond, and the
/// call after a wait gives a frame. A wait to a tick of the clock instead lost frames on a Steam Deck: the clock's ticks
/// are not the display's.
#[test]
fn the_display_is_the_monitors_whatever_the_loop_does() {
    const HZ: f64 = 60.0;
    let mut sim = headless::start(&format!("{QUERY}&{}", headless::PLAIN), headless::SMALL);
    sim.draw_every_frame();
    sim.set_display(HZ);
    let mut sim = flown(sim);
    for (step, calls) in [(0.0005, 600), (0.004, 300), (1.0 / HZ, 120), (0.046, 60), (0.002, 400)] {
        for call in 0..calls {
            frames_of(&mut sim, 1, step);
            assert_eq!(sim.display(), Some(HZ), "call {call} of those {} ms apart", step * 1000.0);
        }
    }
    // The loop of the window, for two seconds of the clock: a call, then the wait it asks for, and half a
    // millisecond of the call's own work.
    let (began, mut calls, mut waited, mut waited_before) = (app::native::now(), 0, 0, Duration::ZERO);
    while app::native::now() - began < 2000.0 {
        sim.fly();
        calls += 1;
        // The call after a wait is not wasted: the frame is due.
        assert!(waited_before == Duration::ZERO || sim.gave(), "no frame after a wait of {waited_before:?}");
        let wait = sim.wait();
        assert!(wait.as_secs_f64() <= 1.0 / HZ, "a wait of {wait:?}, longer than a tick");
        waited += u32::from(wait > Duration::ZERO);
        waited_before = wait;
        skip_clock(wait.as_secs_f64() * 1000.0 + 0.5);
        assert_eq!(sim.display(), Some(HZ));
    }
    eprintln!("headless: {calls} calls in 2 s of a {HZ} Hz display, {waited} of them waited after");
    // With no display to hold a frame back (here, as with no FIFO), frames come as they fall due, two a tick at most
    // (`Fidelity::due`), and a call held back by the GPU blocks until its oldest frame is done. A loop that spun would
    // make 4000 calls.
    assert!(calls <= 500 && waited >= 60, "{calls} calls, {waited} waits");
}

/// The Actions button (X, 2) held with no release, as when Steam's overlay takes the release, engages the
/// autopilot once at the long press and does nothing more, however long it stays down. The list never opens.
#[test]
fn a_button_held_without_release_acts_once() {
    let mut sim = airborne();
    sim.set_pads(vec![pad(&[])]);
    frames_of(&mut sim, 5, 0.05);
    sim.set_pads(vec![pad(&[2])]);
    let mut engaged = Vec::new();
    for _ in 0..100 {
        frames_of(&mut sim, 1, 0.1);
        let flight = headless::json(&sim, "data-flight");
        engaged.push(flight["autopilot"] == true);
        assert_eq!(flight["actions"], false, "the list stays shut: {flight}");
    }
    let changes = engaged.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(engaged.last() == Some(&true) && changes == 1, "engaged once in 10 s held: {engaged:?}");
    // The home button (16) belongs to Steam: held for 5 s, it changes nothing.
    sim.set_pads(vec![pad(&[])]);
    frames_of(&mut sim, 5, 0.1);
    let before = headless::json(&sim, "data-flight");
    sim.set_pads(vec![pad(&[16])]);
    frames_of(&mut sim, 50, 0.1);
    let after = headless::json(&sim, "data-flight");
    assert_eq!((&after["autopilot"], &after["actions"], &after["camera"]), (&before["autopilot"], &before["actions"], &before["camera"]));
    assert!(sim.body("data-pause").is_none(), "{:?}", sim.body("data-pause"));
}

/// A pad that disappears with the Actions button down (Steam takes it, or it disconnects) leaves no press
/// behind. It returns with the button still down: that is not a press. The autopilot stays off and the list shut.
#[test]
fn a_pad_that_disappears_with_a_button_held_leaves_nothing_held() {
    let mut sim = airborne();
    sim.set_pads(vec![pad(&[])]);
    frames_of(&mut sim, 5, 0.05);
    sim.set_pads(vec![pad(&[2])]);
    frames_of(&mut sim, 4, 0.05);
    sim.set_pads(Vec::new());
    frames_of(&mut sim, 20, 0.1);
    sim.set_pads(vec![pad(&[2])]);
    frames_of(&mut sim, 20, 0.1);
    sim.set_pads(vec![pad(&[])]);
    frames_of(&mut sim, 5, 0.05);
    let flight = headless::json(&sim, "data-flight");
    assert_eq!((&flight["autopilot"], &flight["actions"]), (&false.into(), &false.into()), "{flight}");
}
