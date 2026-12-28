//! Exercise the actual shared pad poll/command/frame path with a flight.
use input::{Inputs, Keys, Pad, Saved, Tracking};
use session::{
    actions,
    flight::{self, Camera, Flight},
};
use sim::{Aircraft, Earth};
fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(
        &std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap(),
    )
    .unwrap()
}
fn site() -> session::airport::Site {
    let airport = session::airport::Airport::from_json(
        &std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap(),
    )
    .unwrap();
    airport.site("31").unwrap()
}
fn pad(buttons: &[usize], axes: &[(usize, f64)]) -> Pad {
    let mut p = Pad {
        mapping: "standard".into(),
        buttons: vec![0.0; 17],
        axes: vec![0.0; 4],
        ..Default::default()
    };
    for &b in buttons {
        p.buttons[b] = 1.0;
    }
    for &(a, v) in axes {
        p.axes[a] = v;
    }
    p
}
fn frame(ac: &Aircraft, f: Flight, previous: &mut Tracking, p: Pad) -> Flight {
    frame_at(ac, f, previous, p, 1.0 / 60.0)
}
fn frame_at(ac: &Aircraft, f: Flight, previous: &mut Tracking, p: Pad, dt: f64) -> Flight {
    let (tracking, commands) = input::gamepad::poll(previous, &[p], &Saved::new());
    let held = f;
    let f = commands
        .into_iter()
        .filter(|&c| !held.captures(c, tracking.pad.as_ref()))
        .fold(f, |f, c| flight::apply(ac, &Earth::SMOOTH, &site(), &f, c));
    let f = flight::tick(
        ac,
        &Earth::SMOOTH,
        &f,
        &Inputs::new(&Keys::new(), &tracking),
        dt,
    );
    *previous = tracking;
    f
}
#[test]
fn live_list_captures_only_its_buttons_and_requires_release_after_closing() {
    let ac = aircraft("pc21");
    let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    let mut tracking = Tracking::default();
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    // The list opens as X comes up: held, X is the autopilot's.
    f = frame(&ac, f, &mut tracking, pad(&[2], &[]));
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    assert!(f.actions.open);
    let t = f.state.time;
    // A toggles gear; the same input cannot apply the brake. The left
    // stick and power remain usable while the list is open.
    let power = f.controls.throttle;
    f = frame(&ac, f, &mut tracking, pad(&[0, 5], &[(0, 1.0)]));
    assert_eq!(f.controls.gear, 1.0);
    assert_eq!(f.controls.brake, 0.0);
    assert_eq!(f.controls.roll, 1.0);
    assert!(f.controls.throttle > power);
    assert!(f.state.time > t && !f.paused);
    f = frame(&ac, f, &mut tracking, pad(&[13], &[]));
    assert_eq!(actions::selected(&ac, &f), actions::Action::Airbrake);
    f = frame(&ac, f, &mut tracking, pad(&[0, 1, 15], &[]));
    assert!(!f.actions.open);
    assert_eq!(f.controls.brake, 0.0);
    assert_eq!(f.controls.flaps, 0.0);
    f = frame(&ac, f, &mut tracking, pad(&[0, 15], &[]));
    assert_eq!(f.controls.brake, 0.0);
    assert_eq!(f.controls.flaps, 0.0);
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    f = frame(&ac, f, &mut tracking, pad(&[0, 15], &[]));
    assert_eq!(f.controls.brake, 1.0);
    assert_eq!(f.controls.flaps, ac.flap_positions()[1].1);
    // The list opens as X comes up: held, X is the autopilot's.
    f = frame(&ac, f, &mut tracking, pad(&[2], &[]));
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    assert!(f.actions.open);
    assert_eq!(actions::selected(&ac, &f), actions::Action::Airbrake);
}
/// A menu captures the pad's flap buttons until they are let go and the
/// flight is flown; the keyboard's flap keys are not the pad's, and move
/// the lever at once, flown or not (`//app:resume_test` presses X right
/// after the pause menu closes).
#[test]
fn a_menu_s_capture_holds_the_pad_s_flaps_and_not_the_keys() {
    let ac = aircraft("c172sp");
    let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    f.reset_menu_input();
    assert!(f.captures(input::Command::FlapsDown, Some(&input::Pad::default())));
    let keyed = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, input::Command::FlapsDown);
    assert_eq!(keyed.controls.flaps, 1.0 / 3.0);
    let mut tracking = Tracking::default();
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    f.reset_menu_input();
    f = frame(&ac, f, &mut tracking, pad(&[15], &[]));
    assert_eq!(f.controls.flaps, 0.0);
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    f = frame(&ac, f, &mut tracking, pad(&[15], &[]));
    assert_eq!(f.controls.flaps, 1.0 / 3.0);
}

