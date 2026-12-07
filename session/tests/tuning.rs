//! A pad's tuning (`input::tuning`) felt in flight, through the path the
//! page takes: the pad polled with its tuning by its id, then a frame of
//! the flight. A pad tuned otherwise flies otherwise; one that is not
//! is not tuned flies with the default; every axis can be turned round.
use input::tuning::{Invert, Preset, Tuning, Tunings};
use input::{Inputs, Keys, Pad, Saved, Tracking};
use session::flight::{self, Camera, Flight};
use sim::{Aircraft, Earth};

const ID: &str = "Test Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)";

fn aircraft() -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string("assets/aircraft/pc21/flight.json").unwrap()).unwrap()
}

fn site() -> session::airport::Site {
    session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap())
        .unwrap()
        .site("31")
        .unwrap()
}

fn pad(buttons: &[(usize, f64)], axes: &[(usize, f64)], timestamp: f64) -> Pad {
    let mut p = Pad { id: ID.into(), mapping: "standard".into(), buttons: vec![0.0; 17], axes: vec![0.0; 4], timestamp, ..Default::default() };
    for &(b, v) in buttons {
        p.buttons[b] = v;
    }
    for &(a, v) in axes {
        p.axes[a] = v;
    }
    p
}

/// The flight after `frames` frames of the pad held so, tuned so.
fn fly(tuning: Tuning, buttons: &[(usize, f64)], axes: &[(usize, f64)], frames: usize) -> Flight {
    let ac = aircraft();
    let mut f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    f.camera = Camera::Cockpit;
    let tunings: Tunings = [(ID.to_string(), tuning)].into();
    let mut tracking = Tracking::default();
    // The pad at rest first: a browser shows a pad only after a press.
    for i in 0..frames + 2 {
        let p = if i < 2 { pad(&[], &[], i as f64) } else { pad(buttons, axes, i as f64) };
        let (next, _) = input::gamepad::poll_tuned(&tracking, &[p], &Saved::new(), &tunings);
        f = flight::tick(&ac, &Earth::SMOOTH, &f, &Inputs::new(&Keys::new(), &next), 1.0 / 60.0);
        tracking = next;
    }
    f
}

fn inverted(set: impl Fn(&mut Invert)) -> Tuning {
    let mut t = Tuning::default();
    set(&mut t.invert);
    t
}

#[test]
fn an_untuned_pad_flies_with_the_default() {
    let f = fly(Tuning::default(), &[], &[(1, 0.5)], 1);
    assert!((f.controls.pitch - input::gamepad::curve((0.5 - 0.12) / 0.88)).abs() < 1e-9, "{}", f.controls.pitch);
}

#[test]
fn a_preset_is_felt_at_once() {
    let standard = fly(Tuning::default(), &[], &[(1, 0.5)], 1).controls.pitch;
    let direct = fly(Tuning::default().with_preset(Preset::Direct), &[], &[(1, 0.5)], 1).controls.pitch;
    let relaxed = fly(Tuning::default().with_preset(Preset::Relaxed), &[], &[(1, 0.5)], 1).controls.pitch;
    // Direct: linear past a 6 % dead zone; relaxed: softer than standard.
    assert!((direct - (0.5 - 0.06) / 0.94).abs() < 1e-9, "{direct}");
    assert!(relaxed < standard && standard < direct, "{relaxed} {standard} {direct}");
    // A thumb inside relaxed's dead zone does nothing.
    assert_eq!(fly(Tuning::default().with_preset(Preset::Relaxed), &[], &[(1, 0.15)], 1).controls.pitch, 0.0);
}

#[test]
fn each_axis_turns_round() {
    let back = |t| fly(t, &[], &[(1, 0.6)], 1).controls.pitch;
    assert!(back(Tuning::default()) > 0.0);
    assert_eq!(back(inverted(|i| i.pitch = true)), -back(Tuning::default()));

    let right = |t| fly(t, &[], &[(0, 0.6)], 1).controls.roll;
    assert!(right(Tuning::default()) > 0.0);
    assert_eq!(right(inverted(|i| i.roll = true)), -right(Tuning::default()));

    let pedal = |t| fly(t, &[(7, 0.8)], &[], 1).controls.yaw;
    assert!(pedal(Tuning::default()) > 0.0);
    assert_eq!(pedal(inverted(|i| i.yaw = true)), -pedal(Tuning::default()));

    // R1 held a second: more power, or less turned round.
    let power = |t| fly(t, &[(5, 1.0)], &[], 60).controls.throttle;
    let start = fly(Tuning::default(), &[], &[], 1).controls.throttle;
    assert!(power(Tuning::default()) > start);
    assert!(power(inverted(|i| i.throttle = true)) < start);

    let look = |t| fly(t, &[], &[(2, 0.8), (3, 0.8)], 30).look.cockpit;
    let (plain, x, y) = (look(Tuning::default()), look(inverted(|i| i.look_x = true)), look(inverted(|i| i.look_y = true)));
    assert!(plain.yaw > 0.0 && plain.pitch != 0.0);
    assert!((x.yaw + plain.yaw).abs() < 1e-9 && (x.pitch - plain.pitch).abs() < 1e-9);
    assert!((y.pitch + plain.pitch).abs() < 1e-9 && (y.yaw - plain.yaw).abs() < 1e-9);
}

#[test]
fn look_speed_scales_the_turn() {
    let yaw = |look| fly(Tuning { look, ..Tuning::default() }, &[], &[(2, 0.8)], 30).look.cockpit.yaw;
    assert!((yaw(2.0) - 2.0 * yaw(1.0)).abs() < 1e-9);
}

#[test]
fn another_pad_keeps_its_own_tuning() {
    // The tuning is the tuned pad's alone: a pad with another id flies
    // with the default.
    let ac = aircraft();
    let f = Flight::in_air(&ac, &Earth::SMOOTH, &site());
    let tunings: Tunings = [("Other Pad".to_string(), inverted(|i| i.pitch = true))].into();
    let (t0, _) = input::gamepad::poll_tuned(&Tracking::default(), &[pad(&[], &[], 0.0)], &Saved::new(), &tunings);
    let (t1, _) = input::gamepad::poll_tuned(&t0, &[pad(&[], &[(1, 0.6)], 1.0)], &Saved::new(), &tunings);
    let f = flight::tick(&ac, &Earth::SMOOTH, &f, &Inputs::new(&Keys::new(), &t1), 1.0 / 60.0);
    assert!(f.controls.pitch > 0.0);
}
