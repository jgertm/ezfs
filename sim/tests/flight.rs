//! Scripted flights through the whole simulation, over an earth with no
//! terrain.

use glam::{DQuat, DVec2, DVec3};
use sim::geodesy;
use sim::{Aircraft, Controls, DT, Earth, Geodetic, State, Telemetry, step, telemetry};

/// Sea level on the ellipsoid, and nothing but sea.
const EARTH: Earth = Earth::SMOOTH;

fn aircraft() -> Aircraft {
    Aircraft::from_toml(include_str!("../../assets/aircraft/light_single.toml")).unwrap()
}

/// Palo Alto, and somewhere in the other two hemispheres.
fn palo_alto() -> Geodetic {
    Geodetic::from_degrees(37.4585, -122.1120, 0.0)
}

fn sydney() -> Geodetic {
    Geodetic::from_degrees(-33.9461, 151.1772, 0.0)
}

fn parked(ac: &Aircraft, site: Geodetic, heading: f64) -> State {
    State::parked(ac, &EARTH, site.lat, site.lon, heading)
}

fn airborne(site: Geodetic, altitude: f64, speed: f64, heading: f64) -> State {
    State::at(Geodetic { height: altitude, ..site }, heading, speed)
}

/// Flies for `duration` seconds, asking `pilot` for controls every step, and
/// returns the telemetry trace sampled once per simulated second.
fn fly(
    ac: &Aircraft,
    start: State,
    duration: f64,
    pilot: impl Fn(&State, &Telemetry) -> Controls,
) -> (State, Vec<Telemetry>) {
    fly_over(ac, &EARTH, start, duration, pilot)
}

fn fly_over(
    ac: &Aircraft,
    earth: &Earth,
    start: State,
    duration: f64,
    pilot: impl Fn(&State, &Telemetry) -> Controls,
) -> (State, Vec<Telemetry>) {
    let steps = (duration / DT).round() as usize;
    let per_second = (1.0 / DT).round() as usize;
    (0..steps).fold((start, Vec::new()), |(s, mut trace), i| {
        let t = telemetry(ac, earth, &s);
        if i % per_second == 0 {
            trace.push(t);
        }
        (step(ac, earth, &s, &pilot(&s, &t), DT), trace)
    })
}

/// How far `end` is from `start` over the ground, as (along, across) the
/// given heading, m. Measured in the tangent plane at `start`.
fn track(start: &State, end: &State, heading: f64) -> DVec2 {
    let ned = geodesy::local(start.pos).frame.conjugate() * (end.pos - start.pos);
    let (sin, cos) = heading.sin_cos();
    DVec2::new(ned.x * cos + ned.y * sin, ned.y * cos - ned.x * sin)
}

#[test]
fn parked_aircraft_stays_put() {
    let ac = aircraft();
    let start = parked(&ac, palo_alto(), 2.0);
    let brakes = Controls {
        brake: 1.0,
        ..Controls::default()
    };
    let (end, _) = fly(&ac, start, 20.0, |_, _| brakes);
    let t = telemetry(&ac, &EARTH, &end);

    assert!(!end.crashed);
    assert!(t.on_ground);
    assert!(track(&start, &end, 2.0).length() < 0.05, "drifted {}", track(&start, &end, 2.0));
    assert!(end.vel.length() < 0.01, "still moving at {}", end.vel);
    assert!((t.heading - 2.0).abs() < 0.001, "heading {}", t.heading);
    assert!(t.pitch.abs() < 0.05, "sits at pitch {}", t.pitch);
    assert!(t.roll.abs() < 0.01, "sits at roll {}", t.roll);
    assert!((0.5..1.5).contains(&t.height), "sits {} m up", t.height);
}

#[test]
fn altitude_is_measured_from_sea_level() {
    let ac = aircraft();
    // Sea level 30 m below the ellipsoid, as around San Francisco, and a
    // plateau 500 m above the sea.
    let sea_level = |_: f64, _: f64| -30.0;
    let ground = |_: f64, _: f64| 470.0;
    let earth = Earth {
        ground: &ground,
        sea_level: &sea_level,
        temperature_offset: 0.0,
    };
    let site = palo_alto();
    let start = State::parked(&ac, &earth, site.lat, site.lon, 1.0);
    let (end, _) = fly_over(&ac, &earth, start, 10.0, |_, _| Controls {
        brake: 1.0,
        ..Controls::default()
    });
    let t = telemetry(&ac, &earth, &end);

    assert!(t.on_ground && !end.crashed);
    assert!((0.5..1.5).contains(&t.height), "{} m above the ground", t.height);
    assert!((500.5..501.5).contains(&t.altitude), "{} m above sea level", t.altitude);
    let above_ellipsoid = geodesy::from_ecef(end.pos).height;
    assert!((470.5..471.5).contains(&above_ellipsoid), "{above_ellipsoid} m above the ellipsoid");

    // The air thins with altitude above the sea, not above the ellipsoid.
    let cruise = State::at(Geodetic { height: 2970.0, ..site }, 0.0, 50.0);
    let t = telemetry(&ac, &earth, &cruise);
    assert!((t.altitude - 3000.0).abs() < 1e-6);
    let expected = 50.0 * (sim::aero::density(3000.0) / sim::aero::SEA_LEVEL_DENSITY).sqrt();
    assert!((t.ias - expected).abs() < 1e-9, "indicated {} m/s", t.ias);
}

