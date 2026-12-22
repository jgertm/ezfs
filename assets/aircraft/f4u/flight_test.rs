use sim::{Aircraft, Controls, DT, Earth, Geodetic, State, Telemetry, step, telemetry};

/// An earth with no terrain: the ground is the ellipsoid.
const EARTH: &Earth = &Earth::SMOOTH;

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/f4u/flight.json")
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

#[test]
fn takes_off_raises_the_gear_and_climbs() {
    let ac = aircraft();
    let mut straight = flightlab::Straight::new(&Controls::default(), 2.0);
    let mut gear = 0.0;
    // Full power, rotate at 90 KEAS, hold ten degrees, gear up
    // once climbing at 30 m above the runway.
    let pilot = |s: &State, t: &Telemetry| {
        let pitch = if t.ias < 90.0 * flightlab::KNOT {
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
        Controls { throttle: 1.0, pitch, roll, yaw, gear, ..Controls::held() }
    };
    let end = fly(&ac, parked(&ac), 60.0, pilot);
    let t = telemetry(&ac, EARTH, &end);

    assert!(!end.crashed);
    assert_eq!(end.gear, 1.0, "the gear is up");
    assert!(t.altitude > 300.0, "only climbed to {} m", t.altitude);
    assert!(t.vertical_speed > 8.0, "climbing at {} m/s", t.vertical_speed);
    let governor = ac.rotor.governor.unwrap();
    assert!((t.rpm - governor.rpm).abs() < 0.01 * governor.rpm, "at {} rev/min", t.rpm);
}

#[test]
fn matches_the_reference_dimensions_and_power() {
    let ac = aircraft();
    let book = flightlab::reference::Reference::load("assets/aircraft/f4u/reference");
    let value = |key| book.value("f4u", key);
    assert!((ac.wing_span - value("span_ft") * 0.3048).abs() < 0.001);
    assert!((2.0 * ac.rotor.radius - value("propeller_in") * 0.0254).abs() < 0.001);
    assert_eq!(ac.rotor.blades, value("blades"));
    let propeller_rpm = value("rpm") / book.value("engine", "gear_ratio");
    assert!((ac.rotor.governor.unwrap().rpm - propeller_rpm).abs() < 0.1);
    assert!((ac.engine.rated_power() - value("power_hp") * 745.7).abs() < 1.0);
}

#[test]
fn the_governor_holds_in_a_fast_climb() {
    use flightlab::{Day, KNOT, measure};
    let ac = aircraft();
    let day = Day { elevation: -1000., ..Day::STANDARD };
    day.earth(|earth| {
        let t = measure::climb(&ac, earth, 0., 239. * KNOT, 1., 0.);
        assert!(t.converged);
        assert!((t.steady.engine_speed - ac.engine.rated_speed()).abs() < 0.1);
        assert!(measure::rate_of_climb(&t) > 0.);
    });
}

/// The gap is a known limit of the model (README, "Estimates and limits").
#[test]
fn the_neutral_point_against_flight() {
    use flightlab::trim::{Problem, trim};
    use flightlab::{Day, FOOT, measure};
    let book = flightlab::reference::Reference::load("assets/aircraft/f4u/reference");
    let value = |key| book.value("stability", key);
    let ac = aircraft().loaded(value("weight_lb") * 0.45359237, 0.0);
    // The reference centre of gravity is at 27.6% of the mean chord.
    let cg = 0.276;
    Day::STANDARD.earth(|earth| {
        let h = 9000.0 * FOOT;
        let p = Problem::at_throttle(h, measure::true_airspeed(value("speed_mph") * 0.44704, h, earth), 0.0);
        let t = trim(&ac, earth, &p);
        assert!(t.converged);
        let d = measure::derivatives(&ac, earth, &p, &t);
        let gap = cg - d.pitch_alpha / d.lift_alpha - value("neutral_point");
        println!("FINDING: the neutral point is {:.1} % of the chord aft of the flight test", 100.0 * gap);
        assert!((0.0..0.08).contains(&gap), "{gap}");
        assert!(d.yaw_beta > 0.0 && d.roll_beta < 0.0 && d.pitch_q < 0.0);
    });
}
