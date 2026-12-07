//! The tutorial flown from start to end by a learner at the keyboard,
//! through `tutorial::frame`, the page's own frame step, from Palo
//! Alto's runway 31 over an earth with no terrain. Also: every step's
//! start holds hands off without a mistake, and a mistake starts the
//! step again.

use input::Keys;
use session::airport::{Airport, Site};
use session::flight::Flight;
use session::pilot::{FRAME, Hand, Seen, Straight, Wanted, World, hands, see, turned};
use session::tutorial::{self, Asked, Family, Place, Run, STEPS};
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

/// What the learner remembers within a step.
#[derive(Clone, Copy)]
struct Mind {
    step: usize,
    hand: Hand,
    straight: Straight,
    frames: usize,
    /// The heading at the step's start, rad.
    keep: f64,
}

impl Mind {
    fn new(step: usize, flight: &Flight, heading: f64) -> Mind {
        Mind { step, hand: Hand::on(&flight.controls), straight: Straight::from(flight, heading), frames: 0, keep: 0.0 }
    }
}

/// The stick force that rolls to `bank`, rad, and holds it.
fn bank(seen: &Seen, bank: f64) -> f64 {
    (2.0 * (bank - seen.telemetry.roll) - 0.5 * seen.state.omega.x).clamp(-0.5, 0.5)
}

/// What the learner does in a frame: the keys held, and what is asked.
fn learn(world: &World, run: &Run, flight: &Flight, mind: Mind) -> (Mind, Keys, Asked) {
    let seen = see(world, flight);
    let t = &seen.telemetry;
    let p = &run.progress;
    let mut mind = if mind.step == p.step { mind } else { Mind { keep: t.heading, ..Mind::new(p.step, flight, world.site.heading) } };
    mind.frames += 1;
    let idle = Wanted { pitch: 0.0, roll: 0.0, yaw: 0.0, throttle: flight.controls.throttle, brake: false };
    let both = |ways: [bool; 2]| if ways[0] { -0.8 } else { 0.8 };
    let mut asked = Asked::default();
    let wanted = match STEPS[p.step].name {
        "intro" => {
            asked.chosen = mind.frames > 30;
            idle
        }
        "pitch" => Wanted { pitch: both(p.ways), ..idle },
        "tap" => Wanted { pitch: 0.3, ..idle },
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
            let wanted = if p.ways[0] { 0.0 } else { -0.25 };
            Wanted { pitch, roll: bank(&seen, wanted), throttle: 1.0, ..idle }
        }
        "level" => {
            let aim = if t.altitude < tutorial::LEVEL * 0.3048 { 0.12 } else { (0.04 - 0.05 * t.vertical_speed).clamp(-0.05, 0.12) };
            let (hand, pitch) = mind.hand.hold(&seen, aim);
            mind.hand = hand;
            // The heading the turn ended on, kept: in the climb at full
            // power the 172 yaws left.
            let keep = (0.7 * turned(t.heading, mind.keep)).clamp(-0.17, 0.17);
            Wanted { pitch, roll: bank(&seen, keep), throttle: 1.0, ..idle }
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
fn fly(world: &World, family: Family, step: usize, within: f64) -> Result<(Run, Vec<usize>, Flight), String> {
    let field = tutorial::field(world);
    let start = tutorial::place(world, &Flight::on_runway(world.aircraft, world.earth, world.site), STEPS[step].from)?;
    let mut run = tutorial::start(world, step, family, &start);
    let (mut flight, mut mind, mut seen) = (start, Mind::new(step, &start, world.site.heading), vec![step]);
    for _ in 0..(within / FRAME) as usize {
        if run.ended {
            return Ok((run, seen, flight));
        }
        let (next, keys, asked) = learn(world, &run, &flight, mind);
        mind = next;
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None };
        // The autopilot's key, pressed once on the hold step.
        if STEPS[run.progress.step].name == "hold" && mind.frames == 30 {
            flight = session::flight::apply(world.aircraft, world.earth, world.site, &flight, input::Command::ToggleAutopilot);
        }
        let flight_paused = Flight { paused: asked.paused, ..flight };
        (run, flight) = tutorial::frame(world, field, &run, &flight_paused, &inputs, &asked, FRAME);
        flight.paused = false;
        if run.again > 0.0 {
            let t = see(world, &flight).telemetry;
            return Err(format!("a mistake in {}: {:.1} m/s, {:.0} m up, bank {:.0}, pitch {:.0}", STEPS[run.progress.step].name, t.ias, t.height, t.roll.to_degrees(), t.pitch.to_degrees()));
        }
        if seen.last() != Some(&run.progress.step) {
            seen.push(run.progress.step);
        }
    }
    Err(format!("not done after {within} s, in {}", STEPS[run.progress.step].name))
}

#[test]
fn a_learner_at_the_keyboard_flies_the_whole_tutorial() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let (run, seen, flight) = fly(world, Family::Keys, 0, 600.0)?;
    assert!(run.ended);
    assert_eq!(seen, (0..STEPS.len()).collect::<Vec<_>>());
    assert_eq!(run.mistakes, 0);
    let left = -turned(site.heading, see(world, &flight).telemetry.heading).to_degrees();
    println!("the tutorial ends {left:.1} degrees left of the runway");
    assert!((tutorial::TURN..tutorial::HILLS).contains(&left), "ends {left:.1} degrees left of the runway");
    Ok(())
}