/// The Actions button held as a menu opens, and let go of in it: the
/// flight goes on with the list closed.
#[test]
fn a_press_taken_into_a_menu_opens_nothing_after_it() {
    let ac = aircraft("c172sp");
    let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    let mut tracking = Tracking::default();
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    f = frame(&ac, f, &mut tracking, pad(&[2], &[]));
    assert!(f.actions.press.down);
    f.reset_menu_input();
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    assert!(!f.actions.open, "the list opened by itself");
}

#[test]
fn capability_gates_and_pause_camera_boundaries() {
    let ac = aircraft("c172sp");
    let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    // The 172S's gear is fixed: no row for it.
    assert!(!actions::rows(&ac, &f).iter().any(|r| r.action == actions::Action::Gear));
    actions::change(&ac, &mut f, actions::Action::Gear, 0);
    assert_eq!(f.controls.gear, 0.0);
    let mut tracking = Tracking::default();
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    f = frame(&ac, f, &mut tracking, pad(&[], &[(2, 1.0)]));
    let chase = f.look.chase.yaw;
    f = frame(&ac, f, &mut tracking, pad(&[3], &[(3, -1.0)]));
    assert_eq!(f.camera, Camera::Cockpit);
    assert_eq!(f.look.chase.yaw, chase);
    assert!(f.look.cockpit.pitch > 0.0);
    f = frame(&ac, f, &mut tracking, pad(&[11], &[]));
    assert_eq!(f.look.cockpit.pitch, 0.0);
    assert_eq!(f.look.chase.yaw, chase);
    f = frame(&ac, f, &mut tracking, pad(&[9], &[]));
    let time = f.state.time;
    f = frame(&ac, f, &mut tracking, pad(&[2, 5], &[(2, 1.0)]));
    assert!(!f.actions.open);
    assert_eq!(f.look.cockpit.yaw, 0.0);
    assert_eq!(f.state.time, time);
    f = frame(&ac, f, &mut tracking, pad(&[9, 5], &[]));
    let throttle = f.controls.throttle;
    for _ in 0..60 {
        f = frame(&ac, f, &mut tracking, pad(&[5], &[]));
    }
    assert_eq!(f.controls.throttle, throttle);
}

#[test]
fn left_click_sets_only_pitch_trim_and_view_resets_on_the_runway() {
    let ac = aircraft("c172sp");
    let f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    let (tracking, _) = input::gamepad::poll(&Tracking::default(), &[pad(&[], &[])], &Saved::new());
    let command = |button| {
        let (_, commands) = input::gamepad::poll(&tracking, &[pad(&[button], &[])], &Saved::new());
        assert_eq!(commands.len(), 1);
        commands[0]
    };
    // The trim for level flight is solved over the frames that follow
    // the press, a speed a frame, and set when it is found.
    let asked = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, command(10));
    assert_eq!(asked.state, f.state);
    assert_eq!(asked.controls.trim, f.controls.trim);
    let solved = |f: Flight| {
        let none = Keys::new();
        let (mut f, mut frames) = (f, 0);
        while f.leveling.is_some() {
            f = flight::tick(&ac, &Earth::SMOOTH, &f, &Inputs::new(&none, &Tracking::default()), 1.0 / 60.0);
            frames += 1;
            assert!(frames < 60, "solved within a second");
        }
        f
    };
    let trimmed = solved(asked);
    assert_ne!(trimmed.controls.trim, f.controls.trim);
    assert_eq!(trimmed.controls.throttle, f.controls.throttle);
    let reset = flight::apply(&ac, &Earth::SMOOTH, &site(), &trimmed, command(8));
    assert!(reset.parking_brake);
    // On the runway there is nothing to trim for.
    assert_eq!(solved(flight::apply(&ac, &Earth::SMOOTH, &site(), &reset, command(10))).controls.trim, reset.controls.trim);
}

