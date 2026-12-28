//! Trim for level flight, end to end: each aircraft is put into a
//! climb, a descent, slow with flaps, fast, gear down, through the
//! page's own command (`Command::LevelTrim`, `flight::apply`), and then
//! flown hands off, the wings alone held level (so that the spiral mode
//! does not take it, and what is measured is the pitch). Its vertical
//! speed, averaged over each period of its phugoid, comes to level and
//! stays there; so does its height. Where the power cannot hold level
//! flight, the command does nothing.
use input::Command;
use session::flight::{self, Flight};
use session::level_trim;
use sim::{Aircraft, Controls, DT, Earth, State};

const FPM: f64 = 0.3048 / 60.0;

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> session::airport::Site {
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    airport.site("31").unwrap()
}

/// Hands off but for the wings, held level by a pilot's hand on the
/// wheel or stick.
fn hands_off(ac: &Aircraft, state: &State, controls: Controls) -> Controls {
    let t = sim::telemetry(ac, &Earth::SMOOTH, state);
    let roll = (-1.0 * t.roll - 0.3 * state.omega.x).clamp(-0.3, 0.3);
    Controls { pitch: 0.0, roll, yaw: 0.0, by_position: false, ..controls }
}

/// Flies `seconds`, recording vertical speed, m/s, and altitude, m,
/// each tenth of a second. The tanks stay full: an aircraft that burns
/// them climbs slowly from a trim that was right.
fn fly(ac: &Aircraft, state: State, controls: Controls, seconds: f64) -> (State, Vec<(f64, f64)>) {
    let steps = (seconds / DT).round() as usize;
    let every = (0.1 / DT).round() as usize;
    let mut trace = Vec::new();
    let mut s = state;
    for n in 0..steps {
        s = State { used: state.used, ..sim::step(ac, &Earth::SMOOTH, &s, &hands_off(ac, &s, controls), DT) };
        if n % every == 0 {
            let t = sim::telemetry(ac, &Earth::SMOOTH, &s);
            trace.push((t.vertical_speed, t.altitude));
        }
    }
    (s, trace)
}

/// The start in the air (`Flight::in_air`), 1500 m higher.
fn high(ac: &Aircraft, site: &session::airport::Site) -> Flight {
    let low = Flight::in_air(ac, &Earth::SMOOTH, site);
    let t = sim::telemetry(ac, &Earth::SMOOTH, &low.state);
    let at = sim::Geodetic { lat: t.lat, lon: t.lon, height: t.altitude + 1500.0 };
    Flight { state: State::at(at, t.heading, t.tas).airborne(ac, &low.controls), ..low }
}

/// The page's frames after the command, flown hands off, until the trim
/// is solved: the flight then, and how many frames it took.
fn by_frames(ac: &Aircraft, mut f: Flight) -> (Flight, usize) {
    let (keys, tracking) = (input::Keys::new(), input::Tracking::default());
    let mut frames = 0;
    while f.leveling.is_some() {
        f = flight::tick(ac, &Earth::SMOOTH, &f, &input::Inputs::new(&keys, &tracking), 1.0 / 60.0);
        frames += 1;
        assert!(frames < 30, "solved within half a second");
    }
    (f, frames)
}

struct Case {
    name: &'static str,
    aircraft: &'static str,
    /// Set before the run-up, and flown hands off for `before` seconds
    /// to put the aircraft where the case starts.
    controls: Controls,
    before: f64,
    /// Flown after the trim, s.
    after: f64,
    /// From the start on final as it is, 300 m up; otherwise 1500 m
    /// higher, out of the way of the phugoid.
    low: bool,
}

fn base() -> Controls {
    Controls { throttle: 0.5, ..Controls::default() }
}

fn cases() -> Vec<Case> {
    let c172 = |name, controls, before| Case { name, aircraft: "c172sp", controls, before, after: 480.0, low: false };
    let pc21 = |name, controls, before| Case { name, aircraft: "pc21", controls, before, after: 480.0, low: false };
    vec![
        Case { low: true, ..c172("172 in-air start", base(), 0.0) },
        c172("172 climbing", Controls { throttle: 1.0, trim: 0.1, ..base() }, 20.0),
        c172("172 descending", Controls { throttle: 0.65, trim: -0.1, ..base() }, 20.0),
        c172("172 slow, flaps 10", Controls { throttle: 0.75, flaps: 1.0 / 3.0, trim: -0.05, ..base() }, 20.0),
        pc21("PC-21 start in the air, higher", base(), 0.0),
        pc21("PC-21 fast", Controls { throttle: 0.7, gear: 1.0, trim: -0.42, ..base() }, 30.0),
        pc21("PC-21 gear down, climbing", Controls { throttle: 0.6, trim: 0.1, ..base() }, 20.0),
    ]
}

