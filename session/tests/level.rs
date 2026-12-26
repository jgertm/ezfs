//! "AP" is level flight: every aircraft of the fleet, engaged as a player
//! engages it (`Command::ToggleAutopilot`) in level flight, in its usual and
//! in its steepest climb and in a descent, levels off and stays there, with
//! nobody at the throttle. Where the power cannot hold the altitude it
//! shows amber and does not sink in silence.
use input::{Command, Inputs, Keys, Tracking};
use session::autopilot;
use session::flight::{self, Flight};
use sim::damage::Part;
use sim::{Aircraft, Earth, State};

const FRAME: f64 = 1.0 / 60.0;
const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;
/// Level to the instrument, ft/min; and what it keeps within for a minute
/// from then on, ft/min and ft. An airliner at take-off thrust gains 4 kt a
/// second, and its lift with it: there 300 ft/min.
const LEVEL: f64 = 100.0;
const KEEPS: (f64, f64) = (200.0, 100.0);
const AT_TAKE_OFF_THRUST: f64 = 300.0;

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> session::airport::Site {
    session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap().site("31").unwrap()
}

/// Steady at `knots` true airspeed: level, or as `throttle` makes it climb
/// or sink.
fn steady(ac: &Aircraft, feet: f64, knots: f64, flap: f64, throttle: Option<f64>) -> Flight {
    use flightlab::trim::{Problem, trim};
    let p = match throttle {
        None => Problem::level(feet * FOOT, knots * KNOT),
        Some(throttle) => Problem::at_throttle(feet * FOOT, knots * KNOT, throttle),
    };
    let t = trim(ac, &Earth::SMOOTH, &Problem { flap, ..p });
    assert!(t.converged, "no steady flight at {feet} ft, {knots} kt, throttle {throttle:?}");
    Flight { state: t.state, controls: flightlab::measure::forces(ac, &t), ..Flight::in_air(ac, &Earth::SMOOTH, &site()) }
}

struct Flown {
    /// Each frame: altitude, ft, vertical speed, ft/min, and whether AP was
    /// amber or off.
    seen: Vec<(f64, f64, bool)>,
    end: Flight,
}

fn engaged(ac: &Aircraft, f: &Flight, throttle: Option<f64>, seconds: f64) -> Flown {
    let mut f = flight::apply(ac, &Earth::SMOOTH, &site(), f, Command::ToggleAutopilot);
    assert!(f.autopilot.engaged);
    if let Some(throttle) = throttle {
        f = flight::apply(ac, &Earth::SMOOTH, &site(), &f, Command::SetThrottle(throttle));
    }
    let (keys, tracking) = (Keys::new(), Tracking::default());
    let seen = (0..(seconds / FRAME) as usize)
        .map(|_| {
            f = flight::tick(ac, &Earth::SMOOTH, &f, &Inputs::new(&keys, &tracking), FRAME);
            let t = sim::telemetry(ac, &Earth::SMOOTH, &f.state);
            (t.altitude / FOOT, t.vertical_speed / FOOT * 60.0, f.autopilot.amber(f.state.time) || !f.autopilot.engaged)
        })
        .collect();
    Flown { seen, end: f }
}

/// What it did, and whether it levelled off within `within` s and stayed.
fn stays(name: &str, ac: &Aircraft, from: f64, flown: &Flown, within: f64, keeps: f64) -> (String, bool) {
    let level = flown.seen.iter().position(|s| s.1.abs() < LEVEL).unwrap_or(flown.seen.len() - 1);
    let there = flown.seen[level].0;
    let minute = &flown.seen[level..(level + (60.0 / FRAME) as usize).min(flown.seen.len())];
    let most = |v: &dyn Fn(&(f64, f64, bool)) -> f64| minute.iter().map(|s| v(s).abs()).fold(0.0, f64::max);
    let (climb, off) = (most(&|s| s.1), most(&|s| s.0 - there));
    let t = sim::telemetry(ac, &Earth::SMOOTH, &flown.end.state);
    let time = level as f64 * FRAME;
    let shows = autopilot::annunciation(&flown.end.autopilot).into_iter().map(|(text, _)| text).collect::<Vec<_>>().join(" ");
    let line = format!("{name:<44} level after {time:4.1} s and {:+6.0} ft, then within {climb:3.0} ft/min and {off:3.0} ft; {:3.0} kt, Mach {:.2}, {shows}", there - from, t.ias / KNOT, t.mach);
    let good = time < within && climb < keeps && off < KEEPS.1 && flown.end.autopilot.engaged && shows == format!("AP LVL ALT {:.0}", flown.end.autopilot.altitude.unwrap() / FOOT);
    (line, good && (there - flown.seen.last().unwrap().0).abs() < KEEPS.1)
}

