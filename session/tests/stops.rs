//! The keyboard's full pull and push at speed (`session::stops`), through the
//! page's own input path: no limit load is passed and nothing breaks. Nor does
//! a gamepad's stick at `SOFT` of its travel, and one all the way back breaks
//! the aircraft.

use input::{Inputs, Keys, Pad, Saved, Tracking};
use session::flight::{self, Flight};
use session::stops::SOFT;
use sim::{Aircraft, Earth};

const FLEET: [&str; 8] = ["b738", "crj7", "c172sp", "pa28", "sr22", "pc21", "f4u", "t38a"];

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> session::airport::Site {
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    airport.site("31").unwrap()
}

/// What the pilot holds: a key that pulls or pushes with one that rolls, or
/// a gamepad's stick the same way.
#[derive(Clone, Copy, Debug)]
struct Hold {
    pad: bool,
    pull: f64,
    roll: f64,
    /// The time between two frames, s.
    frame: f64,
}

/// The most that the airframe bore, over its limit, the greatest pitch force
/// given, and the flight after `seconds`.
fn held(ac: &Aircraft, earth: &Earth, start: Flight, hold: Hold, seconds: f64) -> (f64, f64, Flight) {
    let stick = Pad { mapping: "standard".into(), buttons: vec![0.0; 17], axes: vec![hold.roll, hold.pull, 0.0, 0.0], ..Default::default() };
    let mut keys = Keys::new();
    if !hold.pad {
        keys.extend((hold.pull != 0.0).then(|| (if hold.pull > 0.0 { "ArrowDown" } else { "ArrowUp" }).to_string()));
        keys.extend((hold.roll != 0.0).then(|| "ArrowRight".to_string()));
    }
    let mut tracking = Tracking::default();
    (0..(seconds / hold.frame) as usize).fold((0.0, 0.0, start), |(most, force, f), _| {
        if hold.pad {
            tracking = input::gamepad::poll(&tracking, std::slice::from_ref(&stick), &Saved::new()).0;
        }
        let f = flight::tick(ac, earth, &f, &Inputs::new(&keys, &tracking), hold.frame);
        let borne = sim::structure::strain(ac, &f.state, f.state.load_factor, 0.0, 0.0);
        (f64::max(most, borne.wings[0].max(borne.wings[1])), f64::max(force, f.controls.pitch.abs()), f)
    })
}

const BREAKS: Earth = Earth { loads_break: true, ..Earth::SMOOTH };

/// Level at `keas`, m/s equivalent, `height` m up, or None where the
/// aircraft cannot fly so.
fn level(ac: &Aircraft, height: f64, keas: f64) -> Option<Flight> {
    let density = sim::atmosphere::air(height, 0.0).density;
    let tas = keas * (sim::atmosphere::SEA_LEVEL_DENSITY / density).sqrt();
    let t = flightlab::trim::trim(ac, &Earth::SMOOTH, &flightlab::trim::Problem::at_throttle(height, tas, 1.0));
    t.converged.then(|| Flight { state: t.state, controls: flightlab::measure::forces(ac, &t), ..Flight::in_air(ac, &Earth::SMOOTH, &site()) })
}

const KEYS: Hold = Hold { pad: false, pull: 1.0, roll: 0.0, frame: 1.0 / 60.0 };

