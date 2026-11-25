//! The PC-21 flight model file loads and flies: parked, it stays put on
//! its wheels, standing the way the model is drawn (nose up); its engine
//! idles with the propeller on its low pitch stop; at full power it takes
//! off, the gear comes up, the governor holds the propeller's speed and it
//! climbs. The gear will not come up with weight on the wheels.

use glam::{DVec3, Vec3};
use sim::{Aircraft, Controls, DT, Earth, Geodetic, State, Telemetry, powerplant, step, telemetry};

/// An earth with no terrain: the ground is the ellipsoid.
const EARTH: &Earth = &Earth::SMOOTH;

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/pc21/flight.json")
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
    model::load(&std::fs::read("assets/aircraft/pc21/pc21.glb").unwrap()).unwrap()
}

/// A point of the model in the flight model's body axes.
fn to_body(model: &model::Model, point: Vec3) -> DVec3 {
    let from_cg = (point - model.aircraft.reference_cg).as_dvec3();
    DVec3::new(-from_cg.z, from_cg.x, -from_cg.y)
}

#[test]
fn stands_on_its_wheels_as_drawn() {
    let ac = aircraft();
    let model = model();
    // The engine stopped, so that only the springs hold it: even ground
    // idle's thrust against the brakes tips it a little.
    let brakes = Controls { brake: 1.0, cutoff: true, ..Controls::default() };
    let start = State { engine_speed: 0.0, ..parked(&ac) };
    let end = fly(&ac, start, 20.0, |_, _| brakes);
    let t = telemetry(&ac, EARTH, &end);

    assert!(!end.crashed);
    assert!(t.on_ground);
    assert!(end.vel.length() < 0.01, "still moving at {}", end.vel);
    assert!((end.pos - start.pos).length() < 0.01, "moved {} m", (end.pos - start.pos).length());
    // The model stands on the drawing's ground line, 2.1 degrees nose up,
    // and that is where the springs hold the flight model.
    // Heights straight down, as telemetry gives them.
    let pitch = model.aircraft.ground_pitch as f64;
    let drawn = model.aircraft.height_above_ground(model.aircraft.reference_cg) as f64 / pitch.cos();
    assert!((t.height - drawn).abs() < 0.008, "sits {} m up, drawn {drawn}", t.height);
    assert!((t.pitch - pitch).abs() < 0.003, "sits at pitch {}, drawn {pitch}", t.pitch);
    assert!(t.roll.abs() < 0.001, "sits at roll {}", t.roll);
}

