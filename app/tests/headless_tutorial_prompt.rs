//! The prompt for the first-flight tutorial (`app/src/tutorial.rs`): it
//! stays while the player flies, makes way for all else, comes back after a
//! tutorial that was not completed, starts one when it is clicked or
//! tapped, and is clear of the instruments and the touch controls. That it
//! is gone once the tutorial is completed is headless_kept_pads.rs's.

use app::native::skip_clock;
use headless::{PLAIN, SMALL, Sim, act, frames, json, key, menu, pad, resume, settled, tap, until};
use input::touch::{Insets, Layout, Mode, reach};

const DAY: &str = "scale=off&date=2026-04-20&time=17:30";

fn offered(sim: &Sim) -> bool {
    sim.body("data-tutorial").is_some_and(|_| json(sim, "data-tutorial")["offer"] == true)
}

fn step(sim: &Sim) -> String {
    sim.body("data-tutorial").map_or(String::new(), |_| json(sim, "data-tutorial")["name"].as_str().unwrap_or("").to_string())
}

fn wait_step(sim: &mut Sim, name: &str) {
    until(sim, 3000, name, |sim| step(sim) == name);
}

fn wait_prompt(sim: &mut Sim) {
    until(sim, 600, "the prompt", offered);
}

fn middle([left, top, width, height]: [f32; 4]) -> (f32, f32) {
    (left + width / 2.0, top + height / 2.0)
}

#[test]
fn it_stays_until_the_tutorial_is_completed() {
    let sim = &mut settled(&format!("?offer&{DAY}&{PLAIN}"), SMALL);
    wait_prompt(sim);
    // A minute, with the stick and the power moved.
    sim.key_down("KeyR", "r", false);
    sim.key_down("KeyS", "s", false);
    for _ in 0..30 {
        skip_clock(2000.0);
        frames(sim, 1);
        assert!(offered(sim), "gone while the player flies");
    }
    sim.key_up("KeyR");
    sim.key_up("KeyS");
    // Under a menu it is gone, and back after it.
    key(sim, "Escape");
    frames(sim, 2);
    assert!(menu(sim) == "Paused" && !offered(sim));
    // From the menu's row, left halfway.
    act(sim, "row", "TUTORIAL");
    wait_step(sim, "intro");
    key(sim, "Enter");
    wait_step(sim, "pitch");
    key(sim, "Escape");
    act(sim, "row", "END TUTORIAL");
    wait_prompt(sim);
    // By a click, and skipped.
    let (x, y) = middle(sim.tutorial_tapped().expect("the prompt is drawn"));
    assert!(sim.pointer(x, y));
    wait_step(sim, "intro");
    key(sim, "ArrowDown");
    key(sim, "Enter");
    wait_prompt(sim);
    // By a gamepad, whose Start opens the menu.
    let pad = &mut pad("Fake Pad (STANDARD GAMEPAD Vendor: 28de Product: 1205)", "standard");
    tap(sim, pad, 9);
    until(sim, 60, "the menu", |sim| menu(sim) == "Paused");
    resume(sim);
    wait_prompt(sim);
}

#[test]
fn it_makes_way_and_a_dated_address_has_none() {
    let sim = &mut settled(&format!("?offer&mode=combat&aircraft=f4u&{DAY}&{PLAIN}"), SMALL);
    until(sim, 900, "the round", |sim| sim.body("data-combat").is_some());
    frames(sim, 5);
    assert!(!offered(sim), "in Air Combat");
    sim.set_scene(&format!("?offer&mode=combat&lesson=guns&aircraft=f4u&{DAY}&{PLAIN}")).unwrap();
    until(sim, 900, "the lesson", |sim| sim.body("data-lesson").is_some());
    assert!(!offered(sim), "in a lesson");
    let sim = &mut settled(&format!("?{DAY}&{PLAIN}"), SMALL);
    frames(sim, 5);
    assert!(sim.body("data-tutorial").is_none(), "with a date and no offer");
}

/// On every phone and tablet, and in desktop windows.
#[test]
fn it_is_clear_of_the_instruments_and_the_touch_controls() {
    let apart = |a: [f32; 4], b: [f32; 4]| a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];
    let sim = &mut settled(&format!("?offer&{DAY}&{PLAIN}&detail=0.01"), SMALL);
    wait_prompt(sim);
    let around = |sim: &Sim, k: f32| sim.tutorial_tapped().map(|[l, t, w, h]| [l / k, t / k, (l + w) / k, (t + h) / k]).expect("the prompt is drawn");
    for d in reach::devices() {
        let k = d.screen.ratio.round() as f32;
        sim.resize((d.width as f32 * k) as u32, (d.height as f32 * k) as u32);
        sim.show_touch(Some((d.width, d.height)));
        frames(sim, 3);
        let at = around(sim, k);
        assert!(at[0] >= 0.0 && at[1] >= 0.0 && at[2] <= d.width as f32, "{}: {at:?}", d.name);
        for (_, control, r) in &Layout::new(d.width, d.height, Insets::default(), Mode::Flight).controls {
            assert!(apart(at, [r.left as f32, r.top as f32, r.right as f32, r.bottom as f32]), "{}: over {control:?}", d.name);
        }
        let strip: Vec<f32> = sim.touch_drawn()["strip"].as_array().expect("the strip").iter().map(|v| v.as_f64().unwrap() as f32).collect();
        assert!(apart(at, [strip[0], strip[1], strip[2], strip[3]]), "{}: over the strip", d.name);
        // Small: a tenth of the picture's height, or a finger's size.
        assert!(at[3] - at[1] < (d.height as f32 / 10.0).max(30.0), "{}: {at:?}", d.name);
    }
    sim.show_touch(None);
    for (w, h) in [(640, 400), (1280, 800), (1920, 1080)] {
        sim.resize(w, h);
        frames(sim, 3);
        let at = around(sim, 1.0);
        for (id, [l, t, wide, high], _) in sim.readouts() {
            assert!(apart(at, [l, t, l + wide, t + high]), "{w} by {h}: over {id}");
        }
    }
    // A finger's tap starts it.
    let (x, y) = middle(sim.tutorial_tapped().unwrap());
    sim.finger(1, record::Phase::Down, x, y);
    sim.finger(1, record::Phase::Up, x, y);
    wait_step(sim, "intro");
}
