//! Take-offs from the keyboard, with no browser: the pilot of
//! `session::pilot` holds keys, the page's bindings turn them into
//! controls, and the page's frame step flies the aircraft, a sixtieth of
//! a second at a time. From the default start on Palo Alto's runway, over
//! an earth with no terrain.
//!
//! That the page itself calls the same step with the keys a browser
//! reports is `//app:keyboard_test`'s and `//app:pc21_test`'s to show.

use session::airport::{Airport, Site};
use session::flight::Flight;
use session::pilot::{World, accelerate, airborne, clear, climb, press, rotate, run_up, turned, wait};
use sim::{Aircraft, Earth, Telemetry, telemetry};

const EARTH: &Earth = &Earth::SMOOTH;
const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;

fn aircraft(id: &str) -> Aircraft {
    let path = format!("assets/aircraft/{id}/flight.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Aircraft::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Palo Alto's runway 31, as the build has it from the FAA's record:
/// what the page starts on.
fn runway_31() -> Site {
    let path = "assets/airports/kpao.runways.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Airport::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}")).site("31").expect("a runway")
}

fn seen(world: &World, flight: &Flight) -> Telemetry {
    telemetry(world.aircraft, world.earth, &flight.state)
}

/// How far to the right of the runway's centreline the aircraft is, m.
fn off_centreline(site: &Site, flight: &Flight) -> f64 {
    let from_centre = site.frame.conjugate() * (flight.state.pos - site.centre);
    let (sin, cos) = site.heading.sin_cos();
    from_centre.y * cos - from_centre.x * sin
}

fn on_the_runway(world: &World, flight: &Flight) {
    let (site, t) = (world.site, seen(world, flight));
    let (across, off) = (off_centreline(site, flight), turned(site.heading, t.heading).to_degrees());
    assert!(across.abs() < site.width / 2.0, "{across} m off the centreline of a runway {} m wide", site.width);
    assert!(off.abs() < 5.0, "pointing {off} degrees off the runway");
}