/// The pitch trim moves alike from the keys, the d-pad and Aircraft
/// Actions' left and right (and so from the touch controls, which are a
/// pad and the list): a tap is one step (`input::trim::STEP`), a hold
/// moves it by `input::trim::travel` of how long it is held, whatever
/// the frame rate.
#[test]
fn the_trim_moves_alike_from_every_device_at_any_frame_rate() {
    let ac = aircraft("c172sp");
    let pitch_trim = actions::rows(&ac, &Flight::in_air(&ac, &Earth::SMOOTH, &site()))
        .iter()
        .position(|r| r.action == actions::Action::PitchTrim)
        .unwrap();
    // Each device's way of holding nose-up trim, from a flight ready
    // for it, and its way of letting go.
    #[derive(Clone, Copy, Debug)]
    enum Device {
        Keys,
        Pad,
        List,
    }
    let fly = |device: Device, hz: f64, frames: usize| {
        let dt = 1.0 / hz;
        let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
        let mut tracking = Tracking::default();
        let mut frame = |f: Flight, keys: &[&str], buttons: &[usize]| {
            let (next, commands) = input::gamepad::poll(&tracking, &[pad(buttons, &[])], &Saved::new());
            let f = commands.into_iter().fold(f, |f, c| flight::apply(&ac, &Earth::SMOOTH, &site(), &f, c));
            let keys: Keys = keys.iter().map(|k| k.to_string()).collect();
            let f = flight::tick(&ac, &Earth::SMOOTH, &f, &Inputs::new(&keys, &next), dt);
            tracking = next;
            f
        };
        f = frame(f, &[], &[]);
        if let Device::List = device {
            f = frame(f, &[], &[2]);
            f = frame(f, &[], &[]);
            for _ in 0..pitch_trim {
                f = frame(f, &[], &[13]);
                f = frame(f, &[], &[]);
            }
            assert_eq!(actions::selected(&ac, &f), actions::Action::PitchTrim);
        }
        let from = f.controls.trim;
        for _ in 0..frames {
            f = match device {
                Device::Keys => frame(f, &["KeyG"], &[]),
                Device::Pad => frame(f, &[], &[13]),
                Device::List => frame(f, &[], &[15]),
            };
        }
        f = frame(f, &[], &[]);
        f.controls.trim - from
    };
    for device in [Device::Keys, Device::Pad, Device::List] {
        for hz in [30.0, 60.0, 120.0] {
            let tap = fly(device, hz, 1);
            assert!((tap - input::trim::STEP).abs() < 1e-12, "{device:?} at {hz} Hz: a tap moves {tap}");
            for seconds in [1.0, 2.0, 3.0] {
                let held = fly(device, hz, (seconds * hz) as usize);
                let want = input::trim::travel(seconds);
                assert!((held - want).abs() < 1e-9, "{device:?} at {hz} Hz, {seconds} s: {held}, not {want}");
            }
        }
    }
}

