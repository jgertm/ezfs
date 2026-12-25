//! The mouse flies the simulator, without a browser and without a GPU
//! (`//app:headless`): a click on the picture takes the pointer,
//! movement is the stick, a click centres it, Escape lets go of it (and
//! the next pauses), Shift turns movement into look, the wheel trims, a
//! menu opening lets go, and the keys still work beside it; then a
//! take-off and a turn flown with the mouse on the stick and R for the
//! throttle.
//!
//! The test is the window: it grants the pointer when the simulator may
//! take it, and gives the movement, buttons and wheel as the native
//! window does. What it cannot show is a browser's pointer lock; the
//! browser's own smoke test clicks the picture
//! (`tests/smoke.rs`).

use headless::{control, flight, json, key, menu, press, readout, resume, settled, step, steps_until, until};

type Sim = headless::Sim;

/// What the simulator says the mouse is doing: `data-mouse`.
fn mouse(sim: &Sim) -> serde_json::Value {
    json(sim, "data-mouse")
}

/// A click of a button: 0 left, 2 right.
fn click(sim: &mut Sim, button: i16) {
    sim.mouse_button(button, true);
    sim.mouse_button(button, false);
}

/// A click on the picture, as the window takes it: the pointer is the
/// simulator's if no menu is open. Then a click centres the stick.
fn capture(sim: &mut Sim) {
    assert!(sim.mouse_may_capture(), "a menu is open");
    sim.mouse_captured();
    click(sim, 0);
    step(sim);
    assert!(sim.mouse_flies());
}

/// What the stick reads, for a movement of `px` from centre with the
/// default tuning: past the dead zone, through the pad's curve.
fn stick_for(px: f64) -> f64 {
    let t = input::mouse::Tuning::default();
    input::gamepad::curve(((px - t.deadzone) / (t.travel - t.deadzone)).min(1.0))
}

fn close(a: f64, b: f64, within: f64) -> bool {
    (a - b).abs() <= within
}

