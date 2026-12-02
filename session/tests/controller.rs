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
    let (tracking, commands) = input::gamepad::poll(previous, &[p], &Saved::new());
    let f = commands
        .into_iter()
        .fold(f, |f, c| flight::apply(ac, &Earth::SMOOTH, &site(), &f, c));
    let f = flight::tick(
        ac,
        &Earth::SMOOTH,
        &f,
        &Inputs::new(&Keys::new(), &tracking),
        1.0 / 60.0,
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
    f = frame(&ac, f, &mut tracking, pad(&[2], &[]));
    assert!(f.actions.open);
    let t = f.state.time;
    // A toggles gear; the same input cannot apply the brake. Axes,
    // camera and power remain usable while the list is open.
    let power = f.controls.throttle;
    f = frame(&ac, f, &mut tracking, pad(&[0, 5], &[(0, 1.0), (2, 1.0)]));
    assert_eq!(f.controls.gear, 1.0);
    assert_eq!(f.controls.brake, 0.0);
    assert_eq!(f.controls.roll, 1.0);
    assert!(f.controls.throttle > power);
    assert!(f.look.chase.yaw > 0.0);
    assert!(f.state.time > t && !f.paused);
    f = frame(&ac, f, &mut tracking, pad(&[13], &[]));
    assert_eq!(f.actions.selected, 1);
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
    assert_eq!(f.controls.flaps, 1.0 / 3.0);
    f = frame(&ac, f, &mut tracking, pad(&[2], &[]));
    assert!(f.actions.open);
    assert_eq!(f.actions.selected, 1);
}
#[test]
fn capability_gates_and_pause_camera_boundaries() {
    let ac = aircraft("c172sp");
    let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    assert!(
        !actions::rows(&ac, &f)
            .iter()
            .find(|r| r.action == actions::Action::Gear)
            .unwrap()
            .enabled
    );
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
    let trimmed = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, command(10));
    assert_ne!(trimmed.controls.trim, f.controls.trim);
    assert_eq!(trimmed.state, f.state);
    assert_eq!(trimmed.controls.throttle, f.controls.throttle);
    let reset = flight::apply(&ac, &Earth::SMOOTH, &site(), &trimmed, command(8));
    assert!(reset.parking_brake);
    assert_eq!(flight::apply(&ac, &Earth::SMOOTH, &site(), &reset, command(10)).controls.trim, reset.controls.trim);
}