#[test]
fn springs_start_where_the_wheels_hang() {
    let ac = aircraft();
    let model = model();
    let extended = model::pose(&model, |_, a| match a.control.as_str() {
        "nose_strut" | "main_strut" => -1.0,
        _ => 0.0,
    });
    for (contact, wheel) in [("nose", "nose_wheel"), ("left main", "main_wheel_left"), ("right main", "main_wheel_right")] {
        let node = model.node(wheel).unwrap();
        let to_model = extended[node];
        let axle = to_body(&model, to_model.transform_point3(Vec3::ZERO));
        let lowest = model::triangles(&model, node)
            .flatten()
            .map(|p| to_body(&model, to_model.transform_point3(p)).z)
            .fold(f64::MIN, f64::max);
        let pos = ac.contacts.iter().find(|c| c.name == contact).unwrap().pos;
        let apart = pos - DVec3::new(axle.x, axle.y, lowest);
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
    assert_eq!(found, [("main_strut_left", "left main"), ("main_strut_right", "right main"), ("nose_strut", "nose")]);
    let depths = sim::ground::contact_depths(&ac, EARTH, &parked(&ac));
    for leg in &legs {
        let standing = leg.input(depths[leg.contact] as f32);
        assert!(standing.abs() < 0.05, "{} stands at {standing}", model.nodes[leg.node].name);
    }
}

#[test]
fn idles_on_the_ground_stop_and_holds_its_speed_at_full_power() {
    let ac = aircraft();
    let governor = ac.rotor.governor.expect("a constant-speed propeller");
    let brakes = Controls { brake: 1.0, ..Controls::default() };
    let idle = fly(&ac, parked(&ac), 20.0, |_, _| brakes);
    let t = telemetry(&ac, EARTH, &idle);
    // At idle on the ground the blades are on their ground stop.
    assert_eq!(Some(idle.blade_pitch), governor.ground_stop, "the blades are on their ground stop");
    assert!(t.rpm < 0.9 * governor.rpm, "idling at {} rev/min", t.rpm);

    // Full power on the brakes, then off them: the governor takes the
    // shaft to its speed and holds it; the power is the low-speed limit.
    let full = Controls { throttle: 1.0, ..brakes };
    let run = fly(&ac, idle, 10.0, |_, _| full);
    let t = telemetry(&ac, EARTH, &run);
    assert!((t.rpm - governor.rpm).abs() < 0.02 * governor.rpm, "at {} rev/min", t.rpm);
    let p = powerplant(&ac, EARTH, &run, &full);
    assert!((p.power - 805_000.0).abs() < 20_000.0, "{} W on the brakes", p.power);
}

#[test]
fn takes_off_raises_the_gear_and_climbs() {
    let ac = aircraft();
    let mut straight = flightlab::Straight::new(&Controls::default(), 2.0);
    let mut gear = 0.0;
    // Full power, rotate at 50 m/s (97 KEAS), hold ten degrees, gear up
    // once climbing at 30 m above the runway.
    let pilot = |s: &State, t: &Telemetry| {
        let pitch = if t.ias < 50.0 {
            0.0
        } else {
            let target = if t.on_ground { 7f64 } else { 10f64 }.to_radians();
            (4.0 * (target - t.pitch) - 1.5 * s.omega.y).clamp(-1.0, 1.0)
        };
        if !t.on_ground && t.height > 30.0 && t.vertical_speed > 2.0 {
            gear = 1.0;
        }
        let (roll, yaw) = straight.fly(s, t);
        let off = (2.0 - t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        let (roll, yaw) = if t.on_ground { (0.0, (3.0 * off - 1.5 * s.omega.z).clamp(-1.0, 1.0)) } else { (roll, yaw) };
        Controls { throttle: 1.0, pitch, roll, yaw, gear, ..Controls::default() }
    };
    let end = fly(&ac, parked(&ac), 60.0, pilot);
    let t = telemetry(&ac, EARTH, &end);

    assert!(!end.crashed);
    assert_eq!(end.gear, 1.0, "the gear is up");
    // Ten degrees nose up is well short of the best climb: this shows the
    // take-off, the gear and the climb work, not how well it climbs, which
    // performance_test.rs holds to the published figures.
    assert!(t.altitude > 300.0, "only climbed to {} m", t.altitude);
    assert!(t.vertical_speed > 8.0, "climbing at {} m/s", t.vertical_speed);
    let governor = ac.rotor.governor.unwrap();
    assert!((t.rpm - governor.rpm).abs() < 0.01 * governor.rpm, "at {} rev/min", t.rpm);
}

#[test]
fn stays_put_at_ground_idle_without_the_brakes() {
    let ac = aircraft();
    let idle = Controls::default();
    let start = parked(&ac);
    let end = fly(&ac, start, 30.0, |_, _| idle);
    let moved = flightlab::ground_track(&start, &end, 2.0).0;
    assert!(moved.abs() < 1.0, "crept {moved} m in half a minute");
}

#[test]
fn the_gear_stays_down_with_weight_on_the_wheels() {
    let ac = aircraft();
    let up = Controls { brake: 1.0, gear: 1.0, ..Controls::default() };
    let end = fly(&ac, parked(&ac), 10.0, |_, _| up);
    assert_eq!(end.gear, 0.0);
    assert!(!end.crashed && telemetry(&ac, EARTH, &end).on_ground);
}
