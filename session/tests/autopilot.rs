//! The autopilot, the wing leveller, flown end to end in each aircraft
//! through the page's own frame (`flight::tick`, 60 frames a second,
//! hands off) and engaged as a scripted sequence engages it, by the
//! command (`Command::ToggleAutopilot`, `flight::apply`): each aircraft
//! at a low and a high speed, from level flight, a climb, a descent, a
//! turn and a steep descending turn, from upsets, through an updraft,
//! in a crosswind and in moderate turbulence, for five minutes. It
//! holds the altitude at which it is level: each comes to the wings
//! within 2 degrees of level, the vertical speed within 100 ft a minute
//! of nothing and the altitude within 50 ft of that one, in a stated
//! time and at a stated distance from where it engaged, and stays there, at the pilot's
//! throttle, under its never-exceed speed, never stalling and within
//! its load factor's limits. On the ground it cannot be engaged, and a pilot's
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

/// Level at `knots` true airspeed and `feet`.
fn level(ac: &Aircraft, feet: f64, knots: f64) -> Flight {
    let t = flightlab::trim::trim(ac, &Earth::SMOOTH, &flightlab::trim::Problem::level(feet * FOOT, knots * KNOT));
    assert!(t.converged, "no level trim at {knots} kt, {feet} ft");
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

/// As `upset`, and turning at the rate of a coordinated turn at that
/// bank.
fn turning(ac: &Aircraft, f: Flight, bank: f64, pitch: f64) -> Flight {
    let f = upset(ac, f, bank, pitch);
    let t = sim::telemetry(ac, &Earth::SMOOTH, &f.state);
    let ned = sim::geodesy::ned_frame(t.lat, t.lon);
    let rate = 9.80665 * bank.to_radians().tan() / f.state.vel.length();
    let omega = f.state.att.conjugate() * (ned * DVec3::new(0.0, 0.0, rate));
    Flight { state: State { omega, ..f.state }, ..f }
}

/// An updraft a minute after it engages, a disturbance once it holds
/// the altitude: from 60 to 65 s, of 8 m/s at most, the "one minus
/// cosine" shape of a discrete gust (EASA CS-25.341(a)).
const UPDRAFT: (f64, f64, f64) = (60.0, 65.0, 8.0);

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
    /// Bank, deg, vertical speed, ft/min, and the altitude from the one
    /// it holds at the end, ft, each frame.
    bank: Vec<f64>,
    climb: Vec<f64>,
    error: Vec<f64>,
    /// Whether the altitude it holds was the altimeter's as it engaged.
    target: bool,
    /// The load factor's extremes while steady, g.
    steady_load: (f64, f64),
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
fn run(ac: &Aircraft, f: Flight, seconds: f64, turbulent: bool, crosswind: f64, updraft: bool) -> Run {
    let (keys, tracking) = (Keys::new(), Tracking::default());
    let engaged_at = sim::telemetry(ac, &Earth::SMOOTH, &f.state).altitude;
    let mut f = flight::apply(ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot);
    let engaged = f.autopilot.altitude.expect("an altitude at engagement");
    let at_start = (trims(&f.controls), trim_rows(ac, &f));
    let heading = sim::telemetry(ac, &Earth::SMOOTH, &f.state).heading;
    let steady = Weather::wind_from(heading - std::f64::consts::FRAC_PI_2, crosswind);
    assert!(f.autopilot.engaged, "engages in the air");
    let mut out = Run {
        bank: vec![],
        climb: vec![],
        error: vec![],
        target: (engaged - engaged_at).abs() < 0.01,
        steady_load: (f64::MAX, f64::MIN),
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
        let time = i as f64 * FRAME;
        // The wind is north, east and down: an updraft is up.
        let up = if updraft && (UPDRAFT.0..UPDRAFT.1).contains(&time) {
            let phase = std::f64::consts::TAU * (time - UPDRAFT.0) / (UPDRAFT.1 - UPDRAFT.0);
            DVec3::new(0.0, 0.0, -UPDRAFT.2 * 0.5 * (1.0 - phase.cos()))
        } else {
            DVec3::ZERO
        };
        let wind = steady + up + if turbulent { gust(f.state.pos) } else { DVec3::ZERO };
        gusts += wind.length_squared();
        let earth = Earth { weather: Weather { wind, ..Weather::STANDARD }, ..Earth::SMOOTH };
        f = flight::tick(ac, &earth, &f, &Inputs::new(&keys, &tracking), FRAME);
        let t = sim::telemetry(ac, &earth, &f.state);
        let r = sim::rates(ac, &earth, &f.state, &f.controls);
        out.bank.push(t.roll.to_degrees());
        out.climb.push(t.vertical_speed / FOOT * 60.0);
        out.error.push(t.altitude / FOOT);
        out.pitch = t.pitch.to_degrees();
        out.ias = t.ias / KNOT;
        let n = r.load_factor();
        out.load = (out.load.0.min(n), out.load.1.max(n));
        if f.autopilot.steady {
            out.steady_load = (out.steady_load.0.min(n), out.steady_load.1.max(n));
        }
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
    let target = f.autopilot.altitude.expect("the altitude it holds") / FOOT;
    out.error.iter_mut().for_each(|e| *e -= target);
    out.gust = (gusts / frames as f64 / 3.0).sqrt();
    out.held = f.autopilot.force;
    out.trims = (at_start.0, trims(&f.controls));
    out.rows = (at_start.1, trim_rows(ac, &f));
    // Disconnected, and flown hands off; and the same aircraft trimmed
    // level by the solver where it was, at its speed, without it, flown
    // the same.
    f = flight::apply(ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot);
    assert!(!f.autopilot.engaged);
    let t = sim::telemetry(ac, &Earth::SMOOTH, &f.state);
    // The solver's usual guess first, then one from where it flies,
    // then with the stick held at its trim: the PC-21's slow trims need
    // the later ones.
    let level = flightlab::trim::Problem { used: f.state.used, ..flightlab::trim::Problem::level(t.altitude, t.tas) };
    let near = flightlab::trim::Problem { start: flightlab::trim::Steady { alpha: t.alpha, throttle: f.controls.throttle, engine_speed: f.state.engine_speed, ..level.start }, ..level };
    let held = flightlab::trim::Problem { stick_free: false, tab: f.controls.trim, ..near };
    let own = [level, near, held].iter().map(|p| flightlab::trim::trim(ac, &Earth::SMOOTH, p)).find(|t| t.converged);
    let own = own.unwrap_or_else(|| panic!("no level trim at {:.0} kt, {:.0} ft", t.tas / KNOT, t.altitude / FOOT));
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

/// The altitude it holds, ft either way: in
/// still air, and in moderate turbulence.
const ALTITUDE: f64 = 50.0;
const TURBULENT_ALTITUDE: f64 = 150.0;

/// When the bank had come within 2 degrees of level, the vertical
/// speed within 100 ft a minute of nothing and the altitude within
/// `ALTITUDE` of the one it holds, to stay there, s; None if it
/// never did.
fn settled(run: &Run) -> Option<f64> {
    let outside = (0..run.bank.len()).rposition(|i| run.bank[i].abs() > 2.0 || run.climb[i].abs() > 100.0 || run.error[i].abs() > ALTITUDE);
    match outside {
        None => Some(0.0),
        Some(i) if i + 1 < run.bank.len() => Some((i + 1) as f64 * FRAME),
        Some(_) => None,
    }
}

/// The altitude's excursion from the one it holds, ft: the
/// farthest either way, signed; and the overshoot after it, the most it
/// went past that altitude the other way as it came back.
fn excursion(run: &Run) -> (f64, f64) {
    let (peak, far) = run.error.iter().enumerate().fold((0, 0.0f64), |(i, m), (j, &e)| if e.abs() > m.abs() { (j, e) } else { (i, m) });
    let over = run.error[peak..].iter().fold(0.0f64, |m, &e| m.max(-far.signum() * e));
    (far, over)
}

struct Case {
    name: &'static str,
    aircraft: &'static str,
    start: fn(&Aircraft) -> Flight,
    turbulent: bool,
    /// A steady wind from the left, m/s.
    crosswind: f64,
    /// An updraft once it holds the altitude (`UPDRAFT`).
    updraft: bool,
    /// The most time it may take to settle, s (from the updraft's end,
    /// where there is one), and the most excursion from the altitude it
    /// holds, ft.
    within: f64,
    excursion: f64,
    /// The throttle the pilot sets as it engages: the autopilot has no
    /// autothrottle. A pilot levelling off from an idle descent opens it,
    /// and so does one slow in a turn, where level flight's power cannot
    /// win back the height. None leaves it where the start has it.
    power: Option<f64>,
}

/// The most overshoot, ft, as it comes back to the altitude it engaged
/// at.
const OVERSHOOT: f64 = 30.0;

/// Each aircraft at a low and a high speed: the 172S at 65 and 120 kt,
/// the PC-21 at 140 and 280 kt; and the PA-28, the F4U and the T-38A in a cruise and a
/// climb.
fn cases() -> Vec<Case> {
    let case = |name, aircraft, start: fn(&Aircraft) -> Flight, within, excursion| Case { name, aircraft, start, turbulent: false, crosswind: 0.0, updraft: false, within, excursion, power: None };
    vec![
        case("172 level 65 kt", "c172sp", |ac| level(ac, 5000.0, 65.0), 15.0, 20.0),
        case("172 level 120 kt", "c172sp", |ac| level(ac, 5000.0, 120.0), 15.0, 20.0),
        case("172 cruise", "c172sp", |ac| trimmed(ac, 5000.0, 105.0, 0.65), 15.0, 20.0),
        case("172 slow climb, full power", "c172sp", |ac| trimmed(ac, 3000.0, 62.0, 1.0), 15.0, 30.0),
        case("172 climb 90 kt, full power", "c172sp", |ac| trimmed(ac, 3000.0, 90.0, 1.0), 15.0, 30.0),
        Case { power: Some(1.0), ..case("172 descent 65 kt, idle", "c172sp", |ac| trimmed(ac, 5000.0, 65.0, 0.0), 15.0, 30.0) },
        Case { power: Some(1.0), ..case("172 descent 120 kt, idle", "c172sp", |ac| trimmed(ac, 5000.0, 120.0, 0.0), 15.0, 50.0) },
        Case { power: Some(1.0), ..case("172 turn 30 bank 65 kt", "c172sp", |ac| turning(ac, level(ac, 5000.0, 65.0), 30.0, 0.0), 15.0, 50.0) },
        case("172 turn 30 bank 120 kt", "c172sp", |ac| turning(ac, level(ac, 5000.0, 120.0), 30.0, 0.0), 15.0, 50.0),
        Case { power: Some(1.0), ..case("172 steep descending turn 65 kt", "c172sp", |ac| turning(ac, level(ac, 5000.0, 65.0), 50.0, -10.0), 30.0, 170.0) },
        case("172 steep descending turn 120 kt", "c172sp", |ac| turning(ac, level(ac, 5000.0, 120.0), 50.0, -10.0), 30.0, 170.0),
        case("172 upset 45 bank 15 pitch", "c172sp", |ac| upset(ac, trimmed(ac, 5000.0, 105.0, 0.65), 45.0, 15.0), 20.0, 100.0),
        case("172 upset 60 left, 10 down", "c172sp", |ac| upset(ac, trimmed(ac, 5000.0, 105.0, 0.65), -60.0, -10.0), 60.0, 350.0),
        Case { updraft: true, ..case("172 updraft", "c172sp", |ac| trimmed(ac, 5000.0, 105.0, 0.65), 10.0, 50.0) },
        Case { crosswind: 10.3, ..case("172 crosswind 20 kt", "c172sp", |ac| trimmed(ac, 3000.0, 105.0, 0.65), 15.0, 20.0) },
        Case { turbulent: true, ..case("172 turbulence", "c172sp", |ac| trimmed(ac, 3000.0, 105.0, 0.65), f64::INFINITY, TURBULENT_ALTITUDE) },
        case("PC-21 level 140 kt", "pc21", |ac| level(ac, 10_000.0, 140.0), 15.0, 25.0),
        case("PC-21 level 280 kt", "pc21", |ac| level(ac, 10_000.0, 280.0), 15.0, 25.0),
        case("PC-21 cruise", "pc21", |ac| trimmed(ac, 10_000.0, 250.0, 0.6), 15.0, 25.0),
        case("PC-21 slow climb, full power", "pc21", |ac| trimmed(ac, 3000.0, 130.0, 1.0), 40.0, 240.0),
        case("PC-21 climb 200 kt, full power", "pc21", |ac| trimmed(ac, 3000.0, 200.0, 1.0), 50.0, 310.0),
        Case { power: Some(1.0), ..case("PC-21 descent 140 kt, idle", "pc21", |ac| trimmed(ac, 10_000.0, 140.0, 0.0), 20.0, 40.0) },
        Case { power: Some(1.0), ..case("PC-21 descent 280 kt, idle", "pc21", |ac| trimmed(ac, 10_000.0, 280.0, 0.0), 35.0, 220.0) },
        Case { power: Some(1.0), ..case("PC-21 turn 30 bank 140 kt", "pc21", |ac| turning(ac, level(ac, 10_000.0, 140.0), 30.0, 0.0), 15.0, 90.0) },
        case("PC-21 turn 30 bank 280 kt", "pc21", |ac| turning(ac, level(ac, 10_000.0, 280.0), 30.0, 0.0), 15.0, 30.0),
        Case { power: Some(1.0), ..case("PC-21 steep descending turn 140 kt", "pc21", |ac| turning(ac, level(ac, 10_000.0, 140.0), 50.0, -10.0), 60.0, 430.0) },
        case("PC-21 steep descending turn 280 kt", "pc21", |ac| turning(ac, level(ac, 10_000.0, 280.0), 50.0, -10.0), 95.0, 650.0),
        case("PC-21 upset 45 bank 15 pitch", "pc21", |ac| upset(ac, trimmed(ac, 10_000.0, 250.0, 0.6), 45.0, 15.0), 60.0, 400.0),
        case("PC-21 upset 60 left, 10 down", "pc21", |ac| upset(ac, trimmed(ac, 10_000.0, 250.0, 0.6), -60.0, -10.0), 95.0, 680.0),
        Case { updraft: true, ..case("PC-21 updraft", "pc21", |ac| trimmed(ac, 10_000.0, 250.0, 0.6), 10.0, 50.0) },
        Case { crosswind: 15.4, ..case("PC-21 crosswind 30 kt", "pc21", |ac| trimmed(ac, 3000.0, 250.0, 0.6), 15.0, 35.0) },
        Case { turbulent: true, ..case("PC-21 turbulence", "pc21", |ac| trimmed(ac, 3000.0, 250.0, 0.6), f64::INFINITY, TURBULENT_ALTITUDE) },
        case("F4U cruise", "f4u", |ac| trimmed(ac, 10_000.0, 200.0, 0.6), 15.0, 50.0),
        case("F4U climb 150 kt, full power", "f4u", |ac| trimmed(ac, 3000.0, 150.0, 1.0), 50.0, 310.0),
        case("Bf 109 cruise", "bf109", |ac| trimmed(ac, 10_000.0, 200.0, 0.6), 15.0, 50.0),
        case("Bf 109 climb 150 kt, full power", "bf109", |ac| trimmed(ac, 3000.0, 150.0, 1.0), 50.0, 310.0),
        case("PA-28 cruise", "pa28", |ac| trimmed(ac, 5000.0, 110.0, 0.7), 15.0, 20.0),
        case("PA-28 climb 80 kt, full power", "pa28", |ac| trimmed(ac, 3000.0, 80.0, 1.0), 15.0, 30.0),
        case("SR22 cruise", "sr22", |ac| trimmed(ac, 8000.0, 150.0, 0.7), 15.0, 30.0),
        case("SR22 climb 101 kt, full power", "sr22", |ac| trimmed(ac, 3000.0, 101.0, 1.0), 20.0, 60.0),
        case("T-38A cruise", "t38a", |ac| level(ac, 20_000.0, 495.0), 15.0, 50.0),
        case("T-38A climb 350 kt, part thrust", "t38a", |ac| trimmed(ac, 3000.0, 350.0, 0.5), 50.0, 310.0),
        case("737 level 220 kt", "b738", |ac| level(ac, 5000.0, 220.0), 15.0, 50.0),
        case("737 cruise", "b738", |ac| level(ac, 35_000.0, 452.0), 15.0, 50.0),
        case("737 climb 250 kt, part thrust", "b738", |ac| trimmed(ac, 5000.0, 250.0, 0.45), 50.0, 310.0),
        case("737 turn 30 bank 250 kt", "b738", |ac| turning(ac, level(ac, 5000.0, 250.0), 30.0, 0.0), 25.0, 100.0),
        Case { updraft: true, ..case("737 updraft", "b738", |ac| level(ac, 5000.0, 250.0), 20.0, 50.0) },
        case("CRJ level 200 kt", "crj7", |ac| level(ac, 5000.0, 200.0), 15.0, 50.0),
        case("CRJ cruise", "crj7", |ac| level(ac, 35_000.0, 447.0), 15.0, 50.0),
        case("CRJ climb 250 kt, part thrust", "crj7", |ac| trimmed(ac, 5000.0, 250.0, 0.45), 50.0, 310.0),
        case("CRJ turn 30 bank 250 kt", "crj7", |ac| turning(ac, level(ac, 5000.0, 250.0), 30.0, 0.0), 25.0, 100.0),
        Case { updraft: true, ..case("CRJ updraft", "crj7", |ac| level(ac, 5000.0, 250.0), 20.0, 50.0) },
    ]
}

/// The most bank and heading change over 20 s hands off after it is
/// disconnected, deg, in still air, beyond the airframe's own (`Run::own`):
/// the aircraft trimmed level by the solver at that speed, and
/// flown the same. The 172S has no aileron or rudder trim, and slow, at
/// part throttle, it rolls hands off by itself. With those trims (the
/// PC-21) the aircraft is in trim. Without them the forces it held go.
const AFTER: [(f64, f64); 2] = [(3.0, 3.0), (8.0, 12.0)];

/// The never-exceed speeds, KEAS (the model's indicated airspeed is
/// the equivalent airspeed): the 172S's Vne, 163 KIAS (POH 2-4), the
/// PC-21's Vmo, 370 KEAS (TCDS 2), the PA-28's Vne, 154 KIAS, the SR22's, 204 KCAS, the F4U's estimated limit, the Bf 109's 750 km/h, the
/// T-38A's limit (T.O. 1T-38A-1, section V), and the VMO of the 737 and the CRJ-700, as `assets/aircraft/*/airframe.toml`
/// give them.
fn never_exceed(id: &str) -> f64 {
    match id {
        "pc21" => 370.0,
        "pa28" => 154.0,
        "sr22" => 204.0,
        "f4u" => 400.0,
        "bf109" => 405.0,
        "t38a" => 710.0,
        "b738" => 340.0,
        "crj7" => 330.0,
        _ => 163.0,
    }
}

/// Each case for five minutes, then 20 s hands off. In turbulence the
/// bank is held to the same band most of the time, and never far
/// outside it.
#[test]
fn it_holds_the_wings_level_and_the_altitude_it_was_engaged_at() {
    let cases = cases();
    let outcomes = laps::parallel::map_singly(&cases, |_, case| {
        let ac = aircraft(case.aircraft);
        let start = (case.start)(&ac);
        let start = case.power.map_or(start, |p| flight::apply(&ac, &Earth::SMOOTH, &site(), &start, Command::SetThrottle(p)));
        let r = run(&ac, start, 300.0, case.turbulent, case.crosswind, case.updraft);
        let settle = settled(&r).map(|s| if case.updraft { s - UPDRAFT.1 } else { s });
        let (far, over) = excursion(&r);
        let tail = |v: &[f64]| v[v.len() / 4..].iter().fold(0.0f64, |m, x| m.max(x.abs()));
        let minute = r.error[r.error.len() - (60.0 / FRAME) as usize..].iter().fold(0.0f64, |m, e| m.max(e.abs()));
        let inside = r.bank.iter().skip(r.bank.len() / 4).filter(|b| b.abs() <= 2.0).count() as f64 / (r.bank.len() - r.bank.len() / 4) as f64;
        let report = format!(
            "{:<36} settled {:>6}  excursion {:+4.0} ft  overshoot {:3.0} ft  last minute ±{:3.0} ft  end: pitch {:+.1}°, IAS {:.0} kt  bank {:>4.1}°  in band {:>3.0}%  g {:.2}..{:.2} (steady {:.2}..{:.2})  roll rate {:>4.1}°/s  ball {:.3} g  flow {:.2}",
            case.name,
            settle.map_or("never".into(), |s| format!("{s:.1}s")),
            far,
            over,
            minute,
            r.pitch,
            r.ias,
            tail(&r.bank),
            inside * 100.0,
            r.load.0,
            r.load.1,
            r.steady_load.0,
            r.steady_load.1,
            r.roll_rate,
            r.ball,
            r.flow,
        ) + &format!(
            "\n{:<36} IAS {:.0}..{:.0} kt  gust {:.1} m/s  held {:+.3} {:+.3} {:+.3}  trims {:+.3} {:+.3} {:+.3} -> {:+.3} {:+.3} {:+.3}  list {:?} -> {:?}  20 s hands off: bank {:.1}°, heading {:.1}° (own {:.1}°, {:.1}°)",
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
        if !r.target {
            failures.push("it does not engage at the altimeter's altitude".into());
        }
        if r.stalled {
            failures.push("stalled".into());
        }
        if r.throttle.is_nan() {
            failures.push("the throttle moved".into());
        }
        // Gusts load the wing whatever it does: in turbulence and in the
        // updraft the load factor is the air's.
        let calm = !case.turbulent && !case.updraft;
        if calm && (r.load.0 < autopilot::LOAD_FACTOR.0 - 0.1 || r.load.1 > autopilot::LOAD_FACTOR.1 + 0.1) {
            failures.push(format!("load factor {:.2}..{:.2}", r.load.0, r.load.1));
        }
        if calm && (r.steady_load.0 < autopilot::HOLD_LOAD_FACTOR.0 - 0.05 || r.steady_load.1 > autopilot::HOLD_LOAD_FACTOR.1 + 0.05) {
            failures.push(format!("load factor while steady {:.2}..{:.2}", r.steady_load.0, r.steady_load.1));
        }
        if far.abs() > case.excursion {
            failures.push(format!("excursion {far:+.0} ft"));
        }
        if !case.turbulent && over > OVERSHOOT {
            failures.push(format!("overshoot {over:.0} ft"));
        }
        if case.turbulent && r.error[(15.0 / FRAME) as usize..].iter().any(|e| e.abs() > TURBULENT_ALTITUDE) {
            failures.push("altitude in turbulence".into());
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
            // The Bf 109 has no rudder trim, and the autopilot no pedals.
            if r.ball > if case.aircraft == "bf109" { 0.04 } else { 0.03 } {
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

/// In HDG it turns to the heading and holds it: a little way, a quarter
/// turn, across north and nearly all the way about, each way and in a
/// crosswind. It turns the short way, never past `MOST_BANK`, past the
/// heading by a degree at most, and is on it in time: that of a
/// coordinated turn at that bank, with 15 s to roll in and settle. It
/// holds the altitude the whole time, and the ball in the middle once it
/// has rolled, two seconds after. At a hundred knots and at three hundred
/// the law is the same.
#[test]
fn in_heading_mode_it_turns_to_the_heading_and_holds_it() {
    let cases: Vec<_> = [("c172sp", 100.0), ("pc21", 132.0), ("pc21", 220.0), ("pc21", 300.0)]
        .into_iter()
        .flat_map(|(id, knots)| [(5.0, 0.0), (90.0, 0.0), (-90.0, 10.0), (170.0, 0.0), (-170.0, 0.0)].map(|(by, wind)| (id, knots, by, wind)))
        .collect();
    let failed: Vec<String> = laps::parallel::map(&cases, |_, &(id, knots, by, wind): &(&str, f64, f64, f64)| {
        let ac = aircraft(id);
        let (keys, tracking) = (Keys::new(), Tracking::default());
        let start = level(&ac, 3000.0, knots);
        let from = autopilot::heading(&start.state);
        let to = (from + by.to_radians()).rem_euclid(std::f64::consts::TAU);
        let earth = Earth { weather: Weather { wind: Weather::wind_from(from, wind), ..Weather::STANDARD }, ..Earth::SMOOTH };
        let start = Flight { autopilot: autopilot::Autopilot { heading: Some(to), ..start.autopilot }, ..start };
        let mut f = flight::apply(&ac, &earth, &site(), &start, Command::ToggleAutopilot);
        let target = f.autopilot.altitude.unwrap();
        let lacks = |f: &Flight| {
            let left = (to - autopilot::heading(&f.state)).to_degrees();
            by.signum() * ((left + 180.0).rem_euclid(360.0) - 180.0)
        };
        let due = by.abs().to_radians() * knots * KNOT / (9.80665 * autopilot::MOST_BANK.tan()) + 15.0;
        let (mut lean, mut low, mut high, mut ball, mut past, mut on, mut rolled, mut stalled) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0, 0.0, false);
        for i in 0..((due + 60.0) / FRAME) as usize {
            f = flight::tick(&ac, &earth, &f, &Inputs::new(&keys, &tracking), FRAME);
            let t = sim::telemetry(&ac, &earth, &f.state);
            stalled |= t.stalled || !f.autopilot.engaged;
            (low, high) = (low.min((t.altitude - target) / FOOT), high.max((t.altitude - target) / FOOT));
            lean = lean.max(t.roll.to_degrees().abs());
            let time = i as f64 * FRAME;
            if f.state.omega.x.to_degrees().abs() > 1.0 {
                rolled = time;
            }
            if time - rolled > 2.0 {
                ball = ball.max((sim::rates(&ac, &earth, &f.state, &f.controls).specific_force.y / 9.80665).abs());
            }
            past = past.max(-lacks(&f));
            if lacks(&f).abs() > 1.0 {
                on = (i + 1) as f64 * FRAME;
            }
        }
        let name = format!("{id} {knots} kt by {by} in {wind} m/s");
        let speed = sim::telemetry(&ac, &earth, &f.state).ias / KNOT;
        println!("{name}: on it in {on:.0} s of {due:.0}, past it {past:.2} deg, at the end {:.2} off, bank {lean:.1}, altitude {low:.0}..{high:.0} ft, ball {ball:.3} g, IAS {speed:.0} kt", lacks(&f));
        [
            (!stalled, "stalled or disconnected"),
            (on < due, "late"),
            (past < 1.0 && lacks(&f).abs() < 0.2, "not on the heading"),
            (lean < autopilot::MOST_BANK.to_degrees() + 2.0, "too much bank"),
            (low > -ALTITUDE && high < ALTITUDE, "off the altitude"),
            (ball < 0.03, "the ball is off"),
        ]
        .into_iter()
        .filter(|(good, _)| !good)
        .map(|(_, what)| format!("{name}: {what}"))
        .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The panel's heading: right and left go to the next ten degrees across
/// north, A flies it in HDG, and with the autopilot off they do nothing.
#[test]
fn the_list_sets_the_heading() {
    use session::actions::{self, Action};
    let ac = aircraft("pc21");
    let (keys, tracking) = (Keys::new(), Tracking::default());
    let tick = |f: &Flight| flight::tick(&ac, &Earth::SMOOTH, f, &Inputs::new(&keys, &tracking), FRAME);
    let shown = |f: &Flight| actions::rows(&ac, f).into_iter().find(|r| r.action == Action::Heading).unwrap().value;
    let mut f = level(&ac, 3000.0, 200.0);
    let now = autopilot::shown(autopilot::heading(&f.state));
    f.actions.panel = true;
    actions::change(&ac, &mut f, Action::Heading, 1);
    f = tick(&f);
    assert!(!f.autopilot.engaged && f.autopilot.bug.is_none() && actions::rows(&ac, &f).iter().all(|r| r.action != Action::Heading));
    actions::change(&ac, &mut f, Action::Autopilot, 0);
    f = tick(&f);
    actions::change(&ac, &mut f, Action::Heading, 0);
    f = tick(&f);
    assert_eq!((f.autopilot.engaged, shown(&f)), (true, now));
    f.autopilot.heading = Some(f64::to_radians(344.0));
    for (way, heading) in [(1, "350"), (1, "000"), (1, "010"), (-1, "000"), (-1, "350")] {
        actions::change(&ac, &mut f, Action::Heading, way);
        f = tick(&f);
        assert_eq!(shown(&f), heading);
    }
    actions::change(&ac, &mut f, Action::Lateral, -1);
    f = tick(&f);
    assert!(f.autopilot.engaged && f.autopilot.heading.is_none());
    // Disconnected, it forgets the heading: it engages in LVL again.
    f.autopilot.heading = Some(1.0);
    for engaged in [false, true] {
        f = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot);
        assert_eq!((f.autopilot.engaged, f.autopilot.heading), (engaged, None));
    }
}

/// Above its ceiling, where full power cannot hold the altitude it was
/// engaged at (the 172S's published service ceiling is 14,000 ft, the
/// PC-21's 38,000 ft): it holds the altitude while the speed lasts, then
/// holds the nose at the stall margin and sinks. It stays engaged, never
/// stalling, never at its `FAIL` flow, and shows amber while it holds
/// the nose down: the 172S through the last 30 s; the PC-21, which wins
/// back speed as it sinks, climbs on it and sinks again, for part of it.
#[test]
fn where_full_power_cannot_hold_the_altitude_it_sinks_above_the_stall() {
    for (id, feet, knots, share) in [("c172sp", 20_000.0, 75.0, 1.0), ("pc21", 45_000.0, 260.0, 0.25)] {
        let ac = aircraft(id);
        let f = trimmed(&ac, feet, knots, 1.0);
        let (keys, tracking) = (Keys::new(), Tracking::default());
        let mut f = flight::apply(&ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot);
        let (mut least, mut amber, mut lost, mut fastest) = (1.0f64, 0, 0.0, 0.0f64);
        let (frames, last) = ((180.0 / FRAME).round() as usize, (30.0 / FRAME).round() as usize);
        for i in 0..frames {
            f = flight::tick(&ac, &Earth::SMOOTH, &f, &Inputs::new(&keys, &tracking), FRAME);
            let t = sim::telemetry(&ac, &Earth::SMOOTH, &f.state);
            assert!(f.autopilot.engaged && !t.stalled, "{id}: disconnected or stalled");
            least = least.min(t.attached);
            amber += (i >= frames - last && f.autopilot.amber(f.state.time)) as usize;
            lost = feet - t.altitude / FOOT;
            fastest = fastest.min(t.vertical_speed / FOOT * 60.0);
        }
        println!("{id} above the ceiling: least flow {least:.2}, {lost:.0} ft lost at the end, {fastest:+.0} ft/min at most");
        assert!(least > autopilot::FAIL, "{id}: the flow went to {least:.2}");
        assert!(amber as f64 >= share * last as f64, "{id}: amber for only {amber} of the last {last} frames");
        assert!(lost > 500.0, "{id}: it holds its height at {feet} ft: {lost:.0} ft lost");
    }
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
    let f = commands.into_iter().filter(|&c| !f.captures(c, next.pad.as_ref())).fold(f, |f, c| flight::apply(ac, &Earth::SMOOTH, &site(), &f, c));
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
        f.actions.panel = true;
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

/// A pilot's input disconnects it: the stick pushed well off centre, a
/// key, the trim; a thumb or a hand that only rests on the stick does not.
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
    // A little past it, it flies on, and the stick does nothing.
    for _ in 0..120 {
        f = frame(&ac, f, &mut tracking, &none, pad(&[], &[(0, 0.25)]));
    }
    assert!(f.autopilot.engaged && sim::telemetry(&ac, &Earth::SMOOTH, &f.state).roll.to_degrees().abs() < 2.0, "a resting thumb");
    // Pushed, it disconnects at once.
    f = frame(&ac, f, &mut tracking, &none, pad(&[], &[(0, 0.6)]));
    assert!(!f.autopilot.engaged, "a roll input");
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


/// Far from level it comes back before the ground: engaged upside down,
/// steeply nose up and in a steep dive, it does not stall, disconnect, or fly into the sea, stays within the loads
/// every aeroplane is built for (14 CFR 25.337), and is steady at the end
/// of the two minutes. Each from the height a pilot would try it at.
/// The PA-28 has the speed that its climb of 60 degrees leaves above the stall at the top without a push below 0 g.
#[test]
fn it_comes_back_from_upside_down_and_from_a_steep_climb_or_dive() {
    let aircraft_at = [("c172sp", 8000.0, 110.0), ("pa28", 5500.0, 121.0), ("sr22", 8000.0, 150.0), ("pc21", 15_000.0, 250.0), ("f4u", 15_000.0, 250.0), ("bf109", 15_000.0, 250.0), ("t38a", 25_000.0, 480.0), ("t38a", 5000.0, 640.0)];
    let attitudes = [(180.0, 0.0), (170.0, 20.0), (0.0, 60.0), (0.0, -45.0), (120.0, -20.0)];
    let cases: Vec<_> = aircraft_at.iter().flat_map(|a| attitudes.iter().map(move |b| (*a, *b))).filter(|(a, b)| !(a.1 == 5000.0 && b.1 < 0.0)).collect();
    let outcomes = laps::parallel::map_singly(&cases, |_, &((id, feet, knots), (bank, pitch))| {
        let ac = aircraft(id);
        let (keys, tracking) = (Keys::new(), Tracking::default());
        let start = upset(&ac, level(&ac, feet, knots), bank, pitch);
        let mut f = flight::apply(&ac, &Earth::SMOOTH, &site(), &start, Command::ToggleAutopilot);
        let (mut least, mut most, mut low, mut off) = (f64::MAX, f64::MIN, f64::MAX, None);
        for i in 0..(120.0 / FRAME) as usize {
            f = flight::tick(&ac, &Earth::SMOOTH, &f, &Inputs::new(&keys, &tracking), FRAME);
            let n = sim::rates(&ac, &Earth::SMOOTH, &f.state, &f.controls).load_factor();
            (least, most) = (least.min(n), most.max(n));
            low = low.min(sim::telemetry(&ac, &Earth::SMOOTH, &f.state).altitude / FOOT);
            if !f.autopilot.engaged {
                off = Some(i as f64 * FRAME);
                break;
            }
        }
        let t = sim::telemetry(&ac, &Earth::SMOOTH, &f.state);
        let report = format!("{id} {feet} ft {knots} kt, bank {bank}, pitch {pitch}: off {off:?}, lowest {low:.0} ft, load {least:.2}..{most:.2} g, end bank {:.1}, vertical speed {:.0} ft/min", t.roll.to_degrees(), t.vertical_speed / FOOT * 60.0);
        let good = off.is_none() && least > -1.0 && most < 2.5 + 0.7 && t.roll.to_degrees().abs() < 2.0 && t.vertical_speed.abs() / FOOT * 60.0 < 600.0;
        (report, good)
    });
    outcomes.iter().for_each(|(report, _)| println!("{report}"));
    let failed: Vec<_> = outcomes.iter().filter(|(_, good)| !good).map(|(report, _)| report).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The T-38A's thin wing sheds its flow over many degrees of angle of
/// attack: it holds its altitude from a slow cruise to past Mach 1, where
/// the wing is well short of the stall, without its stall protection.
#[test]
fn it_holds_the_t_38a_s_altitude_from_a_slow_cruise_to_past_mach_1() {
    let ac = aircraft("t38a");
    let cases = [(1000.0, 200.0), (10_000.0, 250.0), (10_000.0, 300.0), (20_000.0, 300.0), (30_000.0, 400.0), (40_000.0, 480.0), (30_000.0, 590.0), (30_000.0, 650.0)];
    let outcomes = laps::parallel::map_singly(&cases, |_, &(feet, knots)| {
        let (keys, tracking) = (Keys::new(), Tracking::default());
        let mut f = flight::apply(&ac, &Earth::SMOOTH, &site(), &level(&ac, feet, knots), Command::ToggleAutopilot);
        let (mut error, mut amber) = (0.0f64, false);
        for _ in 0..(120.0 / FRAME) as usize {
            f = flight::tick(&ac, &Earth::SMOOTH, &f, &Inputs::new(&keys, &tracking), FRAME);
            error = error.max((sim::telemetry(&ac, &Earth::SMOOTH, &f.state).altitude / FOOT - feet).abs());
            amber |= f.autopilot.amber(f.state.time);
        }
        (format!("T-38A {feet} ft {knots} kt: {error:.0} ft off, amber {amber}, engaged {}", f.autopilot.engaged), error < 50.0 && !amber && f.autopilot.engaged)
    });
    outcomes.iter().for_each(|(report, _)| println!("{report}"));
    assert!(outcomes.iter().all(|(_, good)| *good));
}
