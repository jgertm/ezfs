//! The autopilot, the wing leveller, flown end to end in each aircraft
//! through the page's own frame (`flight::tick`, 60 frames a second,
//! hands off) and engaged as a scripted sequence engages it, by the
//! command (`Command::ToggleAutopilot`, `flight::apply`): from cruise,
//! from upsets, from a slow full-power climb, in a crosswind and in
//! moderate turbulence, for five minutes. Each settles to the wings
//! within 2 degrees of level and the vertical speed within 100 ft a
//! minute of nothing, takes the altitude there and holds it within
//! 50 ft, at the pilot's throttle, under its never-exceed speed, never stalling
//! and within its load factor's limits; on the ground it cannot be
//! engaged, and a pilot's
//! input on the stick or the trim disconnects it. The long and the short
//! press of the Actions button are flown through the pad's path.
use glam::{DQuat, DVec3, EulerRot};
use input::{Command, Inputs, Keys, Pad, Saved, Tracking};
use session::autopilot;
use session::flight::{self, Flight};
use sim::atmosphere::Weather;
use sim::{Aircraft, Earth, State};

const FRAME: f64 = 1.0 / 60.0;
const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> session::airport::Site {
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    airport.site("31").unwrap()
}

/// Trimmed at `knots` true airspeed and `feet`, at `throttle`, climbing
/// or descending as that power does at that speed; the pilot's forces
/// those of the trim.
fn trimmed(ac: &Aircraft, feet: f64, knots: f64, throttle: f64) -> Flight {
    let p = flightlab::trim::Problem::at_throttle(feet * FOOT, knots * KNOT, throttle);
    let t = flightlab::trim::trim(ac, &Earth::SMOOTH, &p);
    assert!(t.converged, "no trim at {knots} kt, {feet} ft, throttle {throttle}");
    Flight { state: t.state, controls: flightlab::measure::forces(ac, &t), ..Flight::in_air(ac, &Earth::SMOOTH, &site()) }
}

/// The same flight turned to `bank` and `pitch`, degrees, its velocity
/// turned with it, and not rotating.
fn upset(ac: &Aircraft, f: Flight, bank: f64, pitch: f64) -> Flight {
    let t = sim::telemetry(ac, &Earth::SMOOTH, &f.state);
    let ned = sim::geodesy::ned_frame(t.lat, t.lon);
    let att = ned * DQuat::from_euler(EulerRot::ZYX, t.heading, pitch.to_radians(), bank.to_radians());
    // The air meets it as it met it trimmed: the same angle of attack.
    let body = f.state.att.conjugate() * f.state.vel;
    Flight { state: State { att, vel: att * body, omega: DVec3::ZERO, ..f.state }, ..f }
}

/// Moderate turbulence: the air's velocity about the mean wind, a
/// field of place frozen in the air (`noise::TURBULENCE`), gradient
/// noise of three octaves on cells of 150 m, a component a field. Its
/// strength is measured where the aircraft flies (`Run::gust`).
fn gust(at: DVec3) -> DVec3 {
    let key = noise::TURBULENCE.key();
    let one = |k: u32| 12.0 * noise::fractal(noise::gradient, key.octave(100 + k), noise::Point::new(noise::volume(at, 150.0)), 3, 0.5);
    DVec3::new(one(0), one(1), one(2))
}

struct Run {
    /// Bank, deg, and vertical speed, ft/min, each frame.
    bank: Vec<f64>,
    climb: Vec<f64>,
    /// When it took the altitude, s, and the most it was below and above
    /// it after, ft.
    captured: Option<f64>,
    error: (f64, f64),
    /// At the end: pitch attitude, deg; indicated airspeed, kt.
    pitch: f64,
    ias: f64,
    /// Extremes over the run: load factor, roll rate (deg/s), the main
    /// wing's attached fraction; and the most lateral specific force
    /// after settling, g.
    load: (f64, f64),
    roll_rate: f64,
    flow: f64,
    ball: f64,
    stalled: bool,
    throttle: f64,
    engaged: bool,
    gust: f64,
    speed: (f64, f64),
    /// The trims, pitch, aileron and rudder, when it engaged and as it
    /// was disconnected, of their travel; and the forces it held then.
    trims: ([f64; 3], [f64; 3]),
    held: [f64; 3],
    /// Over the 20 s flown hands off after it was disconnected: the most
    /// bank, deg, and how far the heading went, deg.
    after_bank: f64,
    after_heading: f64,
    /// The same, of the aircraft trimmed level by the solver at the speed
    /// it was disconnected at, without it: the airframe's own.
    own: (f64, f64),
    /// What the Actions list showed of the aileron and rudder trims, as
    /// it engaged and as it was disconnected.
    rows: (Vec<String>, Vec<String>),
}

