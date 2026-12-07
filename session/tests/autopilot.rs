//! The autopilot, the wing leveller, flown end to end in each aircraft
//! through the page's own frame (`flight::tick`, 60 frames a second,
//! hands off) and engaged as a scripted sequence engages it, by the
//! command (`Command::ToggleAutopilot`, `flight::apply`): from cruise,
//! from an upset of 45 degrees of bank and 15 of pitch, from a slow
//! full-power climb, and in moderate turbulence. Each settles to the
//! wings within 2 degrees of level and the nose within 1.5 of the
//! horizon, at full throttle, never stalling and within its load
//! factor's limits; on the ground it cannot be engaged, and a pilot's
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
    /// Bank and pitch, deg, each frame.
    bank: Vec<f64>,
    pitch: Vec<f64>,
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
}

/// Engages it, then flies `seconds` hands off, in turbulence if asked.
fn run(ac: &Aircraft, f: Flight, seconds: f64, turbulent: bool) -> Run {
    let (keys, tracking) = (Keys::new(), Tracking::default());
    let mut f = flight::apply(ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot);
    assert!(f.autopilot.engaged, "engages in the air");
    let mut out = Run {
        bank: vec![],
        pitch: vec![],
        load: (f64::MAX, f64::MIN),
        roll_rate: 0.0,
        flow: 1.0,
        ball: 0.0,
        stalled: false,
        throttle: 1.0,
        engaged: true,
        gust: 0.0,
        speed: (f64::MAX, f64::MIN),
    };
    let mut gusts = 0.0;
    let frames = (seconds / FRAME).round() as usize;
    for i in 0..frames {
        let wind = if turbulent { gust(f.state.pos) } else { DVec3::ZERO };
        gusts += wind.length_squared();
        let earth = Earth { weather: Weather { wind, ..Weather::STANDARD }, ..Earth::SMOOTH };
        f = flight::tick(ac, &earth, &f, &Inputs::new(&keys, &tracking), FRAME);
        let t = sim::telemetry(ac, &earth, &f.state);
        let r = sim::rates(ac, &earth, &f.state, &f.controls);
        out.bank.push(t.roll.to_degrees());
        out.pitch.push(t.pitch.to_degrees());
        let n = r.load_factor();
        out.load = (out.load.0.min(n), out.load.1.max(n));
        out.roll_rate = out.roll_rate.max(f.state.omega.x.abs().to_degrees());
        out.flow = out.flow.min(t.attached);
        out.stalled |= t.stalled;
        out.throttle = out.throttle.min(f.controls.throttle);
        out.engaged &= f.autopilot.engaged;
        out.speed = (out.speed.0.min(t.ias / KNOT), out.speed.1.max(t.ias / KNOT));
        if i as f64 * FRAME > seconds / 2.0 {
            out.ball = out.ball.max((r.specific_force.y / 9.80665).abs());
        }
    }
    out.gust = (gusts / frames as f64 / 3.0).sqrt();
    out
}

/// When the bank had come within 2 degrees of level and the pitch
/// within 1.5 of the horizon, to stay there, s; None if it never did.
fn settled(run: &Run) -> Option<f64> {
    let outside = run.bank.iter().zip(&run.pitch).rposition(|(b, p)| b.abs() > 2.0 || p.abs() > 1.5);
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
}

