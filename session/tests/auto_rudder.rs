//! The automatic rudder (`session::auto_rudder`), flown through the page's own
//! input path in each aircraft, against the same flight with the feet off.

use input::tuning::{Tuning, Tunings};
use input::{Inputs, Keys, Pad, Saved, Tracking};
use session::auto_rudder::AutoRudder;
use session::flight::{self, Flight};
use session::pilot::{Hand, World, see, turned};
use sim::atmosphere::Weather;
use sim::{Aircraft, Earth, Telemetry, telemetry};

const KNOT: f64 = 1852.0 / 3600.0;
const FRAME: f64 = 1.0 / 60.0;
const EARTH: &Earth = &Earth::SMOOTH;

/// A shard of the test takes one.
const FLEET: [&str; 9] = ["b738", "crj7", "c172sp", "pa28", "sr22", "pc21", "f4u", "bf109", "t38a"];

fn mine() -> impl Iterator<Item = (&'static str, Aircraft)> {
    shards::mine(FLEET.len()).map(|n| (FLEET[n], aircraft(FLEET[n])))
}

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

/// What the pilot gives: back, right and right pedal, each a share of the
/// travel, and the throttle.
#[derive(Clone, Copy, Debug, Default)]
struct Hands {
    pitch: f64,
    roll: f64,
    yaw: f64,
    throttle: f64,
}

/// A flight with a gamepad that is as good as a real stick.
struct Flown<'a> {
    ac: &'a Aircraft,
    earth: &'a Earth<'a>,
    flight: Flight,
    pads: Tracking,
    tunings: Tunings,
}

