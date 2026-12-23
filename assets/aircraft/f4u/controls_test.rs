//! The Corsair's control forces and roll rates against the flight tests
//! of NACA RM A7C05 (reference/handling.toml). The pilot's force is 60
//! lbf in pitch (`sim::controls`) and 45 lbf in roll (flight.toml), so
//! these forces set how much the aircraft does with the stick at its stop.

use flightlab::measure::{self, true_airspeed};
use flightlab::reference::Reference;
use flightlab::trim::{Problem, trim};
use flightlab::{Day, FOOT, fly};
use sim::{Aircraft, Controls};
use sim::controls::{Axis, POUND_FORCE};

const MPH: f64 = 0.44704;
const POUND: f64 = 0.45359237;

/// The reference loading's centre of gravity, percent of the mean chord
/// (airframe.toml, `[cg]`).
const REFERENCE_CG: f64 = 27.6;

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/f4u/flight.json")
}

fn reference() -> Reference {
    Reference::load("assets/aircraft/f4u/reference")
}

/// The force a g in steady turns to 2 g and to 3 g, the mean of left and
/// right, at each speed and centre of gravity flown.
#[test]
fn the_stick_force_a_g_in_turns_against_flight() {
    let (book, ac) = (reference(), aircraft());
    let table = book.table("force_per_g");
    let height = table.condition("altitude_ft") * FOOT;
    let points: Vec<[f64; 4]> = table
        .rows()
        .flat_map(|r| {
            [(2.0, "left_2g", "right_2g"), (3.0, "left_3g", "right_3g")]
                .map(|(g, left, right)| [r.get("mph"), r.get("cg_percent"), g, 0.5 * (r.get(left) + r.get(right))])
        })
        .collect();
    let flown = laps::parallel::map_singly(&points, |_, &[mph, cg, g, _]| {
        let ac = ac.loaded(table.condition("weight_lb") * POUND, (REFERENCE_CG - cg) / 100.0 * ac.chord);
        Day::STANDARD.earth(|earth| {
            let t = trim(&ac, earth, &Problem::at_throttle(height, true_airspeed(mph * MPH, height, earth), 1.0));
            assert!(t.converged, "{mph} mph at {cg} %");
            let force = |side| measure::force_per_g_in_turn(&ac, earth, &t, g, side) / POUND_FORCE;
            0.5 * (force(-1.0) + force(1.0))
        })
    });
    for ([mph, cg, g, book], force) in points.iter().zip(&flown) {
        println!("{mph} mph, {cg} %, {g} g: {force:.1} lbf/g, flight {book:.1}");
    }
    // Left and right turns differ by up to 6.5 lbf/g in flight.
    for ([mph, cg, g, book], force) in points.iter().zip(&flown) {
        assert!((force - book).abs() < 6.0, "{force:.1} lbf/g at {mph} mph, {cg} % and {g} g, {book:.1} in flight");
    }
    let squares: f64 = points.iter().zip(&flown).map(|(p, force)| (force - p[3]).powi(2)).sum();
    let rms = (squares / points.len() as f64).sqrt();
    assert!(rms < 4.0, "{rms:.1} lbf/g rms from flight");
}

/// A lateral force of 30 lbf: full aileron while it holds it, less above.
#[test]
fn the_roll_rate_against_flight() {
    let (book, ac) = (reference(), aircraft());
    let table = book.table("roll");
    let height = table.condition("altitude_ft") * FOOT;
    let fraction = table.condition("force_lb") * POUND_FORCE / ac.controls.strength(Axis::Roll);
    let points: Vec<[f64; 2]> = table.rows().map(|r| [r.get("mph"), 0.5 * (r.get("left") + r.get("right"))]).collect();
    let flown = laps::parallel::map_singly(&points, |_, &[mph, _]| {
        Day::STANDARD.earth(|earth| {
            let speed = true_airspeed(mph * MPH, height, earth);
            let t = trim(&ac, earth, &Problem::at_throttle(height, speed, 1.0));
            assert!(t.converged, "{mph} mph");
            [-1.0, 1.0].map(|side| measure::roll_rate(&ac, earth, &t, side * fraction).to_radians() * ac.wing_span / (2.0 * speed))
        })
    });
    for ([mph, book], [left, right]) in points.iter().zip(&flown) {
        println!("{mph} mph: pb/2V {left:.4} left, {right:.4} right, flight {book:.4}");
    }
    for ([mph, book], [left, right]) in points.iter().zip(&flown) {
        let mean = 0.5 * (left + right);
        assert!((mean / book - 1.0).abs() < 0.12, "pb/2V {mean:.4} at {mph} mph, {book:.4} in flight");
    }
}

/// All the pilot's force, at the speed where the flight tests used it.
#[test]
fn a_full_force_rolls_as_hard_as_in_flight() {
    let (book, ac) = (reference(), aircraft());
    let (mph, helix) = (book.value("strong_roll", "mph"), book.value("strong_roll", "helix"));
    let height = book.table("roll").condition("altitude_ft") * FOOT;
    Day::STANDARD.earth(|earth| {
        let speed = true_airspeed(mph * MPH, height, earth);
        let t = trim(&ac, earth, &Problem::at_throttle(height, speed, 1.0));
        assert!(t.converged);
        let rates = [-1.0, 1.0].map(|side| measure::roll_rate(&ac, earth, &t, side));
        let mean = (0.5 * (rates[0] + rates[1])).to_radians() * ac.wing_span / (2.0 * speed);
        println!("{mph} mph, full force: {rates:.1?} deg/s, pb/2V {mean:.4}, flight {helix:.4}");
        assert!((mean / helix - 1.0).abs() < 0.12, "pb/2V {mean:.4}, {helix:.4} in flight");
    });
}

/// The ailerons reach the stop about as soon as a test pilot put them there.
#[test]
fn the_stick_goes_over_as_fast_as_in_flight() {
    let (book, ac) = (reference(), aircraft());
    Day::STANDARD.earth(|earth| {
        let height = book.table("roll").condition("altitude_ft") * FOOT;
        let t = trim(&ac, earth, &Problem::level(height, true_airspeed(140.0 * MPH, height, earth)));
        assert!(t.converged);
        let c = Controls { roll: -1.0, ..measure::forces(&ac, &t) };
        let (_, trace) = fly(&ac, earth, t.state, 1.0, 1, |_, _| c);
        let over = trace.iter().find(|x| x.state.aileron < -0.98).expect("full aileron").state.time - t.state.time;
        println!("full aileron in {over:.2} s");
        assert!((over - book.value("throw", "seconds")).abs() < 0.08, "{over} s");
    });
}