/// What the Actions list shows on the aileron and rudder trims' rows.
fn trim_rows(ac: &Aircraft, f: &Flight) -> Vec<String> {
    use session::actions::Action;
    session::actions::rows(ac, f).into_iter().filter(|r| matches!(r.action, Action::RollTrim | Action::YawTrim)).map(|r| r.value).collect()
}

fn trims(c: &sim::Controls) -> [f64; 3] {
    [c.trim, c.roll_trim, c.yaw_trim]
}

/// Engages it, then flies `seconds` hands off, in turbulence if asked.
/// Then disconnects it and flies 20 s hands off. `crosswind`: a steady
/// wind from the left of the heading, m/s.
fn run(ac: &Aircraft, f: Flight, seconds: f64, turbulent: bool, crosswind: f64) -> Run {
    let (keys, tracking) = (Keys::new(), Tracking::default());
    let mut f = flight::apply(ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot);
    let at_start = (trims(&f.controls), trim_rows(ac, &f));
    let heading = sim::telemetry(ac, &Earth::SMOOTH, &f.state).heading;
    let steady = Weather::wind_from(heading - std::f64::consts::FRAC_PI_2, crosswind);
    assert!(f.autopilot.engaged, "engages in the air");
    let mut out = Run {
        bank: vec![],
        climb: vec![],
        captured: None,
        error: (0.0, 0.0),
        pitch: 0.0,
        ias: 0.0,
        load: (f64::MAX, f64::MIN),
        roll_rate: 0.0,
        flow: 1.0,
        ball: 0.0,
        stalled: false,
        throttle: f.controls.throttle,
        engaged: true,
        gust: 0.0,
        speed: (f64::MAX, f64::MIN),
        trims: ([0.0; 3], [0.0; 3]),
        held: [0.0; 3],
        after_bank: 0.0,
        after_heading: 0.0,
        own: (0.0, 0.0),
        rows: (vec![], vec![]),
    };
    let mut gusts = 0.0;
    let frames = (seconds / FRAME).round() as usize;
    for i in 0..frames {
        let wind = steady + if turbulent { gust(f.state.pos) } else { DVec3::ZERO };
        gusts += wind.length_squared();
        let earth = Earth { weather: Weather { wind, ..Weather::STANDARD }, ..Earth::SMOOTH };
        f = flight::tick(ac, &earth, &f, &Inputs::new(&keys, &tracking), FRAME);
        let t = sim::telemetry(ac, &earth, &f.state);
        let r = sim::rates(ac, &earth, &f.state, &f.controls);
        out.bank.push(t.roll.to_degrees());
        out.climb.push(t.vertical_speed / FOOT * 60.0);
        if let Some(h) = f.autopilot.altitude {
            out.captured.get_or_insert(i as f64 * FRAME);
            let e = (t.altitude - h) / FOOT;
            out.error = (out.error.0.min(e), out.error.1.max(e));
        }
        out.pitch = t.pitch.to_degrees();
        out.ias = t.ias / KNOT;
        let n = r.load_factor();
        out.load = (out.load.0.min(n), out.load.1.max(n));
        out.roll_rate = out.roll_rate.max(f.state.omega.x.abs().to_degrees());
        out.flow = out.flow.min(t.attached);
        out.stalled |= t.stalled;
        if f.controls.throttle != out.throttle {
            out.throttle = f64::NAN;
        }
        out.engaged &= f.autopilot.engaged;
        out.speed = (out.speed.0.min(t.ias / KNOT), out.speed.1.max(t.ias / KNOT));
        if i as f64 * FRAME > seconds / 2.0 {
            out.ball = out.ball.max((r.specific_force.y / 9.80665).abs());
        }
    }
    out.gust = (gusts / frames as f64 / 3.0).sqrt();
    out.held = f.autopilot.force;
    out.trims = (at_start.0, trims(&f.controls));
    out.rows = (at_start.1, trim_rows(ac, &f));
    // Disconnected, and flown hands off; and the same aircraft trimmed
    // level where it was by the solver, without it, flown the same.
    f = flight::apply(ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot);
    assert!(!f.autopilot.engaged);
    let t = sim::telemetry(ac, &Earth::SMOOTH, &f.state);
    let own = flightlab::trim::trim(ac, &Earth::SMOOTH, &flightlab::trim::Problem::level(t.altitude, t.tas));
    assert!(own.converged, "no level trim at {:.0} kt", t.tas / KNOT);
    let own = Flight { state: own.state, controls: flightlab::measure::forces(ac, &own), ..Flight::in_air(ac, &Earth::SMOOTH, &site()) };
    (out.after_bank, out.after_heading) = hands_off(ac, f, steady, turbulent);
    out.own = hands_off(ac, own, steady, turbulent);
    out
}