fn cases() -> Vec<Case> {
    vec![
        Case { name: "172 cruise", aircraft: "c172sp", start: |ac| trimmed(ac, 5000.0, 105.0, 0.65), turbulent: false, within: 15.0 },
        Case { name: "172 upset 45 bank 15 pitch", aircraft: "c172sp", start: |ac| upset(ac, trimmed(ac, 5000.0, 105.0, 0.65), 45.0, 15.0), turbulent: false, within: 15.0 },
        Case { name: "172 upset 60 left, 10 down", aircraft: "c172sp", start: |ac| upset(ac, trimmed(ac, 5000.0, 105.0, 0.65), -60.0, -10.0), turbulent: false, within: 15.0 },
        Case { name: "172 slow climb, full power", aircraft: "c172sp", start: |ac| trimmed(ac, 3000.0, 62.0, 1.0), turbulent: false, within: 15.0 },
        Case { name: "172 turbulence", aircraft: "c172sp", start: |ac| trimmed(ac, 3000.0, 105.0, 0.65), turbulent: true, within: f64::INFINITY },
        Case { name: "PC-21 cruise", aircraft: "pc21", start: |ac| trimmed(ac, 10_000.0, 250.0, 0.6), turbulent: false, within: 15.0 },
        Case { name: "PC-21 upset 45 bank 15 pitch", aircraft: "pc21", start: |ac| upset(ac, trimmed(ac, 10_000.0, 250.0, 0.6), 45.0, 15.0), turbulent: false, within: 15.0 },
        Case { name: "PC-21 upset 60 left, 10 down", aircraft: "pc21", start: |ac| upset(ac, trimmed(ac, 10_000.0, 250.0, 0.6), -60.0, -10.0), turbulent: false, within: 15.0 },
        Case { name: "PC-21 slow climb, full power", aircraft: "pc21", start: |ac| trimmed(ac, 3000.0, 110.0, 1.0), turbulent: false, within: 15.0 },
        Case { name: "PC-21 turbulence", aircraft: "pc21", start: |ac| trimmed(ac, 3000.0, 250.0, 0.6), turbulent: true, within: f64::INFINITY },
    ]
}

/// Each case for 60 s. In turbulence the attitude is held to the same
/// band most of the time, and never far outside it.
#[test]
fn it_holds_the_wings_level_and_the_nose_on_the_horizon() {
    let cases = cases();
    let outcomes = laps::parallel::map_singly(&cases, |_, case| {
        let ac = aircraft(case.aircraft);
        let r = run(&ac, (case.start)(&ac), 60.0, case.turbulent);
        let settle = settled(&r);
        let tail = |v: &[f64]| v[v.len() / 4..].iter().fold(0.0f64, |m, x| m.max(x.abs()));
        let inside = r.bank.iter().zip(&r.pitch).skip(r.bank.len() / 4).filter(|(b, p)| b.abs() <= 2.0 && p.abs() <= 1.5).count() as f64
            / (r.bank.len() - r.bank.len() / 4) as f64;
        let report = format!(
            "{:<30} settled {:>5}  bank {:>4.1}°  pitch {:>4.1}°  in band {:>3.0}%  g {:.2}..{:.2}  roll rate {:>4.1}°/s  ball {:.3} g  flow {:.2}  IAS {:.0}..{:.0} kt  gust {:.1} m/s",
            case.name,
            settle.map_or("never".into(), |s| format!("{s:.1}s")),
            tail(&r.bank),
            tail(&r.pitch),
            inside * 100.0,
            r.load.0,
            r.load.1,
            r.roll_rate,
            r.ball,
            r.flow,
            r.speed.0,
            r.speed.1,
            r.gust,
        );
        let mut failures = vec![];
        if !r.engaged {
            failures.push("disconnected".to_string());
        }
        if r.stalled {
            failures.push("stalled".into());
        }
        if r.throttle < 1.0 {
            failures.push(format!("throttle {}", r.throttle));
        }
        // Gusts load the wing whatever it does: in turbulence the load
        // factor is the air's.
        if !case.turbulent && (r.load.0 < autopilot::LOAD_FACTOR.0 - 0.1 || r.load.1 > autopilot::LOAD_FACTOR.1 + 0.1) {
            failures.push(format!("load factor {:.2}..{:.2}", r.load.0, r.load.1));
        }
        if r.roll_rate > autopilot::ROLL_RATE.to_degrees() * 1.5 {
            failures.push(format!("roll rate {:.1}", r.roll_rate));
        }
        if case.turbulent {
            if !(1.0..4.0).contains(&r.gust) {
                failures.push(format!("the turbulence is not moderate: {:.1} m/s", r.gust));
            }
            if inside < 0.8 || tail(&r.bank) > 8.0 || tail(&r.pitch) > 5.0 {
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
        assert_eq!(f.controls.throttle, 1.0, "{id}: full throttle");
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

    // The throttle stays where it was held, full, on each device.
    assert_eq!(f.controls.throttle, 1.0);
    let mut tracking = Tracking::default();
    let mut f = start(&mut tracking);
    f = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, Command::SetThrottle(0.3));
    f = frame(&ac, f, &mut tracking, &none, pad(&[], &[]));
    assert!(f.autopilot.engaged && f.controls.throttle == 1.0, "the throttle is held");
}
