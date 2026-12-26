//! The keyboard's full pull and push at speed (`session::stops`), through the
//! page's own input path: no limit load is passed and nothing breaks. Nor does
//! a gamepad's stick at `SOFT` of its travel, and one held all the way back
//! breaks the aircraft.

use input::{Inputs, Keys, Pad, Saved, Tracking};
use session::flight::{self, Flight};
use session::stops::{Hand, SOFT};
use sim::{Aircraft, Earth};

const FLEET: [&str; 9] = ["b738", "crj7", "c172sp", "pa28", "sr22", "pc21", "f4u", "bf109", "t38a"];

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

const FRAME: f64 = 1.0 / 60.0;

const KEYS: Hold = Hold { pad: false, pull: 1.0, roll: 0.0, frame: FRAME };

#[test]
fn the_keys_and_most_of_a_stick_stop_short_of_the_limit_load() {
    let fleet = FLEET.map(aircraft);
    let runs: Vec<_> = (0..FLEET.len()).flat_map(|n| [0.5, 0.7, 0.85].into_iter().flat_map(move |of| [300.0, 6000.0].map(|height| (n, of, height)))).collect();
    let told = laps::parallel::map(&runs, |_, &(n, of, height)| {
        let ac = &fleet[n];
        let limits = ac.structure.as_ref().unwrap();
        let mut told = Vec::new();
        let Some(start) = level(ac, height, of * limits.never_exceed) else { return told };
        for (pad, pull, roll, seconds) in [(false, 1.0, 0.0, 4.0), (false, 1.0, 1.0, 2.0), (false, -1.0, 0.0, 3.0), (true, SOFT, 0.0, 4.0), (true, 0.8, 0.4, 2.0), (true, -SOFT, 0.0, 3.0)] {
            let hold = Hold { pad, pull, roll, frame: if height > 1000.0 { 1.0 / 60.0 } else { 1.0 / 30.0 } };
            let (free, _, _) = held(ac, &Earth::SMOOTH, start, hold, seconds);
            let (most, force, end) = held(ac, &BREAKS, start, hold, seconds);
            let line = format!("{} at {:.0} m/s, {height} m, pad {pad} {pull} {roll}: {most:.2} of the limit, {free:.2} with no stop, the most force {force:.2}", FLEET[n], of * limits.never_exceed);
            assert!(end.state.damage.is_whole() && !end.state.crashed, "{line}: {:?}", end.state.damage);
            assert!(most <= 1.0, "{line}");
            // Not far short of it, and hardly a stop where there is no need.
            // A stick's curve gives less than its travel, and a push stops as
            // many g short as a pull, of a smaller limit.
            assert!(most > f64::min(if pad { 0.6 } else { 0.8 }, free - 0.1), "{line}");
            told.push((line, free));
        }
        told
    });
    told.iter().flatten().for_each(|(line, _)| println!("{line}"));
    assert!(told.iter().flatten().filter(|(_, free)| *free > 1.05).count() > 10);
}

/// The T-38A near its top speed: a stick held all the way back breaks it, and the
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

/// What the stop costs a frame, while a key pulls at speed and while a stick
/// moves a little.
#[test]
fn the_stop_is_cheap() {
    for (id, speed) in [("t38a", 320.0), ("b738", 170.0)] {
        let ac = aircraft(id);
        let start = level(&ac, 1500.0, speed).unwrap();
        let cost = |frame: &dyn Fn(Hand) -> Hand| {
            let began = std::time::Instant::now();
            (0..100).fold(Hand::default(), |hand, _| std::hint::black_box(frame(hand)));
            began.elapsed().as_secs_f64() / 100.0 * 1e6
        };
        let pitched = |pitch: f64| sim::Controls { pitch, ..start.controls };
        let pull = cost(&|hand| hand.stopped(&ac, &BREAKS, &start.state, pitched(1.0), FRAME).0);
        let gentle = cost(&|hand| hand.softened(&ac, &BREAKS, &start.state, pitched(0.2), FRAME).0);
        println!("{id}: {pull:.0} µs, gently {gentle:.0} µs");
    }
}

/// The stick's force grows evenly to the stop up to `SOFT` of its travel, and
/// stays there; held for more than a second, it goes on to its full force.
#[test]
fn a_stick_goes_on_from_the_stop_to_its_full_force() {
    let ac = aircraft("t38a");
    let start = level(&ac, 300.0, 300.0).unwrap();
    let force = |pitch: f64, frames: usize| {
        let controls = sim::Controls { pitch, ..start.controls };
        (0..frames).fold((Hand::default(), 0.0), |(hand, _), _| {
            let (hand, given) = hand.softened(&ac, &BREAKS, &start.state, controls, FRAME);
            (hand, given.pitch.abs())
        }).1
    };
    for way in [1.0, -1.0] {
        let forces = [5, 125].map(|frames| (0..=20).map(|n| force(way * n as f64 / 20.0, frames)).collect::<Vec<f64>>());
        println!("{forces:.2?}");
        let [quick, held] = &forces;
        assert!(quick[0] == 0.0 && quick[18] < 0.6 && (quick[9] - 0.5 * quick[18]).abs() < 0.02, "{quick:?}");
        assert!(quick[18..].iter().all(|f| (f - quick[18]).abs() < 0.02), "{quick:?}");
        assert!((held[18] - quick[18]).abs() < 0.02 && held[19] > held[18] + 0.1 && held[20] == 1.0, "{held:?}");
    }
}
