//! Each aircraft of the build takes off with the flaps and trims that a start on a
//! runway gives it. The pilot of these flights steers with the pedals, leaves
//! the stick alone until the rotation speed, raises the nose, and lets go of
//! everything 15 m up. With `--nocapture` the tests print each flight, and the
//! trims for a new aircraft (assets/aircraft/README.md, "Take-off flaps
//! and trim").

use flightlab::{KNOT, Loop, ground_track};
use session::airport::{Airport, Site};
use session::flight::Flight;
use sim::controls::{Axis, POUND_FORCE};
use sim::{Aircraft, Controls, DT, Earth, State, step, telemetry};

const EARTH: &Earth = &Earth::SMOOTH;

fn site() -> Site {
    let text = std::fs::read_to_string("assets/airports/kpao.runways.json").expect("the runways");
    Airport::from_json(&text).expect("an airport").site("31").expect("a runway")
}

/// An aircraft of the build, and its rotation speed, m/s, at a flap setting.
struct Entry {
    id: String,
    ac: Aircraft,
    speed: f64,
    flap: f64,
}

/// The aircraft that rotate for the take-off: all but the helicopters.
fn fleet() -> Vec<Entry> {
    let path = std::env::var("MANIFEST").expect("MANIFEST, the list of aircraft");
    let list: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(path).expect("the list")).expect("a list");
    list.iter()
        .filter_map(|entry| {
            let ac = flightlab::load(entry["flight"].as_str().unwrap());
            if ac.helicopter.is_some() {
                return None;
            }
            let rotation = entry["speeds"].as_array().unwrap().iter().find(|s| s["kind"] == "rotation").expect("a rotation speed");
            Some(Entry {
                id: entry["id"].as_str().unwrap().into(),
                ac,
                speed: rotation["low"].as_f64().unwrap() * KNOT,
                flap: rotation["flap"].as_f64().unwrap_or(0.0),
            })
        })
        .collect()
}

/// What a take-off is flown with: the trims (pitch, roll, yaw), the flap and
/// the rotation speed, m/s, and whether the pilot lets go of the controls.
#[derive(Clone, Copy)]
struct How {
    trims: [f64; 3],
    flap: f64,
    rotate: f64,
    lets_go: bool,
}

#[derive(Clone, Copy)]
struct Moment {
    state: State,
    /// The pilot's forces, a part of the greatest: pitch, roll and yaw.
    force: [f64; 3],
    ias: f64,
    bank: f64,
    pitch: f64,
    along: f64,
    across: f64,
    height: f64,
    held: bool,
}

/// The nose attitude of the rotation, rad: a light aircraft's tail is low.
fn attitude(ac: &Aircraft) -> f64 {
    if ac.mass < 2000.0 { 7.5f64.to_radians() } else { 10f64.to_radians() }
}

/// A flight from the brakes' release to 10 s after the pilot lets go 15 m up,
/// or would.
fn take_off(ac: &Aircraft, site: &Site, how: &How) -> Vec<Moment> {
    let flight = Flight::on_runway(ac, EARTH, site);
    let start = State { flap: how.flap, ..flight.state };
    let base = Controls { trim: how.trims[0], roll_trim: how.trims[1], yaw_trim: how.trims[2], flaps: how.flap, brake: 0.0, ..flight.controls };
    let ground = telemetry(ac, EARTH, &start).height;
    let mut feet = Loop::new(5.0, 2.0, -2.5, (-1.0, 1.0));
    let mut ball = Loop::new(2.0, 1.0, 0.0, (-1.0, 1.0));
    let mut hand = Loop::new(5.0, 3.0, -2.0, (-1.0, 1.0));
    let mut wrist = Loop::new(1.5, 0.5, -0.6, (-1.0, 1.0));
    let (mut s, mut aim, mut up) = (start, None::<f64>, None::<f64>);
    let mut trace = Vec::new();
    for i in 0..(120.0 / DT) as usize {
        let t = telemetry(ac, EARTH, &s);
        let time = s.time - start.time;
        let (along, across) = ground_track(&start, &s, site.heading);
        let height = t.height - ground;
        if height > 15.0 && up.is_none() {
            up = Some(time);
        }
        if up.is_some_and(|up| time > up + 10.0) || s.crashed {
            break;
        }
        let held = up.is_none() || !how.lets_go;
        let off = session::pilot::turned(t.heading, site.heading - (0.03 * across).clamp(-0.1, 0.1));
        let mut force = [0.0; 3];
        if t.ias >= how.rotate || aim.is_some() {
            let to = (aim.unwrap_or(t.pitch) + 0.052 * DT).min(attitude(ac)).max(t.pitch.min(attitude(ac)) - 0.1);
            aim = Some(to);
            force[0] = hand.output(to - t.pitch, s.omega.y);
            force[1] = wrist.output(if t.on_ground { 0.0 } else { off.clamp(-0.2, 0.2) } - t.roll, s.omega.x);
        }
        force[2] = if t.on_ground { ball.sum = feet.sum; feet.output(off, s.omega.z) } else { ball.output(t.beta, 0.0) };
        if !held {
            force = [0.0; 3];
        }
        if i % 10 == 0 {
            trace.push(Moment { state: s, force, ias: t.ias, bank: t.roll, pitch: t.pitch, along, across, height, held });
        }
        let throttle = (time / 3.0).min(1.0);
        s = step(ac, EARTH, &s, &Controls { throttle, pitch: force[0], roll: force[1], yaw: force[2], ..base }, DT);
    }
    trace
}

