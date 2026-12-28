//! The tutorial flown from start to end through `tutorial::frame`, the
//! page's own frame step, from Palo Alto's runway 31 over an earth with
//! no terrain, to a stop on San Carlos's 30: by a careful learner, and by
//! sloppy ones who wander off the heading, level off anywhere from 600 to
//! 1500 ft, never quite level the wings, and on the way down do only what
//! the coach says, late and by too much. With no mistake; one who comes in
//! too high goes around and lands. Also: every step's start holds
//! hands off without a mistake, a short press of the Actions button in
//! the autopilot step closes the list it opens, and a crash or the
//! wheels off the pavement starts the step again.

use input::Keys;
use session::airport::{Airport, Site};
use session::arrival::Advice;
use session::flight::Flight;
use session::pilot::{FRAME, Hand, Seen, Straight, Wanted, World, hands, see, turned};
use session::tutorial::{self, Asked, Done, Family, Place, Run, STEPS};
use sim::{Aircraft, Earth};

const EARTH: &Earth = &Earth::SMOOTH;
const KNOT: f64 = 1852.0 / 3600.0;

fn aircraft() -> Aircraft {
    let path = "assets/aircraft/c172sp/flight.json";
    Aircraft::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// San Carlos's runway 30, as the page reads it.
fn runway_30() -> Site {
    static SITE: std::sync::OnceLock<Site> = std::sync::OnceLock::new();
    *SITE.get_or_init(|| Airport::from_json(&std::fs::read_to_string("assets/airports/ksql.runways.json").unwrap()).unwrap().takeoff(tutorial::LANDS.1).unwrap())
}

fn runway_31() -> Site {
    let text = std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap();
    Airport::from_json(&text).unwrap().site("31").unwrap()
}

/// How the learner flies.
#[derive(Clone, Copy, Debug)]
enum Style {
    /// As the words say.
    Careful,
    /// The turn held on to `overshoot` degrees, the wings left `bank`
    /// degrees off level after it, and the climb stopped at `level`
    /// ft, after an overshoot. On the way down, the throttle stopped
    /// `power` past the setting in the words, or short of it. The trim held `past` s too long at first.
    /// One who `levels` presses the trim for level flight instead: where the
    /// words ask for trim, on each card, a second into each step in the air,
    /// and a second after each change of the flaps.
    Sloppy { overshoot: f64, bank: f64, level: f64, power: f64, past: f64, levels: bool },
}

/// What the learner remembers within a step.
#[derive(Clone, Copy)]
struct Mind {
    step: usize,
    hand: Hand,
    straight: Straight,
    frames: usize,
    /// The heading at the step's start, rad, and the altitude, m.
    keep: f64,
    height: f64,
    /// The step's phase, and the frames in it.
    phase: (usize, usize),
    /// On the way down: the attitude and the power held, and the advice
    /// that is heard, with the frames since.
    aim: f64,
    ias: f64,
    power: f64,
    heard: (Option<Advice>, usize),
    /// The force the hand holds, as it feels it.
    felt: f64,
    /// The trim's key: which way, 1 nose up, for how many frames the words have
    /// asked for it, and for how many more it is held.
    trims: (f64, i32, i32),
    /// The trim for level flight pressed now.
    levels: bool,
    /// Where a hand on a stick has the controls, and the way of its trim.
    wants: (Wanted, f64),
}

impl Mind {
    fn new(step: usize, flight: &Flight, heading: f64) -> Mind {
        Mind { step, hand: Hand::on(&flight.controls), straight: Straight::from(flight, heading), frames: 0, keep: 0.0, height: 0.0, phase: (0, 0), aim: 0.0, ias: 0.0, power: 0.0, heard: (None, 0), felt: flight.controls.pitch, trims: (0.0, 0, 0), levels: false, wants: (Wanted { pitch: 0.0, roll: 0.0, yaw: 0.0, throttle: flight.controls.throttle, brake: false }, 0.0) }
    }
}

/// The run with its cards read.
fn read(run: Run) -> Run {
    Run { card: None, ..run }
}

/// The stick force that rolls to `bank`, rad, and holds it.
fn bank(seen: &Seen, bank: f64) -> f64 {
    (2.0 * (bank - seen.telemetry.roll) - 0.5 * seen.state.omega.x).clamp(-0.5, 0.5)
}

/// What the learner does in a frame: the keys held, and what is asked.
fn learn(world: &World, style: Style, run: &Run, flight: &Flight, mind: Mind) -> (Mind, Keys, Asked) {
    let seen = see(world, flight);
    let t = &seen.telemetry;
    let p = &run.progress;
    let mut mind = if mind.step == p.step { mind } else { Mind { keep: t.heading, height: t.altitude, aim: t.pitch, ias: t.ias, power: flight.controls.throttle, ..Mind::new(p.step, flight, if p.step >= tutorial::named("join").unwrap() { runway_30().heading } else { world.site.heading }) } };
    mind.frames += 1;
    mind.phase = if mind.phase.0 == p.phase { (p.phase, mind.phase.1 + 1) } else { (p.phase, 1) };
    // A card: read, and on.
    if run.card.is_some() {
        let levels = matches!(style, Style::Sloppy { levels: true, .. });
        return (Mind { frames: 0, phase: (p.phase, 0), levels, ..mind }, Keys::new(), Asked { chosen: true, ..Asked::default() });
    }
    let sloppy = matches!(style, Style::Sloppy { .. });
    // The bank a hand leaves in the steps at height, rad.
    let lean = if sloppy { 0.15 } else { 0.0 };
    let idle = Wanted { pitch: 0.0, roll: 0.0, yaw: 0.0, throttle: flight.controls.throttle, brake: false };
    let both = |ways: [bool; 2]| if ways[0] { -0.8 } else { 0.8 };
    let mut asked = Asked::default();
    (mind.wants, mind.levels) = ((idle, 0.0), false);
    let off = mind;
    let wanted = match STEPS[p.step].name {
        "intro" => {
            asked.chosen = mind.frames > 30;
            idle
        }
        "pitch" => Wanted { pitch: both(p.ways), ..idle },
        // A tap of 0.1 s every half second.
        "tap" => Wanted { pitch: if mind.frames % 30 < 6 { 1.0 } else { 0.0 }, ..idle },
        "roll" => Wanted { roll: both(p.ways), ..idle },
        "yaw" => Wanted { yaw: both(p.ways), ..idle },
        "brake" => Wanted { brake: true, ..idle },
        "power" => Wanted { throttle: 1.0, ..idle },
        "roll-out" => {
            let (straight, roll, yaw) = mind.straight.hold(&seen);
            mind.straight = straight;
            Wanted { roll, yaw, throttle: 1.0, ..idle }
        }
        "rotate" | "climb" => {
            let aim = if t.ias < 55.0 * KNOT { 0.0 } else { 0.14 };
            let (hand, pitch) = mind.hand.hold(&seen, aim);
            let (straight, roll, yaw) = mind.straight.hold(&seen);
            (mind.hand, mind.straight) = (hand, straight);
            Wanted { pitch, roll, yaw, throttle: 1.0, ..idle }
        }
        "turn" => {
            let (hand, pitch) = mind.hand.hold(&seen, 0.12);
            mind.hand = hand;
            let wanted = match style {
                Style::Careful => if p.ways[1] { 0.0 } else { 0.42 },
                // Banked on well past the change the step asks for,
                // then rolled out short of level.
                Style::Sloppy { overshoot, bank, .. } => {
                    if turned(mind.keep, t.heading) < overshoot.to_radians() { 0.45 } else { bank.to_radians() }
                }
            };
            Wanted { pitch, roll: bank(&seen, wanted), throttle: 1.0, ..idle }
        }
        "level" => {
            let (feet, off) = match style {
                Style::Careful => (tutorial::LEVEL, 0.0),
                Style::Sloppy { bank, level, .. } => (level, bank.to_radians()),
            };
            let error = feet * 0.3048 - t.altitude;
            // A pitch for the vertical speed the error wants: a sloppy
            // hand pulls harder and goes past.
            let gain = if matches!(style, Style::Careful) { 0.05 } else { 0.12 };
            let aim = (0.04 + gain * (error / 20.0 - t.vertical_speed)).clamp(-0.1, 0.14);
            let (hand, pitch) = mind.hand.hold(&seen, aim);
            mind.hand = hand;
            Wanted { pitch, roll: bank(&seen, off), throttle: 1.0, ..idle }
        }
        // The nose held level, and let go where the words say so.
        "trim" => {
            if p.phase == 2 && p.coach.said.advice.is_none() {
                mind.hand = Hand::on(&Default::default());
                Wanted { roll: bank(&seen, 0.0), ..idle }
            } else {
                let (hand, pitch) = mind.hand.hold(&seen, (t.alpha - 0.02 * t.vertical_speed).clamp(-0.2, 0.2));
                mind.hand = hand;
                Wanted { pitch, roll: bank(&seen, 0.0), ..idle }
            }
        }
        "trade" => {
            let (hand, pitch) = mind.hand.hold(&seen, [0.25, -0.08][p.phase]);
            mind.hand = hand;
            Wanted { pitch, roll: bank(&seen, lean), ..idle }
        }
        // A sloppy hand lets the altitude go down.
        "slow" => {
            let climb = if sloppy { -3.0 } else { ((mind.height - t.altitude) / 5.0).clamp(-3.0, 3.0) };
            let (hand, pitch) = mind.hand.hold(&seen, t.alpha + climb / t.tas);
            mind.hand = hand;
            Wanted { pitch, roll: bank(&seen, lean), throttle: 0.0, ..idle }
        }
        "stall" => Wanted { pitch: 0.8, roll: bank(&seen, lean), throttle: 0.0, ..idle },
        // A sloppy learner reads for two seconds with the stick back.
        "recover" => match p.phase {
            0 if sloppy && mind.frames < 120 => Wanted { pitch: 0.6, throttle: 0.0, ..idle },
            0 => Wanted { pitch: -0.5, roll: bank(&seen, 0.0), throttle: 0.0, ..idle },
            1 => {
                let (hand, pitch) = mind.hand.hold(&seen, -0.05);
                mind.hand = hand;
                Wanted { pitch, roll: bank(&seen, 0.0), throttle: 1.0, ..idle }
            }
            3 => {
                if mind.phase.1 == 1 {
                    (mind.aim, mind.ias) = (t.pitch, t.ias);
                }
                mind.aim = (mind.aim + 0.004 * (t.ias + 4.0 * (t.ias - mind.ias) / FRAME - 80.0 * KNOT) * FRAME).clamp(-0.1, 0.25);
                mind.ias = t.ias;
                let (hand, pitch) = mind.hand.hold(&seen, mind.aim);
                mind.hand = hand;
                Wanted { pitch, roll: bank(&seen, 0.0), throttle: 1.0, ..idle }
            }
            _ => {
                let (hand, pitch) = mind.hand.hold(&seen, if t.ias < 65.0 * KNOT { 0.0 } else { 0.08 });
                mind.hand = hand;
                Wanted { pitch, roll: bank(&seen, 0.0), throttle: 1.0, ..idle }
            }
        },
        "flaps" => {
            let (hand, pitch) = mind.hand.hold(&seen, if p.phase == 0 { 0.2 } else { 0.08 });
            mind.hand = hand;
            Wanted { pitch, roll: bank(&seen, lean), throttle: 1.0, ..idle }
        }
        // Hands off: the autopilot flies, and a hand on the stick would
        // disconnect it.
        "hold" => return (off, Keys::new(), asked),
        "menu" => {
            asked.paused = (30..60).contains(&mind.frames);
            return (off, Keys::new(), asked);
        }
        "join" | "approach" | "final" | "land" | "stop" | "around" => arrive(style, run, &seen, &mut mind),
        other => panic!("no learner for {other}"),
    };
    let trim = trims(style, run, flight, &mut mind);
    if matches!(style, Style::Sloppy { levels: true, .. }) {
        mind.levels = trim.is_some_and(|_| mind.trims.1 == 31) || !t.on_ground && (mind.frames == 60 || mind.phase.1 == 90);
        return (Mind { wants: (wanted, 0.0), ..mind }, hands(&wanted, &flight.controls), asked);
    }
    let mut keys = hands(&wanted, &flight.controls);
    keys.extend(trim.map(str::to_string));
    (Mind { wants: (wanted, trim.map_or(0.0, |k| if k == "KeyG" { 1.0 } else { -1.0 })), ..mind }, keys, asked)
}

/// The trim key that the learner holds: the one the words name, until
/// they go away. A sloppy one holds it `past` s longer.
fn trims(style: Style, run: &Run, flight: &Flight, mind: &mut Mind) -> Option<&'static str> {
    let p = &run.progress;
    mind.felt += (flight.controls.pitch - mind.felt) * FRAME;
    let way = match p.coach.said.advice {
        Some(Advice::TrimUp | Advice::Falls) => 1.0,
        Some(Advice::TrimDown | Advice::Rises) => -1.0,
        None if STEPS[p.step].name == "trim" && p.phase == 1 => -1.0,
        _ => 0.0,
    };
    // Told to release it, one who holds it too long does.
    if matches!(p.coach.said.advice, Some(Advice::ReleaseUp | Advice::ReleaseDown)) {
        mind.trims.2 = mind.trims.2.min((0.25 / FRAME) as i32);
    }
    // Read for half a second. Then the key is held until the words go away, and
    // for a reaction time after that; "a moment" is a second, and another one
    // to feel what is left.
    let late = 0.25 + if let Style::Sloppy { past, .. } = style { past } else { 0.0 };
    let moment = matches!(p.coach.said.advice, Some(Advice::Rises | Advice::Falls));
    mind.trims = match mind.trims {
        (_, read, left) if way != 0.0 && read < 30 => (way, read + 1, left - 1),
        (_, read, _) if way != 0.0 && moment => (way, read + 1, i32::from((read - 30) % 120 < 60 && mind.felt * way > 0.01)),
        (_, read, _) if way != 0.0 => (way, read + 1, (late / FRAME) as i32),
        (to, _, left) => (to, 0, left - 1),
    };
    (mind.trims.2 > 0).then_some(if mind.trims.0 > 0.0 { "KeyG" } else { "KeyT" })
}

