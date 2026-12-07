//! A steady high-g turn flown with a gamepad's thumb, through the page's
//! own input path (`input::gamepad::poll`, `input::controls`,
//! `session::flight::tick`): the bank holds while the thumb holds the
//! pull.
//!
//! A thumb pulling a pad's stick back does not pull straight back: its
//! direction wanders a few degrees either way. That sideways part is a
//! roll force. A real stick's breakout and the pilot's hand keep such a
//! small force from rolling the aircraft; a pad has neither, and with
//! the stick's sideways part taken as it came, a thumb wandering 4
//! degrees swung the PC-21's bank through 8.5 degrees in a 4 g turn at
//! 250 KEAS, and 15.6 for 8 degrees, against 2.6 with the thumb held
//! straight. The pad's angular deadzone
//! (`input::gamepad::ANGULAR_DEADZONE`) takes it out.

use input::{Inputs, Keys, Pad, Saved, Tracking};
use session::flight::{self, Flight};
use sim::{Aircraft, Earth};

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> session::airport::Site {
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    airport.site("31").unwrap()
}

/// The left stick at (`right`, `back`), -1..1 each.
fn thumb(right: f64, back: f64) -> Pad {
    let mut axes = vec![0.0; 4];
    axes[0] = right;
    axes[1] = back;
    Pad { mapping: "standard".into(), buttons: vec![0.0; 17], axes, ..Default::default() }
}

const FRAME: f64 = 1.0 / 60.0;

struct Turn {
    /// Bank, deg, a frame at a time, from when the thumb is held.
    bank: Vec<f64>,
    load_factor: f64,
    speed: f64,
}

/// From level at `keas`, 10,000 ft, full power: rolls to 60 degrees and
/// pulls to `g` with loops on the thumb for `settle` seconds, then holds
/// the thumb straight back as far as it was, its direction wandering by
/// `wander` degrees either way, for `hold` seconds.
fn turn(ac: &Aircraft, keas: f64, g: f64, wander: f64) -> Turn {
    let (settle, hold) = (5.0, 5.0);
    let earth = Earth::SMOOTH;
    let height = 10_000.0 * flightlab::FOOT;
    let density = sim::atmosphere::air(height, 0.0).density;
    let tas = keas * flightlab::KNOT * (sim::atmosphere::SEA_LEVEL_DENSITY / density).sqrt();
    let t = flightlab::trim::trim(ac, &earth, &flightlab::trim::Problem::at_throttle(height, tas, 1.0));
    assert!(t.converged, "no trim at {keas} KEAS");
    let mut f = Flight { state: t.state, controls: flightlab::measure::forces(ac, &t), ..Flight::in_air(ac, &earth, &site()) };
    let mut tracking = Tracking::default();
    let (mut right, mut back) = (0.0, 0.0);
    let mut back_sum = 0.0;
    let (mut held_right, mut held_back, mut count) = (0.0, 0.0, 0.0);
    let mut bank = Vec::new();
    let mut n = 1.0;
    let frames = ((settle + hold) / FRAME).round() as usize;
    for i in 0..frames {
        let time = i as f64 * FRAME;
        let tel = sim::telemetry(ac, &earth, &f.state);
        if time < settle {
            let ramp = (time / 2.0).min(1.0);
            right = (1.2 * (60f64.to_radians() * ramp - tel.roll) - 0.3 * f.state.omega.x).clamp(-1.0, 1.0);
            back_sum += 0.15 * (1.0 + (g - 1.0) * ramp - n) * FRAME;
            back = (back_sum + 0.05 * (1.0 + (g - 1.0) * ramp - n)).clamp(-1.0, 1.0);
            if time > settle - 0.5 {
                held_right += right;
                held_back += back;
                count += 1.0;
            }
        } else {
            bank.push(tel.roll.to_degrees());
            let (r, b) = (held_right / count, held_back / count);
            let wander = wander.to_radians() * (0.6 * (2.1 * time).sin() + 0.4 * (5.3 * time + 1.0).sin());
            // Straight back, as hard as the loops had it, but for the wander.
            let (length, direction) = (r.hypot(b), wander);
            (right, back) = (length * direction.sin(), length * direction.cos());
        }
        let (next, _) = input::gamepad::poll(&tracking, &[thumb(right, back)], &Saved::new());
        tracking = next;
        f = flight::tick(ac, &earth, &f, &Inputs::new(&Keys::new(), &tracking), FRAME);
        n = sim::dynamics::rates(ac, &earth, &f.state, &f.controls).load_factor();
    }
    Turn { bank, load_factor: n, speed: sim::telemetry(ac, &earth, &f.state).ias / flightlab::KNOT }
}

fn range(x: &[f64]) -> f64 {
    x.iter().cloned().fold(f64::MIN, f64::max) - x.iter().cloned().fold(f64::MAX, f64::min)
}

/// How far the bank swings about its slow drift, deg peak to peak: the
/// range of what is left of it after the best straight line in time.
/// A turn whose speed bleeds away drifts in bank as its trim changes;
/// that is not a wobble.
fn swing(bank: &[f64]) -> f64 {
    let n = bank.len() as f64;
    let t: Vec<f64> = (0..bank.len()).map(|i| i as f64 * FRAME).collect();
    let (mt, mb) = (t.iter().sum::<f64>() / n, bank.iter().sum::<f64>() / n);
    let slope = t.iter().zip(bank).map(|(t, b)| (t - mt) * (b - mb)).sum::<f64>() / t.iter().map(|t| (t - mt).powi(2)).sum::<f64>();
    let left: Vec<f64> = t.iter().zip(bank).map(|(t, b)| b - mb - slope * (t - mt)).collect();
    range(&left)
}

#[test]
fn the_bank_holds_in_a_high_g_turn_while_a_thumb_holds_the_pull() {
    let ac = aircraft("pc21");
    for (keas, g) in [(250.0, 4.0), (300.0, 4.0), (300.0, 5.0)] {
        let steady = turn(&ac, keas, g, 0.0);
        let thumb = turn(&ac, keas, g, 4.0);
        println!(
            "{keas} KEAS {g} g: bank swings {:.1} deg held straight (moves {:.1}), {:.1} with the thumb wandering 4 deg (moves {:.1}); {:.2} g and {:.0} KEAS at the end",
            swing(&steady.bank),
            range(&steady.bank),
            swing(&thumb.bank),
            range(&thumb.bank),
            thumb.load_factor,
            thumb.speed
        );
        // Held straight, the bank only drifts: the turn is stable.
        assert!(swing(&steady.bank) < 3.0, "{keas} KEAS {g} g: bank swung {:.1} deg with the thumb held", swing(&steady.bank));
        // Wandering, it is held about as well: a thumb's few degrees
        // either way are not a roll.
        assert!(swing(&thumb.bank) < 3.0, "{keas} KEAS {g} g: bank swung {:.1} deg with the thumb wandering 4 deg", swing(&thumb.bank));
    }
}
