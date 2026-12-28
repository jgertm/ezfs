//! The tutorial flown from start to end through `tutorial::frame`, the
//! page's own frame step, from Palo Alto's runway 31 over an earth with
//! no terrain: by a careful learner, and by sloppy ones who wander off
//! the heading, level off anywhere from 600 to 1500 ft and never quite
//! level the wings, with no mistake. Also: every step's start holds
//! hands off without a mistake, a short press of the Actions button in
//! the autopilot step closes the list it opens, and a crash or the
//! wheels off the pavement starts the step again.

use input::Keys;
use session::airport::{Airport, Site};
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
    /// ft, after an overshoot.
    Sloppy { overshoot: f64, bank: f64, level: f64 },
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
}

impl Mind {
    fn new(step: usize, flight: &Flight, heading: f64) -> Mind {
        Mind { step, hand: Hand::on(&flight.controls), straight: Straight::from(flight, heading), frames: 0, keep: 0.0, height: 0.0, phase: (0, 0) }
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
    let mut mind = if mind.step == p.step { mind } else { Mind { keep: t.heading, height: t.altitude, ..Mind::new(p.step, flight, world.site.heading) } };
    mind.frames += 1;
    mind.phase = if mind.phase.0 == p.phase { (p.phase, mind.phase.1 + 1) } else { (p.phase, 1) };
    // A card: read, and on.
    if run.card.is_some() {
        return (Mind { frames: 0, phase: (p.phase, 0), ..mind }, Keys::new(), Asked { chosen: true, ..Asked::default() });
    }
    let sloppy = matches!(style, Style::Sloppy { .. });
    // The bank a hand leaves in the steps at height, rad.
    let lean = if sloppy { 0.15 } else { 0.0 };
    let idle = Wanted { pitch: 0.0, roll: 0.0, yaw: 0.0, throttle: flight.controls.throttle, brake: false };
    let both = |ways: [bool; 2]| if ways[0] { -0.8 } else { 0.8 };
    let mut asked = Asked::default();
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
                Style::Careful => if p.ways[1] { 0.0 } else { -0.42 },
                // Banked on well past the change the step asks for,
                // then rolled out short of level.
                Style::Sloppy { overshoot, bank, .. } => {
                    if -turned(mind.keep, t.heading) < overshoot.to_radians() { -0.45 } else { -bank.to_radians() }
                }
            };
            Wanted { pitch, roll: bank(&seen, wanted), throttle: 1.0, ..idle }
        }
        "level" => {
            let (feet, off) = match style {
                Style::Careful => (tutorial::LEVEL, 0.0),
                Style::Sloppy { bank, level, .. } => (level, -bank.to_radians()),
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
        // The button, then hands off.
        "trim" => return (mind, Keys::new(), asked),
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
        "hold" => return (mind, Keys::new(), asked),
        "menu" => {
            asked.paused = (30..60).contains(&mind.frames);
            return (mind, Keys::new(), asked);
        }
        other => panic!("no learner for {other}"),
    };
    (mind, hands(&wanted, &flight.controls), asked)
}

/// Flies the tutorial from `step` until it ends, at most `within`
/// seconds; returns the run and the steps seen, in order.
fn fly(world: &World, style: Style, family: Family, step: usize, within: f64) -> Result<(Run, Vec<usize>, Flight), String> {
    let field = tutorial::field(world);
    let start = tutorial::place(world, &Flight::on_runway(world.aircraft, world.earth, world.site), STEPS[step].from)?;
    let mut run = tutorial::start(world, step, family, &start);
    let (mut flight, mut mind, mut seen) = (start, Mind::new(step, &start, world.site.heading), vec![step]);
    for _ in 0..(within / FRAME) as usize {
        if run.ended {
            return Ok((run, seen, flight));
        }
        let (next, keys, asked) = learn(world, style, &run, &flight, mind);
        mind = next;
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
        // The keys of the steps that ask for one, pressed half a second in.
        let press = match (STEPS[run.progress.step].name, mind.phase) {
            ("hold", (_, 30)) => Some(input::Command::ToggleAutopilot),
            ("trim", (0, 30)) => Some(input::Command::LevelTrim),
            ("flaps", (1, 30)) => Some(input::Command::FlapsDown),
            ("flaps", (3, 30)) => Some(input::Command::FlapsUp),
            _ => None,
        };
        if let Some(command) = press {
            flight = session::flight::apply(world.aircraft, world.earth, world.site, &flight, command);
        }
        let flight_paused = Flight { paused: asked.paused, ..flight };
        (run, flight) = tutorial::frame(world, field, &run, &flight_paused, &inputs, &asked, FRAME);
        flight.paused = false;
        if run.again > 0.0 {
            let t = see(world, &flight).telemetry;
            return Err(format!("a mistake in {}: {:.1} m/s, {:.0} m up, bank {:.0}, pitch {:.0}", STEPS[run.progress.step].name, t.ias, t.height, t.roll.to_degrees(), t.pitch.to_degrees()));
        }
        if seen.last() != Some(&run.progress.step) {
            let t = see(world, &flight).telemetry;
            println!("{:>5.0} s, {}: {:.0} kt, {:.0} ft, {:.0} fpm, pitch {:.0}, bank {:.0}", flight.state.time - start.state.time, STEPS[run.progress.step].name, t.ias / KNOT, t.altitude / 0.3048, t.vertical_speed / 0.3048 * 60.0, t.pitch.to_degrees(), t.roll.to_degrees());
            seen.push(run.progress.step);
        }
    }
    Err(format!("not done after {within} s, in {}", STEPS[run.progress.step].name))
}

