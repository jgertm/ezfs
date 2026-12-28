//! Why a flight ended (`session::cause`): scripted flights through the
//! page's own frame step, each of which ends in a crash of one category;
//! most in pairs that look alike from outside. And how a crash is shown
//! (`session::ending`).

use std::sync::Arc;

use glam::{DQuat, DVec3, Vec3};
use input::{Inputs, Keys, Pad, Tracking};
use session::airport::{Airport, Site};
use session::cause::{Cause, Met, cause};
use session::flight::{self, Camera, Flight};
use sim::atmosphere::{Turbulence, Weather};
use sim::geodesy::{self, Geodetic};
use sim::solid::{HARD, Shape, Solid};
use sim::{Aircraft, Controls, Earth, Part, State};

const FRAME: f64 = 1.0 / 60.0;

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> Site {
    Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap().site("31").unwrap()
}

/// How far along the runway from its middle and right of its centre line a
/// place is, m.
fn from_middle(site: &Site, lat: f64, lon: f64) -> (f64, f64) {
    let from = site.frame.conjugate() * (geodesy::to_ecef(Geodetic { lat, lon, height: 0.0 }) - site.centre);
    let (sin, cos) = site.heading.sin_cos();
    (from.x * cos + from.y * sin, from.y * cos - from.x * sin)
}

/// In the air over the runway's line, `along` from its middle and `height`
/// up, at a true airspeed, m/s, on a path `down` degrees below level.
fn aloft(ac: &Aircraft, along: f64, height: f64, speed: f64, down: f64) -> Flight {
    let site = site();
    let at = Geodetic { height, ..site.on_centreline(along) };
    let controls = Controls { throttle: 0.6, ..Controls::default() };
    let level = State::at(at, site.heading, speed).airborne(ac, &controls);
    let turn = level.att * DQuat::from_rotation_y(-down.to_radians()) * level.att.conjugate();
    let state = State { att: turn * level.att, vel: turn * level.vel, ..level };
    Flight { state, controls, parking_brake: false, ..Flight::on_runway(ac, &Earth::SMOOTH, &site) }
}

/// On its wheels on the runway's line at a speed, m/s.
fn rolling(ac: &Aircraft, along: f64, speed: f64) -> Flight {
    let site = site();
    let at = site.on_centreline(along);
    let parked = Flight::parked(ac, &Earth::SMOOTH, at.lat, at.lon, site.heading);
    let ahead = parked.state.att * DVec3::X;
    Flight { state: State { vel: ahead * speed, ..parked.state }, parking_brake: false, ..parked }
}

/// A wall across the runway's line, 40 m high and 2 km wide.
fn wall(along: f64) -> Arc<Solid> {
    let site = site();
    let local = geodesy::local(geodesy::to_ecef(site.on_centreline(along)));
    let across = DVec3::new(-site.heading.sin(), site.heading.cos(), 0.0);
    let corner = |side: f64, up: f64| (local.frame * (across * side - DVec3::Z * up)).as_vec3();
    let corners: Vec<Vec3> = vec![corner(-1000.0, -5.0), corner(1000.0, -5.0), corner(1000.0, 40.0), corner(-1000.0, 40.0)];
    let origin = geodesy::to_ecef(site.on_centreline(along));
    Arc::new(Solid::new(origin, Shape::new(corners, &[0, 1, 2, 0, 2, 3]), Vec::new(), HARD).unwrap())
}

/// The stick, back and right, 1 at its stops.
type Stick<'a> = &'a dyn Fn(f64, &sim::Telemetry) -> [f64; 2];

const LET_GO: Stick<'static> = &|_, _| [0.0; 2];
const BACK: Stick<'static> = &|_, _| [1.0, 0.0];

/// Holds the flight path that a flight has, by the stick.
fn hold(down: f64) -> impl Fn(f64, &sim::Telemetry) -> [f64; 2] {
    move |_, t| {
        let path = (t.vertical_speed / t.tas.max(1.0)).asin();
        [(15.0 * (-down.to_radians() - path)).clamp(-1.0, 1.0), (-1.5 * t.roll).clamp(-0.5, 0.5)]
    }
}

