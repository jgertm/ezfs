//! A helicopter on the page: it starts on its skids with its rotor at the
//! governed speed, the throttle key lifts it with the collective, and what
//! only a wing has is not there.
//!
//! The simulator is started with `stepped`: the flight moves a tenth of
//! a second for each step asked of it.

use headless::{control, flight, readout, settled, step, text};

#[allow(dead_code)]
mod raster;

const DAY: &str = "date=2026-04-20&time=17:30";

#[test]
fn the_collective_key_lifts_the_r22() {
    let sim = &mut settled(&format!("?still&stepped&aircraft=r22&{DAY}&{}", headless::PLAIN), headless::SMALL);
    for _ in 0..20 {
        step(sim);
    }
    assert_eq!(flight(sim)["on_ground"], true);
    assert!((101.0..=105.0).contains(&readout(sim, "rotor")), "the rotor at {}", text(sim, "rotor"));
    assert_eq!((text(sim, "flaps"), text(sim, "thr"), text(sim, "warning")), (String::new(), String::new(), String::new()));
    let rows = flight(sim)["actions_rows"].to_string();
    assert!(rows.contains("Governor") && !rows.contains("Autopilot") && !rows.contains("Flaps"), "{rows}");

    sim.key_down("KeyR", "r", false);
    let lifts = (0..100).find(|_| {
        step(sim);
        flight(sim)["on_ground"] == false
    });
    sim.key_up("KeyR");
    let at = control(sim, "throttle");
    assert!(lifts.is_some() && (0.3..0.6).contains(&at), "{lifts:?}, the collective at {at}");
    // It stays where it was put, and the governor holds the rotor.
    for _ in 0..10 {
        step(sim);
    }
    assert_eq!(control(sim, "throttle"), at);
    assert!(flight(sim)["height"].as_f64().unwrap() > 1.0 && (98.0..=108.0).contains(&readout(sim, "rotor")), "{} m, rotor {}", flight(sim)["height"], text(sim, "rotor"));
}

/// In the air it starts in steady flight. With no hand on it that lasts for
/// a few seconds: a helicopter leaves its trim by itself. The panel shows it: the picture is in the test's outputs.
#[test]
fn it_starts_in_the_air_in_trim() {
    let sim = &mut settled(&format!("?still&stepped&aircraft=r22&agl=300&camera=cockpit&{DAY}&{}", headless::PLAIN), (1280, 800));
    for _ in 0..10 {
        step(sim);
    }
    let f = flight(sim);
    let (climb, knots) = (f["vs"].as_f64().unwrap(), readout(sim, "ias"));
    assert!(climb.abs() < 100.0 && (60.0..=70.0).contains(&knots), "climbs at {climb} ft/min at {knots} kt");
    let down = input::Pad { index: 1, mapping: "standard".into(), axes: vec![0.0, 0.0, 0.0, 0.6], buttons: vec![0.0; 17], timestamp: 1.0, ..Default::default() };
    sim.set_pads(vec![down]);
    for _ in 0..5 {
        step(sim);
    }
    let (w, h) = (1280, 800);
    raster::write("cockpit-r22", w, h, &raster::raster_over(&sim.over_picture(), w as usize, h as usize, |_, _| [0.4, 0.55, 0.7]));
}
