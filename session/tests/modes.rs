//! The autothrottle and the modes of the autopilot, end to end in each
//! aircraft through the page's own frame (`flight::tick`, 60 frames a
//! second) and its Aircraft Actions: speeds, altitudes, vertical speeds and
//! headings selected as a player selects them, in still air, in the
//! living air and in turbulence.
use input::{Command, Inputs, Keys, Tracking};
use session::actions::{self, Action};
use session::autopilot::Climb;
use session::autothrottle::Speed;
use session::flight::{self, Flight};
use session::panel;
use sim::atmosphere::{Turbulence, Weather};
use sim::{Aircraft, Earth};

const FRAME: f64 = 1.0 / 60.0;
const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;
/// 2026-04-20, 14:00 in Palo Alto.
const AFTERNOON: f64 = 1_776_718_800.0;

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> session::airport::Site {
    session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap().site("31").unwrap()
}

/// Level at `knots` true airspeed and `feet`, the autopilot and the
/// autothrottle on.
fn level(ac: &Aircraft, feet: f64, knots: f64) -> Flight {
    let t = flightlab::trim::trim(ac, &Earth::SMOOTH, &flightlab::trim::Problem::level(feet * FOOT, knots * KNOT));
    assert!(t.converged, "no level trim at {knots} kt, {feet} ft");
    let f = Flight { state: t.state, controls: flightlab::measure::forces(ac, &t), utc: AFTERNOON, ..Flight::in_air(ac, &Earth::SMOOTH, &site()) };
    let mut f = flight::apply(ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot);
    actions::change(ac, &mut f, Action::Autothrottle, 0);
    f
}

/// Still, the game's living air in a wind of 15 kt, or moderate turbulence.
#[derive(Clone, Copy, PartialEq)]
enum Air {
    Still,
    Living,
    Moderate,
}

struct Seen {
    ias: f64,
    altitude: f64,
    heading: f64,
    load: f64,
    /// Of the speed never to be exceeded, and of the dive speed.
    strain: f64,
    dive: f64,
    /// The same of the speed of its flaps.
    flaps: f64,
    stalled: bool,
    flight: Flight,
}

/// `seconds` on with the keys held, seen each second.
fn on(ac: &Aircraft, f: &Flight, seconds: usize, kind: Air, held: &[&str]) -> Vec<Seen> {
    let keys: Keys = held.iter().map(|k| k.to_string()).collect();
    let tracking = Tracking::default();
    let weather = match kind {
        Air::Still => Weather::STANDARD,
        Air::Living => Weather { wind: Weather::wind_from(1.0, 15.0 * KNOT), ..Weather::STANDARD },
        Air::Moderate => Weather { turbulence: Turbulence::Moderate, ..Weather::STANDARD },
    };
    let earth = &Earth { weather, utc: (kind != Air::Still).then_some(AFTERNOON), ground: &|_, _| 5.0, ..Earth::SMOOTH };
    let mut f = *f;
    (0..seconds)
        .map(|_| {
            for _ in 0..60 {
                f = flight::tick(ac, earth, &f, &Inputs::new(&keys, &tracking), FRAME);
            }
            // The instruments', in the air there.
            let t = sim::telemetry(ac, &Earth { utc: earth.utc.map(|_| f.utc), ..*earth }, &f.state);
            Seen { ias: t.ias, altitude: t.altitude / FOOT, heading: t.heading.to_degrees(), load: f.state.load_factor, strain: t.strain.speed, dive: t.strain.dive, flaps: t.strain.flaps, stalled: t.stalled, flight: f }
        })
        .collect()
}

const LIGHT: [(&str, f64, f64); 3] = [("c172sp", 2000.0, 100.0), ("pc21", 10_000.0, 230.0), ("f4u", 10_000.0, 220.0)];
const T38A: [(&str, f64, f64); 2] = [("t38a", 15_000.0, 380.0), ("t38a", 33_000.0, 500.0)];
const B738: [(&str, f64, f64); 2] = [("b738", 5000.0, 250.0), ("b738", 35_000.0, 452.0)];
const CRJ7: [(&str, f64, f64); 2] = [("crj7", 5000.0, 250.0), ("crj7", 35_000.0, 447.0)];