struct World<'a> {
    ground: &'a dyn Fn(f64, f64) -> f64,
    solids: Vec<Arc<Solid>>,
    breaks: bool,
    air: Turbulence,
}

/// The land's height by the distance along and across the runway's line.
fn land(height: impl Fn(f64, f64) -> f64) -> impl Fn(f64, f64) -> f64 {
    let site = site();
    move |lat, lon| {
        let (along, across) = from_middle(&site, lat, lon);
        height(along, across)
    }
}

/// Flies to the crash, a minute at the most.
fn flown(ac: &Aircraft, world: &World, start: Flight, stick: Stick) -> Flight {
    let earth_at = |utc: f64| Earth { ground: world.ground, solids: &world.solids, loads_break: world.breaks, weather: Weather { turbulence: world.air, ..Weather::STANDARD }, utc: (world.air != Turbulence::Off).then_some(utc), ..Earth::SMOOTH };
    let keys = Keys::new();
    let mut tracking = Tracking::default();
    let mut flight = start;
    for n in 0..3600 {
        let earth = earth_at(flight.utc);
        let [pull, roll] = stick(n as f64 * FRAME, &sim::telemetry(ac, &earth, &flight.state));
        let pad = Pad { mapping: "standard".into(), buttons: vec![0.0; 17], axes: vec![roll, pull, 0.0, 0.0], ..Default::default() };
        tracking = input::gamepad::poll(&tracking, std::slice::from_ref(&pad), &Default::default()).0;
        flight = flight::tick(ac, &earth, &flight, &Inputs::new(&keys, &tracking), FRAME);
        if flight.state.crashed {
            return flight;
        }
    }
    let t = sim::telemetry(ac, &earth_at(flight.utc), &flight.state);
    println!("no crash: {:.0} m up at {:.0} m/s, {:?}", t.height, t.tas, flight.past);
    flight
}

