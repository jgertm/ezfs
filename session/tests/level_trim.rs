//! Trim for level flight, end to end. The solver's (`level_trim::level`, a
//! start's): each aircraft from a climb, a descent, slow with flaps, fast,
//! gear down, is flown hands off with the trim found, the wings alone held
//! level; its vertical speed, averaged over each period of its phugoid, comes
//! to level and stays there; so does its height. The pilot's press
//! (`Command::LevelTrim`): what height each aircraft keeps in each situation
//! in which a player presses it, and what the screen says of it.
use input::Command;
use session::flight::{self, Flight};
use session::level_trim::{self, Outcome};
use session::pilot::{self, FRAME, Hand, Seen, Wanted, World, see};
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

struct Flown {
    report: String,
    failures: Vec<String>,
}

fn run(case: &Case) -> Flown {
    let ac = aircraft(case.aircraft);
    let site = site();
    let start = if case.low { Flight::in_air(&ac, &Earth::SMOOTH, &site) } else { high(&ac, &site) };
    let controls = Controls { by_position: false, ..case.controls };
    let (state, _) = fly(&ac, start.state, controls, case.before);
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
    let mut report = format!(
        "{}: at {:.0} KTAS, {:.0} m, {:+.0} fpm, tab {:+.4}",
        case.name,
        t.tas / 0.514_444,
        t.altitude,
        t.vertical_speed / FPM,
        controls.trim
    );
    let mut failures = Vec::new();
    // No frame of the page spends much more than a frame's time on it: 600
    // evaluations, 15 ms in the page (//app:level_trim_timing_test).
    if most > 610 {
        failures.push(format!("{}: a step of the solve took {most} evaluations", case.name));
    }
    let Some(level) = level else {
        failures.push(format!("{}: no level flight found", case.name));
        return Flown { report, failures };
    };
    let trimmed = Controls { trim: level.tab, ..controls };
    // The phugoid's period, Lanchester's: pi sqrt(2) V / g.
    let period = std::f64::consts::PI * 2f64.sqrt() * level.speed / 9.81;
    let (end, trace) = fly(&ac, state, trimmed, case.after);
    let m = means(&trace, period);
    let e = sim::telemetry(&ac, &Earth::SMOOTH, &end);
    report += &format!(
        " -> tab {:+.5} for {:.1} KTAS (solved in {:.0} ms, {} evaluations, at most {} a frame); period {:.0} s; means, fpm: {}; at the end {:.1} KTAS",
        level.tab,
        level.speed / 0.514_444,
        solved * 1000.0,
        evaluations,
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
    Flown { report, failures }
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

/// Where a player presses level trim.
#[derive(Clone, Copy)]
struct Press {
    name: &'static str,
    /// In stall speeds, the flaps up.
    speed: f64,
    /// The flap lever's detent.
    flaps: usize,
    /// More throttle than level flight at that speed takes.
    more: f64,
    /// The slope flown before, and for how long, s; then level for so long.
    slope: f64,
    sloped: f64,
    level: f64,
    bank: f64,
    says: Option<Outcome>,
}

const CRUISE: Press = Press { name: "cruise", speed: 2.0, flaps: 0, more: 0.0, slope: 0.0, sloped: 0.0, level: 3.0, bank: 0.0, says: Some(Outcome::Level) };

const PRESSES: [Press; 7] = [
    CRUISE,
    Press { name: "nose a little up", slope: 0.02, sloped: 3.0, level: 0.0, ..CRUISE },
    Press { name: "banked", bank: 0.17, ..CRUISE },
    Press { name: "slow, flaps", speed: 1.35, flaps: 1, ..CRUISE },
    Press { name: "levelled off at climb power", speed: 1.5, more: 1.0, slope: 0.08, sloped: 8.0, says: Some(Outcome::Climbs), ..CRUISE },
    Press { name: "after a descent", more: -0.15, slope: -0.05, sloped: 10.0, says: Some(Outcome::Sinks), ..CRUISE },
    Press { name: "less power", more: -0.2, says: Some(Outcome::Sinks), ..CRUISE },
];

const AIRCRAFT: [&str; 9] = ["c172sp", "pa28", "sr22", "pc21", "f4u", "bf109", "t38a", "crj7", "b738"];

/// The keys of a pilot who flies a slope and a bank.
fn flown(hand: Hand, seen: &Seen, slope: f64, bank: f64) -> (Hand, Wanted) {
    let t = &seen.telemetry;
    let path = (t.vertical_speed / t.tas).clamp(-1.0, 1.0).asin();
    let (hand, pitch) = hand.hold(seen, (t.pitch + 1.5 * (slope - path)).clamp(-0.2, 0.4));
    let roll = (1.5 * (bank - t.roll) - 0.4 * seen.state.omega.x).clamp(-0.5, 0.5);
    (hand, Wanted { pitch, roll, yaw: 0.0, throttle: seen.controls.throttle, brake: false })
}

/// Level flight at 1,800 m with the flap lever at a detent and at an equivalent
/// airspeed, m/s: in trim, at the power that holds it.
fn level_at(ac: &Aircraft, flaps: usize, speed: f64) -> Flight {
    let (site, earth) = (site(), Earth::SMOOTH);
    let at = sim::Geodetic { height: 1800.0, ..site.start() };
    let speed = speed * (sim::atmosphere::SEA_LEVEL_DENSITY / earth.weather.air(at.height).density).sqrt();
    let controls = Controls { throttle: 0.5, flaps: ac.flap_positions()[flaps].1, gear: 1.0, ..Controls::default() };
    let state = State::at(at, 0.5, speed).airborne(ac, &controls);
    let made = Flight { state, controls, parking_brake: false, ..Flight::in_air(ac, &earth, &site) };
    flight::begin_level(ac, &earth, made).solved(ac, &earth)
}

/// `press` made in an aircraft, the stick held level for `held` s after it and
/// then let go, but for the `wings` if they are held: the least and the most
/// height, ft, and the most bank, rad, 10, 30 and 60 s after it was let go, and
/// how it came out.
fn pressed(id: &str, press: &Press, held: f64, wings: bool) -> ([[f64; 2]; 3], [f64; 3], Outcome) {
    let (ac, site, earth) = (aircraft(id), site(), Earth::SMOOTH);
    let world = World { aircraft: &ac, earth: &earth, site: &site };
    let mut f = level_at(&ac, press.flaps, press.speed * flight::stall_speed(&ac));
    f.controls.throttle = (f.controls.throttle + press.more).clamp(0.0, 1.0);
    let mut hand = Hand::on(&f.controls);
    let mut fly = |mut f: Flight, seconds: f64, slope: f64, bank: f64| {
        for _ in 0..(seconds / FRAME).round() as usize {
            let (next, wanted) = flown(hand, &see(&world, &f), slope, bank);
            hand = next;
            f = pilot::frame(&world, &f, &pilot::hands(&wanted, &f.controls));
        }
        f
    };
    f = fly(f, press.sloped, press.slope, press.bank);
    f = fly(f, press.level, 0.0, press.bank);
    f = flight::apply(&ac, &earth, &site, &f, Command::LevelTrim);
    f = fly(f, held, 0.0, press.bank);
    let from = see(&world, &f).telemetry.altitude;
    let (mut heights, mut banks) = ([[0.0f64; 2]; 3], [0.0f64; 3]);
    for n in 1..=(60.0 / FRAME) as usize {
        let seen = see(&world, &f);
        let (_, wanted) = flown(hand, &seen, 0.0, press.bank);
        let roll = if wings { wanted.roll } else { 0.0 };
        f = pilot::frame(&world, &f, &pilot::hands(&Wanted { pitch: 0.0, roll, ..wanted }, &f.controls));
        let t = see(&world, &f).telemetry;
        let height = (t.altitude - from) / 0.3048;
        for ((range, bank), seconds) in heights.iter_mut().zip(&mut banks).zip([10.0, 30.0, 60.0]) {
            if n as f64 * FRAME <= seconds {
                *range = [range[0].min(height), range[1].max(height)];
                *bank = bank.max(t.roll.abs());
            }
        }
    }
    (heights, banks, f.actions.level.expect("it came out somehow"))
}

/// After the press the aircraft keeps its height as well as a trim can: level
/// where the power is that of about this speed; with more it climbs and with
/// less it sinks, and in neither does it first go far the other way.
#[test]
fn a_press_of_level_trim_keeps_the_height() {
    let cases: Vec<(&str, Press, f64)> = AIRCRAFT.iter().flat_map(|&id| PRESSES.iter().flat_map(move |&press| [0.0, 3.0].map(|held| (id, press, held)))).collect();
    let cases: Vec<_> = shards::mine(cases.len()).map(|n| cases[n]).collect();
    let failures = laps::parallel::map(&cases, |_, (id, press, held)| {
        let (heights, _, outcome) = pressed(id, press, *held, true);
        let line = format!("{id}, {}, held {held} s: {outcome:?}, {}", press.name, heights.map(|[a, b]| format!("{a:+.0} {b:+.0} ft")).join(" | "));
        println!("{line}");
        let within = |most: [f64; 3], up: bool| heights.iter().zip(most).all(|(range, most)| if up { range[1] <= most } else { -range[0] <= most });
        let good = match outcome {
            Outcome::Level => {
                let most = if press.bank != 0.0 || press.slope != 0.0 && *held == 0.0 { DISTURBED } else { LEVEL };
                within(most, true) && within(most, false)
            }
            Outcome::Climbs => within(OTHER_WAY, false),
            Outcome::Sinks => within(OTHER_WAY, true) && within(SINK, false),
            _ => false,
        };
        (!good || press.says.is_some_and(|says| says != outcome)).then_some(line)
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The equivalent airspeed at which it stalls with the flap lever at a detent, m/s.
fn stall_with(ac: &Aircraft, detent: usize) -> f64 {
    let lift = session::stall::greatest_lift(ac, ac.flap_positions()[detent].1);
    (ac.mass * sim::atmosphere::G0 / (0.5 * sim::atmosphere::SEA_LEVEL_DENSITY * ac.wing_area * lift)).sqrt()
}

/// Each detent of an aircraft's flaps, and speeds that one flies with it: from
/// near the stall to near the limit of the flaps, m/s.
fn with_flaps(ac: &Aircraft) -> Vec<(usize, f64)> {
    let of = |detent: usize| {
        let flap = ac.flap_positions()[detent].1;
        let stall = stall_with(ac, detent);
        let limit = ac.structure.as_ref().and_then(|s| s.flap_limit(flap)).map_or(2.0 * stall, |limit| 0.97 * limit);
        [1.12 * stall, 1.3 * stall, 1.6 * stall, limit].into_iter().filter(move |v| *v <= limit).map(move |v| (detent, v))
    };
    (0..ac.flap_positions().len()).flat_map(of).collect()
}

/// A press in level flight changes nothing, at each detent of the flaps: the
/// aircraft keeps its speed and its height. Below the speed of the least drag
/// too, where a little more power than it needs holds another speed far off.
/// The aircraft that a start in the air leaves steady: the propellers of the
/// others roll them off near the stall before the press.
#[test]
fn a_press_in_level_flight_keeps_the_speed() {
    let steady = AIRCRAFT.into_iter().filter(|id| !["pc21", "f4u", "bf109"].contains(id));
    let cases: Vec<(&str, usize, f64)> = steady.flat_map(|id| with_flaps(&aircraft(id)).into_iter().map(move |(detent, speed)| (id, detent, speed))).collect();
    let cases: Vec<_> = shards::mine(cases.len()).map(|n| cases[n]).collect();
    let failures = laps::parallel::map(&cases, |_, &(id, detent, speed)| {
        let (ac, site, earth) = (aircraft(id), site(), Earth::SMOOTH);
        let world = World { aircraft: &ac, earth: &earth, site: &site };
        let start = level_at(&ac, detent, speed);
        // Not all have the power for each speed.
        if start.controls.throttle >= 1.0 {
            return None;
        }
        // Flown level for a while, until it is steady.
        let (mut f, mut hand) = (start, Hand::on(&start.controls));
        for _ in 0..(8.0 / FRAME) as usize {
            let (next, wanted) = flown(hand, &see(&world, &f), 0.0, 0.0);
            hand = next;
            f = pilot::frame(&world, &f, &pilot::hands(&wanted, &f.controls));
        }
        let from = see(&world, &f).telemetry;
        f = flight::apply(&ac, &earth, &site, &f, Command::LevelTrim);
        let (mut swing, mut height, mut slower_faster) = (0.0f64, 0.0f64, [0.0f64; 2]);
        for _ in 0..(40.0 / FRAME) as usize {
            let (next, wanted) = flown(hand, &see(&world, &f), 0.0, 0.0);
            hand = next;
            f = pilot::frame(&world, &f, &pilot::hands(&Wanted { pitch: 0.0, ..wanted }, &f.controls));
            let t = see(&world, &f).telemetry;
            swing = swing.max(t.vertical_speed.abs() / 0.3048 * 60.0);
            height = height.max((t.altitude - from.altitude).abs() / 0.3048);
            let off = (t.tas - from.tas) / 0.514444;
            slower_faster = [slower_faster[0].min(off), slower_faster[1].max(off)];
        }
        let line = format!("{id}, flaps {}, {:.0} kt: {:?}, {swing:.0} ft/min, {height:.0} ft, {slower_faster:.1?} kt", ac.flap_positions()[detent].0, speed / 0.514444, f.actions.level);
        println!("{line}");
        (f.actions.level != Some(Outcome::Level) || swing > 200.0 || height > 100.0).then_some(line)
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The flaps go down a step in level flight, the throttle stays, and 5 s after
/// they are there the pilot presses and lets go. The aircraft then sinks
/// steadily, by the power that it lacks: the two light aircraft that slow down
/// the most swing by little about that. And the list says of each aircraft what
/// it does for the next minutes. The aircraft that a start in the air leaves
/// steady, as above.
#[test]
fn a_press_after_the_flaps_moved_does_not_swing() {
    let steps = |id: &'static str| (1..aircraft(id).flap_positions().len()).map(move |detent| (id, detent));
    let cases: Vec<(&str, usize)> = AIRCRAFT.into_iter().filter(|id| !["pc21", "f4u", "bf109"].contains(id)).flat_map(steps).collect();
    let cases: Vec<_> = shards::mine(cases.len()).map(|n| cases[n]).collect();
    let failures = laps::parallel::map(&cases, |_, &(id, detent)| {
        let (ac, site, earth) = (aircraft(id), site(), Earth::SMOOTH);
        let world = World { aircraft: &ac, earth: &earth, site: &site };
        let limit = ac.structure.as_ref().and_then(|s| s.flap_limit(ac.flap_positions()[detent].1)).unwrap_or(f64::INFINITY);
        let mut f = level_at(&ac, detent - 1, (1.4 * stall_with(&ac, detent)).max(1.15 * stall_with(&ac, detent - 1)).min(limit));
        let mut hand = Hand::on(&f.controls);
        let mut fly = |mut f: Flight, seconds: f64| {
            for _ in 0..(seconds / FRAME).round() as usize {
                let (next, wanted) = flown(hand, &see(&world, &f), 0.0, 0.0);
                hand = next;
                f = pilot::frame(&world, &f, &pilot::hands(&wanted, &f.controls));
            }
            f
        };
        f = fly(f, 3.0);
        f.controls.flaps = ac.flap_positions()[detent].1;
        f = fly(f, ac.flap_time * (f.controls.flaps - f.state.flap).abs() + 5.0);
        f = fly(flight::apply(&ac, &earth, &site, &f, Command::LevelTrim), 1.0);
        let mut climbs = vec![];
        for _ in 0..(120.0 / FRAME) as usize {
            let (_, wanted) = flown(hand, &see(&world, &f), 0.0, 0.0);
            f = pilot::frame(&world, &f, &pilot::hands(&Wanted { pitch: 0.0, ..wanted }, &f.controls));
            climbs.push(see(&world, &f).telemetry.vertical_speed / 0.3048 * 60.0);
        }
        let (first, last) = climbs.split_at(climbs.len() / 2);
        let steady = last.iter().sum::<f64>() / last.len() as f64;
        let most = first.iter().fold(0.0f64, |most, climb| most.max(climb.abs()));
        let line = format!("{id}, flaps to {}: {:?}, most {most:.0} ft/min, then {steady:.0} ft/min", ac.flap_positions()[detent].0, f.actions.level.unwrap());
        println!("{line}");
        // 100 ft/min, and what the speed still changes.
        let honest = match f.actions.level {
            Some(Outcome::Level) => steady.abs() < 130.0,
            Some(Outcome::Sinks) => steady < -70.0,
            Some(Outcome::Climbs) => steady > 70.0,
            _ => false,
        };
        (!honest || ["c172sp", "pa28"].contains(&id) && most > 350.0).then_some(line)
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Near the stall and with little power there is no steady flight at the
/// present speed, but there is one a little faster: the press trims for it,
/// and does not run the trim to its stop, nose up into the stall.
#[test]
fn a_press_near_the_stall_trims_for_a_little_faster() {
    let ac = aircraft("f4u");
    for (detent, stalls) in [(1, 1.05), (2, 1.08), (3, 1.12)] {
        let controls = Controls { throttle: 0.1, flaps: ac.flap_positions()[detent].1, gear: 1.0, ..Controls::default() };
        let speed = 1.045 * stalls * stall_with(&ac, detent);
        let state = State::at(sim::Geodetic { height: 900.0, ..site().start() }, 0.5, speed).airborne(&ac, &controls);
        let mut solve = level_trim::within(&ac, &Earth::SMOOTH, &state, controls);
        while solve.outcome().is_none() {
            solve = level_trim::advance(&ac, &Earth::SMOOTH, &solve);
            assert!(solve.spent() <= 600, "a step of {} evaluations", solve.spent());
        }
        let found = solve.outcome().flatten().unwrap_or_else(|| panic!("flaps {detent}, {speed:.1} m/s: no trim"));
        println!("flaps {detent}, {speed:.1} m/s: {found:.3?}");
        assert!((speed..1.12 * speed).contains(&found.speed) && found.tab < 0.6 && !found.short, "flaps {detent}, {speed:.1} m/s: {found:?}");
    }
}

/// With an aileron trim in the cockpit, the press sets it and the rudder's
/// trim too: the stick let go altogether, the wings stay level and the
/// aircraft goes into no dive. At climb power the speed goes on changing, and
/// with it what a propeller asks for: there the trims are right for a while.
#[test]
fn a_press_of_level_trim_holds_the_wings_too() {
    let fleet = AIRCRAFT.into_iter().filter(|id| aircraft(id).lateral_trim.aileron.is_some_and(|k| k.cockpit.is_some()));
    let cases: Vec<(&str, Press)> = fleet.flat_map(|id| PRESSES.iter().filter(|p| p.bank == 0.0).map(move |&press| (id, press))).collect();
    assert!(cases.len() >= 30, "{} cases", cases.len());
    let cases: Vec<_> = shards::mine(cases.len()).map(|n| cases[n]).collect();
    let failures = laps::parallel::map(&cases, |_, (id, press)| {
        let (heights, banks, outcome) = pressed(id, press, 0.0, false);
        let banks = banks.map(f64::to_degrees);
        let line = format!("{id}, {}, let go: {outcome:?}, bank {banks:.0?}, {}", press.name, heights.map(|[a, b]| format!("{a:+.0} {b:+.0} ft")).join(" | "));
        println!("{line}");
        let sunk = if outcome == Outcome::Sinks { SINK } else { DISTURBED };
        let for_long = if outcome == Outcome::Climbs { 1 } else { 3 };
        let good = (0..for_long).all(|n| banks[n] <= BANK[outcome as usize] && -heights[n][0] <= sunk[n]);
        (!good).then_some(line)
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The most bank, degrees, after a press that came out level, with power to
/// spare, or with too little.
const BANK: [f64; 3] = [8.0, 15.0, 8.0];

/// The most height, ft, that is lost or gained in 10, 30 and 60 s: where the
/// trim is level; where the bank is held, with less lift, or the nose was up
/// as the hand let go; the way that the power does not take the aircraft; and by
/// too little power.
const LEVEL: [f64; 3] = [70.0, 120.0, 140.0];
const DISTURBED: [f64; 3] = [145.0, 310.0, 310.0];
const OTHER_WAY: [f64; 3] = [100.0, 130.0, 130.0];
const SINK: [f64; 3] = [85.0, 720.0, 1350.0];

/// A press at almost the same speed and power gives almost the same trim.
#[test]
fn the_trim_does_not_jump_with_the_speed_or_the_power() {
    let fleet: Vec<&str> = shards::mine(3).map(|n| ["c172sp", "pc21", "b738"][n]).collect();
    let failures = laps::parallel::map(&fleet, |_, id| {
        let ac = aircraft(id);
        let at = sim::Geodetic { height: 1500.0, ..site().start() };
        let tab = |speed: f64, throttle: f64| {
            let controls = Controls { throttle, gear: 1.0, ..Controls::default() };
            let state = State::at(at, 0.5, speed * flight::stall_speed(&ac)).airborne(&ac, &controls);
            let mut solve = level_trim::within(&ac, &Earth::SMOOTH, &state, controls);
            while solve.outcome().is_none() {
                solve = level_trim::advance(&ac, &Earth::SMOOTH, &solve);
                assert!(solve.spent() <= 600, "{id}: a step of {} evaluations", solve.spent());
            }
            solve.outcome().flatten().unwrap_or_else(|| panic!("{id}: no trim at {speed} stall speeds, throttle {throttle}")).tab
        };
        // How much one step differs from the next: near the stall the tab goes
        // far with the speed, but evenly.
        // Where it comes to its stop, or off it, it goes on no further.
        let on = |a: f64, b: f64| (2.0 * b - a).clamp(-1.0, 1.0);
        let jumps = |tabs: Vec<f64>| tabs.windows(3).map(|w| (on(w[0], w[1]) - w[2]).abs().min((on(w[2], w[1]) - w[0]).abs())).fold(0.0, f64::max);
        let by_speed = [0.0, 0.3, 0.6].map(|throttle| jumps((0..60).map(|n| tab(1.3 + 0.02 * n as f64, throttle)).collect()));
        let by_power = [1.4, 1.8, 2.2].map(|speed| jumps((0..=50).map(|n| tab(speed, 0.02 * n as f64)).collect()));
        println!("{id}: by speed {by_speed:.4?}, by power {by_power:.4?}");
        by_speed.into_iter().chain(by_power).any(|jump| jump > 0.04).then(|| format!("{id}: by speed {by_speed:.4?}, by power {by_power:.4?}"))
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// What the Aircraft Actions list says of a press; on the ground nothing is set.
#[test]
fn the_list_says_how_it_came_out() {
    let (ac, site) = (aircraft("c172sp"), site());
    let world = World { aircraft: &ac, earth: &Earth::SMOOTH, site: &site };
    let said = |start: Flight| {
        let f = flight::apply(&ac, &Earth::SMOOTH, &site, &start, Command::LevelTrim);
        let f = pilot::wait(&world, f, 1.5);
        let row = session::actions::rows(&ac, &f).into_iter().find(|row| row.action == session::actions::Action::LevelTrim).expect("the row");
        (row.value, f.controls.trim)
    };
    let air = Flight::in_air(&ac, &Earth::SMOOTH, &site);
    let at = |throttle: f64| said(Flight { controls: Controls { throttle, ..air.controls }, ..air }).0;
    assert_eq!([at(1.0), at(0.0)], ["climbs", "sinks"]);
    let ground = Flight::on_runway(&ac, &Earth::SMOOTH, &site);
    assert_eq!(said(ground), ("unable".to_string(), ground.controls.trim));
}

/// The power of a speed in level flight has the propeller where its governor
/// puts it, also when a power tried before had the blades on their low stop:
/// a governor turns them up from the stop before the engine goes over its
/// speed.
#[test]
fn the_power_of_a_speed_keeps_the_governors_speed() {
    let at = sim::Geodetic { height: 900.0, ..site().start() };
    let governed: Vec<(&str, Aircraft)> = AIRCRAFT.iter().map(|&id| (id, aircraft(id))).filter(|(_, ac)| ac.rotor.governor.is_some()).collect();
    let cases: Vec<(&str, &Aircraft, f64, f64)> = governed
        .iter()
        .flat_map(|(id, ac)| ac.flap_positions().into_iter().flat_map(move |(_, flaps)| (0..8).map(move |i| (*id, ac, flaps, 1.2 + 0.1 * i as f64))))
        .collect();
    let cases: Vec<_> = shards::mine(cases.len()).map(|n| cases[n]).collect();
    let failures = laps::parallel::map(&cases, |_, &(id, ac, flaps, stalls)| {
        let earth = Earth::SMOOTH;
        let controls = Controls { throttle: 0.6, flaps, ..Controls::default() };
        let state = State::at(at, 0.5, stalls * flight::stall_speed(ac)).airborne(ac, &controls);
        let mut power = level_trim::power(ac, &earth, &state, controls);
        while power.outcome().is_none() {
            power = power.advance(ac, &earth);
        }
        let (throttle, _, flown) = power.outcome().unwrap()?;
        let over = flown.engine_speed / ac.rotor.governor.unwrap().set(throttle);
        let line = format!("{id}, flaps {flaps:.2}, {:.0} kt: throttle {throttle:.3}, {over:.4} of the governor's speed, blades {:.2} degrees", stalls * flight::stall_speed(ac) / 0.514444, flown.blade_pitch.to_degrees());
        println!("{line}");
        (over > 1.001).then_some(line)
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}