#[test]
fn the_mouse_flies_the_simulator() {
    let sim = &mut settled(&format!("?still&stepped&date=2026-04-20&time=17:30&{}", headless::PLAIN), headless::SMALL);
    sim.mouse_moved(0.0, 0.0);
    step(sim);
    assert_eq!(mouse(sim)["captured"], false, "flying by mouse before a click");

    // A click on the picture: the pointer is the simulator's, the stick
    // at centre, and nothing was paused or opened by it.
    capture(sim);
    assert_eq!(menu(sim), "");

    // Toward the player is back, right is right, as far as moved.
    sim.mouse_moved(0.0, 150.0);
    step(sim);
    assert!(close(control(sim, "pitch"), stick_for(150.0), 1e-3), "pitch {} for 150 px: mouse {}", control(sim, "pitch"), mouse(sim));
    sim.mouse_moved(100.0, 0.0);
    step(sim);
    let both = mouse(sim);
    assert!(both["stick"][0].as_f64().unwrap() > 0.0 && both["stick"][1].as_f64().unwrap() > 0.0, "{both}");
    assert_eq!(both["flies"], true);
    assert!(control(sim, "roll") > 0.0);
    // Held, it stays where it is.
    let held = (control(sim, "pitch"), control(sim, "roll"));
    for _ in 0..5 {
        step(sim);
    }
    assert_eq!((control(sim, "pitch"), control(sim, "roll")), held, "the stick moved, held still");

    // A click centres it at once.
    click(sim, 0);
    step(sim);
    assert_eq!((control(sim, "pitch"), control(sim, "roll")), (0.0, 0.0));

    // A key takes its axis from the mouse; the mouse keeps the other.
    sim.mouse_moved(120.0, 120.0);
    step(sim);
    sim.key_down("KeyW", "w", false);
    step(sim);
    step(sim);
    assert!(control(sim, "pitch") < 0.0, "W against the mouse's back stick: pitch {}", control(sim, "pitch"));
    assert!(control(sim, "roll") > 0.0, "the mouse's roll went with W");
    sim.key_up("KeyW");
    click(sim, 0);
    for _ in 0..3 {
        step(sim);
    }

    // Shift held: movement looks, right is right, and the stick stays.
    let look = |sim: &Sim| flight(sim)["look"][0].as_f64().unwrap_or(f64::NAN);
    let before = look(sim);
    sim.key_down("ShiftLeft", "Shift", false);
    sim.mouse_moved(100.0, 0.0);
    step(sim);
    assert_eq!(mouse(sim)["look"], true);
    let turned = look(sim) - before;
    assert!(close(turned, 20f64.to_radians(), 0.01), "looked {turned} rad for 100 px");
    assert_eq!(control(sim, "roll"), 0.0);
    // With Shift the wheel is the throttle, away from the player more.
    let throttle = control(sim, "throttle");
    sim.mouse_wheel(-100.0, 0);
    step(sim);
    assert!(close(control(sim, "throttle") - throttle, 0.05, 1e-6), "a notch moved the throttle {}", control(sim, "throttle") - throttle);
    sim.key_up("ShiftLeft");
    // The right button held looks too.
    sim.mouse_button(2, true);
    sim.mouse_moved(-100.0, 0.0);
    sim.mouse_button(2, false);
    step(sim);
    assert_eq!(control(sim, "roll"), 0.0);
    assert!(close(look(sim), before, 0.01));

    // The wheel trims: a notch toward the player, two and a half steps
    // nose up.
    let trim = control(sim, "trim");
    sim.mouse_wheel(100.0, 0);
    step(sim);
    assert!(close(control(sim, "trim") - trim, 2.5 * input::trim::STEP, 1e-9), "a notch trimmed {}", control(sim, "trim") - trim);

    // Escape lets go: the stick centres, nothing pauses, the pointer is
    // free. The next Escape pauses, and the one after closes the menu.
    sim.mouse_moved(0.0, 200.0);
    step(sim);
    assert!(control(sim, "pitch") > 0.3);
    key(sim, "Escape");
    step(sim);
    assert!(!sim.mouse_flies(), "still captured after Escape");
    assert_eq!(mouse(sim)["captured"], false);
    assert_eq!(control(sim, "pitch"), 0.0, "a deflection left held after Escape");
    assert_eq!(menu(sim), "", "the first Escape paused");
    key(sim, "Escape");
    assert_eq!(menu(sim), "Paused", "the second Escape did not pause");
    key(sim, "Escape");
    until(sim, 600, "the menu closed", |sim| menu(sim).is_empty());

    // A menu opening lets go, and the force with it.
    capture(sim);
    sim.mouse_moved(0.0, 200.0);
    step(sim);
    assert!(control(sim, "pitch") > 0.3);
    press(sim, "KeyO", "o");
    assert!(!sim.mouse_flies(), "still captured with a menu open");
    assert!(!sim.mouse_may_capture(), "a click would take the pointer with a menu open");
    resume(sim);
    step(sim);
    assert_eq!(control(sim, "pitch"), 0.0, "the menu left the stick held");

    // The keys alone still fly, the mouse let go of.
    sim.key_down("KeyD", "d", false);
    step(sim);
    step(sim);
    assert!(control(sim, "roll") > 0.2);
    sim.key_up("KeyD");
    for _ in 0..4 {
        step(sim);
    }
    assert_eq!(control(sim, "roll"), 0.0);

    // A take-off and a turn, the stick on the mouse alone: full power
    // with R, rotate gently at 55 kt, climb, then a 20-degree bank to the
    // right held while the heading comes round 30 degrees.
    capture(sim);
    let mut stick = (0.0, 0.0);
    let mut to = |sim: &mut Sim, target: (f64, f64)| {
        sim.mouse_moved(target.0 - stick.0, target.1 - stick.1);
        stick = target;
    };
    sim.key_down("KeyR", "r", false);
    steps_until(sim, 400, "55 kt", |sim| readout(sim, "ias") >= 55.0);
    sim.key_up("KeyR");
    to(sim, (0.0, 80.0));
    steps_until(sim, 150, "off the ground", |sim| flight(sim)["datum_height"].as_f64() > Some(15.0));
    // Climb at 500 fpm: pitch by the vertical speed; roll by the bank
    // and how fast it changes, since the ailerons set a rate of roll.
    let mut last_bank = 0.0;
    let mut fly = |sim: &Sim, bank_wanted: f64| -> (f64, f64) {
        let bank = flight(sim)["bank"].as_f64().unwrap_or(f64::NAN);
        let rolling = bank - last_bank;
        last_bank = bank;
        let roll = (6.0 * (bank_wanted - bank) - 60.0 * rolling).clamp(-150.0, 150.0);
        let pitch = ((500.0 - readout(sim, "vs")) * 0.1).clamp(-60.0, 160.0);
        (roll, pitch)
    };
    for _ in 0..100 {
        let target = fly(sim, 0.0);
        to(sim, target);
        step(sim);
    }
    let f = flight(sim);
    // From 15 m, ten seconds at 500 fpm less what it takes to reach that
    // rate: more than a few metres, for nothing steers the take-off roll
    // and how steeply it is banked by then depends on the ground it ran over.
    assert!(f["datum_height"].as_f64().unwrap() > 25.0, "not climbing: {f}");
    let heading = f["heading"].as_f64().unwrap();
    let turned = |sim: &Sim| (flight(sim)["heading"].as_f64().unwrap() - heading + 180.0).rem_euclid(360.0) - 180.0;
    let mut held = Vec::new();
    for _ in 0..300 {
        let target = fly(sim, 20.0);
        to(sim, target);
        step(sim);
        if turned(sim) > 10.0 {
            held.push(flight(sim)["bank"].as_f64().unwrap());
        }
        if turned(sim) > 30.0 {
            break;
        }
    }
    let f = flight(sim);
    assert!(turned(sim) > 30.0, "turned {} degrees right: {f}", turned(sim));
    let (least, most) = held.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    assert!(least > 12.0 && most < 28.0, "the bank held between {least} and {most} degrees: {held:?}");
    assert!(f["datum_height"].as_f64().unwrap() > 40.0, "lost the height in the turn: {f}");
    key(sim, "Escape");
    step(sim);
    assert!(!sim.mouse_flies());
}

/// The mouse let go of off centre, and a gamepad picked up: the pad
/// flies, and once it is at rest the stick is at centre, not where the
/// mouse was left.
#[test]
fn a_gamepad_takes_over_from_a_mouse_left_off_centre() {
    let sim = &mut settled(&format!("?still&stepped&date=2026-04-20&time=17:30&{}", headless::PLAIN), headless::SMALL);
    let mut pad = headless::pad("Test Pad (STANDARD GAMEPAD)", "standard");
    sim.set_pads(vec![pad.clone()]);
    capture(sim);
    sim.mouse_moved(0.0, 200.0);
    step(sim);
    assert!(control(sim, "pitch") > 0.1);
    let mut roll = |sim: &mut Sim, to: f64| {
        pad.axes[0] = to;
        pad.timestamp += 1.0;
        sim.set_pads(vec![pad.clone()]);
        step(sim);
        step(sim);
    };
    roll(sim, 1.0);
    assert!(control(sim, "roll") > 0.9, "the pad's roll is {}", control(sim, "roll"));
    roll(sim, 0.0);
    assert!(control(sim, "pitch").abs() < 0.01, "the mouse's pull came back: {}", control(sim, "pitch"));
}