#[test]
fn brakes_hold_against_full_power() {
    let ac = aircraft();
    let held = Controls {
        brake: 1.0,
        throttle: 1.0,
        ..Controls::default()
    };
    let start = parked(&ac, palo_alto(), 5.0);
    let (end, _) = fly(&ac, start, 10.0, |_, _| held);
    assert!(!end.crashed);
    assert!(track(&start, &end, 5.0).length() < 1.0, "rolled {}", track(&start, &end, 5.0));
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
    for (site, heading) in [(palo_alto(), 5.55), (sydney(), 1.0), (palo_alto(), 0.0)] {
        let start = parked(&ac, site, heading);
        let (end, trace) = fly(&ac, start, 90.0, pilot);

        assert!(!end.crashed);
        let liftoff = trace.iter().position(|t| !t.on_ground).expect("never left the ground");
        assert!(liftoff < 30, "took {liftoff} s to lift off");
        let t = telemetry(&ac, &EARTH, &end);
        assert!(t.altitude > 150.0, "only climbed to {} m", t.altitude);
        let flown = track(&start, &end, heading);
        assert!(flown.x > 2000.0, "only covered {} m", flown.x);
        assert!(flown.y.abs() < 20.0, "wandered {} m off the centreline", flown.y);
        assert!(t.vertical_speed > 2.0, "climbing at {} m/s", t.vertical_speed);
        assert!((30.0..50.0).contains(&t.ias), "climb speed {} m/s", t.ias);
    }
}

#[test]
fn flies_hands_off() {
    let ac = aircraft();
    let cruise = Controls {
        throttle: 0.55,
        ..Controls::default()
    };
    // Start out of trim, banked and too fast, and let it sort itself out.
    let level = airborne(palo_alto(), 1000.0, 60.0, 4.0);
    let start = State {
        att: level.att * DQuat::from_rotation_x(15f64.to_radians()),
        ..level
    };
    let (end, trace) = fly(&ac, start, 300.0, |_, _| cruise);

    assert!(!end.crashed);
    for t in &trace {
        assert!((30.0..75.0).contains(&t.ias), "airspeed {} m/s", t.ias);
        assert!(t.roll.abs() < 0.5, "bank {} rad", t.roll);
        assert!(!t.stalled);
    }
    let t = telemetry(&ac, &EARTH, &end);
    assert!(t.roll.abs() < 0.1, "still banked {} rad", t.roll);
    assert!((40.0..52.0).contains(&t.ias), "settled at {} m/s", t.ias);
    assert!(t.altitude > 500.0, "sank to {} m", t.altitude);
}

#[test]
fn holds_a_heading_over_a_long_leg() {
    let ac = aircraft();
    // Wings-level autopilot steering due north for ten minutes.
    let pilot = |s: &State, t: &Telemetry| {
        let off_course = (t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
            - std::f64::consts::PI;
        let bank = (-1.5 * off_course).clamp(-0.3, 0.3);
        Controls {
            throttle: 0.55,
            roll: (2.0 * (bank - t.roll) - 0.5 * s.omega.x).clamp(-1.0, 1.0),
            ..Controls::default()
        }
    };
    let start = airborne(palo_alto(), 1000.0, 46.0, 0.0);
    let (end, trace) = fly(&ac, start, 600.0, pilot);
    let t = telemetry(&ac, &EARTH, &end);

    assert!(!end.crashed);
    let north = (t.lat - palo_alto().lat) * geodesy::meridian_radius(t.lat);
    let east = (t.lon - palo_alto().lon) * geodesy::normal_radius(t.lat) * t.lat.cos();
    assert!((22_000.0..34_000.0).contains(&north), "flew {north} m north");
    assert!(east.abs() < 200.0, "drifted {east} m east");
    // The earth curves away by some 60 m over this leg; level flight
    // follows it instead of climbing away along the tangent.
    for t in &trace[60..] {
        assert!(t.pitch.abs() < 0.1, "pitch {}", t.pitch);
        assert!(t.vertical_speed.abs() < 3.0, "vertical speed {}", t.vertical_speed);
    }
}

#[test]
fn glides_like_a_light_single() {
    let ac = aircraft();
    let start = airborne(palo_alto(), 2000.0, 40.0, 3.0);
    let (end, _) = fly(&ac, start, 200.0, |_, _| Controls {
        trim: 0.25,
        ..Controls::default()
    });
    assert!(!end.crashed);
    let lost = 2000.0 - telemetry(&ac, &EARTH, &end).altitude;
    let ratio = track(&start, &end, 3.0).length() / lost;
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
    let (end, trace) = fly(&ac, airborne(palo_alto(), 1500.0, 45.0, 1.0), 40.0, pilot);

    assert!(!end.crashed);
    assert!(trace[..15].iter().any(|t| t.stalled), "never stalled");
    assert!(trace[25..].iter().all(|t| !t.stalled), "did not recover");
    assert!(telemetry(&ac, &EARTH, &end).altitude > 1000.0);
}

#[test]
fn hard_landing_crashes() {
    let ac = aircraft();
    let level = airborne(palo_alto(), 20.0, 30.0, 0.0);
    let start = State {
        vel: level.att * DVec3::new(30.0, 0.0, 12.0),
        ..level
    };
    let (end, _) = fly(&ac, start, 10.0, |_, _| Controls::default());
    assert!(end.crashed);
}

#[test]
fn state_survives_a_snapshot() {
    let ac = aircraft();
    let (mid, _) = fly(&ac, airborne(palo_alto(), 800.0, 50.0, 1.0), 5.0, |_, _| Controls::default());
    let restored: State = serde_json::from_str(&serde_json::to_string(&mid).unwrap()).unwrap();
    assert_eq!(mid, restored);
}
