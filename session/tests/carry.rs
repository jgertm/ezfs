//! A flight that is carried, not flown, as the gallery's clips are
//! filmed (`session::flight::carry`): straight on at its speed, at its
//! height and in its attitude, whatever that attitude is, and the same
//! every time.

use input::{Inputs, Keys, Tracking};
use session::airport::{Airport, Site};
use session::flight::{Flight, tick};
use sim::geodesy::{Geodetic, from_ecef};
use sim::{Aircraft, Controls, Earth, State, telemetry};

const EARTH: &Earth = &Earth::SMOOTH;

fn aircraft() -> Aircraft {
    let path = "assets/aircraft/c172sp/flight.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Aircraft::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Palo Alto's runway 31, as the build has it from the FAA's record.
fn runway_31() -> Site {
    let path = "assets/airports/kpao.runways.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Airport::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}")).site("31").expect("a runway")
}

/// A carried flight `steps` sixtieths of a second on, with nobody at
/// the controls.
fn carried(ac: &Aircraft, flight: Flight, steps: usize) -> Flight {
    let (keys, pads) = (Keys::new(), Tracking::default());
    let inputs = Inputs::new(&keys, &pads);
    (0..steps).fold(flight, |flight, _| tick(ac, EARTH, &flight, &inputs, 1.0 / 60.0))
}

/// In the air over 37.5 N 122.1 W at 900 m, heading 320 at 60 m/s, the
/// nose `pitch` degrees up.
fn airborne(ac: &Aircraft, pitch: f64) -> Flight {
    let site = runway_31();
    let place = Geodetic::from_degrees(37.5, -122.1, 900.0);
    let level = State::at(place, 320f64.to_radians(), 60.0).airborne(ac, &Controls::default());
    // Nose up is a turn about the body's right, as the page's start has it.
    let att = level.att * glam::DQuat::from_rotation_y(pitch.to_radians());
    Flight {
        state: State { att, ..level },
        carried: true,
        ..Flight::on_runway(ac, EARTH, &site)
    }
}

#[test]
fn a_carried_flight_goes_straight_on_at_its_height_and_attitude() {
    let ac = aircraft();
    for pitch in [0.0, 6.0, -90.0] {
        let start = airborne(&ac, pitch);
        let end = carried(&ac, start, 180);
        let (from, to) = (from_ecef(start.state.pos), from_ecef(end.state.pos));
        assert!((to.height - from.height).abs() < 1e-6, "pitch {pitch}: {} m higher", to.height - from.height);
        // Three seconds at 60 m/s.
        let gone = (end.state.pos - start.state.pos).length();
        assert!((gone - 180.0).abs() < 0.01, "pitch {pitch}: went {gone} m");
        let (before, after) = (telemetry(&ac, EARTH, &start.state), telemetry(&ac, EARTH, &end.state));
        assert!((after.pitch - before.pitch).abs() < 1e-9 && (after.roll - before.roll).abs() < 1e-9, "pitch {pitch}: the attitude moved");
        // North-west of where it was, on its heading.
        assert!(to.lat > from.lat && to.lon < from.lon, "pitch {pitch}: not to the north-west");
        let bearing = ((to.lon - from.lon) * from.lat.cos()).atan2(to.lat - from.lat).to_degrees().rem_euclid(360.0);
        // The bearing as on a sphere: within a fifth of a degree of the ellipsoid's.
        assert!((bearing - 320.0).abs() < 0.2, "pitch {pitch}: went towards {bearing}");
        assert!((end.utc - start.utc - 3.0).abs() < 1e-9, "the time ran {} s", end.utc - start.utc);
        assert_ne!(end.state.propeller_angle, start.state.propeller_angle, "the propeller stood still");
    }
}

#[test]
fn frame_n_is_the_same_however_it_is_reached() {
    let ac = aircraft();
    let start = airborne(&ac, 0.0);
    let (once, again) = (carried(&ac, start, 90), carried(&ac, start, 90));
    assert_eq!((once.state.pos, once.state.att, once.utc, once.state.propeller_angle), (again.state.pos, again.state.att, again.utc, again.state.propeller_angle));
    // And the frames on the way make no difference to it.
    let onward = carried(&ac, carried(&ac, start, 30), 60);
    assert_eq!((once.state.pos, once.utc), (onward.state.pos, onward.utc));
}

#[test]
fn a_carried_flight_on_the_ground_rolls_on_its_wheels() {
    let ac = aircraft();
    let site = runway_31();
    let parked = Flight::on_runway(&ac, EARTH, &site);
    let rolling = State::at(from_ecef(parked.state.pos), site.heading, 20.0).vel;
    let start = Flight { state: State { vel: rolling, ..parked.state }, carried: true, ..parked };
    let end = carried(&ac, start, 60);
    let (before, after) = (telemetry(&ac, EARTH, &start.state), telemetry(&ac, EARTH, &end.state));
    assert!(after.on_ground, "it left the ground");
    assert!((after.height - before.height).abs() < 1e-3, "{} m higher on its wheels", after.height - before.height);
    assert!(((end.state.pos - start.state.pos).length() - 20.0).abs() < 0.01, "a second at 20 m/s");
    assert!((end.rolled - 20.0).abs() < 1e-9, "the wheels turned {} m", end.rolled);
}