/// Fast, the PC-21's pitch trim moves slower (`Channel::trim_rate`): alike
/// from the pad, the mouse wheel's command and the list.
#[test]
fn a_fast_aircraft_s_pitch_trim_moves_slower_from_every_device() {
    let ac = aircraft("pc21");
    let mut fast = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    fast.state.vel *= 160.0 / fast.state.vel.length();
    let mut tracking = Tracking::default();
    fast = frame(&ac, fast, &mut tracking, pad(&[], &[]));
    let rate = fast.trim_rate;
    assert!((0.3..0.7).contains(&rate), "{rate}");
    let step = |f: Flight| (f.controls.trim - fast.controls.trim) / input::trim::STEP;
    let from_pad = step(frame(&ac, fast, &mut tracking, pad(&[13], &[])));
    let wheel = step(flight::apply(&ac, &Earth::SMOOTH, &site(), &fast, input::Command::MoveTrim(input::trim::STEP)));
    let mut listed = fast;
    actions::change(&ac, &mut listed, actions::Action::PitchTrim, 1);
    for moved in [from_pad, wheel, step(listed)] {
        // The speed changes a little from frame to frame.
        assert!((moved - rate).abs() < 0.01, "{moved} of a step, not {rate}");
    }
}

/// Trim for level flight from the Aircraft Actions list: OK on its row
/// asks for it as the command does; the trim runs to it, and the row says
/// "set", or that the aircraft, with the engine at idle, sinks.
#[test]
fn the_list_trims_for_level_flight_and_says_how_it_came_out() {
    let ac = aircraft("c172sp");
    let row = |f: &Flight| actions::rows(&ac, f).into_iter().find(|r| r.action == actions::Action::LevelTrim).unwrap();
    let index = actions::rows(&ac, &Flight::in_air(&ac, &Earth::SMOOTH, &site()))
        .iter()
        .position(|r| r.action == actions::Action::LevelTrim)
        .unwrap();
    let pitch = actions::rows(&ac, &Flight::in_air(&ac, &Earth::SMOOTH, &site())).iter().position(|r| r.action == actions::Action::PitchTrim).unwrap();
    assert_eq!(index, pitch + 1, "with the pitch trim");
    for (power, value) in [(None, "set"), (Some(0.0), "sinks")] {
        let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
        if let Some(throttle) = power {
            f.controls.throttle = throttle;
        }
        let mut tracking = Tracking::default();
        f = frame(&ac, f, &mut tracking, pad(&[], &[]));
        f = frame(&ac, f, &mut tracking, pad(&[2], &[]));
        f = frame(&ac, f, &mut tracking, pad(&[], &[]));
        for _ in 0..index {
            f = frame(&ac, f, &mut tracking, pad(&[13], &[]));
            f = frame(&ac, f, &mut tracking, pad(&[], &[]));
        }
        assert_eq!(actions::selected(&ac, &f), actions::Action::LevelTrim);
        let trim = f.controls.trim;
        f = frame(&ac, f, &mut tracking, pad(&[0], &[]));
        assert!(f.leveling.is_some(), "OK asks for it");
        assert_eq!(row(&f).value, "...");
        for _ in 0..600 {
            if f.leveling.is_none() {
                break;
            }
            f = frame(&ac, f, &mut tracking, pad(&[], &[]));
        }
        assert!(f.leveling.is_none(), "solved within ten seconds");
        for _ in 0..60 {
            f = frame(&ac, f, &mut tracking, pad(&[], &[]));
        }
        assert_eq!(row(&f).value, value);
        assert_ne!(f.controls.trim, trim);
        assert_eq!(f.controls.brake, 0.0, "OK applied nothing else");
    }
}