/// The most bank and heading change, deg, over 20 s hands off.
fn hands_off(ac: &Aircraft, mut f: Flight, steady: DVec3, turbulent: bool) -> (f64, f64) {
    let (keys, tracking) = (Keys::new(), Tracking::default());
    let from = sim::telemetry(ac, &Earth::SMOOTH, &f.state).heading;
    (0..(20.0 / FRAME).round() as usize).fold((0.0f64, 0.0f64), |(bank, heading), _| {
        let wind = steady + if turbulent { gust(f.state.pos) } else { DVec3::ZERO };
        let earth = Earth { weather: Weather { wind, ..Weather::STANDARD }, ..Earth::SMOOTH };
        f = flight::tick(ac, &earth, &f, &Inputs::new(&keys, &tracking), FRAME);
        let t = sim::telemetry(ac, &earth, &f.state);
        let turned = (t.heading - from + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        (bank.max(t.roll.to_degrees().abs()), heading.max(turned.to_degrees().abs()))
    })
}

/// When the bank had come within 2 degrees of level and the vertical
/// speed within 100 ft a minute of nothing, to stay there, s; None if it
/// never did.
fn settled(run: &Run) -> Option<f64> {
    let outside = run.bank.iter().zip(&run.climb).rposition(|(b, c)| b.abs() > 2.0 || c.abs() > 100.0);
    match outside {
        None => Some(0.0),
        Some(i) if i + 1 < run.bank.len() => Some((i + 1) as f64 * FRAME),
        Some(_) => None,
    }
}

struct Case {
    name: &'static str,
    aircraft: &'static str,
    start: fn(&Aircraft) -> Flight,
    turbulent: bool,
    /// The most time it may take to settle, s.
    within: f64,
    /// A steady wind from the left, m/s.
    crosswind: f64,
}

fn cases() -> Vec<Case> {
    vec![
        Case { name: "172 cruise", aircraft: "c172sp", start: |ac| trimmed(ac, 5000.0, 105.0, 0.65), turbulent: false, within: 15.0, crosswind: 0.0 },
        Case { name: "172 upset 45 bank 15 pitch", aircraft: "c172sp", start: |ac| upset(ac, trimmed(ac, 5000.0, 105.0, 0.65), 45.0, 15.0), turbulent: false, within: 15.0, crosswind: 0.0 },
        Case { name: "172 upset 60 left, 10 down", aircraft: "c172sp", start: |ac| upset(ac, trimmed(ac, 5000.0, 105.0, 0.65), -60.0, -10.0), turbulent: false, within: 15.0, crosswind: 0.0 },
        Case { name: "172 slow climb, full power", aircraft: "c172sp", start: |ac| trimmed(ac, 3000.0, 62.0, 1.0), turbulent: false, within: 15.0, crosswind: 0.0 },
        Case { name: "172 turbulence", aircraft: "c172sp", start: |ac| trimmed(ac, 3000.0, 105.0, 0.65), turbulent: true, within: f64::INFINITY, crosswind: 0.0 },
        Case { name: "PC-21 cruise", aircraft: "pc21", start: |ac| trimmed(ac, 10_000.0, 250.0, 0.6), turbulent: false, within: 15.0, crosswind: 0.0 },
        Case { name: "PC-21 upset 45 bank 15 pitch", aircraft: "pc21", start: |ac| upset(ac, trimmed(ac, 10_000.0, 250.0, 0.6), 45.0, 15.0), turbulent: false, within: 15.0, crosswind: 0.0 },
        Case { name: "PC-21 upset 60 left, 10 down", aircraft: "pc21", start: |ac| upset(ac, trimmed(ac, 10_000.0, 250.0, 0.6), -60.0, -10.0), turbulent: false, within: 15.0, crosswind: 0.0 },
        Case { name: "PC-21 slow climb, full power", aircraft: "pc21", start: |ac| trimmed(ac, 3000.0, 110.0, 1.0), turbulent: false, within: 15.0, crosswind: 0.0 },
        Case { name: "PC-21 crosswind 30 kt", aircraft: "pc21", start: |ac| trimmed(ac, 3000.0, 250.0, 0.6), turbulent: false, within: 15.0, crosswind: 15.4 },
        Case { name: "172 crosswind 20 kt", aircraft: "c172sp", start: |ac| trimmed(ac, 3000.0, 105.0, 0.65), turbulent: false, within: 15.0, crosswind: 10.3 },
        Case { name: "PC-21 turbulence", aircraft: "pc21", start: |ac| trimmed(ac, 3000.0, 250.0, 0.6), turbulent: true, within: f64::INFINITY, crosswind: 0.0 },
    ]
}

/// The most bank and heading change over 20 s hands off after it is
/// disconnected, deg, in still air, beyond the airframe's own (`Run::own`):
/// the aircraft trimmed level by the solver at that speed and power, and
/// flown the same. The 172S has no aileron or rudder trim, and slow, at
/// part throttle, it rolls hands off by itself. With those trims (the
/// PC-21) the aircraft is in trim. Without them the forces it held go.
const AFTER: [(f64, f64); 2] = [(3.0, 3.0), (8.0, 12.0)];

/// The altitude it holds after it takes it, ft either way: in still
/// air, and in moderate turbulence.
const ALTITUDE: f64 = 50.0;
const TURBULENT_ALTITUDE: f64 = 150.0;

/// The never-exceed speeds, KEAS (the model's indicated airspeed is
/// the equivalent airspeed): the 172S's Vne, 163 KIAS (POH 2-4), and the
/// PC-21's Vmo, 370 KEAS (TCDS 2), as `assets/aircraft/*/airframe.toml`
/// give them.
fn never_exceed(id: &str) -> f64 {
    if id == "pc21" { 370.0 } else { 163.0 }
}

/// Each case for five minutes, then 20 s hands off. In turbulence the
/// bank is held to the same band most of the time, and never far
/// outside it.
#[test]
fn it_holds_the_wings_level_and_the_altitude() {
    let cases = cases();
    let outcomes = laps::parallel::map_singly(&cases, |_, case| {
        let ac = aircraft(case.aircraft);
        let r = run(&ac, (case.start)(&ac), 300.0, case.turbulent, case.crosswind);
        let settle = settled(&r);
        let tail = |v: &[f64]| v[v.len() / 4..].iter().fold(0.0f64, |m, x| m.max(x.abs()));
        let inside = r.bank.iter().skip(r.bank.len() / 4).filter(|b| b.abs() <= 2.0).count() as f64 / (r.bank.len() - r.bank.len() / 4) as f64;
        let report = format!(
            "{:<30} settled {:>5}  captured {:>5}  altitude {:+.0}..{:+.0} ft  end: pitch {:+.1}°, IAS {:.0} kt  bank {:>4.1}°  in band {:>3.0}%  g {:.2}..{:.2}  roll rate {:>4.1}°/s  ball {:.3} g  flow {:.2}",
            case.name,
            settle.map_or("never".into(), |s| format!("{s:.1}s")),
            r.captured.map_or("never".into(), |s| format!("{s:.1}s")),
            r.error.0,
            r.error.1,
            r.pitch,
            r.ias,
            tail(&r.bank),
            inside * 100.0,
            r.load.0,
            r.load.1,
            r.roll_rate,
            r.ball,
            r.flow,
        ) + &format!(
            "\n{:<30} IAS {:.0}..{:.0} kt  gust {:.1} m/s  held {:+.3} {:+.3} {:+.3}  trims {:+.3} {:+.3} {:+.3} -> {:+.3} {:+.3} {:+.3}  list {:?} -> {:?}  20 s hands off: bank {:.1}°, heading {:.1}° (own {:.1}°, {:.1}°)",
            "",
            r.speed.0,
            r.speed.1,
            r.gust,
            r.held[0], r.held[1], r.held[2],
            r.trims.0[0], r.trims.0[1], r.trims.0[2],
            r.trims.1[0], r.trims.1[1], r.trims.1[2],
            r.rows.0, r.rows.1,
            r.after_bank, r.after_heading,
            r.own.0, r.own.1,
        );
        let mut failures = vec![];
        if !r.engaged {
            failures.push("disconnected".to_string());
        }
        if r.stalled {
            failures.push("stalled".into());
        }
        if r.throttle.is_nan() {
            failures.push("the throttle moved".into());
        }
        // Gusts load the wing whatever it does: in turbulence the load
        // factor is the air's.
        if !case.turbulent && (r.load.0 < autopilot::LOAD_FACTOR.0 - 0.1 || r.load.1 > autopilot::LOAD_FACTOR.1 + 0.1) {
            failures.push(format!("load factor {:.2}..{:.2}", r.load.0, r.load.1));
        }
        let band = if case.turbulent { TURBULENT_ALTITUDE } else { ALTITUDE };
        if r.captured.is_none() || r.error.0 < -band || r.error.1 > band {
            failures.push(format!("altitude {:+.0}..{:+.0} ft, captured at {:?}", r.error.0, r.error.1, r.captured));
        }
        if r.speed.1 > never_exceed(case.aircraft) {
            failures.push(format!("{:.0} kt, over its never-exceed speed", r.speed.1));
        }
        if r.roll_rate > autopilot::ROLL_RATE.to_degrees() * 1.5 {
            failures.push(format!("roll rate {:.1}", r.roll_rate));
        }
        if r.trims.1.iter().any(|t| t.abs() >= 1.0) {
            failures.push(format!("a trim at its stop: {:?}", r.trims.1));
        }
        // With a trim on each axis (the PC-21) it hands over an aircraft
        // in trim: the forces run off and it holds its bank and heading
        // hands off. Without aileron and rudder trims (the 172S) it holds
        // those forces, and the aircraft rolls when they go.
        let lateral = ac.lateral_trim.aileron.is_some_and(|t| t.cockpit.is_some());
        let (bank, heading) = AFTER[if lateral { 0 } else { 1 }];
        if !case.turbulent && (r.after_bank > r.own.0 + bank || r.after_heading > r.own.1 + heading) {
            failures.push(format!("drifts hands off: bank {:.1}, heading {:.1}, its own {:.1}, {:.1}", r.after_bank, r.after_heading, r.own.0, r.own.1));
        }
        // What it holds by force at the end is what it has no trim for.
        let untrimmed = if lateral { [true; 3] } else { [true, false, false] };
        if !case.turbulent && r.held.iter().zip(untrimmed).any(|(h, t)| t && h.abs() > 0.01) {
            failures.push(format!("forces still held at the end: {:?}", r.held));
        }
        if lateral && r.rows.0 == r.rows.1 {
            failures.push("the list's trims did not move".into());
        }
        if case.turbulent {
            if !(1.0..4.0).contains(&r.gust) {
                failures.push(format!("the turbulence is not moderate: {:.1} m/s", r.gust));
            }
            if inside < 0.8 || tail(&r.bank) > 8.0 {
                failures.push("does not hold in turbulence".into());
            }
        } else {
            if settle.is_none_or(|s| s > case.within) {
                failures.push(format!("settles in {settle:?}"));
            }
            if r.ball > 0.03 {
                failures.push(format!("the ball is out: {:.3} g", r.ball));
            }
        }
        (report, failures)
    });
    let mut failed = vec![];
    for (case, (report, failures)) in cases.iter().zip(outcomes) {
        println!("{report}");
        failed.extend(failures.into_iter().map(|f| format!("{}: {f}", case.name)));
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Above its ceiling, where full power cannot hold level flight (the
/// 172S's published service ceiling is 14,000 ft): it holds the nose
/// above the stall margin and sinks, and shows amber while it does,
/// engaged, never stalling, never at its `FAIL` flow.
#[test]
fn where_full_power_cannot_hold_the_altitude_it_sinks_above_the_stall() {
    let ac = aircraft("c172sp");
    let f = trimmed(&ac, 18_000.0, 75.0, 1.0);
    let (keys, tracking) = (Keys::new(), Tracking::default());
    let mut f = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot);
    let (mut least, mut amber, mut climb) = (1.0f64, 0, 0.0);
    let frames = (120.0 / FRAME).round() as usize;
    for _ in 0..frames {
        f = flight::tick(&ac, &Earth::SMOOTH, &f, &Inputs::new(&keys, &tracking), FRAME);
        let t = sim::telemetry(&ac, &Earth::SMOOTH, &f.state);
        assert!(f.autopilot.engaged && !t.stalled, "disconnected or stalled");
        least = least.min(t.attached);
        amber += f.autopilot.amber(f.state.time) as usize;
        climb = t.vertical_speed / FOOT * 60.0;
    }
    println!("above the ceiling: least flow {least:.2}, amber {:.0}% of the time, {climb:+.0} ft/min at the end", 100.0 * amber as f64 / frames as f64);
    assert!(least > autopilot::FAIL, "the flow went to {least:.2}");
    assert!(amber > frames / 2, "amber for only {amber} of {frames} frames");
    assert!(climb < 0.0, "it holds its height at 18,000 ft: {climb:+.0} ft/min");
}

#[test]
fn it_cannot_be_engaged_on_the_ground() {
    for id in ["c172sp", "pc21"] {
        let ac = aircraft(id);
        let f = Flight::on_runway(&ac, &Earth::SMOOTH, &site());
        let f = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot);
        assert!(!f.autopilot.engaged, "{id}: engaged on the ground");
        assert!(f.autopilot.amber(f.state.time), "{id}: refused without a word");
        assert!(!f.autopilot.amber(f.state.time + autopilot::ALERT));
    }
}

fn pad(buttons: &[usize], axes: &[(usize, f64)]) -> Pad {
    let mut p = Pad { mapping: "standard".into(), buttons: vec![0.0; 17], axes: vec![0.0; 4], ..Default::default() };
    for &b in buttons {
        p.buttons[b] = 1.0;
    }
    for &(a, v) in axes {
        p.axes[a] = v;
    }
    p
}

/// A frame as the page has it: the pad polled, its commands obeyed,
/// the flight ticked.
fn frame(ac: &Aircraft, f: Flight, tracking: &mut Tracking, keys: &Keys, p: Pad) -> Flight {
    let (next, commands) = input::gamepad::poll(tracking, &[p], &Saved::new());
    let f = commands.into_iter().filter(|&c| !f.captures(c)).fold(f, |f, c| flight::apply(ac, &Earth::SMOOTH, &site(), &f, c));
    let f = flight::tick(ac, &Earth::SMOOTH, &f, &Inputs::new(keys, &next), FRAME);
    *tracking = next;
    f
}

/// The Actions button: a tap opens the list as it comes up; held half a
/// second it engages the autopilot instead, the list never opening on
/// the way; held again it disconnects. The list's row does the same.
#[test]
fn a_long_press_of_the_actions_button_toggles_it_and_a_short_one_opens_the_list() {
    for id in ["c172sp", "pc21"] {
        let ac = aircraft(id);
        let keys = Keys::new();
        let mut f = trimmed(&ac, 5000.0, if id == "pc21" { 200.0 } else { 100.0 }, 0.6);
        let mut tracking = Tracking::default();
        f = frame(&ac, f, &mut tracking, &keys, pad(&[], &[]));
        // A tap, of five frames.
        for _ in 0..5 {
            f = frame(&ac, f, &mut tracking, &keys, pad(&[2], &[]));
            assert!(!f.actions.open, "{id}: opens before the button comes up");
        }
        f = frame(&ac, f, &mut tracking, &keys, pad(&[], &[]));
        assert!(f.actions.open && !f.autopilot.engaged, "{id}: a tap opens the list");
        // A tap closes it.
        f = frame(&ac, f, &mut tracking, &keys, pad(&[2], &[]));
        f = frame(&ac, f, &mut tracking, &keys, pad(&[], &[]));
        assert!(!f.actions.open, "{id}: a tap closes the list");
        // Held: at half a second it engages; the list stays shut
        // throughout and after.
        let mut when = None;
        for i in 0..60 {
            f = frame(&ac, f, &mut tracking, &keys, pad(&[2], &[]));
            assert!(!f.actions.open);
            if f.autopilot.engaged && when.is_none() {
                when = Some((i + 1) as f64 * FRAME);
            }
        }
        f = frame(&ac, f, &mut tracking, &keys, pad(&[], &[]));
        assert!(!f.actions.open && f.autopilot.engaged, "{id}: the long press opened the list");
        let when = when.expect("engaged");
        assert!((when - input::press::LONG).abs() <= 1.5 * FRAME, "{id}: engaged after {when} s");
        assert_eq!(f.controls.throttle, 0.6, "{id}: the throttle stays where the pilot set it");
        // With the list open, a long press toggles it and leaves the list.
        f = frame(&ac, f, &mut tracking, &keys, pad(&[2], &[]));
        f = frame(&ac, f, &mut tracking, &keys, pad(&[], &[]));
        assert!(f.actions.open);
        for _ in 0..40 {
            f = frame(&ac, f, &mut tracking, &keys, pad(&[2], &[]));
        }
        f = frame(&ac, f, &mut tracking, &keys, pad(&[], &[]));
        assert!(f.actions.open && !f.autopilot.engaged, "{id}: a long press with the list open");
        assert!(f.autopilot.amber(f.state.time), "{id}: amber as it disconnects");
        // The list's row engages it, and A on it again disconnects.
        let row = session::actions::Action::Autopilot;
        assert!(session::actions::rows(&ac, &f).iter().any(|r| r.action == row && r.value == "off"));
        session::actions::change(&ac, &mut f, row, 0);
        f = frame(&ac, f, &mut tracking, &keys, pad(&[], &[]));
        assert!(f.autopilot.engaged, "{id}: the row engages it");
        assert!(session::actions::rows(&ac, &f).iter().any(|r| r.action == row && r.value == "on"));
        session::actions::change(&ac, &mut f, row, 1);
        f = frame(&ac, f, &mut tracking, &keys, pad(&[], &[]));
        assert!(f.autopilot.engaged, "{id}: right on the row keeps it on");
        session::actions::change(&ac, &mut f, row, 0);
        f = frame(&ac, f, &mut tracking, &keys, pad(&[], &[]));
        assert!(!f.autopilot.engaged, "{id}: the row disconnects it");
        // The key toggles it at once.
        let f = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, input::key_command("Backslash", "\\").expect("a key"));
        assert!(f.autopilot.engaged, "{id}: the key engages it");
    }
}

/// A pilot's input disconnects it: the stick beyond its deadzone, a
/// key, the trim; within the deadzone and the 7-degree snap to an axis
/// nothing does.
#[test]
fn the_pilot_s_input_disconnects_it() {
    let ac = aircraft("c172sp");
    let start = |tracking: &mut Tracking| {
        let mut f = trimmed(&ac, 5000.0, 100.0, 0.6);
        f = frame(&ac, f, tracking, &Keys::new(), pad(&[], &[]));
        flight::apply(&ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot)
    };
    let none = Keys::new();
    // A thumb resting within the deadzone, and pulling straight back
    // with a sideways wander inside the snap: no roll, so the pull alone
    // counts. Within the deadzone, nothing.
    let mut tracking = Tracking::default();
    let mut f = start(&mut tracking);
    for _ in 0..120 {
        f = frame(&ac, f, &mut tracking, &none, pad(&[], &[(0, 0.05), (1, 0.08)]));
    }
    assert!(f.autopilot.engaged, "the deadzone disconnected it");
    // Past it, it disconnects at once.
    f = frame(&ac, f, &mut tracking, &none, pad(&[], &[(0, 0.3)]));
    assert!(!f.autopilot.engaged, "a roll input past the deadzone");
    assert!(f.autopilot.amber(f.state.time));

    let mut tracking = Tracking::default();
    let mut f = start(&mut tracking);
    f = frame(&ac, f, &mut tracking, &["KeyW".to_string()].into_iter().collect(), pad(&[], &[]));
    assert!(!f.autopilot.engaged, "a pitch key");

    let mut tracking = Tracking::default();
    let mut f = start(&mut tracking);
    f = frame(&ac, f, &mut tracking, &none, pad(&[13], &[]));
    assert!(!f.autopilot.engaged, "the pilot's trim");

    // Engaging it leaves the throttle where the pilot set it, and the
    // pilot moves it while it flies without a disconnect.
    let mut tracking = Tracking::default();
    let mut f = start(&mut tracking);
    assert_eq!(f.controls.throttle, 0.6, "engaging it moved the throttle");
    f = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, Command::SetThrottle(0.3));
    f = frame(&ac, f, &mut tracking, &none, pad(&[], &[]));
    assert!(f.autopilot.engaged && f.controls.throttle == 0.3, "the pilot's throttle");
}