/// Each flight, with the Damage switch on and off where both can crash it
/// so, against its category.
#[test]
fn each_flight_ends_in_its_category() {
    let (c172, t38, b738) = (aircraft("c172sp"), aircraft("t38a"), aircraft("b738"));
    let site = site();
    let flat = land(|_, _| 0.0);
    let hill = land(|along, _| (0.6 * (along - 20_000.0)).max(0.0));
    let steep = land(|along, _| (3.0 * (along - 20_000.0)).max(0.0));
    let cliff = land(move |along, _| if along > site.length / 2.0 { -30.0 } else { 0.0 });
    let far = 19_000.0;
    let mut wrong = Vec::new();
    let mut check = |name: &str, ac: &Aircraft, ground: &dyn Fn(f64, f64) -> f64, solids: &[Arc<Solid>], start: Flight, stick: Stick, breaks: &[bool], expected: Cause| {
        for &breaks in breaks {
            let end = flown(ac, &World { ground, solids: solids.to_vec(), breaks, air: Turbulence::Off }, start, stick);
            let found = cause(&end.past, &[site]);
            println!("{name} (damage {breaks}): {} after {:.1} s, {:?}", found.code(), end.state.time - start.state.time, end.past.first);
            if found != expected || !end.state.crashed {
                wrong.push(format!("{name} (damage {breaks}): {} and not {}", found.code(), expected.code()));
            }
        }
    };
    let both = &[true, false];
    let clean = |flight: Flight| Flight { state: State { gear: 1.0, ..flight.state }, controls: Controls { gear: 1.0, ..flight.controls }, ..flight };
    let idle = |flight: Flight| Flight { controls: Controls { throttle: 0.0, ..flight.controls }, ..flight };

    // Into the same hill: level, held to the last; pulled up too late, the
    // wing stalling in the last moment; and stalled long before.
    check("level into a hill", &c172, &hill, &[], aloft(&c172, far, 150.0, 55.0, 0.0), &hold(0.0), both, Cause::Cfit);
    let late = |_: f64, t: &sim::Telemetry| if from_middle(&site, t.lat, t.lon).0 > 20_025.0 { [1.0, 0.0] } else { hold(0.0)(0.0, t) };
    check("pulled up too late", &c172, &steep, &[], aloft(&c172, far, 150.0, 55.0, 0.0), &late, both, Cause::Cfit);
    check("stalled into a hill", &c172, &hill, &[], idle(aloft(&c172, 19_700.0, 250.0, 35.0, 0.0)), BACK, both, Cause::LocI);
    let slope = land(|along, _| (0.45 * (along - 19_300.0)).max(0.0));
    check("a slope too steep to climb", &c172, &slope, &[], aloft(&c172, far, 20.0, 45.0, -8.0), &hold(-8.0), both, Cause::Cfit);
    check("a jet into a hill", &t38, &hill, &[], clean(aloft(&t38, 17_000.0, 300.0, 180.0, 0.0)), &hold(0.0), both, Cause::Cfit);
    // Down to flat land, far from a runway: in a cruise descent, in a spiral
    // dive, and as in a landing, too hard.
    check("a descent into the ground", &c172, &flat, &[], aloft(&c172, far, 60.0, 62.0, 10.0), &hold(10.0), both, Cause::Cfit);
    let spiral = |_: f64, t: &sim::Telemetry| [0.1, (2.0 * (75f64.to_radians() - t.roll)).clamp(-1.0, 1.0)];
    check("a spiral dive", &c172, &flat, &[], aloft(&c172, far, 400.0, 55.0, 0.0), &spiral, both, Cause::LocI);
    check("a hard landing in a field", &c172, &flat, &[], idle(aloft(&c172, far, 20.0, 36.0, 13.0)), &hold(13.0), both, Cause::Arc);
    // The same landing on the runway, and short of it.
    check("a hard landing on the runway", &c172, &flat, &[], idle(aloft(&c172, -150.0, 20.0, 36.0, 13.0)), &hold(13.0), both, Cause::Arc);
    check("the same short of it", &c172, &flat, &[], idle(aloft(&c172, -site.length / 2.0 - 300.0, 20.0, 36.0, 13.0)), &hold(13.0), both, Cause::Usos);
    // On the wheels: off the runway's end; into a wall on it.
    check("off the runway's end", &c172, &cliff, &[], rolling(&c172, 250.0, 30.0), LET_GO, both, Cause::Re);
    // A wall: met as it taxies, in the climb after a take-off, on final, and
    // in the cruise. A flight that strikes nothing is not stopped by them.
    let breaks = &[true];
    check("taxied into a wall", &c172, &flat, &[wall(far + 60.0)], rolling(&c172, far, 12.0), LET_GO, breaks, Cause::Gcol);
    let full = |flight: Flight| Flight { controls: Controls { throttle: 1.0, ..flight.controls }, ..flight };
    let rotate = |_: f64, t: &sim::Telemetry| [if t.ias > 28.0 { 0.35 } else { 0.0 }, (-1.5 * t.roll).clamp(-0.5, 0.5)];
    check("a wall after the take-off", &c172, &flat, &[wall(50.0)], full(rolling(&c172, -300.0, 20.0)), &rotate, breaks, Cause::Ctol);
    check("a wall on final", &c172, &flat, &[wall(-site.length / 2.0 - 200.0)], idle(aloft(&c172, -site.length / 2.0 - 400.0, 30.0, 35.0, 3.0)), &hold(3.0), breaks, Cause::Ctol);
    check("a wall in the cruise", &c172, &flat, &[wall(far + 400.0)], aloft(&c172, far, 25.0, 60.0, 0.0), &hold(0.0), breaks, Cause::Cfit);
    // Broken in the air by the pilot, high up: neither CFIT nor LOC-I. An
    // overload bent the wings before: whole ones hold a pull at this speed.
    let whole = clean(aloft(&t38, far, 300.0, 310.0, 0.0));
    let bent = [Part::LeftWing, Part::RightWing].into_iter().fold(whole.state.damage, |d, wing| d.struck(&t38, wing, 0.3));
    check("a wing pulled off", &t38, &flat, &[], full(Flight { state: State { damage: bent, ..whole.state }, ..whole }), BACK, breaks, Cause::ScfNp);
    // A leg lost to the speed on the way down is not what ends it.
    check("a dive with the gear out", &t38, &flat, &[], aloft(&t38, far, 1200.0, 170.0, 20.0), &hold(20.0), breaks, Cause::Cfit);
    // Down in a field at a glide's speed with no power.
    let shut = |flight: Flight| Flight { controls: Controls { cutoff: true, ..flight.controls }, ..flight };
    check("the fuel shut off", &c172, &flat, &[], shut(aloft(&c172, far, 120.0, 36.0, 10.0)), &hold(10.0), both, Cause::Fuel);
    let dry = |ac: &Aircraft, flight: Flight| Flight { state: State { used: std::array::from_fn(|i| ac.tanks.get(i).map_or(0.0, |tank| tank.holds)), ..flight.state }, ..flight };
    check("no fuel left", &t38, &flat, &[], dry(&t38, clean(aloft(&t38, far, 250.0, 150.0, 10.0))), &hold(10.0), both, Cause::Fuel);
    let dead = |ac: &Aircraft, flight: Flight| Flight { state: State { damage: flight.state.damage.struck(ac, Part::Engine1, 1.0), ..flight.state }, ..flight };
    check("the engine failed", &c172, &flat, &[], dead(&c172, aloft(&c172, far, 120.0, 36.0, 10.0)), &hold(10.0), both, Cause::ScfPp);
    // An airliner, whose size, weight and speeds are not a light aircraft's.
    let approach = |flight: Flight| Flight { controls: Controls { flaps: 0.75, ..flight.controls }, ..idle(flight) };
    check("an airliner into a hill", &b738, &hill, &[], clean(aloft(&b738, 17_000.0, 300.0, 130.0, 0.0)), &hold(0.0), both, Cause::Cfit);
    check("an airliner stalled", &b738, &flat, &[], idle(clean(aloft(&b738, far, 900.0, 85.0, 0.0))), BACK, both, Cause::LocI);
    check("an airliner landed too hard", &b738, &flat, &[], approach(aloft(&b738, -200.0, 40.0, 75.0, 9.0)), &hold(9.0), both, Cause::Arc);
    check("the same short of the runway", &b738, &flat, &[], approach(aloft(&b738, -site.length / 2.0 - 600.0, 40.0, 75.0, 9.0)), &hold(9.0), both, Cause::Usos);
    check("an airliner off the runway's end", &b738, &cliff, &[], rolling(&b738, 200.0, 40.0), LET_GO, both, Cause::Re);
    check("an airliner into a wall", &b738, &flat, &[wall(1500.0)], full(approach(aloft(&b738, -300.0, 25.0, 85.0, 0.0))), &hold(0.0), breaks, Cause::Cfit);
    check("its fuel shut off", &b738, &flat, &[], shut(clean(aloft(&b738, far, 400.0, 110.0, 5.0))), &hold(5.0), both, Cause::Fuel);
    let both_dead = |ac: &Aircraft, flight: Flight| Flight { state: State { damage: flight.state.damage.struck(ac, Part::engine(0), 1.0).struck(ac, Part::engine(1), 1.0), ..flight.state }, ..flight };
    check("its engines failed", &b738, &flat, &[], both_dead(&b738, clean(aloft(&b738, far, 400.0, 110.0, 5.0))), &hold(5.0), both, Cause::ScfPp);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Wings that an overload has bent before, in a turn near their limit. In
/// still air they hold. In severe turbulence a gust breaks one, at some
/// hours of the day. At others the pull breaks it as the gust takes load
/// off. In the same air a jet pulled too hard breaks its wings alone.
#[test]
fn a_wing_breaks_in_turbulence() {
    let ac = aircraft("c172sp");
    let level = aloft(&ac, 19_000.0, 2500.0, 85.0, 0.0);
    let bent = [Part::LeftWing, Part::RightWing].into_iter().fold(level.state.damage, |d, wing| d.struck(&ac, wing, 0.4));
    let turn = |share: f64| move |_: f64, t: &sim::Telemetry| [(3.0 * (share - t.strain.wings[0].max(t.strain.wings[1])) + 0.2).clamp(0.0, 0.85), (1.5 * (1.0 - t.roll)).clamp(-1.0, 1.0)];
    let ends = |air: Turbulence, share: f64, hour: usize| {
        let start = Flight { state: State { damage: bent, ..level.state }, controls: Controls { throttle: 1.0, ..level.controls }, utc: level.utc + 3600.0 * hour as f64, ..level };
        let end = flown(&ac, &World { ground: &|_, _| 0.0, solids: Vec::new(), breaks: true, air }, start, &turn(share));
        println!("rough air: {air:?} {share} {hour} {} in {:.1} s, {:?}", cause(&end.past, &[]).code(), end.state.time - start.state.time, end.past.first);
        end.past.first.map(|_| cause(&end.past, &[]))
    };
    assert_eq!(ends(Turbulence::Off, 0.8, 0), None);
    let broken: Vec<Cause> = laps::parallel::map_range(24, |hour| ends(Turbulence::Severe, 0.8, hour)).into_iter().flatten().collect();
    assert!(broken.contains(&Cause::Turb), "{broken:?}");
    let t38 = aircraft("t38a");
    let jet = aloft(&t38, 19_000.0, 300.0, 325.0, 0.0);
    let jet = Flight { state: State { gear: 1.0, ..jet.state }, controls: Controls { gear: 1.0, throttle: 1.0, ..jet.controls }, ..jet };
    let pulled = flown(&t38, &World { ground: &|_, _| 0.0, solids: Vec::new(), breaks: true, air: Turbulence::Severe }, jet, &|x: f64, t: &sim::Telemetry| if x < 3.0 { hold(0.0)(x, t) } else { BACK(x, t) });
    assert_eq!(cause(&pulled.past, &[]), Cause::ScfNp);
}

/// In Air Combat: lost to the enemy's rounds, in a collision, and flown into
/// the ground long after a harmless hit.
#[test]
fn a_fight_ends_in_its_category() {
    let ac = aircraft("f4u");
    let earth = Earth { loads_break: true, ..Earth::SMOOTH };
    let start = aloft(&ac, 19_000.0, 60.0, 120.0, 0.0);
    let flown_a_while = (0..60).fold(start, |f, _| flight::tick(&ac, &earth, &f, &Inputs { keys: &Keys::new(), pad: None, pad_before: None, duty: Default::default() }, FRAME));
    let crashed = State { crashed: true, ..flown_a_while.state };
    for (met, expected) in [(Met::Rounds, Cause::Splashed), (Met::Aircraft, Cause::Mac)] {
        let end = session::ending::after(&ac, &earth, &flown_a_while, &flown_a_while.state, &Flight { state: crashed, ..flown_a_while }, Some(met));
        assert_eq!(cause(&end.past, &[]), expected);
    }
    // A wing shot off, and then the ground.
    let shot = |part: Part, share: f64| {
        let state = State { damage: flown_a_while.state.damage.struck(&ac, part, share), ..flown_a_while.state };
        let flight = session::ending::after(&ac, &earth, &flown_a_while, &flown_a_while.state, &Flight { state, ..flown_a_while }, Some(Met::Rounds));
        assert!(flight.past.hit && flight.wreck.is_none());
        let down = &hold(8.0);
        cause(&flown(&ac, &World { ground: &|_, _| 0.0, solids: Vec::new(), breaks: true, air: Turbulence::Off }, flight, if share < 1.0 { down } else { LET_GO }).past, &[])
    };
    assert_eq!(shot(Part::LeftWing, 1.0), Cause::Splashed);
    assert_eq!(shot(Part::Rudder, 0.2), Cause::Cfit);
}

/// A crash is shown in slow time: from the player's view to one that goes
/// round the wreck, with the steps of the simulation as long as ever, no
/// frame that stands still, and the view back at the next start.
#[test]
fn a_crash_is_shown_in_slow_time() {
    let ac = aircraft("c172sp");
    let earth = Earth { loads_break: true, ..Earth::SMOOTH };
    let start = Flight { camera: Camera::Cockpit, ..aloft(&ac, 19_000.0, 30.0, 60.0, 20.0) };
    let end = flown(&ac, &World { ground: &|_, _| 0.0, solids: Vec::new(), breaks: true, air: Turbulence::Off }, start, LET_GO);
    let before = Flight { state: State { crashed: false, ..end.state }, ..end };
    let mut flight = session::ending::after(&ac, &earth, &before, &end.state, &end, None);
    assert_eq!((flight.camera, flight.wreck.unwrap().since), (Camera::Chase, 0.0));
    let (keys, crashed) = (Keys::new(), flight);
    let mut moves = Vec::new();
    for _ in 0..180 {
        let next = flight::tick(&ac, &earth, &flight, &Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() }, FRAME);
        let steps = (next.state.time - flight.state.time) / sim::DT;
        assert!((steps - steps.round()).abs() < 1e-6, "{steps} steps");
        let (a, b) = (session::ending::drawn(&flight), session::ending::drawn(&next));
        moves.push((b.state.pos.distance(a.state.pos) / flight.state.vel.length().max(1.0), b.state.time - a.state.time));
        flight = next;
    }
    let took = flight.state.time - crashed.state.time;
    assert!((0.6..0.8).contains(&took), "3 s of the player's took {took} s");
    // After the first half second each frame is as long as the last.
    assert!(moves[30..].iter().all(|(_, dt)| (dt / (0.2 * FRAME) - 1.0).abs() < 1e-3), "{moves:?}");
    let turned = flight.chase_heading - crashed.chase_heading;
    assert!((0.2..0.4).contains(&turned), "the camera turned {turned} rad");
    let wreck = flight.wreck.unwrap();
    assert!(wreck.pale() == 1.0 && wreck.says() == 1.0 && wreck.hush() > 0.9);
    // The camera comes to rest.
    let late = [10.0, 60.0].map(|since| session::ending::Wreck { since, ..wreck }.turns());
    assert_eq!(late, [0.0, 0.0]);
    let again = flight::started_again(&flight, start);
    assert_eq!((again.camera, again.wreck, again.past.first), (Camera::Cockpit, None, None));
    // Seen from the ground observer, it starts again in the view behind the aircraft.
    let watched = flight::started_again(&Flight { wreck: flight.wreck.map(|w| session::ending::Wreck { camera: Camera::Observer, ..w }), ..flight }, start);
    let left = flight::started_again(&Flight { camera: Camera::Observer, ..start }, start);
    assert_eq!((watched.camera, left.camera), (Camera::Chase, Camera::Chase));
}

/// A flight saved before there was any of this opens. A crash in it is past,
/// and is not shown again.
#[test]
fn an_older_flight_opens() {
    let ac = aircraft("c172sp");
    let flight = aloft(&ac, 19_000.0, 30.0, 60.0, 0.0);
    let mut json = serde_json::to_value(Flight { state: State { crashed: true, ..flight.state }, ..flight }).unwrap();
    let fields = json.as_object_mut().unwrap();
    assert!(fields.remove("past").is_some() && fields.remove("wreck").is_some());
    let old: Flight = serde_json::from_value(json).unwrap();
    let shown = session::ending::after(&ac, &Earth::SMOOTH, &old, &old.state, &old, None);
    assert_eq!((shown.wreck, shown.camera), (None, old.camera));
    assert_eq!(cause(&shown.past, &[]), Cause::Unk);
}