/// On the way to San Carlos. A careful learner holds the coach's gauges in
/// their middle; a sloppy one does what the words say, half a second
/// late, by steps, and nothing else.
fn arrive(style: Style, run: &Run, seen: &Seen, mind: &mut Mind) -> Wanted {
    let (t, p) = (&seen.telemetry, &run.progress);
    let name = STEPS[p.step].name;
    let idle = Wanted { pitch: 0.0, roll: 0.0, yaw: 0.0, throttle: seen.controls.throttle, brake: false };
    if name == "stop" {
        let (straight, _, yaw) = mind.straight.hold(seen);
        mind.straight = straight;
        return Wanted { throttle: 0.0, brake: p.phase == 1, yaw, ..idle };
    }
    if name == "around" {
        let aim = if t.ias < 58.0 * KNOT { 0.03 } else { 0.10 + 0.01 * (t.ias / KNOT - 70.0) };
        let (hand, pitch) = mind.hand.hold(seen, aim.clamp(0.0, 0.2));
        mind.hand = hand;
        let to = turned(t.heading, runway_30().heading);
        let turns = matches!(p.coach.said.advice, Some(Advice::Left | Advice::Right));
        return Wanted { pitch, roll: bank(seen, if turns || matches!(style, Style::Careful) { to.clamp(-0.3, 0.3) } else { 0.0 }), throttle: 1.0, ..idle };
    }
    if name == "land" && p.phase > 0 {
        // The nose up slowly, to eight degrees.
        mind.aim = (mind.aim + if p.phase == 2 { 0.035 } else { 0.01 } * FRAME).min(0.14);
        let (hand, pitch) = mind.hand.hold(seen, mind.aim);
        mind.hand = hand;
        // To the centre line, as anyone does who sees the runway.
        let lean = p.coach.seen.map_or(0.0, |[.., track]| (-1.0 * track.now).clamp(-0.1, 0.1));
        return Wanted { pitch, roll: bank(seen, lean), throttle: 0.0, ..idle };
    }
    let Some([height, speed, track]) = p.coach.seen else { return Wanted { pitch: if name == "join" { 0.2 } else { 0.0 }, ..idle } };
    let lean = (-1.5 * track.now).clamp(-0.35, 0.35);
    let middle = |r: &session::coach::Range| (r.low + r.high) / 2.0;
    match style {
        Style::Careful => {
            // Level round the pattern, where the middle is under the way.
            let margin = 12.0 + 0.0105 * p.coach.left;
            let level = height.high - height.low < 1.5 * margin && p.coach.left > 5000.0;
            let over = height.now - if level { middle(&height) } else { height.high - margin };
            // Down as the way goes, and a little more or less to come onto it.
            let sinks = t.vertical_speed + if level { 0.0 } else { t.ias * if p.coach.left > 5000.0 { 0.073 } else { 0.052 } } + (over / 8.0).clamp(-1.5, 1.5);
            mind.power = (mind.power - 0.03 * sinks * FRAME).clamp(0.0, 1.0);
            let throttle = (mind.power - 0.06 * sinks).clamp(0.0, 1.0);
            mind.aim = (mind.aim + 0.004 * (t.ias + 4.0 * (t.ias - mind.ias) / FRAME - middle(&speed)) * FRAME).clamp(-0.15, 0.15);
            mind.ias = t.ias;
            let (hand, pitch) = mind.hand.hold(seen, mind.aim);
            mind.hand = hand;
            Wanted { pitch, roll: bank(seen, lean), throttle, ..idle }
        }
        Style::Sloppy { power, bank: leans, .. } => {
            let said = p.coach.said.advice;
            mind.heard = if mind.heard.0 == said { (said, mind.heard.1 + 1) } else { (said, 0) };
            // Half a second to read; then again if it is still said after three and a half.
            let does = mind.heard.1 >= 30 && (mind.heard.1 - 30) % 210 == 0;
            if does {
                match said {
                    Some(Advice::HighPower | Advice::FastPower | Advice::Floats) => mind.power = mind.power.min(p.coach.power - power),
                    Some(Advice::LowPower | Advice::SlowPower | Advice::Sinks) => mind.power = mind.power.max(p.coach.power + power),
                    Some(Advice::HighNose | Advice::Climbs | Advice::SlowNose) => mind.aim -= 0.035,
                    Some(Advice::LowNose | Advice::FastNose) => mind.aim += 0.035,
                    _ => {}
                }
                // The step's own words: less power, and the nose for the airspeed.
                if said.is_none() && p.phase < 2 && !matches!(name, "join" | "land") && mind.heard.1 < 60 {
                    mind.power -= 0.1;
                }
                mind.power = mind.power.clamp(0.0, 1.0);
            }
            if name == "join" && mind.phase == (1, 60) {
                mind.power -= 0.25;
            }
            // A turn, banked by hand, until HDG shows what was said.
            let to = turned(t.heading, p.coach.heading);
            // About as far either way: the way that the words say.
            let to = if to.abs() < 2.6 { to } else if said == Some(Advice::Left) { -to.abs() } else { to.abs() };
            let turns = mind.heard.1 >= 30 && matches!(said, Some(Advice::Left | Advice::Right)) && to.abs() > 0.05;
            // Over the last of it a pilot sees the runway.
            let roll = bank(seen, if name == "land" { lean.clamp(-0.12, 0.12) } else if turns { (2.0 * to).clamp(-0.33, 0.33) } else { (0.1 * leans).to_radians() });
            let (hand, pitch) = mind.hand.hold(seen, mind.aim);
            mind.hand = hand;
            Wanted { pitch, roll, throttle: mind.power, ..idle }
        }
    }
}