impl<'a> Flown<'a> {
    fn new(ac: &'a Aircraft, earth: &'a Earth<'a>, flight: Flight) -> Flown<'a> {
        let straight = Tuning { deadzone: 0.0, curve: 0.0, snap: 0.0, trigger: 0.0, ..Tuning::default() };
        Flown { ac, earth, flight, pads: Tracking::default(), tunings: [(String::new(), straight)].into() }
    }

    fn seen(&self) -> Telemetry {
        telemetry(self.ac, self.earth, &self.flight.state)
    }

    fn frame(&mut self, hands: Hands) {
        // The travel of a trigger that gives so much force (`input::from_pad`).
        let pulled = |force: f64| {
            (0..40).fold([0.0, 1.0], |[a, b], _| {
                let m: f64 = 0.5 * (a + b);
                if 0.5 * m + 0.5 * m.powi(3) < force { [m, b] } else { [a, m] }
            })[1]
        };
        let mut buttons = vec![0.0; 17];
        if hands.yaw != 0.0 {
            buttons[if hands.yaw > 0.0 { 7 } else { 6 }] = pulled(hands.yaw.abs().min(1.0));
        }
        let pad = Pad { mapping: "standard".into(), buttons, axes: vec![hands.roll.clamp(-1.0, 1.0), hands.pitch.clamp(-1.0, 1.0), 0.0, 0.0], ..Default::default() };
        self.pads = input::gamepad::poll_tuned(&self.pads, std::slice::from_ref(&pad), &Saved::new(), &self.tunings).0;
        self.flight.controls.throttle = hands.throttle;
        self.flight = flight::tick(self.ac, self.earth, &self.flight, &Inputs::new(&Keys::new(), &self.pads), FRAME);
    }
}

/// In trim, `height` m up, with the hands that hold it so but no feet. None
/// where the aircraft cannot fly so.
fn trimmed(ac: &Aircraft, height: f64, keas: f64, throttle: Option<f64>) -> Option<(Flight, Hands)> {
    use flightlab::trim::{Problem, trim};
    let tas = flightlab::measure::true_airspeed(keas, height, EARTH);
    let t = trim(ac, EARTH, &throttle.map_or(Problem::level(height, tas), |throttle| Problem::at_throttle(height, tas, throttle)));
    if !t.converged {
        return None;
    }
    let controls = sim::Controls { yaw: 0.0, ..flightlab::measure::forces(ac, &t) };
    let mut flight = Flight { state: t.state, controls, parking_brake: false, ..Flight::standing(ac, EARTH, 0.0, 0.0, 0.0) };
    flight.autothrottle.stall = session::stall::Solve::all(ac);
    Some((flight, Hands { pitch: controls.pitch, roll: controls.roll, yaw: 0.0, throttle: controls.throttle }))
}

/// The flight with the setting so.
fn with(flight: Flight, auto: bool) -> Flight {
    Flight { auto_rudder: flight.auto_rudder.set(auto), ..flight }
}

/// The hands that keep a bank, rad, and a flight path as it is.
fn banked(f: &Flown, hands: Hands, bank: f64) -> Hands {
    Hands { roll: 4.0 * (bank - f.seen().roll) - 1.0 * f.flight.state.omega.x, ..hands }
}

fn seconds(s: f64) -> usize {
    (s / FRAME).round() as usize
}

fn deg(x: f64) -> f64 {
    x.to_degrees()
}

/// A full roll each way at full power: as fast as with
/// the feet off, and as fast to the left as to the right.
#[test]
fn it_rolls_as_well_both_ways() {
    for (id, ac) in mine() {
        let stall = flight::stall_speed(&ac);
        let speeds: Vec<f64> = [1.8, 2.5, 3.2, 4.0].iter().map(|k| k * stall).filter(|v| *v < 0.95 * ac.structure.as_ref().unwrap().never_exceed).collect();
        let runs: Vec<_> = speeds.iter().flat_map(|&v| [false, true].into_iter().flat_map(move |auto| [-1.0, 1.0].map(|way| (v, auto, way)))).collect();
        let starts = laps::parallel::map(&speeds, |_, &v| trimmed(&ac, 1500.0, v, Some(1.0)));
        let out = laps::parallel::map(&runs, |n, &(_, auto, way)| {
            let (flight, hands) = starts[n / 4]?;
            let mut f = Flown::new(&ac, EARTH, with(flight, auto));
            for _ in 0..seconds(5.0) {
                f.frame(banked(&f, hands, 0.0));
            }
            let (mut turned, mut slip) = (0.0, 0.0f64);
            for _ in 0..seconds(3.0) {
                f.frame(Hands { roll: way, ..hands });
                turned += f.flight.state.omega.x * FRAME;
                slip = slip.max(f.seen().beta.abs());
            }
            Some((deg(turned).abs(), deg(slip)))
        });
        for (v, of) in speeds.iter().zip(out.chunks(4)) {
            let [Some(off_l), Some(off_r), Some(on_l), Some(on_r)] = of else { continue };
            let line = format!("ROLL {id} {:.0} kt | feet off: left {:.0}°, right {:.0}°, slip {:.1}° | on: left {:.0}°, right {:.0}°, slip {:.1}°", v / KNOT, off_l.0, off_r.0, off_l.1.max(off_r.1), on_l.0, on_r.0, on_l.1.max(on_r.1));
            println!("{line}");
            assert!(on_l.0 + on_r.0 > 0.95 * (off_l.0 + off_r.0), "{line}");
            assert!((on_l.0 - on_r.0).abs() < (off_l.0 - off_r.0).abs() + 0.04 * on_l.0, "{line}");
            assert!(on_l.1.max(on_r.1) < off_l.1.max(off_r.1), "{line}");
        }
    }
}

/// Level turns: no slip is left in them.
#[test]
fn it_turns_with_the_ball_in_the_middle() {
    for (id, ac) in mine() {
        let stall = flight::stall_speed(&ac);
        let banks = [30.0f64, 60.0, 70.0];
        let starts = laps::parallel::map(&banks, |_, bank| trimmed(&ac, 1500.0, 1.7 * stall / bank.to_radians().cos().sqrt(), None));
        let runs: Vec<_> = banks.into_iter().flat_map(|bank| [-1.0, 1.0].into_iter().flat_map(move |way| [false, true].map(|auto| (bank, way, auto)))).collect();
        let out = laps::parallel::map(&runs, |n, &(bank, way, auto): &(f64, f64, bool)| {
            let (flight, hands) = starts[n / 4]?;
            let mut f = Flown::new(&ac, EARTH, with(flight, auto));
            let (mut sum, mut rate, mut slip) = (hands.pitch, 0.0, 0.0);
            let (all, from) = (seconds(30.0), seconds(22.0));
            for n in 0..all {
                let q = f.seen();
                let bank = bank.to_radians() * way * (n as f64 * FRAME / 4.0).min(1.0);
                let climb = (0.05 * (1500.0 - q.altitude)).clamp(-8.0, 8.0) - q.vertical_speed;
                sum = (sum + 0.02 * climb * FRAME).clamp(-1.0, 1.0);
                let pitch = sum + 0.03 * climb - 0.8 * (f.flight.state.omega.y - bank.tan() * bank.sin() * 9.81 / q.tas);
                f.frame(Hands { pitch, throttle: 1.0, ..banked(&f, hands, bank) });
                if n >= from {
                    rate += turning(&f.flight.state);
                    slip += q.beta;
                }
            }
            let k = (all - from) as f64;
            Some((deg(rate / k), deg(slip / k)))
        });
        for (run, of) in runs.chunks(2).zip(out.chunks(2)) {
            let [Some(off), Some(on)] = of else { continue };
            let line = format!("TURN {id} {:+.0}° | feet off: {:+.1}°/s, slip {:+.1}° | on: {:+.1}°/s, slip {:+.2}°", run[0].0 * run[0].1, off.0, off.1, on.0, on.1);
            println!("{line}");
            assert!(on.1.abs() < 0.2, "{line}");
        }
    }
}

/// The rate of turn about the vertical, rad/s.
fn turning(s: &sim::State) -> f64 {
    s.omega.dot(s.att.conjugate() * (sim::geodesy::local(s.pos).frame * glam::DVec3::Z))
}

/// The stick all the way back, out of level flight and of turns, just above
/// the stall and well above it: no more spins than with the feet off.
#[test]
fn it_makes_no_spin() {
    for (id, ac) in mine() {
        let stall = flight::stall_speed(&ac);
        let entries: Vec<_> = [1.15, 1.6].into_iter().flat_map(|over| [1.0f64, 2.0, 3.0, 5.0].map(|g| (over, g))).collect();
        let starts = laps::parallel::map(&entries, |_, &(over, g)| trimmed(&ac, 4000.0, over * stall * g.sqrt(), None));
        let mut runs = Vec::new();
        for auto in [false, true] {
            for (n, &(_, g)) in entries.iter().enumerate() {
                for roll in [-0.5, 0.0, 0.5] {
                    runs.extend([-1.0, 1.0].map(|way| (auto, n, g, roll, way)));
                }
            }
        }
        let out = laps::parallel::map(&runs, |n, &(auto, start, g, roll, way)| {
            let (flight, hands) = starts[start]?;
            let mut f = Flown::new(&ac, EARTH, with(flight, auto));
            // Long enough for it to have the pedals.
            for _ in 0..seconds(3.5) {
                f.frame(banked(&f, hands, 0.0));
            }
            let mut left = seconds(20.0);
            while g > 1.0 && f.seen().roll * way < (1.0 / g).acos() && left > 0 {
                f.frame(Hands { pitch: 0.3, roll: way, yaw: 0.0, throttle: 1.0 });
                left -= 1;
            }
            let mut spun = 0.0;
            for _ in 0..seconds(6.0) {
                f.frame(Hands { pitch: 1.0, roll: roll * way, yaw: 0.0, throttle: if n % 2 == 0 { 0.0 } else { 1.0 } });
                if f.seen().alpha > 18f64.to_radians() {
                    spun += turning(&f.flight.state) * FRAME / std::f64::consts::TAU;
                }
            }
            Some(spun.abs())
        });
        let count = |auto: bool, turns: f64| runs.iter().zip(&out).filter(|(r, o)| r.0 == auto && o.is_some_and(|o| o > turns)).count();
        let of = out.iter().flatten().count() / 2;
        println!("SPIN {id}, of {of}: half a turn, feet off {}, on {}; a turn, feet off {}, on {}", count(false, 0.5), count(true, 0.5), count(false, 1.0), count(true, 1.0));
        assert!(of > 8);
        for turns in [0.5, 1.0] {
            assert!(count(true, turns) <= count(false, turns), "{id}: {turns} turns");
        }
    }
}

/// A kick of the pedals, then nothing, from slow to the fastest that each
/// flies, low and high: it settles as the aircraft does with the feet off, or
/// sooner.
#[test]
fn it_settles() {
    for (id, ac) in mine() {
        let (stall, most) = (flight::stall_speed(&ac), ac.structure.as_ref().unwrap().never_exceed);
        let places: Vec<_> = [3000.0, 9000.0].into_iter().flat_map(|h| [1.7 * stall, 0.75 * most, 0.95 * most].map(|v| (h, v))).collect();
        let starts = laps::parallel::map(&places, |_, &(h, v)| trimmed(&ac, h, v, Some(1.0)).or_else(|| trimmed(&ac, h, v, None)));
        let runs: Vec<_> = places.iter().flat_map(|&(h, v)| [false, true].map(|auto| (h, v, auto))).collect();
        let out = laps::parallel::map(&runs, |n, &(_, _, auto)| {
            let (flight, hands) = starts[n / 2]?;
            let mut f = Flown::new(&ac, EARTH, with(flight, auto));
            let mut track = Vec::new();
            for n in 0..seconds(15.0) {
                let kick = if n >= seconds(5.0) && n < seconds(6.0) { 0.5 } else { 0.0 };
                f.frame(Hands { yaw: kick, ..banked(&f, hands, 0.0) });
                track.push(deg(f.seen().beta));
            }
            let most = |from: f64, to: f64| track[seconds(from)..seconds(to)].iter().fold(0.0f64, |m, b| m.max(b.abs()));
            Some((most(4.5, 5.0), most(5.0, 7.0), most(13.0, 15.0), f.seen().mach))
        });
        for (run, of) in runs.chunks(2).zip(out.chunks(2)) {
            let [Some(off), Some(on)] = of else { continue };
            let line = format!("KICK {id} {:.0} m {:.0} kt M {:.2} | feet off: {:.2}°, kicked to {:.1}°, then {:.2}° | on: {:.2}°, kicked to {:.1}°, then {:.2}°", run[0].0, run[0].1 / KNOT, on.3, off.0, off.1, off.2, on.0, on.1, on.2);
            println!("{line}");
            assert!(on.2 < f64::max(0.3, off.2), "{line}");
        }
    }
}

/// The pilot's feet have the pedals at once and for as long as they are on
/// them: a slip meant is the slip there is with the feet alone. Some time
/// after, it holds the slip at zero again. A twist that is hardly out of its
/// dead zone is no foot.
#[test]
fn the_pilots_feet_come_first() {
    for (id, ac) in mine() {
        let (flight, hands) = trimmed(&ac, 1500.0, 2.0 * flight::stall_speed(&ac), None).unwrap();
        let out = laps::parallel::map(&[false, true], |_, &auto| {
            let mut f = Flown::new(&ac, EARTH, with(flight, auto));
            let mut at = [0.0; 3];
            for n in 0..seconds(24.0) {
                let time = n as f64 * FRAME;
                let yaw = if (6.0..14.0).contains(&time) { 0.3 } else { 0.01 * (7.0 * time).sin() };
                f.frame(Hands { yaw, ..banked(&f, hands, 0.0) });
                for (at, when) in at.iter_mut().zip([6.0, 14.0, 24.0]) {
                    if n + 1 == seconds(when) {
                        *at = deg(f.seen().beta);
                    }
                }
            }
            at
        });
        let line = format!("FEET {id}: slip before, with a foot, and after: feet alone {:.2?}°, on {:.2?}°", out[0], out[1]);
        println!("{line}");
        assert!(out[1][1].abs() > 0.4, "{line}");
        assert!((out[0][1] - out[1][1]).abs() < 0.05 * out[0][1].abs() + 0.05, "{line}");
        assert!(out[1][0].abs() < 0.3 && out[1][2].abs() < 0.3, "{line}");
    }
}

/// A landing with the wind from the side, the nose held along the runway with
/// the feet and the drift with a wing down: the same with it on.
#[test]
fn a_crosswind_landing_stays_the_pilots() {
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    let site = airport.site("31").unwrap();
    for (id, ac) in mine() {
        let runs: Vec<_> = [-1.0, 1.0].into_iter().flat_map(|side| [false, true].map(|auto| (side, auto))).collect();
        let speed = 1.35 * flight::stall_speed(&ac);
        // As much as the feet can hold the nose against.
        let across = if ["c172sp", "pa28", "sr22", "f4u"].contains(&id) { 0.18 } else { 0.06 };
        let out = laps::parallel::map(&runs, |_, &(side, auto)| {
            let wind = Weather::wind_from(site.heading + side * 1.4, across * speed);
            let earth = &Earth { weather: Weather { wind, ..Weather::STANDARD }, ..Earth::SMOOTH };
            let slope = 0.06;
            let from = sim::Geodetic { height: 60.0, ..site.on_centreline(-60.0 / slope - site.length / 2.0) };
            let controls = sim::Controls { throttle: 0.4, ..Default::default() };
            let still = sim::State::at(from, site.heading, speed).airborne(&ac, &controls);
            let state = sim::State { vel: still.vel + earth.wind(still.pos), ..still };
            let mut flight = Flight { state, controls, parking_brake: false, auto_rudder: AutoRudder::default().set(auto), weather: earth.weather, ..Flight::standing(&ac, earth, from.lat, from.lon, site.heading) };
            flight.autothrottle.stall = session::stall::Solve::all(&ac);
            let world = World { aircraft: &ac, earth, site: &site };
            let mut f = Flown::new(&ac, earth, flight);
            let (mut hand, mut aim, mut foot, mut lean, mut power) = (Hand::on(&controls), f.seen().pitch, 0.0, 0.0, 0.4);
            let rest = telemetry(&ac, earth, &sim::State::parked(&ac, earth, from.lat, from.lon, 0.0)).height;
            for _ in 0..seconds(90.0) {
                let seen = see(&world, &f.flight);
                let q = &seen.telemetry;
                let over = sim::geodesy::local(f.flight.state.pos).frame.conjugate() * f.flight.state.vel;
                let (sin, cos) = site.heading.sin_cos();
                let drift = over.y * cos - over.x * sin;
                let end = sim::geodesy::to_ecef(site.on_centreline(0.0));
                let away = sim::geodesy::local(end).frame.conjugate() * (f.flight.state.pos - end);
                let right = away.y * cos - away.x * sin;
                if q.on_ground {
                    return Some((right, deg(turned(site.heading, q.heading)), -q.vertical_speed, f.flight.state.crashed));
                }
                // Down the slope, then a flare.
                let up = q.height - rest;
                let sink = (slope * speed).min(0.4 + 0.3 * up.max(0.0));
                let short = (-sink - q.vertical_speed) / speed;
                aim = (aim + 0.8 * short * FRAME).clamp(-0.2, 0.25);
                let (next, pitch) = hand.hold(&seen, aim + 1.2 * short);
                hand = next;
                power = (power + 0.05 * (speed - q.ias) * FRAME).clamp(0.0, 1.0);
                let throttle = if up < 4.0 { 0.0 } else { (power + 0.06 * (speed - q.ias)).clamp(0.0, 1.0) };
                let off = turned(q.heading, site.heading);
                foot = (foot + 1.0 * off * FRAME).clamp(-1.0, 1.0);
                lean = (lean - 0.003 * (right + 4.0 * drift) * FRAME).clamp(-0.2, 0.2);
                let bank = (lean - 0.006 * right - 0.04 * drift).clamp(-0.25, 0.25);
                let roll = 2.0 * (bank - q.roll) - 0.5 * f.flight.state.omega.x;
                f.frame(Hands { pitch, roll, yaw: foot + 2.0 * off - 0.8 * f.flight.state.omega.z, throttle });
            }
            None
        });
        for (run, of) in runs.chunks(2).zip(out.chunks(2)) {
            let line = format!("LAND {id} wind from {} | feet alone {:.1?} | on {:.1?} (m off the middle, degrees off, m/s of sink, crashed)", if run[0].0 < 0.0 { "the left" } else { "the right" }, of[0], of[1]);
            println!("{line}");
            let [Some(off), Some(on)] = of else { panic!("{line}") };
            assert!(!on.3 && on.0.abs() < 10.0 && on.1.abs() < 5.0 && on.2 < 3.0, "{line}");
            assert!((on.0 - off.0).abs() < 1.0 && (on.1 - off.1).abs() < 1.0, "{line}");
        }
    }
}

/// On the wheels, under the autopilot and in a helicopter it does nothing at
/// all; nor does it with the setting off, whatever it had before.
#[test]
fn it_leaves_the_others_alone() {
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    let site = airport.site("31").unwrap();
    let flown = |ac: &Aircraft, flight: Flight, hands: Hands, auto: bool, time: f64| {
        let mut f = Flown::new(ac, EARTH, with(flight, auto));
        (0..seconds(time)).for_each(|_| f.frame(hands));
        serde_json::to_string(&f.flight.state).unwrap()
    };
    let same = |ac: &Aircraft, flight: Flight, hands: Hands, time: f64| assert_eq!(flown(ac, flight, hands, false, time), flown(ac, flight, hands, true, time));
    for (id, ac) in mine() {
        let ready = Flight { parking_brake: false, ..Flight::on_runway(&ac, EARTH, &site) };
        same(&ac, ready, Hands { throttle: 0.6, ..Hands::default() }, 5.0);
        let (level, hands) = trimmed(&ac, 1500.0, 2.0 * flight::stall_speed(&ac), None).unwrap();
        assert_ne!(flown(&ac, level, Hands { roll: 0.2, ..hands }, false, 5.0), flown(&ac, level, Hands { roll: 0.2, ..hands }, true, 5.0), "{id}");
        let engaged = flight::apply(&ac, EARTH, &site, &Flight { controls: sim::Controls { throttle: hands.throttle, ..level.controls }, ..level }, input::Command::ToggleAutopilot);
        assert!(engaged.autopilot.engaged, "{id}");
        same(&ac, engaged, Hands { throttle: hands.throttle, ..Hands::default() }, 5.0);
    }
    let r22 = aircraft("r22");
    let hover = Flight::in_air(&r22, EARTH, &site);
    same(&r22, hover, Hands { throttle: hover.controls.throttle, ..Hands::default() }, 5.0);
}

/// What it costs a frame.
#[test]
fn it_is_cheap() {
    for (id, ac) in mine() {
        let (flight, hands) = trimmed(&ac, 1500.0, 2.0 * flight::stall_speed(&ac), None).unwrap();
        let cost = |auto: bool| {
            let mut f = Flown::new(&ac, EARTH, with(flight, auto));
            (0..300).for_each(|_| f.frame(hands));
            let began = std::time::Instant::now();
            (0..300).for_each(|_| f.frame(hands));
            began.elapsed().as_secs_f64() / 300.0 * 1e6
        };
        println!("COST {id}: a frame {:.0} µs with the feet off, {:.0} µs with it on", cost(false), cost(true));
    }
}
