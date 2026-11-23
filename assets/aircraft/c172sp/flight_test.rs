//! The 172S flight model file loads and flies: parked, it stays put on its
//! wheels; at full power it takes off and climbs.

use sim::{Aircraft, Controls, DT, Earth, Geodetic, State, Telemetry, step, telemetry};

/// An earth with no terrain: the ground is the ellipsoid.
const EARTH: &Earth = &Earth::SMOOTH;

fn aircraft() -> Aircraft {
    Aircraft::from_toml(include_str!("flight.toml")).unwrap()
}

fn parked(ac: &Aircraft) -> State {
    let site = Geodetic::from_degrees(37.4585, -122.1120, 0.0);
    State::parked(ac, EARTH, site.lat, site.lon, 2.0)
}

fn fly(ac: &Aircraft, start: State, duration: f64, pilot: impl Fn(&State, &Telemetry) -> Controls) -> State {
    let steps = (duration / DT).round() as usize;
    (0..steps).fold(start, |s, _| {
        let t = telemetry(ac, EARTH, &s);
        step(ac, EARTH, &s, &pilot(&s, &t), DT)
    })
}

#[test]
fn stands_on_its_wheels() {
    let ac = aircraft();
    let brakes = Controls { brake: 1.0, ..Controls::default() };
    let end = fly(&ac, parked(&ac), 20.0, |_, _| brakes);
    let t = telemetry(&ac, EARTH, &end);

    assert!(!end.crashed);
    assert!(t.on_ground);
    assert!(end.vel.length() < 0.01, "still moving at {}", end.vel);
    assert!(t.pitch.abs() < 0.05, "sits at pitch {}", t.pitch);
    assert!(t.roll.abs() < 0.01, "sits at roll {}", t.roll);
    assert!((0.8..1.4).contains(&t.height), "sits {} m up", t.height);
}

#[test]
fn takes_off_and_climbs() {
    let ac = aircraft();
    // Full power, rotate at 28 m/s (the handbook's 55 KIAS), then hold eight degrees nose up.
    let pilot = |s: &State, t: &Telemetry| Controls {
        throttle: 1.0,
        pitch: if t.ias < 28.0 {
            0.0
        } else {
            (4.0 * (8f64.to_radians() - t.pitch) - 1.5 * s.omega.y).clamp(-1.0, 1.0)
        },
        ..Controls::default()
    };
    let end = fly(&ac, parked(&ac), 90.0, pilot);
    let t = telemetry(&ac, EARTH, &end);

    assert!(!end.crashed);
    assert!(t.altitude > 150.0, "only climbed to {} m", t.altitude);
    assert!(t.vertical_speed > 1.5, "climbing at {} m/s", t.vertical_speed);
}