/// A stick held where the learner has the controls, with its throttle lever and
/// its trim hat, as the browser reports it (`input/devices`).
fn gladiator(mind: &Mind, held: f64, time: f64) -> input::Pad {
    let (wanted, trim) = mind.wants;
    let mut axes = vec![0.0; 10];
    (axes[0], axes[1], axes[5]) = (wanted.roll, wanted.pitch, -wanted.yaw);
    // At exactly 0 a lever has not said where it is.
    // The first time it is seen it says where it was: it takes the throttle when it moves.
    axes[2] = 2.0 * if mind.frames <= 1 { held } else { wanted.throttle } - 1.0 + 1e-6;
    let mut buttons = vec![0.0; 30];
    buttons[0] = f64::from(wanted.brake);
    buttons[5] = f64::from(trim < 0.0);
    buttons[7] = f64::from(trim > 0.0);
    input::Pad { id: "VKBsim Gladiator EVO R (Vendor: 231d Product: 0200)".into(), timestamp: time * 1000.0, axes, buttons, ..input::Pad::default() }
}

/// The steps that end in trim, and the most force left at their end: that for
/// which the coach asks for trim, 0.04, and twice that on the way down, where a
/// sloppy pilot's speed changes to the end. Without trim, 0.13 and more is left
/// on final, and 0.14 in the slow flight, whose airspeed falls to its end.
const TRIMMED: [(&str, f64); 6] = [("trim", 0.04), ("slow", 0.1), ("recover", 0.04), ("flaps", 0.04), ("join", 0.08), ("final", 0.08)];

/// The nearest to the threshold that anyone touches down, m past it.
const SHORTEST: f64 = 50.0;

/// How much faster the aircraft is where a step places it, kt.
const SPREAD: [f64; 3] = [-2.0, 0.0, 2.0];

/// How many clumsy pilots fly each approach.
const PILOTS: u32 = 12;

/// Flies the tutorial from `step` until it ends, at most `within`
/// seconds; returns the run and the steps seen, in order.
fn fly(world: &World, style: Style, family: Family, step: usize, within: f64, faster: f64) -> Result<(Run, Vec<usize>, Flight), String> {
    fly_on(world, style, family, step, tutorial::place(world, &runway_30(), &Flight::on_runway(world.aircraft, world.earth, world.site), STEPS[step].from)?, within, faster)
}

/// The same from the flight `start`. Where a step places the aircraft, it is
/// `faster` than the step has it, kt.
fn fly_on(world: &World, style: Style, family: Family, step: usize, start: Flight, within: f64, faster: f64) -> Result<(Run, Vec<usize>, Flight), String> {
    fly_and_hear(world, style, family, step, start, within, faster, |_| ())
}

