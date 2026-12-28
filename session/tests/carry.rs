//! A flight that is carried, not flown, as the gallery's clips are
//! filmed (`session::flight::carry`): straight on at its speed, at its
//! height and in its attitude, whatever that attitude is, and the same
//! every time.

use glam::DVec3;
use input::{Inputs, Keys, Tracking};
use session::airport::{Airport, Site};
use session::flight::{Camera, Flight, apply, tick};
use session::observer::{Observer, Shot};
use sim::geodesy::{Geodetic, from_ecef, local};
use sim::sight;
use sim::solid::{HARD, Shape, Solid};
use sim::{Aircraft, Controls, Earth, State, telemetry};

const EARTH: &Earth = &Earth::SMOOTH;

fn aircraft(id: &str) -> Aircraft {
    let path = format!("assets/aircraft/{id}/flight.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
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
    carried_over(ac, EARTH, flight, steps)
}

fn carried_over(ac: &Aircraft, earth: &Earth, flight: Flight, steps: usize) -> Flight {
    let (keys, pads) = (Keys::new(), Tracking::default());
    let inputs = Inputs::new(&keys, &pads);
    (0..steps).fold(flight, |flight, _| tick(ac, earth, &flight, &inputs, 1.0 / 60.0))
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
    let ac = aircraft("c172sp");
    for pitch in [0.0, 6.0, -90.0] {
        let start = airborne(&ac, pitch);
        let end = carried(&ac, start, 180);
        let (from, to) = (from_ecef(start.state.pos), from_ecef(end.state.pos));
        assert!((to.height - from.height).abs() < 1e-6, "pitch {pitch}: {} m higher", to.height - from.height);
        // Three seconds at 60 m/s.
        let gone = (end.state.pos - start.state.pos).length();
        assert!((gone - 180.0).abs() < 0.01, "pitch {pitch}: went {gone} m");
        // About its own local axes. Not by pitch and roll, which straight
        // down are not defined.
        let turned = |state: &State| local(state.pos).frame.conjugate() * state.att;
        let moved = 2.0 * (turned(&start.state).conjugate() * turned(&end.state)).xyz().length();
        assert!(moved < 1e-9, "pitch {pitch}: the attitude moved by {moved} rad");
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
    let ac = aircraft("c172sp");
    let start = airborne(&ac, 0.0);
    let (once, again) = (carried(&ac, start, 90), carried(&ac, start, 90));
    assert_eq!((once.state.pos, once.state.att, once.utc, once.state.propeller_angle), (again.state.pos, again.state.att, again.utc, again.state.propeller_angle));
    // And the frames on the way make no difference to it.
    let onward = carried(&ac, carried(&ac, start, 30), 60);
    assert_eq!((once.state.pos, once.utc), (onward.state.pos, onward.utc));
}

#[test]
fn a_carried_flight_on_the_ground_rolls_on_its_wheels() {
    let ac = aircraft("c172sp");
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

#[test]
fn observer_cycles_ground_shots_and_holds_each_lens_through_recession() {
    let cases = [("c172sp", 50.0), ("pc21", 105.0)];
    let mut previous_leads = [0.0; 6];
    for (aircraft_id, speed) in cases {
        let ac = aircraft(aircraft_id);
        let mut flight = Flight {
            state: State::at(Geodetic::from_degrees(37.5, -122.1, 130.0), 0.0, speed),
            camera: Camera::Observer,
            ..airborne(&ac, 0.0)
        };
        flight = carried(&ac, flight, 1);
        let mut crossing_lens = 0.0;
        for (index, kind) in [Shot::Crossing, Shot::Broadside, Shot::Approach].into_iter().cycle().take(6).enumerate() {
            let shot = flight.observer.unwrap();
            assert_eq!(shot.shot, kind);
            let start = flight.state;
            let (eye, _, lens) = shot.view(EARTH, start.pos);
            match kind {
                Shot::Crossing => crossing_lens = lens,
                Shot::Broadside => assert!(lens > crossing_lens),
                Shot::Approach => assert!(lens < crossing_lens),
            }
            let ground = from_ecef(eye);
            assert!((ground.height - 1.7).abs() < 1e-6);
            let offset = local(start.pos).frame.conjugate() * (eye - start.pos);
            assert!(offset.x > previous_leads[index], "{aircraft_id} {kind:?}: lead {offset}");
            previous_leads[index] = offset.x;
            assert_eq!(offset.y.is_sign_positive(), index % 2 == 0, "{kind:?}: {offset}");
            let mut nearest = (f64::INFINITY, start.time);
            let before_cut = loop {
                let target = flight.state.pos;
                let (where_from, aim, fov) = flight.observer.unwrap().view(EARTH, target);
                assert_eq!((where_from, fov), (eye, lens));
                let ray = aim.conjugate() * (target - eye).normalize();
                assert!(ray.dot(DVec3::NEG_Z) >= (f64::from(fov) * 0.36).cos(), "{aircraft_id} {kind:?}: lost target");
                let distance = eye.distance(target);
                if distance < nearest.0 {
                    nearest = (distance, flight.state.time);
                }
                let before = flight;
                flight = carried(&ac, flight, 1);
                assert!(flight.state.time - start.time < 12.0, "{kind:?}: no straight-flight cut");
                if flight.observer.unwrap().shot != kind {
                    break before;
                }
            };
            let after_pass = before_cut.state.time - nearest.1;
            assert!(after_pass > 1.55, "{kind:?}: cut {after_pass:.2}s after closest approach");
            assert!(eye.distance(before_cut.state.pos) > nearest.0 + 10.0, "{kind:?}: aircraft had not receded");
            println!("{aircraft_id} {kind:?}: lead {:.0} m, side {:+.0} m, lens {:.1}°, cut at {:.2} s ({after_pass:.2} s past closest)", offset.x, offset.y, lens.to_degrees(), flight.state.time - start.time);
        }
    }
}

#[test]
fn observer_pauses_and_resets_with_the_existing_camera_controls() {
    let ac = aircraft("c172sp");
    let site = runway_31();
    let flight = carried(&ac, Flight { camera: Camera::Observer, ..airborne(&ac, 0.0) }, 480);
    let paused = Flight { paused: true, ..flight };
    let frozen = carried(&ac, paused, 120);
    assert_eq!(frozen.observer.unwrap().eye, paused.observer.unwrap().eye);
    assert_eq!(frozen.state.time, paused.state.time);
    let restart = apply(&ac, EARTH, &site, &flight, input::Command::StartOnRunway);
    // Nobody flies a take-off from the ground observer: a start leaves it.
    assert_eq!(restart.camera, Camera::Chase);
    assert!(restart.observer.is_none());
    let watched = Flight { carried: true, camera: Camera::Observer, ..restart };
    assert_eq!(carried(&ac, watched, 1200).observer.unwrap().eye, carried(&ac, watched, 1).observer.unwrap().eye);
    let chase = apply(&ac, EARTH, &site, &flight, input::Command::ToggleCamera);
    assert_eq!(chase.camera, Camera::Chase);
    let cockpit = apply(&ac, EARTH, &site, &chase, input::Command::ToggleCamera);
    assert_eq!(cockpit.camera, Camera::Cockpit);
    let observer = apply(&ac, EARTH, &site, &cockpit, input::Command::ToggleCamera);
    assert_eq!(observer.camera, Camera::Observer);
    assert!(observer.observer.is_none());
}

#[test]
fn observer_uses_ground_track_instead_of_the_nose_and_keeps_overhead_clear() {
    let ac = aircraft("c172sp");
    let mut flight = Flight { camera: Camera::Observer, ..airborne(&ac, -90.0) };
    let local = sim::geodesy::local(flight.state.pos);
    // Fly east with an unrelated heading and a vertical nose.
    flight.state.vel = local.frame * glam::DVec3::new(0.0, 60.0, 0.0);
    let shot = Observer::start(&ac, EARTH, &flight);
    let offset = local.frame.conjugate() * (glam::DVec3::from_array(shot.eye) - flight.state.pos);
    assert!(offset.y > 179.0 && offset.y < 181.0, "eye not ahead of velocity: {offset}");
    assert!(offset.x.abs() >= 29.0, "eye is on the overhead pole");
    for speed in [0.0, 0.1, 4.9] {
        flight.state.vel = local.frame * glam::DVec3::new(speed, 0.0, 0.0);
        flight.observer = Some(Observer::start(&ac, EARTH, &flight));
        let held = carried(&ac, flight, 1200);
        assert_eq!(flight.observer.unwrap().eye, held.observer.unwrap().eye, "slow observer wandered at {speed}");
    }
}

#[test]
fn observer_stays_above_refined_terrain_at_the_same_site() {
    let ac = aircraft("c172sp");
    let flight = airborne(&ac, 0.0);
    let shot = Observer::start(&ac, EARTH, &flight);
    let ground = |lat: f64, lon: f64| 75.0 + 20.0 * (lat + lon).cos();
    let earth = Earth { ground: &ground, ..Earth::SMOOTH };
    let (eye, _, lens) = shot.view(EARTH, flight.state.pos);
    let (raised_eye, _, raised_lens) = shot.view(&earth, flight.state.pos);
    let (old, new) = (from_ecef(eye), from_ecef(raised_eye));
    assert!((old.lat - new.lat).abs() < 1e-12 && (old.lon - new.lon).abs() < 1e-12);
    assert!((new.height - ground(new.lat, new.lon) - 1.7).abs() < 1e-6);
    assert_eq!(raised_lens, lens);
}

#[test]
fn observer_cuts_on_turns_and_tracks_through_the_zenith() {
    let ac = aircraft("c172sp");
    for turn in [-60f64, -12.0, 12.0, 60.0] {
        let start = Flight { camera: Camera::Observer, turn: turn.to_radians(), ..airborne(&ac, 0.0) };
        let end = carried(&ac, start, 60 * 24);
        assert_ne!(end.observer.unwrap().since, carried(&ac, start, 1).observer.unwrap().since, "turn of {turn}°/s pinned the shot");
    }

    let mut flight = Flight { camera: Camera::Observer, ..airborne(&ac, 0.0) };
    let shot = Observer::start(&ac, EARTH, &flight);
    let place = local(DVec3::from_array(shot.eye));
    flight.observer = Some(shot);
    flight.state = State::at(place.offset(DVec3::new(-180.0, 0.0, -80.0)), 0.0, 60.0);
    let mut right = shot.view(EARTH, flight.state.pos).1 * DVec3::X;
    for _ in 0..240 {
        flight = carried(&ac, flight, 1);
        let held = flight.observer.unwrap();
        let (eye, aim, _) = held.view(EARTH, flight.state.pos);
        assert_eq!(held.eye, shot.eye);
        assert!((aim * DVec3::NEG_Z).dot((flight.state.pos - eye).normalize()) > 0.99999);
        let next_right = aim * DVec3::X;
        assert!(right.dot(next_right) > 0.995, "camera rolled abruptly crossing the zenith");
        right = next_right;
    }
}

/// A building without a floor, `size` long, wide and high, m, whose foot's
/// middle is at a place, ECEF.
fn building(foot: DVec3, size: DVec3) -> std::sync::Arc<Solid> {
    let axes = local(foot).frame;
    // North, east, up, from 2 m under the ground.
    let corner = |n: usize| axes * DVec3::new(((n & 1) as f64 - 0.5) * size.x, ((n >> 1 & 1) as f64 - 0.5) * size.y, if n >> 2 == 0 { 2.0 } else { -size.z });
    let corners = (0..8).map(|n| corner(n).as_vec3()).collect();
    let walls = [[4, 5, 7], [4, 7, 6], [0, 1, 5], [0, 5, 4], [1, 3, 7], [1, 7, 5], [3, 2, 6], [3, 6, 7], [2, 0, 4], [2, 4, 6]];
    // North, east and up are left-handed: each is turned round.
    let indices: Vec<u32> = walls.iter().flat_map(|&[a, b, c]| [a, c, b]).collect();
    Solid::new(foot, Shape::new(corners, &indices), Vec::new(), HARD).unwrap().into()
}

#[test]
fn observer_stands_outside_of_buildings_and_sees_past_them() {
    let ac = aircraft("c172sp");
    let flight = Flight { camera: Camera::Observer, ..airborne(&ac, 0.0) };
    let eye = |shot: Observer| DVec3::from_array(shot.eye);
    let planned = eye(Observer::start(&ac, EARTH, &flight));
    let size = DVec3::new(60.0, 60.0, 100.0);
    let over = [building(planned, size)];
    assert!(sight::within(&over, planned) && !sight::within(&over, planned + local(planned).frame * DVec3::new(0.0, 0.0, -100.0)));
    let earth = Earth { stands: &over, ..Earth::SMOOTH };
    let free = |shot: Observer, flight: &Flight| !sight::within(&over, eye(shot)) && sight::is_free(&over, eye(shot), flight.state.pos);
    let shot = Observer::start(&ac, &earth, &flight);
    let moved = eye(shot).distance(planned);
    println!("moved {moved:.1} m");
    assert!((25.0..=120.0).contains(&moved) && free(shot, &flight));

    // One that comes when the shot has begun moves the observer at once.
    let begun = carried(&ac, flight, 30);
    assert_eq!(eye(begun.observer.unwrap()), planned);
    let next = carried_over(&ac, &earth, begun, 1);
    assert!(free(next.observer.unwrap(), &next));
    assert_eq!(next.observer.unwrap().shot, Shot::Crossing);

    // One that hides the aircraft for a second ends the shot.
    let frame = local(planned).frame.conjugate();
    let to = frame * (flight.state.pos - planned);
    let beside = local(planned).offset(DVec3::new(to.x, to.y, 0.0).normalize() * 20.0);
    let before = [building(sim::geodesy::to_ecef(beside), DVec3::new(20.0, 20.0, 300.0))];
    let earth = Earth { stands: &before, ..Earth::SMOOTH };
    let held = carried_over(&ac, &earth, begun, 30);
    assert_eq!(eye(held.observer.unwrap()), planned);
    let cut = carried_over(&ac, &earth, held, 45);
    assert_eq!(cut.observer.unwrap().shot, Shot::Broadside);
    assert!(sight::is_free(&before, eye(cut.observer.unwrap()), cut.state.pos));
}

#[test]
fn the_way_back_from_the_aircraft_shortens_before_a_wall_and_not_at_once() {
    let foot = sim::geodesy::to_ecef(Geodetic::from_degrees(37.5, -122.1, 0.0));
    let axes = local(foot).frame;
    let at = |north: f64, east: f64, up: f64| foot + axes * DVec3::new(north, east, -up);
    // 40 m by 40 m: its south wall is at -20 m.
    let solids = [building(foot, DVec3::new(40.0, 40.0, 50.0))];
    let mut last = None;
    for n in 0..=3000 {
        // An aircraft that comes away to the south, seen from the north.
        let north = 10.0 - n as f64 * 0.01 - 30.0;
        let (aim, eye) = (at(north, 5.0, 30.0), at(north + 11.0, 7.0, 33.0));
        let (whole, room) = (aim.distance(eye), sight::room(&solids, aim, eye));
        let stands = aim + (eye - aim) * (room / whole);
        assert!(!sight::within(&solids, stands), "{north}");
        if let Some(last) = last {
            assert!((room - last as f64).abs() < 0.02, "{north}: from {last} to {room}");
        }
        last = Some(room);
        if n == 3000 {
            assert_eq!(room, whole);
        }
    }
    // A wire on the way is nothing, and nor is an open sky.
    let wire = [building(at(0.0, 0.0, 0.0), DVec3::new(0.05, 40.0, 50.0))];
    let (aim, eye) = (at(-5.0, 0.0, 30.0), at(5.0, 0.0, 33.0));
    assert!(!sight::is_free(&wire, aim, eye));
    assert_eq!(sight::room(&wire, aim, eye), aim.distance(eye));
}
