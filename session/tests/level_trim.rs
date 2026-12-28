//! Trim for level flight, end to end: what height each aircraft keeps, hands
//! off, from each start in the air and after a press of the pilot's
//! (`Command::LevelTrim`) in each situation in which a player presses it, and
//! what the screen says of it.
use input::Command;
use session::flight::{self, Flight};
use session::level_trim::{self, Outcome};
use session::pilot::{self, FRAME, Hand, Seen, Wanted, World, see};
use sim::{Aircraft, Controls, Earth, State};

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> session::airport::Site {
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    airport.site("31").unwrap()
}

/// A start in the air, let go at once: the least and the most height, ft, and
/// the most bank, degrees, within 10, 30 and 60 s, and its speeds, m/s.
fn left_alone(ac: &Aircraft, start: Flight) -> ([[f64; 2]; 3], [f64; 3], [f64; 2]) {
    let (site, earth) = (site(), Earth::SMOOTH);
    let world = World { aircraft: ac, earth: &earth, site: &site };
    let from = see(&world, &start).telemetry;
    let (mut f, mut heights, mut banks) = (start, [[0.0f64; 2]; 3], [0.0f64; 3]);
    for n in 1..=(60.0 / FRAME) as usize {
        f = pilot::frame(&world, &f, &input::Keys::new());
        let t = see(&world, &f).telemetry;
        let height = (t.altitude - from.altitude) / 0.3048;
        for ((range, bank), seconds) in heights.iter_mut().zip(&mut banks).zip([10.0, 30.0, 60.0]) {
            if n as f64 * FRAME <= seconds {
                *range = [range[0].min(height), range[1].max(height)];
                *bank = bank.max(t.roll.to_degrees().abs());
            }
        }
    }
    (heights, banks, [from.tas, see(&world, &f).telemetry.tas])
}