fn all_good(out: Vec<(String, bool)>) {
    out.iter().for_each(|(line, _)| println!("{line}"));
    let failed: Vec<_> = out.iter().filter(|(_, good)| !good).map(|(line, _)| line).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Each aircraft: a height, ft, and true airspeeds, kt, of its cruise, of
/// its usual climb with that climb's throttle, and of its steepest, at full
/// throttle; and the most height that an idle descent takes to level off, ft:
/// that of a pull at the firm limits all the way.
const FLEET: [(&str, f64, f64, (f64, f64), f64, f64); 8] = [
    ("c172sp", 3000.0, 110.0, (85.0, 0.9), 65.0, 33.0),
    ("pa28", 3000.0, 115.0, (90.0, 0.9), 72.0, 37.0),
    ("pc21", 5000.0, 240.0, (190.0, 0.7), 140.0, 120.0),
    ("f4u", 5000.0, 220.0, (170.0, 0.8), 130.0, 126.0),
    ("bf109", 5000.0, 220.0, (170.0, 0.8), 130.0, 126.0),
    ("t38a", 5000.0, 420.0, (420.0, 0.7), 500.0, 281.0),
    ("b738", 5000.0, 260.0, (260.0, 0.8), 190.0, 47.0),
    ("crj7", 5000.0, 260.0, (260.0, 0.8), 190.0, 49.0),
];

#[test]
fn each_aircraft_levels_off_and_stays_there() {
    let cases: Vec<_> = FLEET.iter().flat_map(|a| (0..4).map(move |way| (a, way))).collect();
    all_good(laps::parallel::map_singly(&cases, |_, &(&(id, feet, cruise, usual, steepest, takes), way)| {
        let ac = aircraft(id);
        let level = || steady(&ac, feet, cruise, 0.0, None);
        let (what, f, throttle) = match way {
            0 => ("level", level(), None),
            1 => ("usual climb", steady(&ac, feet, usual.0, 0.0, Some(usual.1)), None),
            2 => ("steepest climb", steady(&ac, feet, steepest, 0.0, Some(1.0)), None),
            // Level again, a pilot opens the throttle.
            _ => ("descent, idle", steady(&ac, feet, cruise, 0.0, Some(0.0)), Some(level().controls.throttle)),
        };
        let climb = sim::telemetry(&ac, &Earth::SMOOTH, &f.state).vertical_speed / FOOT * 60.0;
        let flown = engaged(&ac, &f, throttle, 100.0);
        let keeps = if way == 2 && ["b738", "crj7"].contains(&id) { AT_TAKE_OFF_THRUST } else { KEEPS.0 };
        let (line, good) = stays(&format!("{id} {what} {climb:+.0} ft/min"), &ac, feet, &flown, if way == 0 { 0.1 } else { 30.0 }, keeps);
        let lowest = flown.seen.iter().map(|s| s.0).fold(feet, f64::min);
        (line, good && feet - lowest < takes)
    }));
}

/// The T-38A at 900 ft with both afterburners, faster and faster through
/// Mach 0.98 to over the speed of sound, whole and with a gear leg gone.
#[test]
fn the_t38_stays_level_through_the_speed_of_sound() {
    let ac = aircraft("t38a");
    let cases: Vec<_> = [None, Some(Part::CentreGear), Some(Part::LeftGear), Some(Part::RightGear)].into_iter().flat_map(|lost| [0.0, 5.0, -2.0].map(|path| (lost, path))).collect();
    all_good(laps::parallel::map_singly(&cases, |_, &(lost, path)| {
        let f = steady(&ac, 900.0, 595.0, 0.0, None);
        // Pitched up or down with the path.
        let turned = glam::DQuat::from_rotation_y(f64::to_radians(path));
        let body = f.state.att.conjugate() * f.state.vel;
        let att = f.state.att * turned;
        let damage = lost.map_or(f.state.damage, |part| f.state.damage.struck(&ac, part, 1.0));
        let f = Flight { state: State { att, vel: att * body, damage, ..f.state }, ..f };
        let flown = engaged(&ac, &f, Some(1.0), 100.0);
        let fastest = sim::telemetry(&ac, &Earth::SMOOTH, &flown.end.state).mach;
        let (line, good) = stays(&format!("T-38A, path {path:+.0} degrees, {lost:?} gone"), &ac, 900.0, &flown, 25.0, KEEPS.0);
        (line, good && fastest > 1.0)
    }));
}

/// At idle, clean and with gear and flaps, no aircraft keeps its height for
/// long: AP is amber, or off, before it has lost 100 ft, and until it holds
/// it again.
#[test]
fn it_does_not_sink_in_silence() {
    let cases: Vec<_> = FLEET.iter().flat_map(|a| [0.0, 1.0].map(|flap| (a, flap))).collect();
    all_good(laps::parallel::map_singly(&cases, |_, &(&(id, feet, _, _, steepest, _), flap)| {
        let ac = aircraft(id);
        let knots = if id == "t38a" { 210.0 } else { steepest };
        let flown = engaged(&ac, &steady(&ac, feet, knots, flap, None), Some(0.0), 90.0);
        let silent = flown.seen.iter().filter(|(altitude, climb, amber)| feet - altitude > 100.0 && *climb < -200.0 && !amber).count() as f64 * FRAME;
        let warned = flown.seen.iter().position(|s| s.2).map_or(f64::INFINITY, |i| i as f64 * FRAME);
        let lost = feet - flown.seen.last().unwrap().0;
        (format!("{id} flaps {flap}: amber after {warned:.0} s, {lost:.0} ft lost, {silent:.1} s of it in silence, engaged {}", flown.end.autopilot.engaged), lost > 100.0 && silent == 0.0)
    }));
}
