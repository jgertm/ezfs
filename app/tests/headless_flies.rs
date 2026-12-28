//! The keys and a pad reach the flight: a key moves its control, a
//! command key does what it says, and the frames fly the aircraft with
//! them. Only the wiring is shown, in a few seconds of flight; whole
//! take-offs through the same bindings are `//session:takeoff_test`.
//!
//! The simulator is started with `stepped`: the flight moves a tenth of
//! a second for each step asked of it.

use headless::{control, flight, held, press, readout, settled, step, steps_until, text};

const DAY: &str = "date=2026-04-20&time=17:30";

#[test]
fn the_keyboard_flies_the_172() {
    let sim = &mut settled(&format!("?still&stepped&{DAY}&{}", headless::PLAIN), headless::SMALL);
    // Standing on the runway with the engine idling.
    steps_until(sim, 100, "the engine turning", |sim| readout(sim, "rpm") > 0.0);
    assert!(readout(sim, "gs") < 3.0, "moving before the throttle is touched");
    assert!((400.0..1000.0).contains(&readout(sim, "rpm")), "idling at {} RPM", readout(sim, "rpm"));
    assert_eq!(readout(sim, "g"), 1.0, "the g meter standing");
    assert!((control(sim, "flaps") - 1.0 / 3.0).abs() < 1e-6, "the flaps are out for the take-off");

    // A command key: the flap lever moves a notch at once.
    press(sim, "KeyX", "x");
    step(sim);
    assert!((control(sim, "flaps") - 2.0 / 3.0).abs() < 1e-6, "the flap lever at {}", control(sim, "flaps"));

    // The stick, the ailerons and the pedals follow their keys while
    // they are held, each way, and spring back when they are let go.
    for (name, positive, negative) in [("pitch", "KeyS", "KeyW"), ("roll", "KeyD", "KeyA"), ("yaw", "KeyE", "KeyQ")] {
        for (code, way) in [(positive, 1.0), (negative, -1.0)] {
            let moved = held(sim, code, &code[3..].to_lowercase(), 3, name);
            assert!(moved * way > 0.3, "{code} held for three steps left {name} at {moved}");
            for _ in 0..4 {
                step(sim);
            }
            assert_eq!(control(sim, name), 0.0, "{name} did not spring back from {code}");
        }
    }

    // The throttle key held until it is wide open; it stays there, the
    // engine speeds up and the aircraft rolls.
    sim.key_down("KeyR", "r", false);
    steps_until(sim, 30, "the throttle open", |sim| control(sim, "throttle") == 1.0);
    sim.key_up("KeyR");
    steps_until(sim, 150, "20 knots", |sim| readout(sim, "ias") >= 20.0);
    assert_eq!(control(sim, "throttle"), 1.0);
    assert!(readout(sim, "rpm") > 2000.0, "the engine at {} RPM", readout(sim, "rpm"));
    assert_eq!(text(sim, "warning"), "");
}

/// The PC-21 stands on its wheels with the gear shown down, the gear
/// key moves nothing with weight on the wheels, and the throttle key
/// sets it rolling.
#[test]
fn the_keyboard_flies_the_pc21() {
    let sim = &mut settled(&format!("?still&stepped&aircraft=pc21&{DAY}&{}", headless::PLAIN), headless::SMALL);
    assert_eq!(flight(sim)["aircraft"], "Pilatus PC-21");
    steps_until(sim, 100, "the engine turning", |sim| readout(sim, "rpm") > 0.0);
    assert!(readout(sim, "gs") < 3.0, "moving before the throttle is touched");
    assert_eq!(text(sim, "gear"), "DOWN");
    assert_eq!(text(sim, "warning"), "");

    // The gear lever up on the ground does nothing: weight on the wheels.
    press(sim, "KeyU", "u");
    for _ in 0..10 {
        step(sim);
    }
    assert_eq!(control(sim, "gear"), 1.0, "the lever did not move");
    assert_eq!(text(sim, "gear"), "DOWN", "the gear came up on the ground");
    press(sim, "KeyU", "u");

    // Half throttle, and it rolls.
    sim.key_down("KeyR", "r", false);
    steps_until(sim, 30, "half throttle", |sim| control(sim, "throttle") >= 0.5);
    sim.key_up("KeyR");
    steps_until(sim, 150, "20 knots", |sim| readout(sim, "ias") >= 20.0);
    assert_eq!(control(sim, "gear"), 0.0);
    assert_eq!(text(sim, "warning"), "");
}

