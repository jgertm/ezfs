//! The cue to raise the flaps, in each aircraft of the build through the
//! page's own frame: it comes in time when the pilot forgets them after a
//! take-off or a go-around, it goes with the lever, and an approach never
//! shows it, in still air, in the living air and in turbulence. With
//! `--nocapture` the tests print each flight.
use std::f64::consts::FRAC_PI_2;

use flightpath::{Path, Point};
use glam::DVec3;
use input::{Inputs, Keys, Tracking};
use session::airport::{Airport, Site};
use session::flight::{self, Flight};
use session::pilot::{FRAME, Hand, Straight, Wanted, World, accelerate, clear, frame, hands, rotate, see};
use sim::atmosphere::{Turbulence, Weather};
use sim::geodesy::{Geodetic, local, to_ecef};
use sim::{Aircraft, Earth, Telemetry};

const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;
/// 2026-04-20, 14:00 in Palo Alto.
const AFTERNOON: f64 = 1_776_718_800.0;

/// The time that a player has from the cue to the limit speed, s.
const IN_TIME: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Air {
    Still,
    Living,
    Moderate,
}

const AIRS: [Air; 3] = [Air::Still, Air::Living, Air::Moderate];

fn earth(air: Air) -> Earth<'static> {
    let weather = match air {
        Air::Still => Weather::STANDARD,
        Air::Living => Weather { wind: Weather::wind_from(FRAC_PI_2, 15.0 * KNOT), ..Weather::STANDARD },
        Air::Moderate => Weather { turbulence: Turbulence::Moderate, ..Weather::STANDARD },
    };
    Earth { weather, utc: (air != Air::Still).then_some(AFTERNOON), ..Earth::SMOOTH }
}

fn site() -> Site {
    let text = std::fs::read_to_string("assets/airports/kpao.runways.json").expect("the runways");
    Airport::from_json(&text).expect("an airport").site("31").expect("a runway")
}

struct Entry {
    id: String,
    ac: Aircraft,
    /// The speeds of the rotation and of the approach, m/s.
    rotation: f64,
    approach: f64,
}

/// The aircraft with a wing.
fn fleet() -> Vec<Entry> {
    let path = std::env::var("MANIFEST").expect("MANIFEST, the list of aircraft");
    let list: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(path).expect("the list")).expect("a list");
    list.iter()
        .filter_map(|entry| {
            let speed = |kind: &str, end: &str| {
                let speeds = entry["speeds"].as_array().unwrap();
                speeds.iter().find(|s| s["kind"] == kind).unwrap_or_else(|| panic!("{}: no {kind}", entry["id"]))[end].as_f64().unwrap() * KNOT
            };
            let ac = flightlab::load(entry["flight"].as_str().unwrap());
            ac.helicopter.is_none().then(|| Entry { id: entry["id"].as_str().unwrap().into(), ac, rotation: speed("rotation", "low"), approach: speed("approach", "high") })
        })
        .collect()
}

/// A frame of a flight: the time, s, whether the cue shows, and the readings.
struct Seen {
    time: f64,
    on: bool,
    t: Telemetry,
    flight: Flight,
}

/// `seconds` at full power with the path up at `slope`, rad, the pilot
/// leaves the flaps where they are.
fn away(world: &World, from: Flight, heading: f64, slope: f64, seconds: f64) -> Vec<Seen> {
    by_hand(world, from, heading, slope, None, seconds)
}