fn ias(ac: &Aircraft, s: Speed, f: &Flight) -> f64 {
    let local = sim::geodesy::local(f.state.pos);
    s.ias(&sim::aero::air_at(ac, &Earth::SMOOTH, &f.state, &local))
}

/// What it keeps to in still air, and 95% of the time in the living air: the altitude,
/// "a tolerance band of +/-65 ft" (FAA AC 91-85B, A.4.1.4(1)) and "altitude
/// +/-100 feet"; the airspeed, "+/-10 knots", of which still air may take a
/// third; the heading "+/-10 degrees" (FAA-S-ACS-11A, AA.VI.B.S8).
const ALTITUDE: [f64; 2] = [65.0, 100.0];
const SPEED: [f64; 2] = [3.0, 10.0];
/// And the altitude in moderate turbulence, where downdraughts can take
/// more than a light aircraft's power gives.
const ROUGH: f64 = 300.0;

/// What a flight of the test keeps to after it has settled.
#[derive(Clone, Copy, PartialEq)]
enum Holds {
    /// The speed and the altitude selected.
    Both,
    /// The altitude, at whatever speed the limits leave.
    Altitude,
}

#[test]
fn it_goes_to_what_is_selected_and_holds_it() {
    selects(&LIGHT);
}

#[test]
fn the_t38_goes_to_what_is_selected_and_holds_it() {
    selects(&T38A);
}

#[test]
fn the_737_goes_to_what_is_selected_and_holds_it() {
    selects(&B738);
}

#[test]
fn the_crj_goes_to_what_is_selected_and_holds_it() {
    selects(&CRJ7);
}