/// The same, each frame given to `hears`.
#[allow(clippy::too_many_arguments)]
fn fly_and_hear(world: &World, style: Style, family: Family, step: usize, start: Flight, within: f64, faster: f64, mut hears: impl FnMut(&Run)) -> Result<(Run, Vec<usize>, Flight), String> {
    let mut run = tutorial::start(world, step, family, &start);
    let (mut flight, mut mind, mut seen) = (start, Mind::new(step, &start, world.site.heading), vec![step]);
    let mut last = (usize::MAX, 0, None);
    let mut tracking = input::gamepad::Tracking::default();
    for _ in 0..(within / FRAME) as usize {
        if run.ended {
            return Ok((run, seen, flight));
        }
        let (next, keys, asked) = learn(world, style, &run, &flight, mind);
        mind = next;
        let stick = family == Family::Stick;
        if stick {
            (tracking, _) = input::gamepad::poll(&tracking, &[gladiator(&mind, flight.controls.throttle, flight.state.time)], &Default::default());
        }
        let none = Keys::new();
        let inputs = if stick { input::Inputs::new(&none, &tracking) } else { input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() } };
        if mind.levels {
            flight = session::flight::apply(world.aircraft, world.earth, world.site, &flight, input::Command::LevelTrim);
        }
        // The keys of the steps that ask for one, pressed half a second in.
        let press = match (STEPS[run.progress.step].name, mind.phase) {
            ("hold", (_, 30)) => Some(input::Command::ToggleAutopilot),
            ("flaps", (1, 30)) => Some(input::Command::FlapsDown),
            ("flaps", (3, 30)) => Some(input::Command::FlapsUp),
            ("approach", (1, 30)) | ("final", (1, 30 | 60)) => Some(input::Command::FlapsDown),
            ("around", (1, 30)) | ("around", (3, 30 | 60 | 90)) => Some(input::Command::FlapsUp),
            _ => None,
        };
        if let Some(command) = press {
            flight = session::flight::apply(world.aircraft, world.earth, world.site, &flight, command);
        }
        let flight_paused = Flight { paused: asked.paused, ..flight };
        let (was, from) = (run.progress, flight.state.pos);
        (run, flight) = tutorial::frame(world, &runway_30(), &run, &flight_paused, &inputs, &asked, FRAME);
        flight.paused = false;
        hears(&run);
        // On the runway, and not before it or on the last metres before it.
        let down = |f: &Flight| see(world, f).telemetry.on_ground;
        if STEPS[was.step].name == "land" && down(&flight) && !down(&flight_paused) {
            let past = -tutorial::arrival(world, &runway_30()).over(flight.state.pos).0;
            println!("touches down {past:.0} m past the threshold");
            if past < SHORTEST {
                return Err(format!("touches down {past:.0} m past the threshold"));
            }
        }
        // Placed elsewhere for a step: a little faster or slower than there.
        if faster != 0.0 && (flight.state.pos - from).length() > 100.0 {
            flight.state.vel += flight.state.vel.normalize() * faster * KNOT;
        }
        // The trim as a step leaves it, and the flaps before they go up.
        let (name, off) = (STEPS[was.step].name, was.coach.trim.off);
        if TRIMMED.iter().any(|(n, _)| *n == name) && if name == "flaps" && was.phase == 2 { run.progress.phase == 3 } else { was.step != run.progress.step && !STEPS[run.progress.step].aside } {
            println!("{name}: left with a force of {off:+.3}, trim {:+.3}", flight.controls.trim);
            let most = TRIMMED.iter().find(|(n, _)| *n == name).map_or(0.0, |(_, most)| *most);
            // First the speed, then the trim.
            let at_speed = was.coach.seen.is_none_or(|[_, speed, _]| speed.place().abs() < 1.0);
            if at_speed && off.abs() > most {
                return Err(format!("{name}: left out of trim, with a force of {off:+.3}"));
            }
        }
        if run.again > 0.0 {
            let t = see(world, &flight).telemetry;
            return Err(format!("a mistake in {}: {:.1} m/s, {:.0} m up, bank {:.0}, pitch {:.0}", STEPS[run.progress.step].name, t.ias, t.height, t.roll.to_degrees(), t.pitch.to_degrees()));
        }
        // Every ten seconds of the way down, with every change of the words.
        let coach = &run.progress.coach;
        if let Some([height, speed, track]) = coach.seen {
            let told = (run.progress.step, run.progress.phase, coach.said.advice);
            if told != last || ((flight.state.time * 6.0) as usize) % 60 == 0 && ((flight.state.time - FRAME) * 6.0) as usize % 60 != 0 {
                let t = see(world, &flight).telemetry;
                let (out, right) = tutorial::arrival(world, &runway_30()).over(flight.state.pos);
                println!("      {:>5.0} s {:?} {:?}: {out:.0} m out, {right:.0} right, {:.0} to go; {:.0} ft ({:.1}), {:.0} kt ({:.1}), HDG {:.0} to {} ({:.1}), {:.0} fpm, throttle {:.2}, flaps {:.2}", flight.state.time, coach.said.advice, run.progress.phase, coach.left, height.now / 0.3048, height.place(), speed.now / KNOT, speed.place(), t.heading.to_degrees(), tutorial::heading(coach.heading), track.place(), t.vertical_speed / 0.3048 * 60.0, flight.controls.throttle, flight.controls.flaps);
                last = told;
            }
        }
        if seen.last() != Some(&run.progress.step) {
            let t = see(world, &flight).telemetry;
            println!("{:>5.0} s, {}: {:.0} kt, {:.0} ft, {:.0} fpm, pitch {:.0}, bank {:.0}", flight.state.time - start.state.time, STEPS[run.progress.step].name, t.ias / KNOT, t.altitude / 0.3048, t.vertical_speed / 0.3048 * 60.0, t.pitch.to_degrees(), t.roll.to_degrees());
            seen.push(run.progress.step);
        }
    }
    Err(format!("not done after {within} s, {} go-arounds, in {}", run.arounds, STEPS[run.progress.step].name))
}

/// How the coach's words change on the way in: how long it is heard, min, how
/// often other words come, how often they are ones that went away in the 10 s
/// before, how often they lead the height the other way than ones of the 10 s
/// before, and how often a number changes while its words stay.
#[derive(Clone, Copy, Debug, Default)]
struct Heard {
    minutes: f64,
    words: f64,
    back: f64,
    turns: f64,
    numbers: f64,
}

/// Counts them a frame at a time; `gone`: the words that went away, and when, s.
#[derive(Clone, Debug, Default)]
struct Ear {
    heard: Heard,
    last: Option<(Advice, String)>,
    gone: Vec<(Advice, f64)>,
}

impl Ear {
    fn after(mut self, run: &Run) -> Ear {
        if run.card.is_some() || !matches!(STEPS[run.progress.step].name, "join" | "approach" | "final" | "land") {
            return self;
        }
        self.heard.minutes += FRAME / 60.0;
        let time = self.heard.minutes * 60.0;
        let said = run.progress.coach.said.advice.map(|a| (a, tutorial::sentence(run).unwrap_or_default()));
        match (&self.last, &said) {
            (Some((a, words)), Some((b, now))) if a == b => self.heard.numbers += f64::from(words != now),
            (last, now) => {
                if let Some((b, _)) = now {
                    let lately = || self.gone.iter().filter(|(_, at)| time - at <= 10.0);
                    self.heard.words += 1.0;
                    self.heard.back += f64::from(lately().any(|(a, _)| a == b));
                    self.heard.turns += f64::from(lately().any(|(a, _)| a.leads() * b.leads() < 0.0));
                }
                self.gone.extend(last.as_ref().map(|(a, _)| (*a, time)));
            }
        }
        Ear { last: said, ..self }
    }
}

/// The steps of a flight without a go-around.
fn in_order() -> Vec<usize> {
    (0..STEPS.len()).filter(|&n| !STEPS[n].aside).collect()
}

/// It stands on San Carlos's runway.
fn lands(flight: &Flight) {
    assert!(runway_30().holds(sim::geodesy::from_ecef(flight.state.pos)) && flight.state.vel.length() < 0.5 && !flight.state.crashed);
}

#[test]
fn a_learner_at_the_keyboard_flies_the_whole_tutorial() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let (run, seen, flight) = fly(world, Style::Careful, Family::Keys, 0, 1200.0, 0.0)?;
    assert!(run.ended);
    assert_eq!(seen, in_order());
    lands(&flight);
    assert_eq!(run.mistakes, 0);
    Ok(())
}

#[test]
fn sloppy_learners_fly_the_whole_tutorial_without_a_mistake() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let styles = [
        Style::Sloppy { overshoot: 50.0, bank: 12.0, level: 600.0, power: 0.0, past: 0.15, levels: false },
        Style::Sloppy { overshoot: 45.0, bank: -10.0, level: 1500.0, power: -0.04, past: 0.15, levels: false },
        Style::Sloppy { overshoot: 12.0, bank: 15.0, level: 1100.0, power: 0.04, past: 0.15, levels: false },
    ];
    // Each also a little faster or slower where a step places the aircraft.
    let flights: Vec<(Style, f64)> = styles.iter().flat_map(|&style| SPREAD.map(|faster| (style, faster))).collect();
    let flown = laps::parallel::map_singly(&flights, |_, &(style, faster)| {
        let world = &World { aircraft: &ac, earth: EARTH, site: &site };
        let what = format!("{style:?}, {faster:+} kt");
        let (run, seen, flight) = fly(world, style, Family::Keys, 0, 1500.0, faster).map_err(|e| format!("{what}: {e}"))?;
        lands(&flight);
        if (run.mistakes, run.arounds) != (0, 0) || seen != in_order() {
            return Err(format!("{what}: {} mistakes, {} go-arounds", run.mistakes, run.arounds));
        }
        println!("{what}: {:.1} min", flight.state.time / 60.0);
        Ok(())
    });
    let faults: Vec<String> = flown.into_iter().filter_map(Result::err).collect();
    assert!(faults.is_empty(), "{faults:#?}");
    Ok(())
}