/// The same at full power, or with the throttle that keeps to an airspeed.
/// It ends when the flaps have been over their limit for some seconds.
fn by_hand(world: &World, from: Flight, heading: f64, slope: f64, speed: Option<f64>, seconds: f64) -> Vec<Seen> {
    let mut power = from.controls.throttle;
    let mut over = 0.0;
    let (mut hand, mut straight) = (Hand::on(&from.controls), Straight::from(&from, heading));
    let mut aim = see(world, &from).telemetry.pitch;
    let mut flight = from;
    (0..(seconds / FRAME) as usize)
        .map_while(|_| {
            let seen = see(world, &flight);
            over += if seen.telemetry.strain.flaps > 1.0 { FRAME } else { 0.0 };
            if over > 4.0 {
                return None;
            }
            let climbs = (seen.telemetry.vertical_speed / seen.state.vel.length()).asin();
            aim = (aim + 0.4 * (slope - climbs) * FRAME).clamp(-0.1, 0.35);
            let (h, pitch) = hand.hold(&seen, aim);
            let (s, roll, yaw) = straight.hold(&seen);
            (hand, straight) = (h, s);
            // A tenth of the throttle for 5 kt, and the rest little by little.
            let throttle = speed.map_or(1.0, |speed| {
                let short = (speed - seen.telemetry.ias) / (50.0 * KNOT);
                power = (power + 0.1 * short * FRAME).clamp(0.0, 1.0);
                (power + short).clamp(0.0, 1.0)
            });
            flight = frame(world, &flight, &hands(&Wanted { pitch, roll, yaw, throttle, brake: false }, &flight.controls));
            Some(Seen { time: flight.state.time - from.state.time, on: flight.flaps_up.on, t: seen.telemetry, flight })
        })
        .collect()
}

/// What is wrong with the cue of a flight whose flaps were forgotten.
fn forgotten(name: &str, ac: &Aircraft, turbulent: bool, trace: &[Seen]) -> Vec<String> {
    let limit = ac.structure.as_ref().unwrap().flap_limit(trace[0].flight.controls.flaps);
    let first = |f: &dyn Fn(&Seen) -> bool| trace.iter().find(|s| f(s));
    let (cue, over) = (first(&|s| s.on), first(&|s| s.t.strain.flaps > 1.0));
    let changes = trace.windows(2).filter(|w| w[0].on != w[1].on).count() + usize::from(trace[0].on);
    let at = |s: Option<&Seen>| s.map_or("never".into(), |s| format!("{:.1} s, {:.0} kt", s.time, s.t.ias / KNOT));
    println!("{name}: limit {:.0} kt; cue {}; over {}; {changes} changes; ends at {:.0} kt, {:.0} m", limit.unwrap_or(f64::NAN) / KNOT, at(cue), at(over), trace.last().unwrap().t.ias / KNOT, trace.last().unwrap().t.height);
    let mut wrong = Vec::new();
    if trace.last().unwrap().flight.state.crashed {
        wrong.push(format!("{name}: crashed"));
    }
    if limit.is_none() && cue.is_some() {
        wrong.push(format!("{name}: a cue with the flaps up"));
    }
    // A go-around may start nearer to the limit than that.
    if let Some(over) = over
        && cue.is_none_or(|cue| cue.time > IN_TIME && over.time - cue.time < IN_TIME)
    {
        wrong.push(format!("{name}: the cue at {}, the limit at {}", at(cue), at(Some(over))));
    }
    // It does not flicker: a gust may hide it, but not for a moment.
    let turns: Vec<f64> = trace.windows(2).filter(|w| w[0].on != w[1].on).map(|w| w[1].time).collect();
    if turns.windows(2).any(|w| w[1] - w[0] < 3.0) || !turbulent && changes > 1 {
        wrong.push(format!("{name}: the cue changes at {turns:.1?} s"));
    }
    wrong
}