/// The trims of a start of the aircraft, as `How` has them.
fn trims(c: &Controls) -> [f64; 3] {
    [c.trim, c.roll_trim, c.yaw_trim]
}

/// The trims with which the sum of the squares of the pilot's forces is
/// least, held on to 10 s after the pilot would let go: Newton's method from
/// the trims of the file, an axis at a time. The rudder's and the ailerons'
/// are not looked for in an aircraft that is symmetric.
fn least_force(ac: &Aircraft, site: &Site, how: &How) -> [f64; 3] {
    let turns = ac.jets.is_empty();
    let given = [true, turns && ac.takeoff_trim.roll.is_some(), turns && ac.takeoff_trim.yaw.is_some()];
    (0..2).fold(how.trims, |trims, _| {
        let at = |trims| take_off(ac, site, &How { trims, lets_go: false, ..*how });
        let here = at(trims);
        std::array::from_fn(|k| {
            if !given[k] {
                return trims[k];
            }
            let mut moved = trims;
            moved[k] += if trims[k] > 0.5 { -0.1 } else { 0.1 };
            let by = moved[k] - trims[k];
            let (a, b) = here.iter().zip(&at(moved)).fold((0.0, 0.0), |(a, b), (x, y)| {
                let slope = (y.force[k] - x.force[k]) / by;
                (a + x.force[k] * slope, b + slope * slope)
            });
            (trims[k] - a / b.max(1e-9)).clamp(-1.0, 1.0)
        })
    })
}

/// What is said of a take-off.
struct Found {
    /// The greatest forces, lbf: pitch, roll and yaw.
    most: [f64; 3],
    /// The farthest from the centreline on the ground, m.
    across: f64,
    /// The turn of the wings in the 10 s without the pilot, rad.
    bank: f64,
    line: String,
}

fn found(name: &str, ac: &Aircraft, how: &How, trace: &[Moment]) -> Found {
    let farthest = |values: &mut dyn Iterator<Item = f64>| values.fold(0.0, |a: f64, b| if b.abs() > a.abs() { b } else { a });
    let most = [Axis::Pitch, Axis::Roll, Axis::Yaw].map(|axis| {
        farthest(&mut trace.iter().map(|m| m.force[axis as usize])) * ac.controls.strength(axis) / POUND_FORCE
    });
    let across = farthest(&mut trace.iter().take_while(|m| m.height < 1.0).map(|m| m.across));
    let go = trace.iter().position(|m| !m.held).unwrap_or(trace.len() - 1);
    let bank = farthest(&mut trace[go..].iter().map(|m| m.bank - trace[go].bank));
    let ends = trace.last().unwrap();
    let over = trace.iter().find(|m| m.height > 35.0 * 0.3048).map_or(f64::NAN, |m| m.along);
    let line = format!(
        "{name:12} flap {:.2}, trims {:+.3} {:+.3} {:+.3}: pedals {:+.0} lbf, stick {:+.0} and {:+.0} lbf, {across:+.1} m off the centreline, 35 ft up after {over:.0} m; hands off, bank {:+.0}, pitch {:+.0} to {:+.0} deg, {:.0} to {:.0} kt, {:.0} m high",
        how.flap, how.trims[0], how.trims[1], how.trims[2], most[2], most[0], most[1],
        bank.to_degrees(), trace[go].pitch.to_degrees(), ends.pitch.to_degrees(), trace[go].ias / KNOT, ends.ias / KNOT, ends.height,
    );
    Found { most, across, bank, line }
}

/// The aircraft whose trims are published, all of them or the rudder's: the
/// trims of the others are those of the least force.
const PUBLISHED: [&str; 3] = ["f4u", "b738", "sr22"];
const PUBLISHED_RUDDER: [&str; 1] = ["pa28"];