#[test]
fn the_keys_and_most_of_a_stick_stop_short_of_the_limit_load() {
    let fleet = FLEET.map(aircraft);
    let runs: Vec<_> = (0..FLEET.len()).flat_map(|n| [0.5, 0.7, 0.85].into_iter().flat_map(move |of| [300.0, 6000.0].map(|height| (n, of, height)))).collect();
    let told = laps::parallel::map(&runs, |_, &(n, of, height)| {
        let ac = &fleet[n];
        let limits = ac.structure.as_ref().unwrap();
        let mut told = Vec::new();
        let Some(start) = level(ac, height, of * limits.never_exceed) else { return told };
        for (pad, pull, roll, seconds) in [(false, 1.0, 0.0, 4.0), (false, 1.0, 1.0, 2.0), (false, -1.0, 0.0, 1.5), (true, SOFT, 0.0, 4.0), (true, SOFT, 0.4, 2.0), (true, -SOFT, 0.0, 1.5)] {
            let hold = Hold { pad, pull, roll, frame: if height > 1000.0 { 1.0 / 60.0 } else { 1.0 / 30.0 } };
            let (free, _, _) = held(ac, &Earth::SMOOTH, start, hold, seconds);
            let (most, force, end) = held(ac, &BREAKS, start, hold, seconds);
            let line = format!("{} at {:.0} m/s, {height} m, pad {pad} {pull} {roll}: {most:.2} of the limit, {free:.2} with no stop, the most force {force:.2}", FLEET[n], of * limits.never_exceed);
            assert!(end.state.damage.is_whole() && !end.state.crashed, "{line}: {:?}", end.state.damage);
            assert!(most <= 1.0, "{line}");
            // Not far short of it, and no stop where there is no need. A
            // stick's curve gives less than its travel.
            let near = if pad { 0.6 } else { 0.8 };
            assert!(if free > 1.05 { most > near } else { free >= 0.9 || most == free }, "{line}");
            told.push((line, free));
        }
        told
    });
    told.iter().flatten().for_each(|(line, _)| println!("{line}"));
    assert!(told.iter().flatten().filter(|(_, free)| *free > 1.05).count() > 10);
}

/// The T-38A near its top speed: a stick all the way back breaks it, and the
/// keys do not; and with the Damage switch off the keys have their full
/// force.
#[test]
fn a_stick_has_its_full_travel() {
    let ac = aircraft("t38a");
    let start = level(&ac, 1500.0, 320.0).expect("it flies so");
    let (_, _, end) = held(&ac, &BREAKS, start, Hold { pad: true, ..KEYS }, 4.0);
    assert!(end.state.damage.gone(sim::Part::LeftWing) || end.state.damage.gone(sim::Part::RightWing), "{:?}", end.state.damage);
    assert!(held(&ac, &BREAKS, start, KEYS, 4.0).2.state.damage.is_whole());
    assert_eq!(held(&ac, &Earth::SMOOTH, start, KEYS, 4.0).1, 1.0);
}

/// What the stop costs a frame, while a key pulls at speed.
#[test]
fn the_stop_is_cheap() {
    let ac = aircraft("t38a");
    let start = level(&ac, 1500.0, 320.0).unwrap();
    let controls = sim::Controls { pitch: 1.0, ..start.controls };
    let began = std::time::Instant::now();
    (0..100).for_each(|_| drop(std::hint::black_box(session::stops::stopped(&ac, &BREAKS, &start.state, controls))));
    println!("{:.0} µs", began.elapsed().as_secs_f64() / 100.0 * 1e6);
}

/// The stick's force stays at the stop up to `SOFT` of its travel, and has no
/// step on the way to its full force.
#[test]
fn a_stick_goes_on_from_the_stop_to_its_full_force() {
    let ac = aircraft("t38a");
    let start = level(&ac, 300.0, 300.0).unwrap();
    let force = |pitch: f64| session::stops::softened(&ac, &BREAKS, &start.state, sim::Controls { pitch, ..start.controls }).pitch;
    for way in [1.0, -1.0] {
        let forces: Vec<f64> = (0..=100).map(|n| way * force(way * n as f64 / 100.0)).collect();
        println!("{:.2} at {SOFT}, {:.2} at the end; {forces:.2?}", forces[90], forces[100]);
        assert!(forces[0] == 0.0 && forces[90] < SOFT && forces[100] == 1.0, "{forces:?}");
        assert!(forces[90..].windows(2).all(|w| w[1] > w[0] && w[1] - w[0] < 0.2), "{forces:?}");
    }
}