/// The mean of each `period` seconds of a trace, from its start.
fn means(trace: &[(f64, f64)], period: f64) -> Vec<f64> {
    let n = (period / 0.1).round() as usize;
    trace.chunks_exact(n).map(|c| c.iter().map(|x| x.0).sum::<f64>() / n as f64).collect()
}

struct Outcome {
    report: String,
    failures: Vec<String>,
}

fn run(case: &Case) -> Outcome {
    let ac = aircraft(case.aircraft);
    let site = site();
    let start = if case.low { Flight::in_air(&ac, &Earth::SMOOTH, &site) } else { high(&ac, &site) };
    let controls = Controls { by_position: false, ..case.controls };
    let (state, _) = fly(&ac, start.state, controls, case.before);
    let set = Flight { state, controls, ..start };
    let t = sim::telemetry(&ac, &Earth::SMOOTH, &state);
    let clock = std::time::Instant::now();
    let level = level_trim::level(&ac, &Earth::SMOOTH, &state, controls);
    let solved = clock.elapsed().as_secs_f64();
    // What each step of it costs, a frame's in the page.
    let mut solve = level_trim::start(&ac, &Earth::SMOOTH, &state, controls);
    let (mut evaluations, mut most) = (0, 0);
    while solve.outcome().is_none() {
        solve = level_trim::advance(&ac, &Earth::SMOOTH, &solve);
        (evaluations, most) = (evaluations + solve.spent(), most.max(solve.spent()));
    }
    let (trimmed, frames) = by_frames(&ac, flight::apply(&ac, &Earth::SMOOTH, &site, &set, Command::LevelTrim));
    let mut report = format!(
        "{}: at {:.0} KTAS, {:.0} m, {:+.0} fpm, tab {:+.4}",
        case.name,
        t.tas / 0.514_444,
        t.altitude,
        t.vertical_speed / FPM,
        controls.trim
    );
    let mut failures = Vec::new();
    // No frame of the page spends more than a frame's time on it: 600
    // evaluations, 15 ms in the page (//app:level_trim_timing_test).
    if most > 600 {
        failures.push(format!("{}: a step of the solve took {most} evaluations", case.name));
    }
    let Some(level) = level else {
        failures.push(format!("{}: no level flight found", case.name));
        return Outcome { report, failures };
    };
    assert_eq!(trimmed.controls.trim, level.tab);
    // The phugoid's period, Lanchester's: pi sqrt(2) V / g.
    let period = std::f64::consts::PI * 2f64.sqrt() * level.speed / 9.81;
    let (end, trace) = fly(&ac, state, trimmed.controls, case.after);
    let m = means(&trace, period);
    let e = sim::telemetry(&ac, &Earth::SMOOTH, &end);
    report += &format!(
        " -> tab {:+.5} for {:.1} KTAS (solved in {:.0} ms, {} evaluations; in the page over {} frames, at most {} a frame); period {:.0} s; means, fpm: {}; at the end {:.1} KTAS",
        level.tab,
        level.speed / 0.514_444,
        solved * 1000.0,
        evaluations,
        frames,
        most,
        period,
        m.iter().map(|v| format!("{:+.0}", v / FPM)).collect::<Vec<_>>().join(" "),
        e.tas / 0.514_444
    );
    // After the transient (the first half), every period's mean within
    // 50 fpm of level, and the height within 50 m.
    let half = &m[m.len() / 2..];
    if let Some(worst) = half.iter().map(|v| v.abs() / FPM).reduce(f64::max).filter(|&w| w > 50.0) {
        failures.push(format!("{}: a period's mean {worst:.0} fpm off level", case.name));
    }
    let heights: Vec<f64> = trace[trace.len() / 2..].iter().map(|x| x.1).collect();
    let (low, high) = heights.iter().fold((f64::MAX, f64::MIN), |(l, h), &x| (l.min(x), h.max(x)));
    report += &format!("; height over the second half {:.0} to {:.0} m", low, high);
    if high - low > 50.0 {
        failures.push(format!("{}: the height wanders over {:.0} m in the second half", case.name, high - low));
    }
    Outcome { report, failures }
}