#[test]
fn each_aircraft_takes_off_in_trim() {
    let site = site();
    let fleet = fleet();
    let wrong = laps::parallel::map_singly(&fleet, |_, e| {
        let ac = &e.ac;
        let start = Flight::on_runway(ac, EARTH, &site);
        assert_eq!([start.state.flap, start.controls.flaps], [ac.takeoff_flaps; 2], "{}: the flaps are not out", e.id);
        // The speed with the flaps of the start, for the same margin.
        let lift = |flap| session::stall::greatest_lift(ac, flap);
        let flap = start.controls.flaps;
        let rotate = e.speed * if flap == e.flap { 1.0 } else { (lift(e.flap) / lift(flap)).sqrt() };
        let how = How { trims: trims(&start.controls), flap, rotate, lets_go: true };
        let fly = |name: &str, how: How| {
            let trace = take_off(ac, &site, &how);
            let crashed = trace.last().unwrap().state.crashed;
            (found(name, ac, &how, &trace), crashed)
        };
        let (before, _) = fly(&format!("{} at 0", e.id), How { trims: [0.0; 3], ..how });
        let (after, crashed) = fly(&e.id, how);
        let mut wrong = Vec::new();
        let mut check = |ok: bool, what: String| if !ok { wrong.push(format!("{}: {what}", e.id)) };
        let mut lines = vec![before.line, after.line.clone()];
        let strength = ac.controls.strength(Axis::Yaw) / POUND_FORCE;
        check(!crashed, "it crashed".into());
        check(after.across.abs() < 5.0 && after.most[2].abs() < 0.5 * strength, format!("the pedals do not hold it: {}", after.line));
        check([0, 2].iter().all(|&k| after.most[k].abs() <= before.most[k].abs() + 1.0), format!("more force than untrimmed: {}", after.line));
        if !PUBLISHED.contains(&e.id.as_str()) {
            // An aircraft without a roll trim turns with its engine.
            check(ac.takeoff_trim.roll.is_none() || after.bank.abs() < 0.4, format!("it rolls hands off: {}", after.line));
            let mut least = least_force(ac, &site, &how);
            lines.push(format!("{:12} least force: {least:+.3?}", e.id));
            if PUBLISHED_RUDDER.contains(&e.id.as_str()) {
                least[2] = how.trims[2];
            }
            let off = least.iter().zip(how.trims).any(|(a, b)| (a - b).abs() > 0.03);
            check(!off, format!("[takeoff_trim] in flight.toml is {:?}, and the least force has {least:.3?}", how.trims));
        }
        println!("{}", lines.join("\n"));
        wrong
    });
    let wrong: Vec<String> = wrong.into_iter().flatten().collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Every way to a start on a runway has the flaps out and the trims set, and
/// the trim keys go on from them. A start in the air has its flaps up.
#[test]
fn every_start_on_a_runway_is_trimmed_and_the_keys_go_on_from_there() {
    use session::flight::{Runway, apply, begin, begin_aloft, tick};
    let (ac, site) = (flightlab::load("assets/aircraft/f4u/flight.json"), site());
    let t = &ac.takeoff_trim;
    let want = [t.pitch, t.roll.unwrap(), t.yaw.unwrap()];
    let menu = begin(&ac, EARTH, &site, Runway::LinedUp).solved(&ac, EARTH);
    let flown = Flight::in_air(&ac, EARTH, &site);
    let aloft = begin_aloft(&ac, EARTH, sim::geodesy::local(flown.state.pos).geodetic, 0.0, 120.0).flight;
    for flight in [flown, aloft] {
        assert_eq!([flight.state.flap, flight.controls.flaps], [0.0; 2], "a start in the air has its flaps up");
    }
    let crashed = Flight { state: State { crashed: true, ..flown.state }, ..flown };
    let again = |from| apply(&ac, EARTH, &site, from, input::Command::StartOnRunway);
    for flight in [menu, again(&flown), again(&crashed)] {
        assert_eq!([flight.state.flap, flight.controls.flaps], [0.4; 2]);
        assert_eq!(trims(&flight.controls), want);
        assert!(flight.parking_brake);
    }
    for (key, k, by) in [("KeyG", 0, input::trim::STEP), ("BracketRight", 1, input::trim::STEP)] {
        let keys = input::Keys::from([key.to_string()]);
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
        let next = tick(&ac, EARTH, &menu, &inputs, 1.0 / 60.0);
        let moved: [f64; 3] = std::array::from_fn(|i| trims(&next.controls)[i] - want[i]);
        assert!((0..3).all(|i| (moved[i] - if i == k { by } else { 0.0 }).abs() < 1e-9), "{key} moved the trims by {moved:?}");
    }
}

/// The Corsair from a player's start, the throttle all the way open and an
/// ordinary rotation: how far off the centreline it gets on the ground, m.
fn corsair_on_keys(ac: &Aircraft, site: &Site, start: Flight) -> Result<f64, String> {
    use session::pilot::{World, accelerate, clear, climb, rotate, see};
    let world = &World { aircraft: ac, earth: EARTH, site };
    let run = accelerate(world, start, site.heading, 1.0, 90.0 * KNOT, 40.0)?;
    let up = rotate(world, run, site.heading, 10f64.to_radians(), clear(world, &run, 15.0), 30.0)?;
    let field = see(world, &start).telemetry.altitude;
    let away = climb(world, up, site.heading, 125.0 * KNOT, field + 150.0, 60.0)?;
    let bank = see(world, &away).telemetry.roll;
    if bank.abs() > 0.15 || away.state.crashed {
        return Err(format!("banked {bank} rad"));
    }
    Ok(ground_track(&start.state, &run.state, site.heading).1)
}

/// The same with a gamepad: the left stick, the triggers for the pedals and a
/// shoulder button for the throttle. The farthest off the centreline, m, and
/// the most of the pedals.
fn corsair_on_a_pad(ac: &Aircraft, site: &Site, start: Flight) -> Result<(f64, f64), String> {
    let (mut flight, mut tracking) = (start, input::Tracking::default());
    let (mut most, mut farthest) = (0.0f64, 0.0f64);
    let field = telemetry(ac, EARTH, &start.state).height;
    for _ in 0..60 * 60 {
        let t = telemetry(ac, EARTH, &flight.state);
        let height = t.height - field;
        if flight.state.crashed {
            return Err("crashed".into());
        }
        if height > 60.0 {
            return Ok((farthest, most));
        }
        let across = ground_track(&start.state, &flight.state, site.heading).1;
        let off = session::pilot::turned(t.heading, site.heading - (0.03 * across).clamp(-0.1, 0.1));
        let w = flight.state.omega;
        let yaw = if t.on_ground { 10.0 * off - 4.0 * w.z } else { 2.0 * t.beta };
        let (pitch, roll) = if t.ias > 90.0 * KNOT { (3.0 * (0.17 - t.pitch) - w.y, -2.0 * t.roll - 0.5 * w.x) } else { (0.0, 0.0) };
        let mut pad = input::Pad { mapping: "standard".into(), buttons: vec![0.0; 17], axes: vec![0.0; 4], ..Default::default() };
        pad.axes[0] = roll.clamp(-0.8, 0.8);
        pad.axes[1] = pitch.clamp(-0.8, 0.8);
        pad.buttons[6] = (-yaw).clamp(0.0, 1.0);
        pad.buttons[7] = yaw.clamp(0.0, 1.0);
        // A button that is down in the first frame does nothing.
        pad.buttons[5] = f64::from(flight.controls.throttle < 1.0 && flight.state.time > start.state.time);
        let next = input::gamepad::poll(&tracking, &[pad], &input::Saved::new()).0;
        flight = session::flight::tick(ac, EARTH, &flight, &input::Inputs::new(&input::Keys::new(), &next), 1.0 / 60.0);
        tracking = next;
        if height < 1.0 {
            most = most.max(flight.controls.yaw.abs());
            farthest = farthest.max(across.abs());
        }
    }
    Err("did not climb away".into())
}

#[test]
fn a_player_takes_off_in_the_corsair() {
    let (ac, site) = (flightlab::load("assets/aircraft/f4u/flight.json"), site());
    let start = Flight::on_runway(&ac, EARTH, &site);
    let untrimmed = Flight { controls: Controls { trim: 0.0, roll_trim: 0.0, yaw_trim: 0.0, ..start.controls }, ..start };
    println!("untrimmed: keys {:.1?}, gamepad {:.1?}", corsair_on_keys(&ac, &site, untrimmed), corsair_on_a_pad(&ac, &site, untrimmed));
    let (keys, pad) = (corsair_on_keys(&ac, &site, start), corsair_on_a_pad(&ac, &site, start));
    println!("trimmed: keys {keys:.1?}, gamepad {pad:.1?}");
    assert!(keys.is_ok_and(|across| across.abs() < 5.0));
    // The runway is 21 m wide, and the Corsair's wheels 3.7 m apart.
    assert!(pad.is_ok_and(|(across, most)| across < 8.0 && most < 0.9));
}