#[test]
fn the_172_takes_off_and_climbs_at_its_best_rate_speed() -> Result<(), String> {
    let (ac, site) = (aircraft("c172sp"), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let runway = site.heading;

    // Standing on the runway with the engine idling.
    let flight = wait(world, Flight::on_runway(&ac, EARTH, &site), 5.0);
    let t = seen(world, &flight);
    assert!(t.on_ground && t.ias < 3.0 * KNOT, "moving at {} m/s before the throttle is touched", t.ias);
    assert!((400.0..1000.0).contains(&t.rpm), "idling at {} RPM", t.rpm);
    let field = t.altitude;

    // The handbook's short-field take-off (POH section 4, figure 5-5): a
    // notch of flap, full throttle against the brakes, brakes off, the
    // nose raised to lift off at 51 KIAS. Airspeeds here are calibrated,
    // as the simulation's are: the handbook's airspeed calibration with
    // 10 degrees of flap (figure 5-1) makes 51 KIAS 57.6 KCAS.
    let flight = press(world, &flight, "KeyX");
    assert!((flight.controls.flaps - 1.0 / 3.0).abs() < 1e-9, "the flap lever at {}", flight.controls.flaps);
    let flight = wait(world, flight, 4.0);
    let flight = run_up(world, flight, 1.0, 2.0)?;
    let t = seen(world, &flight);
    assert!(t.ias < 1.0 && t.rpm > 2000.0, "running up at {} RPM and {} m/s", t.rpm, t.ias);
    assert!(t.flap > 0.3, "the flaps at {}", t.flap);
    let released = flight.state.pos;

    // Down the runway, and the nose up 4 knots short of the lift-off
    // speed, as flightlab's `measure::takeoff` flies it.
    let lift_off = 57.6 * KNOT;
    let flight = accelerate(world, flight, runway, 1.0, lift_off - 4.0 * KNOT, 40.0)?;
    let t = seen(world, &flight);
    on_the_runway(world, &flight);
    assert_eq!(flight.controls.throttle, 1.0);
    assert!(t.on_ground, "left the ground without the stick");
    let flight = rotate(world, flight, runway, 8f64.to_radians(), airborne, 30.0)?;
    let t = seen(world, &flight);
    on_the_runway(world, &flight);
    // The handbook's ground roll at 2550 lb at sea level is 925 ft at 10 C
    // and 995 ft at 20 C: 960 ft on the standard day flown here. Held to
    // the 15 % `handbook.rs` holds flightlab's take-off to.
    let roll = (flight.state.pos - released).length() / FOOT;
    assert!((roll - 960.0).abs() < 0.15 * 960.0, "a ground roll of {roll} ft");
    // FINDING (the 172S's README): the tail skid touches at 8.2 degrees
    // of pitch, where the model flies off about 3 knots faster than the
    // handbook says.
    assert!((lift_off..lift_off + 5.0 * KNOT).contains(&t.ias), "lifted off at {} KCAS", t.ias / KNOT);

    // Clear of the ground at the same attitude.
    let flight = rotate(world, flight.clone(), runway, 8f64.to_radians(), clear(world, &flight, 15.0), 30.0)?;
    let t = seen(world, &flight);
    assert!(!t.on_ground && t.vertical_speed > 0.0, "not climbing");
    assert!(off_centreline(&site, &flight).abs() < site.width, "drifted off the runway in the rotation");

    // Flaps up and a climb at 74 knots, the handbook's best rate of
    // climb speed at sea level, to 1000 ft above the field.
    let flight = press(world, &flight, "KeyZ");
    let speed = |flight: &Flight| seen(world, flight).ias / KNOT;
    let low = climb(world, flight, runway, 74.0 * KNOT, field + 700.0 * FOOT, 120.0)?;
    let flight = climb(world, low, runway, 74.0 * KNOT, field + 1000.0 * FOOT, 60.0)?;
    let t = seen(world, &flight);
    // The last 300 ft, with the speed settled. The handbook's rate of
    // climb at sea level is 730 ft/min, at its heaviest.
    let rate = 300.0 / (flight.state.time - low.state.time) * 60.0;
    assert!((speed(&low) - 74.0).abs() < 3.0 && (speed(&flight) - 74.0).abs() < 3.0, "climbed at {} then {} kt", speed(&low), speed(&flight));
    assert!((600.0..900.0).contains(&rate), "climbing at {rate} ft/min");
    assert!(off_centreline(&site, &flight).abs() < site.width, "{} m off the runway's line", off_centreline(&site, &flight));
    assert!(turned(runway, t.heading).to_degrees().abs() < 3.0, "heading {} degrees", t.heading.to_degrees());
    assert!(t.roll.to_degrees().abs() < 5.0, "banked {} degrees", t.roll.to_degrees());
    assert!(t.flap < 0.01, "the flaps at {}", t.flap);
    assert!(!t.stalled && !flight.state.crashed);
    Ok(())
}

#[test]
fn the_pc21_takes_off_raises_its_gear_and_climbs() -> Result<(), String> {
    let (ac, site) = (aircraft("pc21"), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let runway = site.heading;

    // On its wheels, the gear down, the engine idling.
    let flight = wait(world, Flight::on_runway(&ac, EARTH, &site), 5.0);
    let t = seen(world, &flight);
    assert!(t.on_ground && t.ias < 3.0 * KNOT, "moving at {} m/s before the throttle is touched", t.ias);
    assert_eq!(t.gear, Some(0.0));
    let field = t.altitude;

    // The gear lever up on the ground does nothing: weight on the wheels.
    let flight = wait(world, press(world, &flight, "KeyU"), 2.0);
    assert_eq!(flight.controls.gear, 1.0, "the lever did not move");
    assert_eq!(seen(world, &flight).gear, Some(0.0), "the gear came up on the ground");
    let flight = press(world, &flight, "KeyU");

    // Power set in two stages, as on a turboprop: half to 40 knots, where
    // the rudder starts to bite, then full; down the runway to 100 knots.
    let flight = accelerate(world, flight, runway, 0.5, 40.0 * KNOT, 40.0)?;
    on_the_runway(world, &flight);
    let flight = accelerate(world, flight, runway, 1.0, 100.0 * KNOT, 40.0)?;
    on_the_runway(world, &flight);
    let t = seen(world, &flight);
    assert_eq!(flight.controls.throttle, 1.0);
    assert!(t.rpm > 1900.0, "the propeller at {} RPM", t.rpm);
    assert!(t.on_ground, "left the ground without the stick");

    // Rotate; the gear up once 100 ft up and climbing.
    let flight = rotate(world, flight.clone(), runway, 10f64.to_radians(), clear(world, &flight, 100.0 * FOOT), 30.0)?;
    assert!(seen(world, &flight).vertical_speed > 500.0 * FOOT / 60.0, "not climbing away");
    let flight = press(world, &flight, "KeyU");

    // A climb at 140 knots to 2000 ft above the field.
    let flight = climb(world, flight, runway, 140.0 * KNOT, field + 2000.0 * FOOT, 120.0)?;
    let t = seen(world, &flight);
    assert_eq!(t.gear, Some(1.0), "the gear is not up");
    assert!((t.ias / KNOT - 140.0).abs() < 5.0, "climbing at {} kt", t.ias / KNOT);
    assert!(t.vertical_speed > 2000.0 * FOOT / 60.0, "climbing at {} ft/min", t.vertical_speed / FOOT * 60.0);
    assert!(turned(runway, t.heading).to_degrees().abs() < 3.0, "heading {} degrees", t.heading.to_degrees());
    assert!(t.roll.to_degrees().abs() < 5.0, "banked {} degrees", t.roll.to_degrees());
    assert!(!t.stalled && !flight.state.crashed);
    Ok(())
}


/// Courchevel's runway, the steepest the simulator may meet: 18.6%
/// (AIP France, AD 2 LFLJ, as Wikipedia's "Courchevel Altiport" gives
/// it).
const STEEPEST: f64 = 0.186;

/// Frame times as a browser gives them, s: a first frame as long as the
/// page flies (`app` `MAX_FRAME`, as a page that has just loaded has),
/// then uneven ones, a sixtieth, a thirtieth, a short one and a long one.
fn frame_time(n: usize) -> f64 {
    if n == 0 { 0.1 } else { [1.0 / 60.0, 1.0 / 30.0, 0.007, 0.1, 0.021][n % 5] }
}

/// Standing on its parking brake at the start of a runway, the engine
/// idling, it does not move: not when it is put there, not as the first
/// long frame steps it, not over a minute of uneven frames. On the
/// level, and on a runway as steep as any, facing up it and down it.
/// `//app:start_test` once saw the page's aircraft at 0.10 m/s just
/// after a start: it was put down as on level ground with its tyres
/// relaxed, on 0.7% and against its propeller, and lurched on its gear
/// for a second (`sim::State::at_rest`).
///
/// The PC-21 is held to 14%, not to Courchevel's slope: on its brakes
/// (`mu_brake` 0.25) at ground idle it slides down a slope steeper than
/// about 16%, and facing up one steeper than about 15% it sits back onto
/// its tail, its main wheels being 0.37 m behind its centre of gravity
/// and 1.46 m below it (README, World, "Landing gear").
#[test]
fn it_stands_still_on_its_parking_brake() {
    let site = runway_31();
    let start = site.on_centreline(30.0 - site.length / 2.0);
    let origin = sim::geodesy::local(sim::geodesy::to_ecef(start));
    let (sin, cos) = site.heading.sin_cos();
    let cases: Vec<(&str, f64)> = [("c172sp", STEEPEST), ("pc21", 0.14)]
        .into_iter()
        .flat_map(|(id, steepest)| [(id, 0.0), (id, steepest), (id, -steepest)])
        .collect();
    let failures = laps::parallel::map(&cases, |_, &(id, rise)| {
        let ac = aircraft(id);
        // A plane through the start rising `rise` along the runway's
        // heading: negative, it falls ahead.
        let ground = |lat: f64, lon: f64| {
            let p = sim::geodesy::to_ecef(sim::Geodetic { lat, lon, height: start.height });
            let ned = origin.frame.conjugate() * (p - sim::geodesy::to_ecef(origin.geodetic));
            -30.0 + rise * (ned.x * cos + ned.y * sin)
        };
        let earth = &Earth { ground: &ground, ..*EARTH };
        let world = &World { aircraft: &ac, earth, site: &site };
        let mut flight = Flight::on_runway(&ac, earth, &site);
        let put = flight.state.pos;
        let (mut time, mut n, mut fastest) = (0.0, 0, 0.0f64);
        while time < 60.0 {
            let dt = frame_time(n);
            let inputs = input::Inputs { keys: &input::Keys::new(), pad: None, pad_before: None };
            flight = session::flight::tick(&ac, earth, &flight, &inputs, dt);
            (time, n) = (time + dt, n + 1);
            fastest = fastest.max(seen(world, &flight).ground_speed);
        }
        let moved = flight.state.pos.distance(put);
        let fine = fastest < 1e-3 && moved < 1e-3 && flight.parking_brake && !flight.state.crashed;
        (!fine).then(|| format!("{id} on {:+.1}%: at up to {fastest:.4} m/s, {moved:.4} m from where it was put", rise * 100.0))
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn clean_tiger_rotates_and_retracts_its_gear() -> Result<(), String> {
    let (ac, site) = (aircraft("f5n"), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let flight = Flight::on_runway(&ac, EARTH, &site);
    let start = flight.state.pos;
    let flight = accelerate(world, flight, site.heading, 1.0, 140.0 * KNOT, 45.0)?;
    let flight = rotate(world, flight, site.heading, 12f64.to_radians(), airborne, 25.0)?;
    let t = seen(world, &flight);
    println!("F-5N liftoff {:.1} kt, {:.0} m", t.ias / KNOT, (flight.state.pos - start).length());
    let flight = press(world, &flight, "KeyU");
    let flight = rotate(world, flight.clone(), site.heading, 14f64.to_radians(), clear(world, &flight, 200.0), 35.0)?;
    let t = seen(world, &flight);
    println!("F-5N climb {:.1} kt, {:.1} m/s", t.ias / KNOT, t.vertical_speed);
    assert!(t.gear.unwrap() > 0.99 && t.vertical_speed > 0.0 && !flight.state.crashed);
    Ok(())
}

#[test]
fn tiger_lands_from_a_three_degree_approach() {
    let ac = aircraft("f5n");
    let approach = Flight::in_air(&ac, EARTH, &runway_31());
    let t = telemetry(&ac, EARTH, &approach.state);
    assert!(!t.on_ground && !t.stalled && t.gear == Some(0.0));
    assert!((145.0..165.0).contains(&(t.ias / KNOT)) && t.vertical_speed < 0.0);
    let (landing, _) = flightlab::measure::landing_on_slope(
        &ac, EARTH, 1.0, 155.0 * KNOT, 3f64.to_radians(),
    ).expect("a trimmed approach, touchdown and rollout");
    println!("F-5N touchdown {:.1} kt, sink {:.2} m/s, roll {:.0} m",
             landing.touchdown_speed / KNOT, landing.touchdown_sink, landing.ground_roll);
    assert!(landing.ground_roll > 0.0 && landing.touchdown_sink.abs() < 5.0);
}

#[test]
fn tiger_spools_before_afterburner_and_has_two_compressor_tones() {
    let (ac, site) = (aircraft("f5n"), runway_31());
    let mut state = Flight::on_runway(&ac, EARTH, &site).state;
    let controls = sim::Controls { throttle: 1.0, brake: 1.0, ..Default::default() };
    let thrust = |state: &sim::State, throttle| sim::powerplant(
        &ac, EARTH, state, &sim::Controls { throttle, ..controls }
    ).thrust;
    assert!(thrust(&state, 1.0) < 1500.0);
    for _ in 0..(12.0 / sim::DT) as usize {
        state = sim::step(&ac, EARTH, &state, &controls, sim::DT);
    }
    assert!(thrust(&state, 0.85) > 30000.0);
    assert!(thrust(&state, 1.0) > 1.4 * thrust(&state, 0.85));
    let json = std::fs::read_to_string("assets/aircraft/f5n/flight.json").unwrap();
    let sources = session::sound::aircraft(&ac, &session::sound::table(&json).unwrap().unwrap());
    assert!(sources.propeller.is_none());
    let listener = state.pos + state.att * (ac.rotor.axis * -20.0);
    let inputs = session::sound::inputs(&ac, EARTH, &state, &controls, listener, false);
    let tones = sound::voices(&sources, &inputs);
    assert!(tones.whine > 0.0 && tones.twin_detune > 0.0);
    assert!(tones.bands[sound::model::JET].rms > 0.0);
}