/// Of the clumsy pilots, each with a lean, a throttle hand and a trim of its
/// own, hardly one goes around, whether it comes from the way to San Carlos
/// or from a go-around. The coach is calm: its words change less often than
/// `most`, each minute: other words, the same again within 10 s, the reverse
/// within 10 s, and another number in the same words. The pilots who come from
/// a go-around have less time on the final.
#[test]
fn clumsy_learners_land_on_the_approach_they_are_on() {
    let (ac, site) = (aircraft(), runway_31());
    let unit = |n: u32, what: u32| noise::xxh32(noise::LEARNER.key().0, &[n, what, 77]) as f64 / 4_294_967_296.0;
    for (name, most) in [("join", [4.8, 0.7, 0.4, 0.6]), ("around", [6.6, 1.6, 0.6, 0.6])] {
        let step = tutorial::named(name).unwrap();
        let fly = |n: u32| {
            let world = &World { aircraft: &ac, earth: EARTH, site: &site };
            let style = Style::Sloppy { overshoot: 0.0, bank: 30.0 * unit(n, 0) - 15.0, level: 0.0, power: 0.1 * unit(n, 1) - 0.05, past: 0.3 * unit(n, 3), levels: false };
            let mut start = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
            start.controls.trim += 0.1 * unit(n, 2) - 0.05;
            let mut ear = Ear::default();
            let (run, ..) = fly_and_hear(world, style, Family::Keys, step, start, 1000.0, 0.0, |run| ear = std::mem::take(&mut ear).after(run)).map_err(|e| format!("{style:?}: {e}"))?;
            assert_eq!(run.mistakes, 0, "{style:?}");
            if run.arounds == 0 { Ok(ear.heard) } else { Err(format!("{style:?}: {} go-arounds", run.arounds)) }
        };
        let (landed, faults): (Vec<_>, Vec<_>) = laps::parallel::map_singly(&(0..PILOTS).collect::<Vec<_>>(), |_, &n| fly(n)).into_iter().partition(Result::is_ok);
        let faults: Vec<String> = faults.into_iter().filter_map(Result::err).collect();
        let heard: Vec<Heard> = landed.into_iter().filter_map(Result::ok).collect();
        let minutes: f64 = heard.iter().map(|h| h.minutes).sum();
        let rates = [|h: &Heard| h.words, |h: &Heard| h.back, |h: &Heard| h.turns, |h: &Heard| h.numbers].map(|of| heard.iter().map(of).sum::<f64>() / minutes);
        println!("{name}: other words, again, the reverse, numbers: {rates:.2?} a minute");
        assert!(rates.iter().zip(most).all(|(rate, most)| *rate < most), "{name}: {rates:.2?} a minute, at most {most:?}");
        println!("{name}: {} of {PILOTS} land; {faults:#?}", PILOTS - faults.len() as u32);
        assert!(faults.len() <= 1, "{name}: {faults:#?}");
    }
}

/// One who presses the trim for level flight wherever the coach asks for trim
/// has done what it asks: it does not ask again, and the lesson on trim
/// goes on.
#[test]
fn a_press_of_level_trim_answers_the_coach() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let style = Style::Sloppy { overshoot: 12.0, bank: 5.0, level: 1100.0, power: 0.0, past: 0.0, levels: true };
    for family in [Family::Keys, Family::Stick] {
        let (run, seen, flight) = fly(world, style, family, 0, 1500.0, 0.0).map_err(|e| format!("{family:?}: {e}"))?;
        lands(&flight);
        assert_eq!((run.mistakes, seen), (0, in_order().into_iter().filter(|&n| STEPS[n].only.is_none_or(|only| only == family)).collect()), "{family:?}");
    }
    Ok(())
}

/// The lesson on trim with the hands off the stick: each way out of a trim that
/// needs no push. A press of level trim on a card does nothing: the lesson
/// begins out of trim. A press in the step, and the trim held without a push,
/// go on to its end.
#[test]
fn the_lesson_on_trim_ends_for_one_who_never_pushes() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let step = tutorial::named("trim").unwrap();
    let start = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
    let level = |f: &Flight| session::flight::apply(&ac, EARTH, &site, f, input::Command::LevelTrim);
    for (what, on_card, after) in [("on a card", true, None), ("in the step", false, Some(true)), ("by hand", false, Some(false))] {
        let (mut run, mut flight, mut time) = (tutorial::start(world, step, Family::Pad, &start), start, 0.0);
        while run.card.is_some() {
            flight = if on_card { level(&flight) } else { flight };
            (run, flight) = tutorial::frame(world, &runway_30(), &run, &flight, &input::Inputs { keys: &Keys::new(), pad: None, pad_before: None, duty: Default::default() }, &Asked { chosen: true, ..Asked::default() }, FRAME);
        }
        if on_card {
            for _ in 0..(3.0 / FRAME) as usize {
                (run, flight) = tutorial::frame(world, &runway_30(), &run, &flight, &input::Inputs { keys: &Keys::new(), pad: None, pad_before: None, duty: Default::default() }, &Asked::default(), FRAME);
            }
            let up = see(world, &flight).telemetry.vertical_speed / 0.3048 * 60.0;
            assert!(flight.controls.trim == start.controls.trim && run.progress.phase == 0 && up > 300.0, "{what}: trim {:+.3}, {up:.0} ft/min", flight.controls.trim);
            continue;
        }
        let mut mind = Mind::new(step, &flight, site.heading);
        while run.progress.step == step {
            let t = see(world, &flight).telemetry;
            // The trim first, and only then what the words say.
            let keys: Keys = if after == Some(true) { Keys::new() } else if time < 2.0 { ["KeyT".to_string()].into() } else {
                let (next, keys, _) = learn(world, Style::Careful, &run, &flight, mind);
                mind = next;
                keys
            };
            flight = if after == Some(true) && (time * 60.0) as usize == 60 { level(&flight) } else { flight };
            (run, flight) = tutorial::frame(world, &runway_30(), &run, &flight, &input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() }, &Asked::default(), FRAME);
            time += FRAME;
            assert!(run.mistakes == 0 && time < 120.0, "{what}: phase {} after {time:.0} s, {:.0} ft/min, trim {:+.3}", run.progress.phase, t.vertical_speed * 196.85, flight.controls.trim);
        }
        println!("{what}: {time:.0} s");
    }
    Ok(())
}

/// One who holds the trim on after it is right is told to release it, and it does
/// not run away: it runs faster the longer it is held.
#[test]
fn one_who_holds_the_trim_too_long_is_told_to_release_it() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let style = Style::Sloppy { overshoot: 0.0, bank: 0.0, level: 0.0, power: 0.0, past: 4.0, levels: false };
    let step = tutorial::named("slow").unwrap();
    let start = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
    let (mut told, mut asked, mut most) = (false, false, 0.0f64);
    let _ = fly_and_hear(world, style, Family::Keys, step, start, 45.0, 0.0, |run| {
        let coach = &run.progress.coach;
        if STEPS[run.progress.step].name == "slow" {
            asked |= coach.said.advice == Some(Advice::TrimUp);
            told |= coach.said.advice == Some(Advice::ReleaseUp);
            most = if told { most.max(-coach.trim.off) } else { most };
        }
    });
    println!("the push against the trim at most {most:.3}");
    assert!(asked && told && most < 0.35, "asked {asked}, told {told}, a push of {most:.3}");
    Ok(())
}