/// With the list open the right stick works it, as the d-pad does
/// (`input::steps`), and R3 applies, as A does, while the left stick
/// flies; the view moves neither while the list is open nor after it
/// closes, until the right stick has been let go. The same steps at 30,
/// 60 and 120 frames a second.
#[test]
fn the_right_stick_works_the_list_while_the_left_stick_flies() {
    let ac = aircraft("pc21");
    let row = |action| actions::rows(&ac, &Flight::in_air(&ac, &Earth::SMOOTH, &site())).iter().position(|r| r.action == action).unwrap();
    let (flaps, trim) = (row(actions::Action::Flaps), row(actions::Action::PitchTrim));
    let fly = |hz: f64| {
        let dt = 1.0 / hz;
        let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
        let mut tracking = Tracking::default();
        let mut frame = |f: Flight, buttons: &[usize], axes: &[(usize, f64)]| frame_at(&ac, f, &mut tracking, pad(buttons, axes), dt);
        // For `seconds`, as many frames as that is.
        let frames = |seconds: f64| (seconds * hz).round() as usize;
        f = frame(f, &[], &[]);
        // Looked a little to the right, then the list opened.
        f = frame(f, &[], &[(2, 1.0)]);
        f = frame(f, &[], &[]);
        let view = f.look.chase;
        assert!(view.yaw > 0.0);
        f = frame(f, &[2], &[]);
        f = frame(f, &[], &[]);
        assert!(f.actions.open);
        let left = (0, -0.8);
        // Pushed down and let go, a row at a time, the left stick held
        // over: the aircraft rolls and the view stays.
        for _ in 0..flaps {
            for _ in 0..frames(0.1) {
                f = frame(f, &[], &[left, (3, 1.0)]);
            }
            f = frame(f, &[], &[left]);
            assert!(f.controls.roll < -0.5);
        }
        assert_eq!(actions::selected(&ac, &f), actions::Action::Flaps);
        // To the right, a diagonal: one notch of flaps, the row kept.
        for _ in 0..frames(0.1) {
            f = frame(f, &[], &[left, (2, 0.7), (3, 0.6)]);
        }
        f = frame(f, &[], &[left]);
        assert_eq!((actions::selected(&ac, &f), f.controls.flaps), (actions::Action::Flaps, ac.flap_positions()[1].1));
        // Down a row, and the pitch trim held nose up a second and a
        // half: as far as its keys move it (`input::trim::travel`).
        for _ in 0..trim - flaps {
            f = frame(f, &[], &[left, (3, 1.0)]);
            f = frame(f, &[], &[left]);
        }
        assert_eq!(actions::selected(&ac, &f), actions::Action::PitchTrim);
        let from = f.controls.trim;
        for _ in 0..frames(1.5) {
            f = frame(f, &[], &[left, (2, 1.0)]);
        }
        f = frame(f, &[], &[left]);
        let trimmed = f.controls.trim - from;
        let want = input::trim::travel(frames(1.5) as f64 * dt);
        assert!((trimmed - want).abs() < 1e-9, "{hz} Hz: trimmed {trimmed}, not {want}");
        // Held up a second: up the list by as many rows as the hold has
        // steps, round past the top.
        for _ in 0..frames(1.0) {
            f = frame(f, &[], &[left, (3, -1.0)]);
        }
        f = frame(f, &[], &[left]);
        let up = input::steps::count(frames(1.0) as f64 * dt) as usize;
        let n = actions::rows(&ac, &f).len();
        assert_eq!(actions::index(&ac, &f), (trim + n * up - up) % n, "{hz} Hz");
        // To the lights' row; R3 switches them off, and recentres nothing.
        while actions::selected(&ac, &f) != actions::Action::ExteriorLights {
            f = frame(f, &[], &[(3, 1.0)]);
            f = frame(f, &[], &[]);
        }
        assert!(f.lights.exterior);
        f = frame(f, &[11], &[]);
        assert!(!f.lights.exterior);
        f = frame(f, &[], &[]);
        assert_eq!((f.look.chase.yaw, f.look.chase.pitch), (view.yaw, view.pitch), "{hz} Hz: the view moved");
        // Closed with the stick held over: the view waits for it to come
        // back, then looks again.
        f = frame(f, &[], &[(2, -1.0)]);
        f = frame(f, &[1], &[(2, -1.0)]);
        assert!(!f.actions.open);
        for _ in 0..frames(0.5) {
            f = frame(f, &[], &[(2, -1.0)]);
        }
        assert_eq!(f.look.chase.yaw, view.yaw, "{hz} Hz: the view jumped as the list closed");
        f = frame(f, &[], &[]);
        f = frame(f, &[], &[(2, -1.0)]);
        assert!(f.look.chase.yaw < view.yaw, "{hz} Hz: the view does not look again");
        (actions::index(&ac, &f), f.controls.flaps, f.controls.trim, f.lights)
    };
    let at = [30.0, 60.0, 120.0].map(fly);
    let alike = |a: &(usize, f64, f64, flight::Switches)| (a.0, a.1, a.3) == (at[0].0, at[0].1, at[0].3) && (a.2 - at[0].2).abs() < 1e-12;
    assert!(at.iter().all(alike), "{at:?}");
}

