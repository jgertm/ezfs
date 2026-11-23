//! Scripted flights through the whole simulation.

use sim::{Aircraft, Controls, DT, State, Telemetry, step, telemetry};

fn aircraft() -> Aircraft {
    Aircraft::from_toml(include_str!("../../assets/aircraft/light_single.toml")).unwrap()
}

/// Flies for `duration` seconds, asking `pilot` for controls every step, and
/// returns the telemetry trace sampled once per simulated second.
fn fly(
    ac: &Aircraft,
    start: State,
    duration: f64,
    pilot: impl Fn(&State, &Telemetry) -> Controls,
) -> (State, Vec<Telemetry>) {
    let steps = (duration / DT).round() as usize;
    let per_second = (1.0 / DT).round() as usize;
    (0..steps).fold((start, Vec::new()), |(s, mut trace), i| {
        let t = telemetry(ac, &s);
        if i % per_second == 0 {
            trace.push(t);
        }
        (step(ac, &s, &pilot(&s, &t), DT), trace)
    })
}

#[test]
fn parked_aircraft_stays_put() {
    let ac = aircraft();
    let start = State::parked(&ac, 0.0, 0.0, 0.0);
    let brakes = Controls {
        brake: 1.0,
        ..Controls::default()
    };
    let (end, _) = fly(&ac, start, 20.0, |_, _| brakes);
    let t = telemetry(&ac, &end);

    assert!(!end.crashed);
    assert!(t.on_ground);
    assert!(end.pos.truncate().length() < 0.05, "drifted to {}", end.pos);
    assert!(end.vel.length() < 0.01, "still moving at {}", end.vel);
    assert!(t.pitch.abs() < 0.05, "sits at pitch {}", t.pitch);
    assert!(t.roll.abs() < 0.01, "sits at roll {}", t.roll);
}

#[test]
fn brakes_hold_against_full_power() {
    let ac = aircraft();
    let held = Controls {
        brake: 1.0,
        throttle: 1.0,
        ..Controls::default()
    };
    let (end, _) = fly(&ac, State::parked(&ac, 0.0, 0.0, 0.0), 10.0, |_, _| held);
    assert!(!end.crashed);
    assert!(end.pos.x < 1.0, "rolled {} m", end.pos.x);
}

#[test]
fn takes_off_and_climbs() {
    let ac = aircraft();
    // Full power, rotate at 28 m/s, then hold eight degrees nose up.
    let pilot = |s: &State, t: &Telemetry| Controls {
        throttle: 1.0,
        pitch: if t.ias < 28.0 {
            0.0
        } else {
            (4.0 * (8f64.to_radians() - t.pitch) - 1.5 * s.omega.y).clamp(-1.0, 1.0)
        },
        ..Controls::default()
    };
    let (end, trace) = fly(&ac, State::parked(&ac, 0.0, 0.0, 0.0), 90.0, pilot);

    assert!(!end.crashed);
    let liftoff = trace.iter().position(|t| !t.on_ground).expect("never left the ground");
    assert!(liftoff < 30, "took {liftoff} s to lift off");
    assert!(-end.pos.z > 150.0, "only climbed to {} m", -end.pos.z);
    assert!(end.pos.y.abs() < 20.0, "wandered {} m off the centreline", end.pos.y);
    let t = telemetry(&ac, &end);
    assert!(t.vertical_speed > 2.0, "climbing at {} m/s", t.vertical_speed);
    assert!((30.0..50.0).contains(&t.ias), "climb speed {} m/s", t.ias);
}

#[test]
fn flies_hands_off() {
    let ac = aircraft();
    let cruise = Controls {
        throttle: 0.55,
        ..Controls::default()
    };
    // Start out of trim, banked and too fast, and let it sort itself out.
    let start = State {
        att: State::airborne(1000.0, 60.0, 0.0).att
            * glam::DQuat::from_rotation_x(15f64.to_radians()),
        ..State::airborne(1000.0, 60.0, 0.0)
    };
    let (end, trace) = fly(&ac, start, 300.0, |_, _| cruise);

    assert!(!end.crashed);
    for t in &trace {
        assert!((30.0..75.0).contains(&t.ias), "airspeed {} m/s", t.ias);
        assert!(t.roll.abs() < 0.5, "bank {} rad", t.roll);
        assert!(!t.stalled);
    }
    let t = telemetry(&ac, &end);
    assert!(t.roll.abs() < 0.1, "still banked {} rad", t.roll);
    assert!((40.0..52.0).contains(&t.ias), "settled at {} m/s", t.ias);
    assert!(t.altitude > 500.0, "sank to {} m", t.altitude);
}

#[test]
fn glides_like_a_light_single() {
    let ac = aircraft();
    let (end, _) = fly(&ac, State::airborne(2000.0, 40.0, 0.0), 200.0, |_, _| Controls {
        trim: 0.25,
        ..Controls::default()
    });
    assert!(!end.crashed);
    let ratio = end.pos.truncate().length() / (2000.0 + end.pos.z);
    assert!((7.0..12.0).contains(&ratio), "glide ratio {ratio}");
}

#[test]
fn stalls_and_recovers() {
    let ac = aircraft();
    // Idle, stick fully back for 15 s, then let go.
    let pilot = |s: &State, _: &Telemetry| Controls {
        pitch: if s.time < 15.0 { 1.0 } else { 0.0 },
        ..Controls::default()
    };
    let (end, trace) = fly(&ac, State::airborne(1500.0, 45.0, 0.0), 40.0, pilot);

    assert!(!end.crashed);
    assert!(trace[..15].iter().any(|t| t.stalled), "never stalled");
    assert!(trace[25..].iter().all(|t| !t.stalled), "did not recover");
    assert!(telemetry(&ac, &end).altitude > 1000.0);
}

#[test]
fn hard_landing_crashes() {
    let ac = aircraft();
    let start = State {
        vel: glam::DVec3::new(30.0, 0.0, 12.0),
        ..State::airborne(20.0, 30.0, 0.0)
    };
    let (end, _) = fly(&ac, start, 10.0, |_, _| Controls::default());
    assert!(end.crashed);
}

#[test]
fn state_survives_a_snapshot() {
    let ac = aircraft();
    let (mid, _) = fly(&ac, State::airborne(800.0, 50.0, 1.0), 5.0, |_, _| Controls::default());
    let restored: State = serde_json::from_str(&serde_json::to_string(&mid).unwrap()).unwrap();
    assert_eq!(mid, restored);
}
