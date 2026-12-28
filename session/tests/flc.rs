//! FLC, end to end in each aircraft through the page's own frame
//! (`flight::tick`, 60 frames a second) and its Aircraft Actions.
use input::{Command, Inputs, Keys, Tracking};
use session::actions::{self, Action};
use session::autopilot::Stands;
use session::flight::{self, Flight};
use sim::{Aircraft, Earth};

const FRAME: f64 = 1.0 / 60.0;
const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;
const AFTERNOON: f64 = 1_776_718_800.0;

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> session::airport::Site {
    session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap().site("31").unwrap()
}

/// Each aircraft: height, ft, true airspeed, kt, and the same with its flaps
/// out for the take-off.
const FLEET: [(&str, [(f64, f64); 2]); 9] = [
    ("c172sp", [(6000.0, 95.0), (5000.0, 80.0)]),
    ("pa28", [(6000.0, 105.0), (5000.0, 85.0)]),
    ("sr22", [(6000.0, 150.0), (4000.0, 105.0)]),
    ("pc21", [(10_000.0, 220.0), (5000.0, 140.0)]),
    ("f4u", [(10_000.0, 220.0), (5000.0, 125.0)]),
    ("bf109", [(10_000.0, 220.0), (5000.0, 125.0)]),
    ("t38a", [(15_000.0, 420.0), (6000.0, 230.0)]),
    ("b738", [(30_000.0, 440.0), (6000.0, 200.0)]),
    ("crj7", [(30_000.0, 430.0), (6000.0, 190.0)]),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Power {
    Lever(f64),
    Autothrottle,
}

/// The aircraft level, with the autopilot on.
fn level(ac: &Aircraft, feet: f64, knots: f64, flaps: bool) -> Flight {
    let mut p = flightlab::trim::Problem::level(feet * FOOT, knots * KNOT);
    p.flap = if flaps { ac.flap_positions()[1].1 } else { 0.0 };
    let t = flightlab::trim::trim(ac, &Earth::SMOOTH, &p);
    assert!(t.converged, "no level trim at {knots} kt, {feet} ft");
    let f = Flight { state: t.state, controls: flightlab::measure::forces(ac, &t), utc: AFTERNOON, ..Flight::in_air(ac, &Earth::SMOOTH, &site()) };
    flight::apply(ac, &Earth::SMOOTH, &site(), &f, Command::ToggleAutopilot)
}

fn second(ac: &Aircraft, f: &Flight) -> Flight {
    let (keys, tracking) = (Keys::default(), Tracking::default());
    let earth = &Earth { ground: &|_, _| 5.0, ..Earth::SMOOTH };
    (0..60).fold(*f, |f, _| flight::tick(ac, earth, &f, &Inputs::new(&keys, &tracking), FRAME))
}

/// FLC up and down in each aircraft, at each power, with and without flaps,
/// and with a new speed selected. It reaches the speed, or it says what keeps
/// it from it, and it never flies away from the altitude without a word.
fn flies(fleet: &[(&'static str, [(f64, f64); 2])]) -> String {
    let mut cases = vec![];
    for (id, places) in fleet {
        for flaps in [false, true] {
            for up in [true, false] {
                for power in [Power::Lever(1.0), Power::Lever(0.5), Power::Lever(0.0), Power::Autothrottle] {
                    let part = matches!(power, Power::Lever(l) if l < 1.0);
                    if part && flaps {
                        continue;
                    }
                    for &steps in if part { &[2, -5][..] } else { &[0, 2, -5] } {
                        cases.push((*id, places[flaps as usize], flaps, up, power, steps));
                    }
                }
            }
        }
    }
    let out = laps::parallel::map_singly(&cases, |_, &(id, (feet, knots), flaps, up, power, steps): &(&str, (f64, f64), bool, bool, Power, i32)| {
        let ac = aircraft(id);
        let mut f = (0..8).fold(level(&ac, feet, knots, flaps), |f, _| second(&ac, &f));
        match power {
            Power::Lever(throttle) => f.controls.throttle = throttle,
            Power::Autothrottle => {
                actions::change(&ac, &mut f, Action::Autothrottle, 0);
                f = second(&ac, &f);
            }
        }
        let was = sim::telemetry(&ac, &Earth::SMOOTH, &f.state);
        (0..8).for_each(|_| actions::change(&ac, &mut f, Action::Altitude, if up { 1 } else { -1 }));
        (0..2).for_each(|_| actions::change(&ac, &mut f, Action::Vertical, 1));
        (0..steps.abs()).for_each(|_| actions::change(&ac, &mut f, Action::Speed, steps.signum()));
        let mut reached = None;
        let (mut beyond, mut wrong, mut unsaid) = (0.0f64, 0.0f64, 0usize);
        let (mut stalled, mut strain, mut captured, mut said) = (false, 0.0f64, None, String::new());
        let (mut best, mut loads) = (if up { f64::MIN } else { f64::MAX }, (9.0f64, 0.0f64));
        let mut last = 0.0;
        for s in 0..110 {
            f = second(&ac, &f);
            let t = sim::telemetry(&ac, &Earth::SMOOTH, &f.state);
            stalled |= t.stalled || !f.autopilot.engaged;
            let line = session::autopilot::annunciation(&f.autopilot);
            let word = line.into_iter().find(|(_, stands)| *stands == Stands::Short).map_or(String::new(), |(word, _)| word);
            if f.autopilot.changing.is_some() && word.is_empty() {
                strain = strain.max(t.strain.speed.max(t.strain.flaps));
            }
            loads = (loads.0.min(f.state.load_factor), loads.1.max(f.state.load_factor));
            if !word.is_empty() && !said.contains(&word) {
                said = format!("{said} {word}@{s}");
            }
            let Some(session::autopilot::Climb::Flc(to)) = f.autopilot.changing else {
                captured = captured.or(Some(s));
                continue;
            };
            let local = sim::geodesy::local(f.state.pos);
            let to = to.ias(&sim::aero::air_at(&ac, &Earth::SMOOTH, &f.state, &local)) / KNOT;
            let off = t.ias / KNOT - to;
            last = off;
            let feet = t.altitude / FOOT;
            best = if up { best.max(feet) } else { best.min(feet) };
            let away = if up { best - feet } else { feet - best };
            if word.is_empty() {
                wrong = wrong.max(away);
            }
            // Levelling off it leaves the speed.
            let near = (f.autopilot.altitude.unwrap() / FOOT - feet).abs() < t.vertical_speed.abs() / FOOT * 60.0 * 0.2 + 100.0;
            if near {
                continue;
            }
            if off.abs() < 5.0 && reached.is_none() {
                reached = Some(s);
            }
            // The power has just changed: it takes a while to have its climb.
            if s >= 40 && word.is_empty() && reached.is_some() {
                beyond = beyond.max(off.abs());
            }
            if s >= 70 && off.abs() > 8.0 && word.is_empty() {
                unsaid += 1;
            }
        }
        let ok = !stalled && strain < if power == Power::Lever(1.0) { 1.25 } else { 1.02 } && wrong < 100.0 && unsaid < 10 && beyond < 8.0 && loads.0 > 0.3 && loads.1 < 1.55;
        (ok, format!(
            "{}{id:<7}{} {} {power:?} {steps:+} from {:.0} kt: reached {reached:?}, then within {beyond:.1} kt, last off {last:.1}; wrong way {wrong:.0} ft; unsaid {unsaid} s; captured {captured:?}; {:.2} of the limit; {:.2}..{:.2} g;{said}{}",
            if ok { "ok   " } else { "FAIL " }, if flaps { " flaps" } else { "" }, if up { "up  " } else { "down" }, was.ias / KNOT, strain, loads.0, loads.1, if stalled { " STALLED" } else { "" }
        ))
    });
    out.iter().for_each(|(_, line)| println!("{line}"));
    let failed: Vec<_> = out.iter().filter(|(ok, _)| !ok).map(|(_, line)| line.as_str()).collect();
    assert!(failed.is_empty(), "{} of {}:\n{}", failed.len(), out.len(), failed.join("\n"));
    out.into_iter().map(|(_, line)| line + "\n").collect()
}

/// After a take-off, as a player flew it: the PC-21 with its flaps at 20, all
/// the power, and an airspeed selected that is far under its own. The row
/// stops at the least it can fly, and the aircraft goes there in a steep
/// climb.
#[test]
fn fast_after_the_take_off_it_climbs_at_the_speed_selected() {
    let ac = aircraft("pc21");
    let mut f = level(&ac, 1000.0, 135.0, true);
    f.controls.throttle = 1.0;
    f = (0..12).fold(f, |f, _| second(&ac, &f));
    (0..7).for_each(|_| actions::change(&ac, &mut f, Action::Altitude, 1));
    (0..2).for_each(|_| actions::change(&ac, &mut f, Action::Vertical, 1));
    let selected = |f: &Flight| match f.autopilot.changing {
        Some(session::autopilot::Climb::Flc(session::autothrottle::Speed::Ias(v))) => v / KNOT,
        other => panic!("{other:?}"),
    };
    let ias = |f: &Flight| sim::telemetry(&ac, &Earth::SMOOTH, &f.state).ias / KNOT;
    let was = ias(&f);
    assert!((selected(&f) - was).abs() < 1.0, "it starts at {:.0} kt, flying {was:.0} kt", selected(&f));
    (0..30).for_each(|_| actions::change(&ac, &mut f, Action::Speed, -1));
    let to = selected(&f);
    let least = f.autopilot.range.0 / KNOT;
    assert!(to > least && to < least + 20.0, "{to:.0} kt of at least {least:.0}");
    let seconds = (0..90)
        .find(|_| {
            f = second(&ac, &f);
            (ias(&f) - to).abs() < 5.0
        })
        .unwrap_or_else(|| panic!("{:.0} kt of {to:.0} after 90 s", ias(&f)));
    let climb = sim::telemetry(&ac, &Earth::SMOOTH, &f.state).vertical_speed / FOOT * 60.0;
    println!("from {was:.0} to {to:.0} kt in {seconds} s, at {climb:.0} ft/min");
    assert!(seconds < 50 && climb > 2500.0, "{seconds} s, {climb:.0} ft/min");
}

#[test]
fn light_aircraft_fly_the_speed_or_say_why_not() {
    let said = flies(&FLEET[..3]);
    // The line names the state of the power; it gives no advice.
    let with = |power: &str, way: &str, word: &str| said.lines().any(|l| l.contains(power) && l.contains(way) && l.contains(word));
    assert!(with("Lever(0.0)", " up ", "LOW POWER") && with("Lever(1.0)", " down ", "HIGH POWER"), "{said}");
}

#[test]
fn fast_aircraft_fly_the_speed_or_say_why_not() {
    flies(&FLEET[3..6]);
}

#[test]
fn the_737_flies_the_speed_or_says_why_not() {
    flies(&FLEET[6..7]);
}

#[test]
fn the_crj_flies_the_speed_or_says_why_not() {
    flies(&FLEET[7..]);
}

/// How far the airspeed may be from the one selected as FLC starts, kt.
const AT_START: f64 = 5.0;

/// FLC started with the autothrottle on, up and down: the airspeed stays, and
/// the climb is there as soon as the wing can take it up without a jolt.
fn starts(fleet: &[(&'static str, [(f64, f64); 2])]) {
    let cases: Vec<_> = fleet.iter().flat_map(|(id, places)| [false, true].into_iter().flat_map(move |flaps| [true, false].map(|up| (*id, places[flaps as usize], flaps, up)))).collect();
    let out = laps::parallel::map_singly(&cases, |_, &(id, (feet, knots), flaps, up): &(&str, (f64, f64), bool, bool)| {
        let ac = aircraft(id);
        let mut f = level(&ac, feet, knots, flaps);
        f = second(&ac, &f);
        actions::change(&ac, &mut f, Action::Autothrottle, 0);
        f = (0..25).fold(f, |f, _| second(&ac, &f));
        (0..8).for_each(|_| actions::change(&ac, &mut f, Action::Altitude, if up { 1 } else { -1 }));
        actions::change(&ac, &mut f, Action::Altitude, 0);
        let (mut off, mut climbs, mut loads) = (vec![], vec![], (9.0f64, 0.0f64));
        while let Some(session::autopilot::Climb::Flc(to)) = f.autopilot.changing.filter(|_| f.autopilot.capture.is_none() && off.len() < 60) {
            f = second(&ac, &f);
            let t = sim::telemetry(&ac, &Earth::SMOOTH, &f.state);
            let local = sim::geodesy::local(f.state.pos);
            off.push((t.ias - to.ias(&sim::aero::air_at(&ac, &Earth::SMOOTH, &f.state, &local))) / KNOT);
            climbs.push(t.vertical_speed / FOOT * 60.0);
            loads = (loads.0.min(f.state.load_factor), loads.1.max(f.state.load_factor));
        }
        let most = off.iter().fold(0.0f64, |m, v| if v.abs() > m.abs() { *v } else { m });
        let best = climbs.iter().fold(0.0f64, |m, v| if v.abs() > m.abs() { *v } else { m });
        let half = climbs.iter().position(|v| v / best > 0.5).unwrap_or(99);
        let there = climbs.iter().position(|v| v / best > 0.8).unwrap_or(99);
        let ok = most.abs() < AT_START && best.abs() > 300.0 && half <= 11 && there <= 19;
        (ok, format!("{}{id:<7}{} {} {feet:.0} ft {knots:.0} kt: at most {most:+.1} kt off; {best:+.0} ft/min, half of it after {half} s, 80 % after {there} s; {:.2}..{:.2} g; {} s", if ok { "ok   " } else { "FAIL " }, if flaps { " flaps" } else { "" }, if up { "up  " } else { "down" }, loads.0, loads.1, off.len()))
    });
    out.iter().for_each(|(_, line)| println!("{line}"));
    let failed: Vec<_> = out.iter().filter(|(ok, _)| !ok).map(|(_, line)| line.as_str()).collect();
    assert!(failed.is_empty(), "{} of {}:\n{}", failed.len(), out.len(), failed.join("\n"));
}

#[test]
fn light_aircraft_keep_the_speed_as_it_starts() {
    starts(&FLEET[..3]);
}

#[test]
fn fast_aircraft_keep_the_speed_as_it_starts() {
    starts(&FLEET[3..6]);
}

#[test]
fn the_737_keeps_the_speed_as_it_starts() {
    starts(&FLEET[6..7]);
}

#[test]
fn the_crj_keeps_the_speed_as_it_starts() {
    starts(&FLEET[7..]);
}