/// A right stick held over as the list opens (looking) moves nothing in
/// it until it has come back to its centre.
#[test]
fn a_stick_held_as_the_list_opens_waits_to_be_let_go() {
    let ac = aircraft("c172sp");
    let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    let mut tracking = Tracking::default();
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    f = frame(&ac, f, &mut tracking, pad(&[2], &[(3, 1.0)]));
    let view = f.look.chase;
    for _ in 0..60 {
        f = frame(&ac, f, &mut tracking, pad(&[], &[(3, 1.0)]));
    }
    // The 172S's first row is its lights' (it has no gear or airbrake).
    assert_eq!((actions::selected(&ac, &f), f.look.chase.pitch), (actions::Action::ExteriorLights, view.pitch));
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    f = frame(&ac, f, &mut tracking, pad(&[], &[(3, 1.0)]));
    assert_eq!(actions::selected(&ac, &f), actions::Action::LandingLights);
}

/// With the autopilot on, whose trim moves all the time, the level trim
/// is not touched, and the screen says why.
#[test]
fn a_level_trim_not_set_is_not_called_set() {
    let ac = aircraft("c172sp");
    let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    let mut tracking = Tracking::default();
    f = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, input::Command::ToggleAutopilot);
    assert!(f.autopilot.engaged);
    for _ in 0..30 {
        f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    }
    f.actions.asked = true;
    f = frame(&ac, f, &mut tracking, pad(&[], &[]));
    assert!(f.leveling.is_none());
    assert_eq!(actions::trimmed(&f), Some(("NO TRIM: AUTOPILOT ON", false)));
}

/// A press of level trim that touches a direction of the hat too, before it,
/// in it or after it, sets the trim that a clean press does, and moves no
/// other. A direction pressed afterwards, or held on, trims.
#[test]
fn a_press_that_touches_a_direction_is_the_press() {
    let ac = aircraft("pc21");
    let (press, up) = (10, 12);
    // Which buttons are down in each frame; the trims half a second on.
    let after = |down: &dyn Fn(usize) -> Vec<usize>| {
        let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
        f.controls.trim += 0.1;
        let mut tracking = Tracking::default();
        f = frame(&ac, f, &mut tracking, pad(&[], &[]));
        for n in 0..60 {
            f = frame(&ac, f, &mut tracking, pad(&down(n), &[]));
        }
        assert!(f.leveling.is_none());
        (f.actions.level.map(|(outcome, _)| outcome), f.controls.trim)
    };
    let pressed = |n: usize| if (10..18).contains(&n) { vec![press] } else { vec![] };
    let clean = after(&pressed);
    assert!(clean.0.is_some());
    for (from, to) in [(7, 12), (10, 11), (11, 16), (14, 25), (18, 24)] {
        let touched = after(&|n| if (from..to).contains(&n) { [pressed(n), vec![up]].concat() } else { pressed(n) });
        assert_eq!(touched.0, clean.0, "touched from {from} to {to}");
        // Before the press it moved the aircraft for some frames.
        assert!((touched.1 - clean.1).abs() < 5e-4, "touched from {from} to {to}: {} and {}", touched.1, clean.1);
    }
    let wished = after(&|n| if (40..44).contains(&n) { vec![up] } else { pressed(n) });
    assert!((wished.1 - clean.1).abs() > 3e-4, "a step afterwards is a wish: {} and {}", wished.1, clean.1);
    let held = after(&|n| if n >= 10 { [pressed(n), vec![up]].concat() } else { vec![] });
    assert!((held.1 - clean.1).abs() > 2e-4, "held on, it trims: {} and {}", held.1, clean.1);
}

