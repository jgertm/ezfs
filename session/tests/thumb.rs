//! What a thumb on a gamepad's stick does to a fast aircraft, through the
//! page's own input path (`session::stops`): it corrects in haste and meets
//! the end of the travel, and nothing breaks; and the load grows evenly with
//! the travel, the same at each speed.

use input::{Inputs, Keys, Pad, Saved, Tracking};
use session::flight::{self, Flight};
use sim::damage::Part;
use sim::{Aircraft, Earth};

const KNOT: f64 = 0.514444;

const FLEET: [&str; 9] = ["b738", "crj7", "c172sp", "pa28", "sr22", "pc21", "f4u", "bf109", "t38a"];

const STILL: Earth = Earth { loads_break: true, ..Earth::SMOOTH };

/// Frames of a steady page, and those of a page under load, s.
const FRAMES: [&[f64]; 2] = [&[1.0 / 60.0], &[0.02, 0.05, 0.033, 0.027, 0.045]];

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

/// Level at `keas`, m/s equivalent, or None where the aircraft cannot fly so.
fn level(ac: &Aircraft, height: f64, keas: f64) -> Option<Flight> {
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    let density = sim::atmosphere::air(height, 0.0).density;
    let tas = keas * (sim::atmosphere::SEA_LEVEL_DENSITY / density).sqrt();
    let t = flightlab::trim::trim(ac, &Earth::SMOOTH, &flightlab::trim::Problem::at_throttle(height, tas, 1.0));
    t.converged.then(|| Flight { state: t.state, controls: flightlab::measure::forces(ac, &t), ..Flight::in_air(ac, &Earth::SMOOTH, &airport.site("31").unwrap()) })
}

/// The flight after `seconds` with a stick at the travel back and right that
/// `thumb` gives at a time, and its least and greatest load factor.
fn flown(ac: &Aircraft, earth: &Earth, start: Flight, seconds: f64, frames: &[f64], thumb: impl Fn(f64) -> [f64; 2]) -> (Flight, [f64; 2]) {
    let mut tracking = Tracking::default();
    let (mut f, mut g, mut time) = (start, [1.0f64; 2], 0.0);
    for &frame in frames.iter().cycle() {
        if time >= seconds {
            break;
        }
        let [back, right] = thumb(time);
        let pad = Pad { mapping: "standard".into(), buttons: vec![0.0; 17], axes: vec![right, back, 0.0, 0.0], ..Default::default() };
        tracking = input::gamepad::poll(&tracking, std::slice::from_ref(&pad), &Saved::new()).0;
        f = flight::tick(ac, earth, &f, &Inputs::new(&Keys::new(), &tracking), frame);
        let load = f.state.load_factor;
        g = [g[0].min(load), g[1].max(load)];
        time += frame;
    }
    (f, g)
}

/// Back and right at a time, for a travel.
type Thumb = fn(f64, f64) -> [f64; 2];

/// A sine and a square of `hz`.
fn wave(t: f64, hz: f64) -> f64 {
    (t * hz * std::f64::consts::TAU).sin()
}

const THUMBS: [(&str, Thumb); 9] = [
    ("a tap", |t, x| [if t < 0.15 { x } else { 0.0 }, 0.0]),
    ("a pull and release", |t, x| [if t < 0.6 { x } else { 0.0 }, 0.0]),
    ("a pull, then a push", |t, x| [if t < 0.5 { x } else if t < 1.0 { -x } else { 0.0 }, 0.0]),
    ("a push, then a pull", |t, x| [if t < 0.4 { -x } else if t < 1.0 { x } else { 0.0 }, 0.0]),
    ("corrections at 1 Hz", |t, x| [x * wave(t, 1.0), 0.0]),
    ("corrections at 2 Hz", |t, x| [x * wave(t, 2.0), 0.0]),
    ("corrections at 3 Hz", |t, x| [x * wave(t, 3.0), 0.0]),
    ("hard corners at 2 Hz", |t, x| [x * wave(t, 2.0).signum(), x]),
    ("a pull into a roll", |t, x| [if (0.3..1.2).contains(&t) { x } else { 0.0 }, 0.6]),
];

#[test]
fn a_thumb_in_haste_breaks_nothing() {
    let fleet = FLEET.map(aircraft);
    let speeds = |n: usize| if FLEET[n] == "t38a" { vec![(300.0, 350.0), (300.0, 550.0), (6000.0, 450.0), (6000.0, 600.0)] } else { vec![(300.0, 0.85), (3000.0, 0.7)] };
    let runs: Vec<_> = (0..FLEET.len()).flat_map(|n| speeds(n).into_iter().flat_map(move |at| (0..THUMBS.len()).flat_map(move |k| [0.3, 1.0].map(|x| (n, at, k, x))))).collect();
    let told = laps::parallel::map(&runs, |i, &(n, (height, speed), k, travel)| {
        let ac = &fleet[n];
        let speed = if speed < 1.0 { speed * ac.structure.as_ref().unwrap().never_exceed } else { speed * KNOT };
        let start = level(ac, height, speed)?;
        let gusts = Earth { utc: Some(1.798e9), weather: sim::atmosphere::Weather { wind: glam::DVec3::new(-5.0, 6.0, 0.0), ..Default::default() }, ..STILL };
        let earth = if i % 4 < 2 { &STILL } else { &gusts };
        let (end, [least, most]) = flown(ac, earth, start, 2.0, FRAMES[k % 2], |t| THUMBS[k].1(t, travel));
        let worn = [Part::LeftWing, Part::RightWing].map(|p| end.state.damage.worn[p as usize]);
        let line = format!("{} at {:.0} kt, {height} m, {} of {travel}: {least:.1} to {most:.1} g, wings worn {worn:.3?}", FLEET[n], speed / KNOT, THUMBS[k].0);
        // A pull and a push all the way at once may bend a wing a little.
        assert!(worn.iter().all(|&w| w < if travel < 1.0 { 1e-9 } else { 0.05 }) && !end.state.crashed, "{line}");
        Some(line)
    });
    told.iter().flatten().for_each(|line| println!("{line}"));
    assert!(told.iter().flatten().count() > runs.len() * 3 / 4);
}

/// Half the travel is about half of what the wing bears, and the same at
/// each speed at which the full force is too much.
#[test]
fn the_load_grows_evenly_with_the_travel() {
    let ac = aircraft("t38a");
    let travels: Vec<f64> = (1..=9).map(|n| 0.1 * n as f64).collect();
    let speeds = [(300.0, 350.0), (300.0, 450.0), (300.0, 550.0), (6000.0, 450.0), (6000.0, 600.0)];
    let loads = laps::parallel::map(&speeds, |_, &(height, speed)| {
        let start = level(&ac, height, speed * KNOT).unwrap();
        travels.iter().map(|&x| flown(&ac, &STILL, start, 1.5, FRAMES[0], |_| [x, 0.0]).1[1]).collect::<Vec<_>>()
    });
    for ((height, speed), loads) in speeds.iter().zip(&loads) {
        println!("{speed} kt, {height} m: {loads:.1?} g at {travels:.1?}");
        assert!((5.8..7.0).contains(&loads[8]) && (2.6..4.0).contains(&loads[4]), "{loads:?}");
        assert!(loads[1..].windows(2).all(|w| (0.2..1.2).contains(&(w[1] - w[0]))), "{loads:?}");
    }
    for n in 0..travels.len() {
        let at: Vec<f64> = loads.iter().map(|l| l[n]).collect();
        assert!(at.iter().all(|g| (g - at[0]).abs() < 0.5), "{at:?} g at {}", travels[n]);
    }
}