/// Each start in the air flies on hands off: on final and at a place level, at
/// the power of its speed; as a round of Air Combat starts, at its own power,
/// level or climbing.
#[test]
fn a_start_in_the_air_flies_on_hands_off() {
    let cases: Vec<(&str, &str)> = AIRCRAFT.iter().flat_map(|&id| ["on final", "at a place", "with flaps", "a round"].map(|what| (id, what))).collect();
    let cases: Vec<_> = shards::mine(cases.len()).map(|n| cases[n]).collect();
    let failures = laps::parallel::map(&cases, |_, &(id, what)| {
        let (ac, site, earth) = (aircraft(id), site(), Earth::SMOOTH);
        let at = sim::Geodetic { height: 900.0, ..site.start() };
        let placed = |flaps: f64, speed: f64| {
            let controls = Controls { throttle: 0.6, flaps, ..Controls::default() };
            let state = State::at(at, 0.5, speed).airborne(&ac, &controls);
            flight::begin_level(&ac, &earth, Flight { state, controls, parking_brake: false, ..Flight::standing(&ac, &earth, at.lat, at.lon, 0.5) }).solved(&ac, &earth)
        };
        let stall = flight::stall_speed(&ac);
        let start = match what {
            "on final" => Flight::in_air(&ac, &earth, &site),
            "at a place" => placed(0.0, 2.0 * stall),
            "with flaps" => placed(ac.flap_positions()[1].1, 1.4 * stall),
            _ => flight::begin_aloft(&ac, &earth, at, 0.5, 2.2 * stall).solved(&ac, &earth),
        };
        let (heights, banks, speeds) = left_alone(&ac, start);
        let line = format!("{id}, {what}, throttle {:.2}: {}, bank {banks:.1?}, {speeds:.0?} m/s", start.controls.throttle, heights.map(|[a, b]| format!("{a:+.0} {b:+.0} ft")).join(" | "));
        println!("{line}");
        let trims = ac.lateral_trim;
        let trimmed = [trims.aileron, trims.rudder].into_iter().all(|k| k.is_some_and(|k| k.cockpit.is_some()));
        // Lowest, highest, and bank: to the end, or, where nothing in the
        // cockpit trims the wings level, for 10 s; there the Bf 109 rolls off.
        let good = match (what, trimmed) {
            ("a round", _) => -heights[0][0] <= 30.0,
            (_, true) => -heights[2][0] <= 20.0 && heights[2][1] <= 150.0 && banks[2] <= 1.0,
            _ => -heights[0][0] <= 90.0 && heights[0][1] <= 20.0,
        };
        (!good).then_some(line)
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A start in the air at speed puts a governor's blades near where they
/// hold its speed: from the low pitch stop the solve finds another pitch at
/// which the propeller's torque is the engine's, past the stop, and no
/// level flight, in five times the work. No frame of the page spends more than
/// a frame's time on it: 600 evaluations, 15 ms in the page
/// (//app:level_trim_timing_test).
#[test]
fn a_start_in_the_air_is_trimmed_a_little_a_frame() {
    laps::parallel::map(&AIRCRAFT, |_, &id| {
        let ac = aircraft(id);
        for stalls in [1.3, 2.0, 2.6] {
            let speed = stalls * flight::stall_speed(&ac);
            let controls = Controls { throttle: 0.85, gear: 1.0, ..Controls::default() };
            let at = sim::Geodetic { height: 900.0, ..site().start() };
            let state = State::at(at, 0.5, speed).airborne(&ac, &controls);
            for (what, mut solve) in [("its power", level_trim::power(&ac, &Earth::SMOOTH, &state, controls)), ("its trims", level_trim::trims(&ac, &Earth::SMOOTH, &state, controls))] {
                let (mut most, mut frames) = (0, 0);
                while solve.outcome().is_none() {
                    solve = solve.advance(&ac, &Earth::SMOOTH);
                    (most, frames) = (most.max(solve.spent()), frames + 1);
                }
                println!("{id} at {speed:.0} m/s, {what}: {frames} frames of at most {most} evaluations");
                assert!(solve.outcome().flatten().is_some(), "{id} at {speed} m/s, {what}: no level flight found");
                assert!(most <= 600, "{id} at {speed} m/s, {what}: a step of {most} evaluations");
            }
        }
    });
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
#[test]
fn a_press_in_level_flight_keeps_the_speed() {
    let cases: Vec<(&str, usize, f64)> = AIRCRAFT.into_iter().flat_map(|id| with_flaps(&aircraft(id)).into_iter().map(move |(detent, speed)| (id, detent, speed))).collect();
    let cases: Vec<_> = shards::mine(cases.len()).map(|n| cases[n]).collect();
    let failures = laps::parallel::map(&cases, |_, &(id, detent, speed)| {
        let (ac, site, earth) = (aircraft(id), site(), Earth::SMOOTH);
        let world = World { aircraft: &ac, earth: &earth, site: &site };
        let start = level_at(&ac, detent, speed);
        // Not all have the power for each speed; and the PC-21's nose-down trim
        // ends at 140 kt with the flaps at 34 degrees (its README).
        if start.controls.throttle >= 1.0 || id == "pc21" && detent == 2 && speed > 72.0 {
            return None;
        }
        // Nor has each steady level flight near the stall.
        if level_trim::level(&ac, &earth, &start.state, start.controls).is_none_or(|l| l.climb.abs() > 0.3) {
            println!("{id}, flaps {detent}, {:.0} kt: no level flight", speed / 0.514444);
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
/// it does for the next minutes.
#[test]
fn a_press_after_the_flaps_moved_does_not_swing() {
    let steps = |id: &'static str| (1..aircraft(id).flap_positions().len()).map(move |detent| (id, detent));
    let cases: Vec<(&str, usize)> = AIRCRAFT.into_iter().flat_map(steps).collect();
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
        let mut solve = level_trim::start(&ac, &Earth::SMOOTH, &state, controls);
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
            let mut solve = level_trim::start(&ac, &Earth::SMOOTH, &state, controls);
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