/// In the lesson on trim, one who trims too far each time hears that the nose
/// rises, and that it falls only a time after that, and the reverse.
#[test]
fn the_words_on_the_nose_do_not_turn_round_in_a_few_seconds() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let step = tutorial::named("trim").unwrap();
    let start = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
    let (mut run, mut flight) = (read(tutorial::start(world, step, Family::Keys, &start)), start);
    let (mut last, mut heard): (Option<(Advice, f64)>, Vec<Advice>) = (None, Vec::new());
    for frame in 0..(90.0 / FRAME) as usize {
        let time = frame as f64 * FRAME;
        let step_now = run.progress.step;
        // The trim one way for a second and a half, and then the other way.
        let key = if time % 8.0 < 1.7 { Some("KeyT") } else if (4.0..5.7).contains(&(time % 8.0)) { Some("KeyG") } else { None };
        let keys: Keys = key.into_iter().map(str::to_string).collect();
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
        (run, flight) = tutorial::frame(world, &runway_30(), &run, &flight, &inputs, &Asked::default(), FRAME);
        if run.progress.step != step_now || run.again > 0.0 {
            break;
        }
        if let Some(said) = run.progress.coach.said.advice {
            if let Some((was, at)) = last.filter(|(was, _)| *was != said) {
                assert!(time - at >= 10.0, "{was:?}, and {said:?} {:.1} s later", time - at);
            }
            if heard.last() != Some(&said) {
                heard.push(said);
            }
            last = Some((said, time));
        }
    }
    println!("{heard:?}");
    assert!(!heard.is_empty(), "no words on the nose");
    Ok(())
}

/// The steps that begin with less power say that the throttle is closed to one
/// who has closed it, and ask for less of the others.
#[test]
fn a_closed_throttle_is_not_to_be_closed() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    for name in ["approach", "final"] {
        let step = tutorial::named(name).unwrap();
        let start = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
        for (throttle, closed) in [(0.0, true), (0.4, false)] {
            let start = Flight { state: sim::State { vel: start.state.vel * 1.2, ..start.state }, controls: sim::Controls { throttle, ..start.controls }, ..start };
            let run = read(tutorial::start(world, step, Family::Pad, &start));
            let none = Keys::new();
            let inputs = input::Inputs { keys: &none, pad: None, pad_before: None, duty: Default::default() };
            let (run, _) = tutorial::frame(world, &runway_30(), &run, &start, &inputs, &Asked::default(), FRAME);
            let words = tutorial::sentence(&run).unwrap();
            assert_eq!((words.contains("THE THROTTLE IS CLOSED."), words.contains("[L1]")), (closed, !closed), "{name}, throttle {throttle}: {words}");
        }
    }
    Ok(())
}

/// The throttle closed 130 ft above the runway, off the heading too: within two
/// seconds the coach asks for power, whatever it says of the turn, and no card
/// stops the flight from there to the runway.
#[test]
fn power_near_the_ground_comes_before_a_turn() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let step = tutorial::named("final").unwrap();
    assert_eq!(tutorial::cards(STEPS[tutorial::named("land").unwrap()].id).count(), 0);
    let start = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), Place::Final { out: 650.0, knots: 65.0, flaps: 1.0 })?;
    let (mut run, mut flight) = (read(tutorial::start(world, step, Family::Keys, &start)), start);
    let mut hand = Hand::on(&flight.controls);
    let (mut closed, mut turns) = (None, false);
    for frame in 0..(20.0 / FRAME) as usize {
        let time = frame as f64 * FRAME;
        let seen = see(world, &flight);
        let up = seen.telemetry.altitude - tutorial::arrival(world, &runway_30()).field;
        // Off to the left until the coach says so, and then the throttle closed.
        let (next, pitch) = hand.hold(&seen, start_pitch(world, &start));
        hand = next;
        let said = run.progress.coach.said.advice;
        turns |= said == Some(Advice::Right);
        if turns && closed.is_none() && up < 130.0 * 0.3048 {
            closed = Some(time);
        }
        let throttle = if closed.is_some() { 0.0 } else { start.controls.throttle };
        let keys = hands(&Wanted { pitch, roll: bank(&seen, if turned(runway_30().heading, seen.telemetry.heading) > -0.2 { -0.1 } else { 0.0 }), yaw: 0.0, throttle, brake: false }, &flight.controls);
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
        (run, flight) = tutorial::frame(world, &runway_30(), &run, &flight, &inputs, &Asked::default(), FRAME);
        if let Some(from) = closed {
            if run.progress.coach.said.advice.is_some_and(Advice::is_power) {
                println!("power after {:.1} s, {:.0} ft up", time - from, up / 0.3048);
                assert!(time - from < 2.0, "power after {:.1} s", time - from);
                return Ok(());
            }
        }
    }
    Err(format!("no word on power; closed at {closed:?}"))
}

/// The attitude that a flight starts with, rad.
fn start_pitch(world: &World, start: &Flight) -> f64 {
    see(world, start).telemetry.pitch
}

/// One who holds the trim key much too long goes past, is told so, trims back
/// and lets go.
#[test]
fn a_learner_who_trims_too_far_comes_back() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let step = tutorial::named("trim").unwrap();
    for past in [0.0, 0.3, 0.5, 0.6] {
        let style = Style::Sloppy { overshoot: 0.0, bank: 0.0, level: 0.0, power: 0.1, past, levels: false };
        let start = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
        let (mut run, mut flight, mut mind) = (tutorial::start(world, step, Family::Keys, &start), start, Mind::new(step, &start, site.heading));
        let (mut time, mut least, mut falls) = (0.0, f64::INFINITY, false);
        while run.progress.step == step {
            let (next, keys, asked) = learn(world, style, &run, &flight, mind);
            mind = next;
            let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
            (run, flight) = tutorial::frame(world, &runway_30(), &run, &flight, &inputs, &asked, FRAME);
            time += FRAME;
            least = least.min(flight.controls.trim);
            falls |= run.progress.coach.said.advice == Some(Advice::Falls);
            assert!(run.mistakes == 0 && time < 90.0, "{past} s too long: {} mistakes after {time:.0} s", run.mistakes);
        }
        println!("{past} s too long: down to a trim of {least:+.3}, left at {:+.3} after {time:.0} s", flight.controls.trim);
        assert!(past < 0.5 || falls, "{past} s too long: not told");
    }
    Ok(())
}

/// Come in too high, both kinds of learner go around, fly the pattern and
/// land.
#[test]
fn an_approach_that_is_too_high_goes_around_and_lands() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let at = |name: &str| tutorial::named(name).unwrap();
    for (style, faster) in [Style::Careful, Style::Sloppy { overshoot: 0.0, bank: 12.0, level: 0.0, power: 0.0, past: 0.15, levels: false }].into_iter().flat_map(|style| SPREAD.map(|faster| (style, faster))) {
        let mut start = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), Place::Final { out: 1300.0, knots: 75.0 + faster, flaps: 1.0 / 3.0 })?;
        start.state.pos += start.state.pos.normalize() * 80.0;
        let (run, seen, flight) = fly_on(world, style, Family::Keys, at("final"), start, 900.0, faster).map_err(|e| format!("{style:?}: {e}"))?;
        lands(&flight);
        assert!(run.mistakes == 0 && run.arounds == 1, "{style:?}: {} mistakes, {} go-arounds", run.mistakes, run.arounds);
        let around = seen.iter().rposition(|&n| n == at("around")).unwrap();
        assert_eq!(seen[around..], ["around", "join", "approach", "final", "land", "stop"].map(at), "{style:?}");
    }
    Ok(())
}

/// The level step wants a height without a word of it: the climb before
/// it has come so high.
#[test]
fn the_climb_ends_where_the_level_step_can() {
    let done = |name: &str| STEPS[tutorial::named(name).unwrap()].done;
    let (Done::Height(climbed), Done::Level { height, .. }) = (done("climb"), done("level")) else { panic!("other steps") };
    assert!(climbed >= height, "{climbed} ft climbed, {height} ft wanted");
}