#[test]
fn the_tap_step_is_for_keys_alone() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let (_, seen, _) = fly(world, Family::Pad, 0, 600.0)?;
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
        assert!(across.abs() < 3.0, "{}: starts {across:.1} m off the centre line", step.name);
        assert!(turned(site.heading, t.heading).abs() < 0.1, "{}: starts pointing off the runway", step.name);
        match step.from {
            Place::Runway => assert!(t.on_ground && t.ias < 1.0, "{}", step.name),
            Place::Rolling { knots } => assert!(t.on_ground && (t.ias / KNOT - knots).abs() < 2.0, "{}: {} kt", step.name, t.ias / KNOT),
            Place::Climbing { feet } => assert!(!t.on_ground && ((t.altitude - field) / 0.3048 - feet).abs() < 20.0, "{}", step.name),
            Place::Level { feet } | Place::Holding { feet } => assert!(!t.on_ground && (t.altitude / 0.3048 - feet).abs() < 20.0 && t.vertical_speed.abs() < 1.0, "{}: vs {}", step.name, t.vertical_speed),
        }
        // Hands off, no mistake: five seconds, and on the roll, where
        // the propeller swings the nose and the learner steers, three.
        let hands_off = if matches!(step.from, Place::Rolling { .. }) { 3.0 } else { 5.0 };
        let mut run = tutorial::start(world, n, Family::Keys, &flight);
        let mut now = flight;
        let keys = Keys::new();
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None };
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
    let (mut run, mut now) = (tutorial::start(world, step, Family::Keys, &flight), flight);
    // Full right rudder at full power: off the side.
    let wanted = Wanted { pitch: 0.0, roll: 0.0, yaw: 1.0, throttle: 1.0, brake: false };
    let mut frames = 0;
    while run.mistakes == 0 {
        let keys = hands(&wanted, &now.controls);
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None };
        (run, now) = tutorial::frame(world, field, &run, &now, &inputs, &Asked::default(), FRAME);
        frames += 1;
        assert!(frames < 1200, "still on the runway after 20 s");
    }
    let (_, across) = tutorial::on_runway(world, now.state.pos);
    assert!(across > site.width / 2.0, "TRY AGAIN at {across:.1} m right of the centre line");
    // The picture holds, then the step starts again where it starts.
    let keys = Keys::new();
    let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None };
    for _ in 0..(tutorial::AGAIN / FRAME).ceil() as usize + 2 {
        (run, now) = tutorial::frame(world, field, &run, &now, &inputs, &Asked::default(), FRAME);
    }
    assert_eq!((run.progress.step, run.again), (step, 0.0));
    let (_, across) = tutorial::on_runway(world, now.state.pos);
    assert!(across.abs() < 3.0, "started again {across:.1} m off the centre line");
    Ok(())
}

#[test]
fn turning_on_towards_the_hills_starts_the_turn_again() -> Result<(), String> {
    let (ac, site) = (aircraft(), runway_31());
    let world = &World { aircraft: &ac, earth: EARTH, site: &site };
    let field = tutorial::field(world);
    let step = tutorial::named("turn").unwrap();
    let flight = tutorial::place(world, &Flight::on_runway(&ac, EARTH, &site), STEPS[step].from)?;
    let (mut run, mut now) = (tutorial::start(world, step, Family::Keys, &flight), flight);
    let mut hand = Hand::on(&now.controls);
    let mut frames = 0;
    while run.mistakes == 0 {
        assert!(run.progress.step == step, "the turn ended at {:.0} degrees", turned(site.heading, see(world, &now).telemetry.heading).to_degrees());
        let seen = see(world, &now);
        let (next, pitch) = hand.hold(&seen, 0.12);
        hand = next;
        // A bank of 25 degrees to the left, held.
        let wanted = Wanted { pitch, roll: bank(&seen, -0.44), yaw: 0.0, throttle: 1.0, brake: false };
        let keys = hands(&wanted, &now.controls);
        let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None };
        (run, now) = tutorial::frame(world, field, &run, &now, &inputs, &Asked::default(), FRAME);
        frames += 1;
        assert!(frames < 3600, "no mistake after a minute of turning");
    }
    let left = -turned(site.heading, see(world, &now).telemetry.heading).to_degrees();
    assert!((tutorial::HILLS..tutorial::HILLS + 3.0).contains(&left), "TRY AGAIN at {left:.1} degrees left");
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
    let inputs = input::Inputs { keys: &keys, pad: None, pad_before: None };
    for _ in 0..3 {
        (run, now) = tutorial::frame(world, tutorial::field(world), &run, &now, &inputs, &Asked::default(), FRAME);
    }
    assert_eq!(STEPS[run.progress.step].name, "roll");
    Ok(())
}