#[test]
fn a_learner_at_the_keyboard_flies_the_whole_tutorial() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let (run, seen, _) = fly(world, Style::Careful, Family::Keys, 0, 600.0)?;
    assert!(run.ended);
    assert_eq!(seen, (0..STEPS.len()).collect::<Vec<_>>());
    assert_eq!(run.mistakes, 0);
    Ok(())
}

#[test]
fn sloppy_learners_fly_the_whole_tutorial_without_a_mistake() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let styles = [
        Style::Sloppy { overshoot: 50.0, bank: 12.0, level: 600.0 },
        Style::Sloppy { overshoot: 45.0, bank: -10.0, level: 1500.0 },
        Style::Sloppy { overshoot: 12.0, bank: 15.0, level: 1100.0 },
    ];
    for style in styles {
        let (run, seen, flight) = fly(world, style, Family::Keys, 0, 900.0).map_err(|e| format!("{style:?}: {e}"))?;
        let t = see(world, &flight).telemetry;
        println!("{style:?}: ends {:.0} degrees from the runway's heading at {:.0} ft", turned(site.heading, t.heading).to_degrees(), t.altitude / 0.3048);
        assert!(run.ended && run.mistakes == 0, "{style:?}");
        assert_eq!(seen, (0..STEPS.len()).collect::<Vec<_>>(), "{style:?}");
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
    let (_, seen, _) = fly(world, Style::Careful, Family::Pad, 0, 600.0)?;
    let tap = tutorial::named("tap").unwrap();
    assert!(!seen.contains(&tap));
    assert_eq!(seen.len(), STEPS.len() - 1);
    Ok(())
}

#[test]
fn every_step_starts_in_its_place_and_holds_there_hands_off() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let field = tutorial::field(world);
    for (n, step) in STEPS.iter().enumerate() {
        let flight = tutorial::place(world, &Flight::on_runway(&ac, EARTH, &site), step.from)?;
        let t = see(world, &flight).telemetry;
        let (_, across) = tutorial::on_runway(world, flight.state.pos);
        assert!(across.abs() < if matches!(step.from, Place::Slow { .. } | Place::Stalled) { 100.0 } else { 3.0 }, "{}: starts {across:.1} m off the centre line", step.name);
        assert!(turned(site.heading, t.heading).abs() < if matches!(step.from, Place::Slow { .. } | Place::Stalled) { 0.35 } else { 0.1 }, "{}: starts pointing off the runway", step.name);
        match step.from {
            Place::Runway => assert!(t.on_ground && t.ias < 1.0, "{}", step.name),
            Place::Rolling { knots } => assert!(t.on_ground && (t.ias / KNOT - knots).abs() < 2.0, "{}: {} kt", step.name, t.ias / KNOT),
            Place::Climbing { feet } => assert!(!t.on_ground && ((t.altitude - field) / 0.3048 - feet).abs() < 20.0, "{}", step.name),
            Place::Cruise { .. } | Place::Slow { .. } | Place::Holding => {
                let knots = if let Place::Slow { knots } = step.from { knots } else { 95.0 };
                println!("{}: {:.1} kt, {:.0} ft, {:.0} fpm, trim {:.2}, throttle {:.2}", step.name, t.ias / KNOT, t.altitude / 0.3048, t.vertical_speed / 0.3048 * 60.0, flight.controls.trim, flight.controls.throttle);
                assert!((t.ias / KNOT - knots).abs() < 2.0 && (t.altitude / 0.3048 - tutorial::HIGH).abs() < 50.0 && t.vertical_speed.abs() < 1.5, "{}", step.name);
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
            (run, now) = tutorial::frame(world, field, &run, &now, &inputs, &Asked::default(), FRAME);
            assert!(run.again == 0.0, "{}: a mistake {:.2} s hands off", step.name, frame as f64 * FRAME);
        }
    }
    Ok(())
}