/// A crash far from the runway, one press of the pad's View button,
/// and a take-off. The crash is in San Francisco, 45 km from Palo Alto,
/// with the terrain there loaded and none of the runway's: the start
/// on the runway is made on terrain that comes after the press.
#[test]
fn one_press_of_view_after_a_crash_and_the_aircraft_takes_off() {
    // Nose down at 20 m over the city.
    let sim = &mut settled(&format!("?lat=37.7793&lon=-122.4193&agl=20&pitch=-60&speed=50&heading=0&scale=off&stepped&{DAY}"), headless::SMALL);
    steps_until(sim, 100, "the crash", |sim| flight(sim)["crashed"] == true);
    // The pad's button is named as it prints it.
    assert_eq!(text(sim, "warning"), "PRESS ENTER TO FLY AGAIN");

    // View, once.
    let pad = &mut headless::pad("Fake Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)", "standard");
    headless::button(sim, pad, 8, false);
    assert_eq!(text(sim, "pad"), "Fake Pad");
    assert_eq!(text(sim, "warning"), "PRESS VIEW TO FLY AGAIN");
    headless::button(sim, pad, 8, true);
    steps_until(sim, 100, "the runway", |sim| flight(sim)["airport"] == "KPAO" && flight(sim)["crashed"] == false);
    headless::button(sim, pad, 8, false);

    // On the runway once its terrain is there, on its wheels.
    steps_until(sim, 2000, "the terrain under the runway", |sim| text(sim, "warning").is_empty() || text(sim, "warning").ends_with("FLY AGAIN"));
    let rest = flight(sim);
    assert_eq!(text(sim, "warning"), "", "after one press: {rest}");
    assert_eq!(rest["crashed"], false, "{rest}");
    assert_eq!(rest["parking_brake"], true, "{rest}");
    let height = rest["datum_height"].as_f64().expect("a height");
    assert!((0.0..3.0).contains(&height), "the datum {height} m above the runway: {rest}");

    // Full power, the stick back once it is fast, and away.
    headless::button(sim, pad, 5, true);
    // The right pedal holds the runway against the propeller, or the
    // aircraft runs into the hangars on its left.
    let along = rest["heading"].as_f64().unwrap();
    for _ in 0..900 {
        let now = flight(sim);
        if now["ground_speed"].as_f64().unwrap() > 28.0 || now["crashed"] == true {
            break;
        }
        match now["heading"].as_f64().unwrap() < along {
            true => sim.key_down("KeyE", "e", false),
            false => sim.key_up("KeyE"),
        }
        step(sim);
    }
    sim.key_up("KeyE");
    assert_eq!(flight(sim)["crashed"], false, "{}", flight(sim));
    pad.axes[1] = 0.5;
    headless::button(sim, pad, 5, true);
    steps_until(sim, 900, "the climb", |sim| flight(sim)["crashed"] == true || flight(sim)["datum_height"].as_f64().unwrap() > 15.0);
    let away = flight(sim);
    assert_eq!(away["crashed"], false, "{away}");
    assert!(text(sim, "warning").is_empty() || text(sim, "warning") == "STALL", "{}", text(sim, "warning"));
}

/// Faster and faster with the flaps still out, the page says to raise them
/// before they are over their limit. When it comes in each aircraft is
/// `//session:flaps_up_test`'s.
#[test]
fn the_page_says_to_raise_forgotten_flaps() {
    let sim = &mut settled(&format!("?still&stepped&{DAY}&agl=600&speed=45&flaps=10&{}", headless::PLAIN), headless::SMALL);
    // Level on the autopilot, which leaves the throttle to the pilot.
    press(sim, "Backslash", "\\");
    sim.key_down("KeyR", "r", false);
    steps_until(sim, 300, "a warning", |sim| !text(sim, "warning").is_empty());
    assert_eq!(text(sim, "warning"), "FLAPS UP", "at {} kt", readout(sim, "ias"));
    assert!((85.0..107.0).contains(&readout(sim, "ias")), "at {} kt", readout(sim, "ias"));
    press(sim, "KeyZ", "z");
    step(sim);
    assert_eq!(text(sim, "warning"), "");
}

/// Standing still, the vertical speed is a nothing without a sign.
#[test]
fn no_readout_says_minus_nothing() {
    let sim = &mut settled(&format!("?still&stepped&{DAY}&{}", headless::PLAIN), headless::SMALL);
    for _ in 0..50 {
        step(sim);
        assert!(text(sim, "vs") != "-0" && text(sim, "alt") != "-0", "VS {}, ALT {}", text(sim, "vs"), text(sim, "alt"));
    }
}

/// A crash seen from the cockpit too is shown from outside, with its cause
/// and how to fly again; a menu over it has neither; and the next flight
/// begins in the cockpit.
#[test]
fn a_crash_in_the_cockpit_is_shown_from_outside() {
    let sim = &mut settled(&format!("?still&agl=20&pitch=-60&speed=50&camera=cockpit&stepped&{DAY}&{}", headless::PLAIN), headless::SMALL);
    let drawn = |sim: &headless::Sim| sim.menu_frame().corners().len();
    steps_until(sim, 100, "the crash", |sim| flight(sim)["crashed"] == true);
    step(sim);
    assert!(flight(sim)["camera"] == "Chase" && flight(sim)["cause"].is_null(), "{}", flight(sim));
    let line = drawn(sim);
    steps_until(sim, 100, "the cause", |sim| !flight(sim)["cause"].is_null());
    // Half a second with the nose 60 degrees down is no loss of control.
    assert_eq!(flight(sim)["cause"], "CFIT");
    step(sim);
    assert!(drawn(sim) > line, "the cause is not drawn");
    headless::key(sim, "Enter");
    steps_until(sim, 100, "a new flight", |sim| flight(sim)["crashed"] == false);
    assert!(flight(sim)["camera"] == "Cockpit" && flight(sim)["cause"].is_null(), "{}", flight(sim));
}