#[test]
fn the_tap_step_is_for_keys_alone() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let (_, seen, _) = fly(world, Style::Careful, Family::Pad, 0, 1200.0, 0.0)?;
    let tap = tutorial::named("tap").unwrap();
    assert!(!seen.contains(&tap));
    assert_eq!(seen.len(), in_order().len() - 1);
    Ok(())
}

#[test]
fn every_step_starts_in_its_place_and_holds_there_hands_off() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let field = tutorial::field(world);
    let way = tutorial::arrival(world, &runway_30());
    for (n, step) in STEPS.iter().enumerate() {
        let flight = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), step.from)?;
        let t = see(world, &flight).telemetry;
        let (_, across) = tutorial::on_runway(world, flight.state.pos);
        if matches!(step.from, Place::Runway | Place::Rolling { .. } | Place::Climbing { .. }) {
            assert!(across.abs() < 3.0, "{}: starts {across:.1} m off the centre line", step.name);
            assert!(turned(site.heading, t.heading).abs() < 0.1, "{}: starts pointing off the runway", step.name);
        }
        match step.from {
            Place::Runway => assert!(t.on_ground && t.ias < 1.0, "{}", step.name),
            Place::Rolling { knots } => assert!(t.on_ground && (t.ias / KNOT - knots).abs() < 2.0, "{}: {} kt", step.name, t.ias / KNOT),
            Place::Climbing { feet } => assert!(!t.on_ground && ((t.altitude - field) / 0.3048 - feet).abs() < 20.0, "{}", step.name),
            Place::Cruise { .. } | Place::Slow { .. } | Place::Holding | Place::Inbound => {
                let knots = if let Place::Slow { knots } = step.from { knots } else { 95.0 };
                println!("{}: {:.1} kt, {:.0} ft, {:.0} fpm, trim {:.2}, throttle {:.2}", step.name, t.ias / KNOT, t.altitude / 0.3048, t.vertical_speed / 0.3048 * 60.0, flight.controls.trim, flight.controls.throttle);
                assert!((t.ias / KNOT - knots).abs() < 2.0 && (t.altitude / 0.3048 - tutorial::HIGH).abs() < 50.0 && t.vertical_speed.abs() < 1.5, "{}", step.name);
            }
            Place::Final { out, knots, flaps } => {
                let (at, right) = way.over(flight.state.pos);
                let off = t.altitude - way.field - way.height(at);
                println!("{}: {at:.0} m out, {right:.1} m right, {off:.1} m off the slope, {:.1} kt, {:.0} fpm, throttle {:.2}", step.name, t.ias / KNOT, t.vertical_speed / 0.3048 * 60.0, flight.controls.throttle);
                assert!((at - out).abs() < 5.0 && right.abs() < 5.0 && off.abs() < 6.0 && (t.ias / KNOT - knots).abs() < 3.0 && flight.controls.flaps == flaps, "{}", step.name);
            }
            Place::Stalled => assert!(t.stalled && (t.altitude / 0.3048 - tutorial::HIGH).abs() < 300.0, "{}", step.name),
        }
        // Hands off, no mistake: five seconds, and on the roll, where
        // the propeller swings the nose and the learner steers, three.
        let hands_off = if matches!(step.from, Place::Rolling { .. }) { 3.0 } else { 5.0 };
        let mut run = read(tutorial::start(world, n, Family::Keys, &flight));
        let mut now = flight;
        let keys = Keys::new();
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
        for frame in 0..(hands_off / FRAME) as usize {
            (run, now) = tutorial::frame(world, &runway_30(), &run, &now, &inputs, &Asked::default(), FRAME);
            assert!(run.again == 0.0, "{}: a mistake {:.2} s hands off", step.name, frame as f64 * FRAME);
        }
    }
    Ok(())
}

#[test]
fn leaving_the_runway_on_the_roll_starts_the_step_again_at_its_place() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let step = tutorial::named("roll-out").unwrap();
    let flight = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
    let (mut run, mut now) = (read(tutorial::start(world, step, Family::Keys, &flight)), flight);
    // Full right rudder at full power: off the side.
    let wanted = Wanted { pitch: 0.0, roll: 0.0, yaw: 1.0, throttle: 1.0, brake: false };
    let mut frames = 0;
    while run.mistakes == 0 {
        let keys = hands(&wanted, &now.controls);
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
        (run, now) = tutorial::frame(world, &runway_30(), &run, &now, &inputs, &Asked::default(), FRAME);
        frames += 1;
        assert!(frames < 1200, "still on the runway after 20 s");
    }
    let (_, across) = tutorial::on_runway(world, now.state.pos);
    assert!(across > site.width / 2.0, "TRY AGAIN at {across:.1} m right of the centre line");
    // The picture holds, then the step starts again where it starts.
    let keys = Keys::new();
    let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
    for _ in 0..(tutorial::AGAIN / FRAME).ceil() as usize + 2 {
        (run, now) = tutorial::frame(world, &runway_30(), &run, &now, &inputs, &Asked::default(), FRAME);
    }
    assert_eq!((run.progress.step, run.again), (step, 0.0));
    let (_, across) = tutorial::on_runway(world, now.state.pos);
    assert!(across.abs() < 3.0, "started again {across:.1} m off the centre line");
    Ok(())
}

#[test]
fn a_crash_starts_the_step_again_at_its_place() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    // The step, and the one that starts again.
    for (name, back) in [("climb", "climb"), ("final", "final"), ("land", "land"), ("around", "final")] {
        let [step, back] = [name, back].map(|n| tutorial::named(n).unwrap());
        let flight = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
        let (mut run, mut now) = (read(tutorial::start(world, step, Family::Keys, &flight)), flight);
        // The stick full forward at full power: into the ground.
        let wanted = Wanted { pitch: -1.0, roll: 0.0, yaw: 0.0, throttle: 1.0, brake: false };
        let mut frames = 0;
        while run.mistakes == 0 {
            let keys = hands(&wanted, &now.controls);
            let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
            (run, now) = tutorial::frame(world, &runway_30(), &read(run), &now, &inputs, &Asked::default(), FRAME);
            frames += 1;
            assert!(frames < 3600, "no crash after a minute");
        }
        assert!(now.state.crashed, "TRY AGAIN without a crash");
        let keys = Keys::new();
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
        for _ in 0..(tutorial::AGAIN / FRAME).ceil() as usize + 2 {
            (run, now) = tutorial::frame(world, &runway_30(), &run, &now, &inputs, &Asked::default(), FRAME);
        }
        assert_eq!((run.progress.step, run.again), (back, 0.0));
        let t = see(world, &now).telemetry;
        assert!(!now.state.crashed && !t.on_ground, "started again on the ground");
        let (out, right) = tutorial::arrival(world, &runway_30()).over(now.state.pos);
        assert!(name == "climb" || out < 4000.0 && right.abs() < 10.0, "{name}: started again {out:.0} m from the runway");
    }
    Ok(())
}

#[test]
fn a_short_press_in_the_autopilot_step_closes_the_list_and_a_long_one_engages() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let step = tutorial::named("hold").unwrap();
    let flight = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
    let (mut run, mut now) = (tutorial::start(world, step, Family::Pad, &flight), flight);
    let pad = |x: bool| input::Pad {
        id: "Steam Deck (STANDARD GAMEPAD Vendor: 28de Product: 1205)".into(),
        mapping: "standard".into(),
        axes: vec![0.0; 4],
        buttons: (0..17).map(|b| if b == 2 && x { 1.0 } else { 0.0 }).collect(),
        ..input::Pad::default()
    };
    let keys = Keys::new();
    let mut before = pad(false);
    // A tap of X (0.1 s), a second's rest, then X held for 0.7 s.
    let presses: Vec<bool> = [(false, 30), (true, 6), (false, 60), (true, 42), (false, 30)].iter().flat_map(|&(x, n)| std::iter::repeat_n(x, n)).collect();
    let mut tapped_at = None;
    for (frame, &x) in presses.iter().enumerate() {
        let now_pad = pad(x);
        let inputs = input::Inputs { keys: &keys, pad: Some(&now_pad), pad_before: Some(&before), duty: Default::default() };
        (run, now) = tutorial::frame(world, &runway_30(), &run, &now, &inputs, &Asked::default(), FRAME);
        before = now_pad;
        assert!(!now.actions.open, "the Actions list open at frame {frame}");
        if run.progress.tapped && tapped_at.is_none() {
            tapped_at = Some(frame);
            assert_eq!(run.progress.step, step, "a tap ended the step");
        }
    }
    assert!(tapped_at.is_some_and(|f| f < 40), "the tap was not seen: {tapped_at:?}");
    assert_eq!(STEPS[run.progress.step].name, "menu", "the long press did not engage the autopilot");
    assert!(now.autopilot.engaged);
    assert_eq!(run.mistakes, 0);
    Ok(())
}