#[test]
fn level_trim_levels_each_aircraft_from_each_state() {
    let cases = cases();
    let outcomes = laps::parallel::map(&cases, |_, case| run(case));
    let mut failures = Vec::new();
    for o in outcomes {
        println!("{}", o.report);
        failures.extend(o.failures);
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn where_the_power_cannot_hold_level_nothing_is_trimmed() {
    let ac = aircraft("c172sp");
    let site = site();
    let start = Flight::in_air(&ac, &Earth::SMOOTH, &site);
    let idle = Flight { controls: Controls { throttle: 0.0, trim: 0.05, ..start.controls }, ..start };
    assert!(level_trim::level(&ac, &Earth::SMOOTH, &idle.state, idle.controls).is_none());
    let (after, _) = by_frames(&ac, flight::apply(&ac, &Earth::SMOOTH, &site, &idle, Command::LevelTrim));
    assert_eq!(after.controls.trim, 0.05);
}

/// A start in the air at speed puts a governor's blades near where they
/// hold its speed: from the low pitch stop the solve finds another pitch at
/// which the propeller's torque is the engine's, past the stop, and no
/// level flight, in five times the work.
#[test]
fn a_fast_start_in_the_air_is_trimmed() {
    for (id, speed) in [("f4u", 127.0), ("bf109", 127.0), ("pc21", 130.0)] {
        let ac = aircraft(id);
        let controls = Controls { throttle: 0.85, gear: 1.0, ..Controls::default() };
        let at = sim::Geodetic { height: 900.0, ..site().start() };
        let state = State::at(at, 0.5, speed).airborne(&ac, &controls);
        let mut solve = level_trim::start(&ac, &Earth::SMOOTH, &state, controls);
        let mut most = 0;
        while solve.outcome().is_none() {
            solve = level_trim::advance(&ac, &Earth::SMOOTH, &solve);
            most = most.max(solve.spent());
        }
        let level = solve.outcome().flatten().unwrap_or_else(|| panic!("{id}: no level flight found, a step of {most} evaluations"));
        eprintln!("{id} from {speed} m/s: {level:?}, at most {most} evaluations a step");
        assert!(most <= 600, "{id}: a step of {most} evaluations");
    }
}

/// A start in the air on approach has its flaps down, not on their way
/// there, and level flight is found with them: slower at the same power.
#[test]
fn a_start_with_flaps_is_trimmed_with_them() {
    let ac = aircraft("c172sp");
    let at = sim::Geodetic { height: 600.0, ..site().start() };
    let [up, down] = [0.0, 1.0].map(|flaps| {
        let controls = Controls { throttle: 0.8, flaps, ..Controls::default() };
        let state = State::at(at, 0.5, 38.0).airborne(&ac, &controls);
        assert_eq!(state.flap, flaps);
        level_trim::level(&ac, &Earth::SMOOTH, &state, controls).expect("level flight").speed
    });
    assert!(down < 0.8 * up, "{down:.1} m/s with flaps, {up:.1} without");
}

/// The trim is that of level flight, whatever the aircraft does at the
/// moment: a pull or a push, which a bobweight in the controls feels, or
/// flaps, gear and airbrake on their way to where their levers are.
#[test]
fn the_moment_of_the_press_does_not_change_the_trim() {
    let failures = laps::parallel::map(&["t38a", "pc21", "b738", "c172sp"], |_, id| {
        let ac = aircraft(id);
        let site = site();
        let at = sim::Geodetic { height: 1500.0, ..site.start() };
        let speed = 1.6 * flight::stall_speed(&ac);
        let controls = Controls { throttle: 1.0, flaps: ac.flap_positions()[1].1, gear: 1.0, airbrake: 1.0, ..Controls::default() };
        let still = State::at(at, 0.5, speed).airborne(&ac, &controls);
        let out = ac.description.airbrake_flight;
        let there = State { airbrake: if ac.airbrake_time.is_some() { out } else { 0.0 }, ..still };
        let tab = |state: State| level_trim::tab(&ac, &Earth::SMOOTH, &state, controls).expect("level flight");
        let want = tab(there);
        let states = [
            ("a pull", State { load_factor: 2.5, pitching: 0.5, ..there }),
            ("a push", State { load_factor: -0.3, pitching: -0.5, ..there }),
            ("on their way", State { flap: 0.0, gear: 0.0, airbrake: 0.0, ..there }),
        ];
        let off = |(what, state): (&str, State)| Some(tab(state) - want).filter(|d| d.abs() > 1e-3).map(|d| format!("{id}, {what}: {d:+.4} from {want:+.4}"));
        states.into_iter().filter_map(off).collect::<Vec<_>>()
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}