/// Selects with the list, as a player does, and flies each selection: at a
/// vertical speed in one flight, and in FLC and at the ends of the speeds
/// in another beside it.
fn selects(flown: &[(&'static str, f64, f64)]) {
    let cases: Vec<_> = flown.iter().flat_map(|c| [Air::Still, Air::Living, Air::Moderate].into_iter().flat_map(move |air| [(c, air, 0..4), (c, air, 4..8)])).collect();
    let out = laps::parallel::map_singly(&cases, |_, &(&(id, feet, knots), kind, ref part)| {
        let ac = aircraft(id);
        let mut f = on(&ac, &level(&ac, feet, knots), 30, kind, &[]).pop().unwrap().flight;
        assert!(f.autothrottle.engaged() && f.autopilot.engaged);
        let quarter = |f: &mut Flight| {
            (0..9).for_each(|_| actions::change(&ac, f, Action::Heading, 1));
            if panel::lateral(f) != panel::Lateral::Hdg {
                actions::change(&ac, f, Action::Heading, 0);
            }
        };
        let mut lines = vec![];
        let mut failures = vec![];
        // What is selected, how often, and the seconds to be there in and
        // then to hold it for.
        let steps: [(&str, Action, i32, usize, usize, Holds); 8] = [
            ("faster", Action::Speed, 1, 1, 40, Holds::Both),
            ("slower", Action::Speed, -1, 2, 50, Holds::Both),
            ("up 1000 ft", Action::Altitude, 1, 2, 190, Holds::Both),
            ("down 1000 ft", Action::Altitude, -1, 2, 170, Holds::Both),
            ("FLC up 1000 ft", Action::Altitude, 1, 2, 170, Holds::Both),
            ("FLC down 1000 ft", Action::Altitude, -1, 2, 170, Holds::Both),
            ("as slow as it goes", Action::Speed, -1, 60, 130, Holds::Altitude),
            ("as fast as it goes", Action::Speed, 1, 80, 130, Holds::Altitude),
        ];
        for &(what, action, way, times, within, holds) in &steps[part.clone()] {
            for _ in 0..times {
                actions::change(&ac, &mut f, action, way);
            }
            if action == Action::Altitude {
                // It stays where it is until a mode takes it there: here VS
                // from its row, or FLC from the altitude's.
                assert!(f.autopilot.changing.is_none());
                let row = if what.starts_with("FLC") { Action::Altitude } else { Action::Climb };
                actions::change(&ac, &mut f, row, 0);
                assert!(f.autopilot.armed && matches!(f.autopilot.changing, Some(Climb::Flc(_))) == what.starts_with("FLC"));
                if way > 0 {
                    quarter(&mut f);
                }
            }
            // Downdraughts take their part of the climb.
            let within = if kind == Air::Moderate && action == Action::Altitude { within + 80 } else { within };
            let seen = on(&ac, &f, within + 30, kind, &[]);
            f = seen.last().unwrap().flight;
            let held = &seen[within..];
            // The most of it in still air, else what 95% are under.
            let most = |off: &dyn Fn(&Seen) -> f64| {
                let mut all: Vec<f64> = held.iter().map(off).collect();
                all.sort_by(f64::total_cmp);
                all[if kind == Air::Still { all.len() - 1 } else { all.len() * 95 / 100 }]
            };
            let speed = most(&|s| s.flight.autothrottle.speed.map_or(f64::INFINITY, |v| (s.ias - ias(&ac, v, &s.flight)).abs())) / KNOT;
            let altitude = most(&|s| s.flight.autopilot.altitude.map_or(f64::INFINITY, |m| (s.altitude - m / FOOT).abs()));
            let heading = f.autopilot.heading.map_or(0.0, |h| most(&|s| ((s.heading - h.to_degrees() + 180.0).rem_euclid(360.0) - 180.0).abs()));
            let slowest = seen.iter().map(|s| s.ias / (s.flight.autothrottle.range.0 / session::autothrottle::MARGIN)).fold(9.0, f64::min);
            let strain = seen.iter().map(|s| s.strain).fold(0.0, f64::max);
            let loads = seen.iter().map(|s| s.load).fold((9.0f64, 0.0f64), |(a, b), n| (a.min(n), b.max(n)));
            let i = (kind != Air::Still) as usize;
            let kept = (holds == Holds::Altitude || speed < SPEED[i]) && altitude < ALTITUDE[i] && heading < 10.0;
            // Never near the stall, nor past the limits of the airframe.
            let still = kind == Air::Still;
            let flies = f.autopilot.engaged && f.autothrottle.engaged() && seen.iter().all(|s| !s.stalled);
            // A gust in moderate turbulence is more than the 5 kt to the
            // limit speed. The margin to the dive speed is for such upsets
            // (14 CFR 25.335(b)).
            let limits = if kind == Air::Moderate { seen.iter().all(|s| s.dive < 1.0) && strain < 1.05 } else { strain < 1.0 };
            let safe = flies && (!still || slowest > 1.12) && limits && (!still || (0.7..1.35).contains(&loads.0) && loads.1 < 1.35);
            // Nor does it hunt: in still air the throttle stands still.
            let throttles = held.iter().map(|s| s.flight.controls.throttle).fold((1.0f64, 0.0f64), |(a, b), t| (a.min(t), b.max(t)));
            let hunts = throttles.1 - throttles.0;
            let safe = safe && (!still || holds == Holds::Altitude || hunts < 0.05);
            let line = format!(
                "{id:<7}{feet:6.0} ft {:<5}{what:<19} IAS {:4.0} kt off {speed:5.1}, alt off {altitude:3.0} ft, heading off {heading:3.1}; at least {slowest:.2} Vs, {strain:.2} of the limit speed, {:.2}..{:.2} g, throttle {:.2} by {hunts:.3}",
                match kind { Air::Still => "", Air::Living => "air", Air::Moderate => "turb" }, seen.last().unwrap().ias / KNOT, loads.0, loads.1, f.controls.throttle
            );
            if !(safe && (kept || kind == Air::Moderate && altitude < ROUGH)) {
                failures.push(line.clone());
            }
            lines.push(line);
        }
        (lines, failures)
    });
    let of = |i: usize| out.iter().flat_map(|o| if i == 0 { &o.0 } else { &o.1 }).cloned().collect::<Vec<_>>().join("\n");
    println!("{}", of(0));
    assert!(of(1).is_empty(), "\n{}", of(1));
}

/// Idle and full power in the F4U and the T-38A: normal power is the most
/// of the one, and no afterburner under the speed of sound of the other.
#[test]
fn it_keeps_to_the_power_without_a_time_limit() {
    let f4u = aircraft("f4u");
    let mut f = level(&f4u, 1000.0, 230.0);
    f = on(&f4u, &f, 20, Air::Still, &[]).pop().unwrap().flight;
    (0..40).for_each(|_| actions::change(&f4u, &mut f, Action::Speed, 1));
    let f = on(&f4u, &f, 60, Air::Still, &[]).pop().unwrap().flight;
    let power = sim::powerplant(&f4u, &Earth::SMOOTH, &f.state, &f.controls).power / 745.7;
    assert!((1640.0..1690.0).contains(&power), "{power} hp of 1675");

    let t38 = aircraft("t38a");
    let mut f = on(&t38, &level(&t38, 15_000.0, 400.0), 20, Air::Still, &[]).pop().unwrap().flight;
    (0..12).for_each(|_| actions::change(&t38, &mut f, Action::Altitude, 1));
    actions::change(&t38, &mut f, Action::Altitude, 0);
    let military = t38.jets[0].engine.reheat().unwrap().from;
    let seen = on(&t38, &f, 30, Air::Still, &[]);
    let most = seen.iter().map(|s| s.flight.controls.throttle).fold(0.0, f64::max);
    assert!((most - military).abs() < 1e-6, "{most} of {military}");
}

/// Off on the ground and without fuel, at a touch of the throttle, and the
/// throttle stays where it is.
#[test]
fn it_disconnects_without_a_jump() {
    let ac = aircraft("pc21");
    let f = on(&ac, &level(&ac, 8000.0, 200.0), 5, Air::Still, &[]).pop().unwrap().flight;
    let held = f.controls.throttle;
    let mut off = f;
    actions::change(&ac, &mut off, Action::Autothrottle, 0);
    let off = on(&ac, &off, 5, Air::Still, &[]).pop().unwrap().flight;
    assert!(!off.autothrottle.engaged() && off.autopilot.engaged && (off.controls.throttle - held).abs() < 0.01);
    let starved = Flight { controls: sim::Controls { cutoff: true, ..f.controls }, ..f };
    let starved = on(&ac, &starved, 1, Air::Still, &[]).pop().unwrap().flight;
    assert!(!starved.autothrottle.engaged() && starved.autothrottle.amber(starved.state.time));
    let mut parked = Flight::on_runway(&ac, &Earth::SMOOTH, &site());
    actions::change(&ac, &mut parked, Action::Autothrottle, 0);
    let parked = on(&ac, &parked, 1, Air::Still, &[]).pop().unwrap().flight;
    assert!(!parked.autothrottle.engaged() && parked.controls.throttle == 0.0);
}

#[test]
fn the_737_slows_through_its_flap_speeds_and_lands() {
    slows_and_lands("b738", 142.0, 66_360.0);
}

#[test]
fn the_crj_slows_through_its_flap_speeds_and_lands() {
    slows_and_lands("crj7", 135.5, 30_391.0);
}

/// Every detent of the flaps on the way from 240 kt to the reference speed
/// (`assets/aircraft/*/reference`: `vref`, kt, with full flaps at `mass`,
/// kg), never over the speed of a flap; and then a touchdown with the
/// autothrottle on.
fn slows_and_lands(id: &str, vref: f64, mass: f64) {
    let ac = aircraft(id);
    let mut f = on(&ac, &level(&ac, 3000.0, 240.0), 40, Air::Still, &[]).pop().unwrap().flight;
    let vref = vref * (sim::mass::properties(&ac, &f.state).mass / mass).sqrt();
    let positions = ac.flap_positions();
    for (i, (name, _)) in positions.iter().enumerate().skip(1) {
        // To the speed of the next detent, as far as it goes: then the lever.
        let slow = 1.0 - (1.0 - vref / 215.0) * i as f64 / positions.len() as f64;
        while f.autothrottle.speed.is_some_and(|v| matches!(v, Speed::Ias(v) if v / KNOT > 215.0 * slow)) {
            let before = f.autothrottle.speed;
            actions::change(&ac, &mut f, Action::Speed, -1);
            if f.autothrottle.speed == before { break; }
        }
        f = on(&ac, &f, 40, Air::Still, &[]).pop().unwrap().flight;
        actions::change(&ac, &mut f, Action::Flaps, 1);
        let seen = on(&ac, &f, 40, Air::Still, &[]);
        f = seen.last().unwrap().flight;
        let most = seen.iter().map(|s| s.flaps).fold(0.0, f64::max);
        let slowest = seen.iter().map(|s| s.ias / (s.flight.autothrottle.range.0 / session::autothrottle::MARGIN)).fold(9.0, f64::min);
        println!("{id} flaps {name:<3} {:3.0} kt of {}, {most:.2} of the flaps' speed, at least {slowest:.2} Vs, throttle {:.2}", seen.last().unwrap().ias / KNOT, f.autothrottle.speed.unwrap().shown(), f.controls.throttle);
        assert!(f.autopilot.engaged && f.autothrottle.engaged() && most < 1.0 && slowest > 1.12, "{id}: flaps {name}");
    }
    // As slow as it goes is no more than the reference speed.
    (0..20).for_each(|_| actions::change(&ac, &mut f, Action::Speed, -1));
    let speed = ias(&ac, f.autothrottle.speed.unwrap(), &f) / KNOT;
    println!("{id}: {speed:.0} kt with full flaps, VREF {vref:.0}");
    assert!(speed < vref + 10.0, "{id}: {speed} kt");
    // As fast as it goes is under the limit of the flaps.
    let mut fast = f;
    (0..40).for_each(|_| actions::change(&ac, &mut fast, Action::Speed, 1));
    let fast = on(&ac, &fast, 60, Air::Still, &[]);
    assert!(fast.iter().all(|s| s.flaps < 1.0), "{id}: over the speed of its flaps");

    // The ground comes up to it: it sinks on to a plain at 200 ft/min with
    // the spoilers armed and the autobrake at 2, and nobody at the throttle.
    actions::change(&ac, &mut f, Action::Gear, 0);
    f.controls.spoilers_armed = true;
    f.controls.autobrake = ac.description.autobrake.len().min(2) as u8;
    f = on(&ac, &f, 20, Air::Still, &[]).pop().unwrap().flight;
    (0..3).for_each(|_| actions::change(&ac, &mut f, Action::Altitude, -1));
    actions::change(&ac, &mut f, Action::Climb, 0);
    while panel::climb(&f) < -201.0 * FOOT / 60.0 {
        actions::change(&ac, &mut f, Action::Climb, 1);
    }
    let height = sim::geodesy::from_ecef(f.state.pos).height - 20.0;
    let ground = |_: f64, _: f64| height;
    let earth = &Earth { ground: &ground, ..Earth::SMOOTH };
    let tracking = Tracking::default();
    let lands = |f: Flight, seconds: f64, held: &[&str]| {
        let keys: Keys = held.iter().map(|k| k.to_string()).collect();
        (0..(seconds * 60.0) as usize).fold(f, |f, _| flight::tick(&ac, earth, &f, &Inputs::new(&keys, &tracking), FRAME))
    };
    let mut seconds = 0;
    while !sim::telemetry(&ac, earth, &f.state).on_ground {
        assert!(f.autothrottle.engaged() && f.autopilot.engaged && seconds < 40, "{id}: {seconds} s");
        f = lands(f, 1.0, &[]);
        seconds += 1;
    }
    let touched = f.state.vel.length();
    let f = lands(f, 5.0, &[]);
    println!("{id}: down at {:.0} kt, throttle {:.2}, spoilers {:.1}, autobrake {:.2}", touched / KNOT, f.controls.throttle, f.state.airbrake, f.state.autobrake);
    assert!(!f.state.crashed && !f.autothrottle.engaged() && !f.autopilot.engaged && f.controls.throttle == 0.0, "{id}: the throttle at {}", f.controls.throttle);
    assert!(f.state.airbrake > 0.9, "{id}: the spoilers stayed down");
    let braked = lands(f, 5.0, &[]);
    let slows = (f.state.vel.length() - braked.state.vel.length()) / 5.0;
    if let Some(&asked) = ac.description.autobrake.get(1) {
        assert!((slows / asked - 1.0).abs() < 0.15, "{id}: it slows by {slows:.2} m/s2 of {asked}");
    }
    // The levers are the pilot's: reverse.
    let turned = lands(braked, 4.0, &["KeyF"]);
    println!("{id}: slows by {slows:.2} m/s2; reverse levers {:.1}, doors {:.1}", turned.controls.reverse, turned.state.jets[0].reverse);
    assert!(turned.controls.reverse > 0.9 && turned.state.jets[0].reverse > 0.9 && !turned.state.crashed, "{id}");
}