/// The same of the hat's sideways directions, the roll trim's, which the press
/// sets too where there is one: touched, it comes to the same; trimmed
/// afterwards, it goes on from there, and the pitch trim goes on to its place.
#[test]
fn a_press_that_touches_a_side_moves_no_roll_trim() {
    for id in ["pc21", "c172sp"] {
        let ac = aircraft(id);
        let after = |side: std::ops::Range<usize>| {
            let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
            for n in 0..120 {
                if n == 10 {
                    f = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, input::Command::LevelTrim);
                }
                let keys: Keys = if side.contains(&n) { ["BracketRight".to_string()].into() } else { Keys::new() };
                f = flight::tick(&ac, &Earth::SMOOTH, &f, &Inputs::new(&keys, &Tracking::default()), 1.0 / 60.0);
            }
            f.controls
        };
        let (clean, touched, wished) = (after(0..0), after(7..20), after(50..54));
        assert!((touched.roll_trim - clean.roll_trim).abs() < 1e-3, "{id}: {} and {}", touched.roll_trim, clean.roll_trim);
        assert_eq!(wished.roll_trim != clean.roll_trim, id == "pc21", "{id}: {} and {}", wished.roll_trim, clean.roll_trim);
        assert!((wished.trim - clean.trim).abs() < 1e-3, "{id}: {} and {}", wished.trim, clean.trim);
    }
}

/// The 172 has no aileron or rudder trim: their keys do not disconnect
/// its autopilot. Its elevator trim's do.
#[test]
fn the_keys_of_an_absent_trim_leave_the_autopilot_on() {
    let ac = aircraft("c172sp");
    let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    f = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, input::Command::ToggleAutopilot);
    for (key, engaged) in [("BracketLeft", true), ("Period", true), ("KeyG", false)] {
        let keys: Keys = [key.to_string()].into();
        for _ in 0..12 {
            f = flight::tick(&ac, &Earth::SMOOTH, &f, &Inputs::new(&keys, &Tracking::default()), 1.0 / 60.0);
        }
        assert_eq!(f.autopilot.engaged, engaged, "after {key}");
    }
}

/// The range of a panel's map: a row only where there is a map; left and
/// right go to the next, A goes round. A flight saved before has 20 NM.
#[test]
fn the_map_has_a_range() {
    let ac = aircraft("pc21");
    let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    let row = |f: &Flight| actions::rows(&ac, f).into_iter().find(|r| r.action == actions::Action::MapRange).map(|r| r.value);
    assert_eq!(row(&f), None);
    f.actions.map = true;
    assert_eq!(row(&f).as_deref(), Some("20 nm"));
    let mut seen = Vec::new();
    for direction in [-1, -1, -1, 1, 0, 0, 0, 0, 1] {
        actions::change(&ac, &mut f, actions::Action::MapRange, direction);
        seen.push(actions::map_range(&f));
    }
    assert_eq!(seen, [10.0, 5.0, 5.0, 10.0, 20.0, 40.0, 80.0, 5.0, 10.0]);
    let mut old = serde_json::to_value(f).unwrap();
    old.as_object_mut().unwrap().remove("map_range").unwrap();
    assert_eq!(actions::map_range(&serde_json::from_value::<Flight>(old).unwrap()), 20.0);
}
