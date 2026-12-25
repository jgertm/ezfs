//! The 172S flight model file loads and flies: parked, it stays put on its
//! wheels, standing the way the model is drawn; at full power it takes off
//! and climbs.

use glam::{DVec3, Vec3};
use sim::{Aircraft, Controls, DT, Earth, Geodetic, State, Telemetry, step, telemetry};

/// An earth with no terrain: the ground is the ellipsoid.
const EARTH: &Earth = &Earth::SMOOTH;

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/c172sp/flight.json")
}

fn parked(ac: &Aircraft) -> State {
    let site = Geodetic::from_degrees(37.4585, -122.1120, 0.0);
    State::parked(ac, EARTH, site.lat, site.lon, 2.0)
}

fn fly(ac: &Aircraft, start: State, duration: f64, mut pilot: impl FnMut(&State, &Telemetry) -> Controls) -> State {
    let steps = (duration / DT).round() as usize;
    (0..steps).fold(start, |s, _| {
        let t = telemetry(ac, EARTH, &s);
        step(ac, EARTH, &s, &pilot(&s, &t), DT)
    })
}

fn model() -> model::Model {
    // Bazel runs tests among their data files.
    model::load(&std::fs::read("assets/aircraft/c172sp/c172sp.glb").unwrap()).unwrap()
}

/// A point of the model in the flight model's body axes: forward, right
/// and down from the reference centre of gravity.
fn to_body(model: &model::Model, point: Vec3) -> DVec3 {
    let from_cg = (point - model.aircraft.reference_cg).as_dvec3();
    DVec3::new(-from_cg.z, from_cg.x, -from_cg.y)
}

#[test]
fn stands_on_its_wheels_as_drawn() {
    let ac = aircraft();
    let model = model();
    let brakes = Controls { brake: 1.0, ..Controls::default() };
    let start = parked(&ac);
    let end = fly(&ac, start, 20.0, |_, _| brakes);
    let t = telemetry(&ac, EARTH, &end);

    assert!(!end.crashed);
    assert!(t.on_ground);
    assert!(end.vel.length() < 0.01, "still moving at {}", end.vel);
    // It was put down the way it stands: nothing settles or bounces. The
    // idling propeller leans it a few millimetres into its tyres.
    assert!((end.pos - start.pos).length() < 0.008, "moved {} m", (end.pos - start.pos).length());
    // The model is drawn with its tyres on the ground, and that is where
    // the springs hold the flight model.
    let drawn = model.aircraft.height_above_ground(model.aircraft.reference_cg) as f64;
    assert!((t.height - drawn).abs() < 0.003, "sits {} m up, drawn {drawn}", t.height);
    // Nose up as drawn, but for the idling propeller's pull against the
    // brakes, and the elevator floating in its slipstream.
    let pitch = model.aircraft.ground_pitch as f64;
    assert!((t.pitch - pitch).abs() < 0.005, "sits at pitch {}, drawn {pitch}", t.pitch);
    assert!(t.roll.abs() < 0.001, "sits at roll {}", t.roll);
}

#[test]
fn springs_start_where_the_wheels_hang() {
    let ac = aircraft();
    let model = model();
    // The gear with no weight on it.
    let extended = model::pose(&model, None, |_| true, |_, a| match a.control.as_str() {
        "nose_strut" | "main_gear_flex" => -1.0,
        _ => 0.0,
    });
    for (contact, wheel) in [("nose", "nose_wheel"), ("left main", "main_wheel_left"), ("right main", "main_wheel_right")] {
        let node = model.node(wheel).unwrap();
        // Where the ground it stands on touches the tyre.
        let pitch = model.aircraft.ground_pitch as f64;
        let to_model = extended[node];
        let axle = to_body(&model, to_model.transform_point3(Vec3::ZERO));
        // Down in the plane of the wheel, which a hanging leg cants.
        let axis = (to_body(&model, to_model.transform_point3(Vec3::X)) - axle).normalize();
        let down = DVec3::new(-pitch.sin(), 0.0, pitch.cos()).reject_from_normalized(axis).normalize();
        let radius = model::triangles(&model, node)
            .flatten()
            .map(|p| (to_body(&model, to_model.transform_point3(p)) - axle).dot(down))
            .fold(f64::MIN, f64::max);
        let pos = ac.contacts.iter().find(|c| c.name == contact).unwrap().pos;
        let apart = pos - (axle + radius * down);
        assert!(apart.abs().max_element() < 0.005, "{contact}: {pos} is {apart} from the tyre");
    }
}

#[test]
fn gear_legs_follow_the_springs() {
    let ac = aircraft();
    let model = model();
    let reference_cg = model.aircraft.reference_cg;
    let contacts: Vec<Vec3> = ac
        .contacts
        .iter()
        .map(|c| reference_cg + Vec3::new(c.pos.y as f32, -c.pos.z as f32, -c.pos.x as f32))
        .collect();
    let legs = model::legs(&model, &contacts);
    let mut found: Vec<(&str, &str)> = legs
        .iter()
        .map(|leg| (model.nodes[leg.node].name.as_str(), ac.contacts[leg.contact].name.as_str()))
        .collect();
    found.sort();
    assert_eq!(found, [
        ("main_gear_leg_left", "left main"),
        ("main_gear_leg_right", "right main"),
        ("nose_strut", "nose"),
    ]);
    // In the air the gear hangs; parked, each leg is where it is drawn.
    let depths = sim::ground::contact_depths(&ac, EARTH, &parked(&ac));
    for leg in &legs {
        assert_eq!(leg.input(0.0), -1.0);
        assert_eq!(leg.input(-1.0), -1.0);
        let standing = leg.input(depths[leg.contact] as f32);
        assert!(standing.abs() < 0.05, "{} stands at {standing}", model.nodes[leg.node].name);
        assert_eq!(leg.input(1.0), 1.0);
    }
}

#[test]
fn takes_off_and_climbs() {
    let ac = aircraft();
    // Full power, the nose up at 28 m/s (the handbook's 55 KIAS), then
    // eight degrees nose up, straight ahead.
    let mut straight = flightlab::Straight::new(&Controls::default(), 2.0);
    let pilot = |s: &State, t: &Telemetry| {
        let pitch = if t.ias < 28.0 {
            0.0
        } else {
            let target = if t.on_ground { 6f64 } else { 8f64 }.to_radians();
            (4.0 * (target - t.pitch) - 1.5 * s.omega.y).clamp(-1.0, 1.0)
        };
        let (roll, yaw) = straight.fly(s, t);
        let off = (2.0 - t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        let (roll, yaw) = if t.on_ground { (0.0, (3.0 * off - 1.5 * s.omega.z).clamp(-1.0, 1.0)) } else { (roll, yaw) };
        Controls { throttle: 1.0, pitch, roll, yaw, ..Controls::held() }
    };
    let end = fly(&ac, parked(&ac), 90.0, pilot);
    let t = telemetry(&ac, EARTH, &end);

    assert!(!end.crashed);
    assert!(t.altitude > 150.0, "only climbed to {} m", t.altitude);
    assert!(t.vertical_speed > 1.5, "climbing at {} m/s", t.vertical_speed);
}
