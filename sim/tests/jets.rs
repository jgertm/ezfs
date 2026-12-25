//! Flights with turbojets instead of a propeller: the Cessna 172S's
//! airframe with a small jet under each wing, which is no aircraft but
//! has everything else at values that are tested elsewhere.

use flightlab::trim::{Problem, trim};
use flightlab::fly;
use glam::DVec3;
use sim::aircraft::Description;
use sim::jet::{Jet, JetEngine, Mounted, Reheat, Turbojet};
use sim::{Aircraft, Controls, Earth, Geodetic, State, powerplant, rates, telemetry};

const EARTH: Earth = Earth::SMOOTH;

/// Out along the wing, m.
const OUT: f64 = 2.0;

fn aircraft() -> Aircraft {
    let engine = Turbojet {
        airflow: 2.5,
        pressure_ratio: 5.0,
        exhaust_temperature: 900.0,
        compressor_efficiency: 0.8,
        turbine_efficiency: 0.85,
        overspeed_work: 0.5,
        nozzle: 0.93,
        intake_loss: [0.05, 0.02],
        cutback_temperature: 0.0,
        rpm: 40000.0,
        idle_speed: 0.4,
        idle_temperature: 0.75,
        spool_time: 1.0,
        inertia: 0.02,
        direction: 1.0,
        reheat: Some(Reheat { from: 0.8, temperature: 1800.0, efficiency: 0.8, pressure_loss: 0.04, time: 0.5 }),
    };
    let at = |x: f64, side: f64| DVec3::new(x, side * OUT, 0.0);
    let jet = |side| Mounted { intake: at(0.5, side), nozzle: at(-0.5, side), axis: DVec3::X, engine: JetEngine::Turbojet(engine) };
    let description: Description =
        serde_json::from_str(&std::fs::read_to_string("assets/aircraft/c172sp/flight.json").unwrap()).unwrap();
    Aircraft::new(Description { propeller: None, engine: None, jets: vec![jet(-1.0), jet(1.0)], ..description }).unwrap()
}

fn palo_alto() -> Geodetic {
    Geodetic::from_degrees(37.4585, -122.1120, 0.0)
}

#[test]
fn stands_at_rest_with_its_jets_idling() {
    let ac = aircraft();
    let site = palo_alto();
    let brakes = Controls { brake: 1.0, ..Controls::default() };
    let start = State::at_rest(&ac, &EARTH, site.lat, site.lon, 1.0, &brakes);
    assert_eq!(start.jets[..2], [Jet { speed: 0.4, ..Jet::default() }; 2]);
    assert_eq!(start.jets[2..], [Jet::default(); 2], "no jet is there");
    let (end, _) = fly(&ac, &EARTH, start, 10.0, 1, |_, _| brakes);
    assert!((end.pos - start.pos).length() < 1e-3 && end.vel.length() < 1e-4, "{}", end.vel);
    assert!(end.engine_speed.abs() < 1e-6 && telemetry(&ac, &EARTH, &end).rpm.abs() < 1e-6);
}

/// Newton: off the brakes on level ground the aircraft gains what its
/// exhausts give it, less the rolling friction.
#[test]
fn accelerates_with_the_thrust_of_its_jets() {
    let ac = aircraft();
    let site = palo_alto();
    let full = Controls { brake: 1.0, throttle: 1.0, ..Controls::default() };
    let start = State::at_rest(&ac, &EARTH, site.lat, site.lon, 1.0, &Controls { throttle: 0.0, ..full });
    let (run, _) = fly(&ac, &EARTH, start, 8.0, 1, |_, _| full);
    assert!(run.jets[..2].iter().all(|j| j.speed > 0.99 && j.reheat > 0.99), "{:?}", run.jets);
    let go = Controls { brake: 0.0, ..full };
    let p = powerplant(&ac, &EARTH, &run, &go);
    let r = rates(&ac, &EARTH, &run, &go);
    assert!((p.thrust - r.evaluation.jet_loads.force.x).abs() < 1e-6);
    let left = r.specific_force.x * ac.mass - p.thrust - r.ground.force.dot(run.att * DVec3::X);
    assert!(left.abs() < 0.02 * p.thrust, "{left} N of {} N unaccounted for", p.thrust);
}

#[test]
fn trims_level_and_yaws_towards_a_dead_jet() {
    let ac = aircraft();
    let t = trim(&ac, &EARTH, &Problem::level(1500.0, 60.0));
    assert!(t.converged, "{t:?}");
    assert!((0.05..0.8).contains(&t.controls.throttle), "at {} of the lever", t.controls.throttle);
    let e = rates(&ac, &EARTH, &t.state, &t.controls).evaluation;
    // The two are alike, on either side.
    let thrust = e.jet_loads.force.x;
    assert!(thrust > 0.0 && e.jet_loads.moment.z.abs() < 0.05 * thrust * OUT, "{:?}", e.jet_loads);

    let hold = |shut| Controls { shut, ..t.controls };
    let yaw = |shut| fly(&ac, &EARTH, t.state, 4.0, 1, |_, _| hold(shut)).0;
    let straight = telemetry(&ac, &EARTH, &yaw([false; 4])).heading;
    let turned = |end: &State| {
        let d = telemetry(&ac, &EARTH, end).heading - straight;
        (d + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
    };
    let (left, right) = (yaw([true, false, false, false]), yaw([false, true, false, false]));
    assert!(turned(&right) > 0.01, "to the right: {}", turned(&right));
    assert!(turned(&left) < -0.01, "to the left: {}", turned(&left));
    // The dead one windmills and burns nothing.
    let out = powerplant(&ac, &EARTH, &right, &hold([false, true, false, false])).jets;
    assert!(right.jets[1].speed < 0.5 * right.jets[0].speed);
    assert!(out[1].fuel_flow == 0.0 && out[0].fuel_flow > 0.0, "{out:?}");

    // One dead, the trim finds the rudder that holds it.
    let one = trim(&ac, &EARTH, &Problem { shut: [false, true, false, false], ..Problem::level(1500.0, 50.0) });
    assert!(one.converged && one.steady.throttle > t.steady.throttle, "{one:?}");
    assert!(one.steady.rudder < -0.02, "{}", one.steady.rudder);
}

/// The spools' momentum: pitched up, a spool that turns clockwise seen
/// from behind yaws the nose right.
#[test]
fn the_spools_are_gyroscopes() {
    let ac = aircraft();
    let t = trim(&ac, &EARTH, &Problem::level(1500.0, 60.0));
    let pitching = State { omega: DVec3::new(0.0, 0.2, 0.0), ..t.state };
    let mut heavy = ac.clone();
    heavy.jets.iter_mut().for_each(|j| if let JetEngine::Turbojet(e) = &mut j.engine { e.inertia *= 2.0 });
    let at = |ac: &Aircraft| rates(ac, &EARTH, &pitching, &t.controls).angular_acceleration;
    let more = ac.inertia * (at(&heavy) - at(&ac));
    let w = pitching.omega.cross(sim::dynamics::spin(&ac, &pitching));
    assert!((more + w).length() < 0.02 * w.length(), "{more} against {}", -w);
    assert!(more.z > 0.0);
}

#[test]
fn a_loading_moves_the_jets_with_the_airframe() {
    let ac = aircraft();
    let moved = ac.loaded(ac.mass, 0.1);
    for (a, b) in ac.jets.iter().zip(&moved.jets) {
        assert!((a.nozzle - b.nozzle - DVec3::X * 0.1).length() < 1e-12 && (a.intake - b.intake - DVec3::X * 0.1).length() < 1e-12);
    }
}