#[test]
fn a_step_the_family_does_not_see_moves_on_to_the_next() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let tap = tutorial::named("tap").unwrap();
    let flight = Flight::on_runway(&ac, EARTH, &site);
    let mut run = tutorial::begin(tap, Family::Pad);
    let mut now = flight;
    let keys = Keys::new();
    let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
    for _ in 0..3 {
        (run, now) = tutorial::frame(world, &runway_30(), &run, &now, &inputs, &Asked::default(), FRAME);
    }
    assert_eq!(STEPS[run.progress.step].name, "roll");
    Ok(())
}

/// Learners at the keyboard in the tap step, keyed by the learner's
/// and the press's number (`noise::LEARNER`): each press `press` s long,
/// within the range, then a gap of 0.05 to 0.7 s. Each finishes, with no
/// mistake; returns the time half of them took, and the slowest.
fn tap_step(press: (f64, f64), learners: u32) -> Result<(f64, f64), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let step = tutorial::named("tap").unwrap();
    let start = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
    let unit = |learner: u32, n: u32, what: u32| noise::xxh32(noise::LEARNER.key().0, &[learner, n, what]) as f64 / 4_294_967_296.0;
    let mut times = Vec::new();
    for learner in 0..learners {
        let (mut run, mut now) = (tutorial::start(world, step, Family::Keys, &start), start);
        let (mut n, mut until, mut down, mut time) = (0, 0.0, false, 0.0);
        while STEPS[run.progress.step].name == "tap" {
            if time >= until {
                down = !down;
                until = time + if down { press.0 + (press.1 - press.0) * unit(learner, n, 0) } else { 0.05 + 0.65 * unit(learner, n, 1) };
                n += !down as u32;
            }
            let keys: Keys = if down { ["KeyS".to_string()].into_iter().collect() } else { Keys::new() };
            let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
            (run, now) = tutorial::frame(world, &runway_30(), &run, &now, &inputs, &Asked::default(), FRAME);
            time += FRAME;
            assert_eq!(run.mistakes, 0, "learner {learner}");
            assert!(time < 20.0, "learner {learner}: still in the step after 20 s, {} taps of {n} presses", run.progress.taps);
        }
        times.push(time);
    }
    times.sort_by(f64::total_cmp);
    Ok((times[times.len() / 2], times[times.len() - 1]))
}

/// A first-timer told to tap: presses of 0.05 to 0.6 s, all quick
/// enough to count.
#[test]
fn uneven_taps_finish_the_tap_step_in_a_few_seconds() -> Result<(), String> {
    let (half, slowest) = tap_step((0.05, 0.6), 40)?;
    println!("40 uneven tappers: half done by {half:.1} s, the slowest {slowest:.1} s");
    assert!(slowest < 6.0, "the slowest uneven tapper took {slowest:.1} s");
    Ok(())
}

/// A slow presser who holds every press 0.8 to 1.5 s, past full force:
/// no press counts as a tap, and the step still ends, after six presses
/// or 12 s.
#[test]
fn a_slow_presser_is_not_kept_in_the_tap_step() -> Result<(), String> {
    let (half, slowest) = tap_step((0.8, 1.5), 40)?;
    println!("40 slow pressers: half done by {half:.1} s, the slowest {slowest:.1} s");
    assert!(slowest <= 12.0 + 1.5 + 0.1, "the slowest slow presser took {slowest:.1} s");
    Ok(())
}

/// The airspeeds that the cards name are this aircraft's: the stall with the
/// wings level, and at the load of a level turn at 60 degrees of bank, 2 (POH
/// figure 5-3: 53 and 75 KCAS); and flaps lower the stall, raise the nose and
/// cost airspeed.
#[test]
fn the_numbers_on_the_cards_are_the_aircraft_s() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let cruise = tutorial::place(world, &runway_30(), &Flight::on_runway(&ac, EARTH, &site), Place::Cruise { feet: tutorial::HIGH, off: 0.0 })?;
    // At idle, the nose raised at this load until the stall: its airspeed
    // at a load of 1, as the lift goes with the square of the airspeed. The
    // load falls as the wing lets go.
    let stall = |from: Flight, load: f64| -> Result<f64, String> {
        let think = |held: f64, seen: &Seen| {
            let t = &seen.telemetry;
            // A little more where it sinks: at idle it would sink on without a stall.
            let off = load + (-0.05 * t.vertical_speed).clamp(0.0, 0.3) - seen.state.load_factor;
            let held = (held + 1.5 * off * FRAME).clamp(-1.0, 1.0);
            (held, Wanted { pitch: (held + 0.3 * off).clamp(-1.0, 1.0), roll: bank(seen, 0.0), yaw: 0.0, throttle: if t.ias > 90.0 * KNOT && load > 1.0 { 1.0 } else { 0.0 }, brake: false })
        };
        let end = session::pilot::fly(world, from, from.controls.pitch, 60.0, "to the stall", think, |seen| seen.telemetry.stalled)?;
        let seen = see(world, &end);
        let (knots, load) = (seen.telemetry.ias / KNOT, end.state.load_factor);
        println!("the stall at {knots:.1} kt, load {load:.2}: {:.1} kt at 1", knots / load.sqrt());
        Ok(knots / load.sqrt())
    };
    let (level, loaded) = (stall(cruise, 1.0)?, stall(cruise, 2.0)?);
    let down = session::pilot::wait(world, session::flight::apply(&ac, EARTH, &site, &cruise, input::Command::FlapsDown), 4.0);
    let (before, after) = (see(world, &cruise).telemetry, see(world, &down).telemetry);
    println!("flaps 10, 4 s hands off: the nose {:.1} degrees up, {:.1} kt slower", (after.pitch - before.pitch).to_degrees(), (before.ias - after.ias) / KNOT);
    let flaps = stall(down, 1.0)?;
    assert!((level - 53.0).abs() < 3.0, "{level:.1} kt");
    for one in [level, loaded] {
        assert!((one * 2f64.sqrt() - 75.0).abs() < 4.0, "{:.1} kt at a load of 2", one * 2f64.sqrt());
    }
    assert!(flaps < level - 0.5 && after.ias < before.ias && after.pitch > before.pitch, "{flaps:.1} kt");
    Ok(())
}

/// A flight handed over by a version that wrote the step as its number and
/// had no cards goes on in the same step.
#[test]
fn an_older_version_s_tutorial_goes_on() {
    let run = tutorial::begin(tutorial::named("hold").unwrap(), Family::Pad);
    let mut old = serde_json::to_value(run).unwrap();
    assert_eq!(old["progress"]["step"], "hold");
    old.as_object_mut().unwrap().remove("card");
    let progress = old["progress"].as_object_mut().unwrap();
    progress.insert("step".into(), 12.into());
    progress.remove("phase");
    progress.remove("met");
    // One saved before the coach knew the trim, and before it was calm.
    progress.remove("closed").unwrap();
    let coach = progress["coach"].as_object_mut().unwrap();
    for new in ["trim", "quiet", "led", "short"] {
        coach.remove(new).unwrap();
    }
    coach.insert("counted".into(), 0.0.into());
    assert_eq!(serde_json::from_value::<Run>(old).unwrap(), run);
}