#[test]
fn it_comes_in_time_after_a_take_off_and_goes_with_the_lever() {
    let (site, fleet) = (site(), fleet());
    let cases: Vec<_> = fleet.iter().flat_map(|e| [Air::Still, Air::Moderate].into_iter().flat_map(move |air| [0.01, 0.09].map(|slope| (e, air, slope)))).collect();
    let wrong = laps::parallel::map_singly(&cases, |_, &(e, air, slope)| {
        let name = format!("{} {air:?} {slope}", e.id);
        let world = &World { aircraft: &e.ac, earth: &earth(Air::Still), site: &site };
        let start = Flight { utc: AFTERNOON, ..Flight::on_runway(&e.ac, world.earth, &site) };
        let up = accelerate(world, start, site.heading, 1.0, e.rotation, 90.0)
            .and_then(|run| rotate(world, run, site.heading, 0.14, clear(world, &run, 5.0), 40.0));
        let up = match up { Ok(up) => up, Err(why) => return vec![format!("{name}: {why}")] };
        let world = &World { earth: &earth(air), ..*world };
        let trace = away(world, up, site.heading, slope, 60.0);
        let mut wrong = forgotten(&name, &e.ac, air != Air::Still, &trace);
        // The lever up, and the cue is gone in the next frame, for good.
        if let Some(cue) = trace.iter().find(|s| s.on) {
            let mut raised = cue.flight;
            raised.controls.flaps = 0.0;
            if away(world, raised, site.heading, slope, 10.0).iter().any(|s| s.on) {
                wrong.push(format!("{name}: the cue stays with the lever up"));
            }
        }
        wrong
    });
    let wrong: Vec<String> = wrong.into_iter().flatten().collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The approach's speed level at 1,200 ft, north, for as long as the FMS
/// needs to set the flaps.
fn level(speed: f64) -> Path {
    let from = Geodetic::from_degrees(37.0, -122.0, 1200.0 * FOOT);
    let at = |t: f64| Geodetic { height: from.height, ..local(to_ecef(from)).offset(DVec3::new(speed * t, 0.0, 0.0)) };
    Path::new((0..20).map(|i| 5.0 * f64::from(i)).map(|t| Point::new(AFTERNOON + t, at(t))).collect()).unwrap()
}

#[test]
fn an_approach_does_not_show_it_and_a_go_around_does() {
    let (site, fleet) = (site(), fleet());
    let cases: Vec<_> = fleet.iter().flat_map(|e| AIRS.map(|air| (e, air))).collect();
    let wrong = laps::parallel::map_singly(&cases, |_, &(e, air)| {
        let (ac, name) = (&e.ac, format!("{} {air:?}", e.id));
        let world = &World { aircraft: ac, earth: &earth(air), site: &site };
        let path = level(e.approach);
        let mut f = flight::begin_on(ac, world.earth, &path, AFTERNOON).unwrap().solved(ac, world.earth);
        let (keys, tracking) = (Keys::new(), Tracking::default());
        let (frames, mut power) = ((40.0 / FRAME) as usize, 0.0);
        for i in 0..frames {
            f = flight::tick_along(ac, world.earth, Some(&path), &f, &Inputs::new(&keys, &tracking), FRAME);
            power += if i >= frames / 2 { f.controls.throttle / (frames / 2) as f64 } else { 0.0 };
        }
        // The throttle's mean, not where a gust had it.
        f.controls.throttle = power;
        // The pilot has it from here, three degrees down to 200 ft.
        f.fms.engaged = false;
        f.autopilot.engaged = false;
        f.autothrottle = Default::default();
        f.controls.flaps = 1.0;
        f.controls.gear = 0.0;
        let mut trace = by_hand(world, f, 0.0, -3f64.to_radians(), Some(e.approach), 180.0);
        trace.truncate(trace.iter().position(|s| s.t.height < 200.0 * FOOT).unwrap_or(trace.len()));
        let shown = trace.iter().filter(|s| s.on).count();
        let most = trace.iter().map(|s| s.t.strain.flaps.sqrt()).fold(0.0, f64::max);
        let Seen { t, flight: f, .. } = trace.last().unwrap();
        println!("{name}: approach at {:.0} kt, flaps {:.2}, throttle {:.2}, {:.0} ft; {most:.2} of the limit at the most; the cue in {shown} frames", t.ias / KNOT, t.flap, f.controls.throttle, t.height / FOOT);
        let mut wrong = Vec::new();
        if shown > 0 || t.flap < 0.9 || f.state.crashed {
            wrong.push(format!("{name}: the cue in {shown} frames of an approach, flaps {:.2}", t.flap));
        }
        // In turbulence the gusts of the approach itself pass the limit.
        if air != Air::Moderate {
            wrong.extend(forgotten(&format!("{name} go-around"), ac, air != Air::Still, &away(world, *f, 0.0, 0.05, 60.0)));
        }
        wrong
    });
    let wrong: Vec<String> = wrong.into_iter().flatten().collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}