#[test]
fn leaving_the_runway_on_the_roll_starts_the_step_again_at_its_place() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let field = tutorial::field(world);
    let step = tutorial::named("roll-out").unwrap();
    let flight = tutorial::place(world, &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
    let (mut run, mut now) = (read(tutorial::start(world, step, Family::Keys, &flight)), flight);
    // Full right rudder at full power: off the side.
    let wanted = Wanted { pitch: 0.0, roll: 0.0, yaw: 1.0, throttle: 1.0, brake: false };
    let mut frames = 0;
    while run.mistakes == 0 {
        let keys = hands(&wanted, &now.controls);
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
        (run, now) = tutorial::frame(world, field, &run, &now, &inputs, &Asked::default(), FRAME);
        frames += 1;
        assert!(frames < 1200, "still on the runway after 20 s");
    }
    let (_, across) = tutorial::on_runway(world, now.state.pos);
    assert!(across > site.width / 2.0, "TRY AGAIN at {across:.1} m right of the centre line");
    // The picture holds, then the step starts again where it starts.
    let keys = Keys::new();
    let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
    for _ in 0..(tutorial::AGAIN / FRAME).ceil() as usize + 2 {
        (run, now) = tutorial::frame(world, field, &run, &now, &inputs, &Asked::default(), FRAME);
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
    let field = tutorial::field(world);
    let step = tutorial::named("climb").unwrap();
    let flight = tutorial::place(world, &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
    let (mut run, mut now) = (read(tutorial::start(world, step, Family::Keys, &flight)), flight);
    // The stick full forward at full power: into the ground.
    let wanted = Wanted { pitch: -1.0, roll: 0.0, yaw: 0.0, throttle: 1.0, brake: false };
    let mut frames = 0;
    while run.mistakes == 0 {
        let keys = hands(&wanted, &now.controls);
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
        (run, now) = tutorial::frame(world, field, &run, &now, &inputs, &Asked::default(), FRAME);
        frames += 1;
        assert!(frames < 3600, "no crash after a minute");
    }
    assert!(now.state.crashed, "TRY AGAIN without a crash");
    let keys = Keys::new();
    let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() };
    for _ in 0..(tutorial::AGAIN / FRAME).ceil() as usize + 2 {
        (run, now) = tutorial::frame(world, field, &run, &now, &inputs, &Asked::default(), FRAME);
    }
    assert_eq!((run.progress.step, run.again), (step, 0.0));
    let t = see(world, &now).telemetry;
    assert!(!now.state.crashed && !t.on_ground, "started again on the ground");
    Ok(())
}

#[test]
fn a_short_press_in_the_autopilot_step_closes_the_list_and_a_long_one_engages() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let field = tutorial::field(world);
    let step = tutorial::named("hold").unwrap();
    let flight = tutorial::place(world, &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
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
        (run, now) = tutorial::frame(world, field, &run, &now, &inputs, &Asked::default(), FRAME);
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
        (run, now) = tutorial::frame(world, tutorial::field(world), &run, &now, &inputs, &Asked::default(), FRAME);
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
    let field = tutorial::field(world);
    let step = tutorial::named("tap").unwrap();
    let start = tutorial::place(world, &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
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
            (run, now) = tutorial::frame(world, field, &run, &now, &inputs, &Asked::default(), FRAME);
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
    let cruise = tutorial::place(world, &Flight::on_runway(&ac, EARTH, &site), Place::Cruise { feet: tutorial::HIGH, off: 0.0 })?;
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
    assert_eq!(serde_json::from_value::<Run>(old).unwrap(), run);
}
