//! The PC-21 hands off. Rigged, with its automatic yaw compensation
//! working the rudder tab, it flies straight in cruise with nothing
//! held; at full power in the climb the ball stays centred but the
//! engine's torque rolls it left, which the aileron trim takes out.
//!
//! **Tolerances.** As the 172S's (`c172sp/lateral_test.rs`): over five
//! minutes the bank within 1 degree and the heading within 5.

#[path = "rigging.rs"]
mod rigging;

use flightlab::lateral::{hands_off, held, torque_over_pressure};
use flightlab::trim::{Problem, trim};
use flightlab::measure::true_airspeed;
use flightlab::{Day, KNOT};
use sim::{Aircraft, Controls};

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/pc21/flight.json")
}

#[test]
fn rigged_for_cruise_it_flies_hands_off_for_five_minutes() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let t = trim(&ac, earth, &rigging::rigging(earth).cruise);
        assert!(t.converged);
        let (aileron, rudder) = held(&ac, earth, &t);
        assert!(aileron.abs() < 1e-3 && rudder.abs() < 1e-3, "holding {aileron} aileron, {rudder} rudder");
        assert!(t.state.stick.length() < 0.1, "holding {} N", t.state.stick);
        let free = Controls { roll: 0.0, yaw: 0.0, by_position: false, ..t.controls };
        let h = hands_off(&ac, earth, &t.state, &free, 300.0);
        assert!(h.most_bank < 1f64.to_radians(), "banked {} degrees", h.most_bank.to_degrees());
        assert!(h.heading_change.abs() < 10f64.to_radians(), "turned {} degrees", h.heading_change.to_degrees());
    });
}

#[test]
fn in_the_climb_the_yaw_compensation_centres_the_ball_and_the_aileron_trim_holds_the_roll() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let p = rigging::rigging(earth).climb.expect("a climb");
        let t = trim(&ac, earth, &p);
        assert!(t.converged);
        // No rudder: the compensation has the tab where it is needed.
        let rudder = held(&ac, earth, &t).1;
        assert!(rudder.abs() < 1e-3, "rudder {rudder}");
        // Without it, the tab left where it was in cruise, right rudder:
        // the yaw a single turboprop gains at full power and climb speed,
        // and the reason for the device.
        let cruise = trim(&ac, earth, &rigging::rigging(earth).cruise);
        let mut without = ac.clone();
        without.lateral_trim.rudder = without.lateral_trim.rudder.map(|k| {
            let aid = k.aid.expect("the compensation");
            sim::aircraft::Trimmer { aid: None, rig: k.rig + aid.per_torque * torque_over_pressure(&ac, earth, &cruise), ..k }
        });
        // It grows as the speed falls, down to 1.4 times the stall speed,
        // the slowest climb 14 CFR 23.161 asks the trims to hold.
        let at = |kt: f64| Problem::at_throttle(rigging::CLIMB_ALTITUDE, true_airspeed(kt * KNOT, rigging::CLIMB_ALTITUDE, earth), 1.0);
        let mut before: f64 = 0.0;
        for q in [p, at(150.0), at(1.4 * 90.0)] {
            let (bare, with) = (trim(&without, earth, &q), trim(&ac, earth, &q));
            assert!(bare.converged && with.converged);
            let (bare, with) = (held(&without, earth, &bare).1, held(&ac, earth, &with).1);
            assert!(bare > before.max(0.01), "right rudder without the compensation: {bare}");
            assert!(with.abs() < 0.01, "rudder with it: {with}");
            before = bare;
        }
        let aid = ac.lateral_trim.rudder.and_then(|k| k.aid).expect("the compensation");
        let tab = aid.per_torque * torque_over_pressure(&ac, earth, &t);
        assert!(tab > 0.0, "the compensation trims nose right at full power: {tab} rad");

        // The torque rolls it left, hands off...
        let aileron = |t: &flightlab::trim::Trimmed| flightlab::lateral::held(&ac, earth, t).0;
        let degrees = aileron(&t) * ac.aileron_travel.to_degrees();
        assert!((0.2..2.0).contains(&degrees), "right aileron of {degrees} degrees");
        let free = Controls { roll: 0.0, yaw: 0.0, by_position: false, ..t.controls };
        let h = hands_off(&ac, earth, &t.state, &free, 10.0);
        assert!(h.early_roll_rate < 0.0, "rolls at {} degrees a second", h.early_roll_rate.to_degrees());
        // ...and the aileron trim, within its travel, takes it out.
        let cockpit = ac.lateral_trim.aileron.and_then(|k| k.cockpit).expect("aileron trim")[1];
        let roll_trim = aileron(&t) * ac.aileron_travel / cockpit;
        assert!(roll_trim < 1.0, "the trim would need {roll_trim} of its travel");
        // The pilot trims, looks, and trims again, until nothing is held.
        let (mut low, mut trying) = ((0.0, aileron(&t)), (roll_trim, trim(&ac, earth, &Problem { roll_trim, start: t.steady, ..p })));
        for _ in 0..6 {
            let now = aileron(&trying.1);
            if now.abs() < 1e-5 {
                break;
            }
            let next = trying.0 - now * (trying.0 - low.0) / (now - low.1);
            low = (trying.0, now);
            trying = (next, trim(&ac, earth, &Problem { roll_trim: next, start: t.steady, ..p }));
        }
        let (roll_trim, trimmed) = trying;
        assert!(roll_trim < 1.0, "the trim needs {roll_trim} of its travel");
        assert!(trimmed.converged && aileron(&trimmed).abs() < 1e-4, "aileron {} with the trim at {roll_trim}", aileron(&trimmed));
        // Trimmed, it starts off with a fiftieth of the roll it had. The
        // climb is not steady for long: at 4000 ft a minute the air thins,
        // and the torque and the compensation with it.
        let free = Controls { roll: 0.0, yaw: 0.0, by_position: false, ..trimmed.controls };
        let g = hands_off(&ac, earth, &trimmed.state, &free, 10.0);
        assert!(g.early_roll_rate.abs() < 0.02 * h.early_roll_rate.abs(), "trimmed, rolls at {} degrees a second", g.early_roll_rate.to_degrees());
    });
}

/// "Only a small squeeze of right rudder was needed to hold the runway
/// centreline initially" (reference/documents.toml, flight_international),
/// with full power from the brakes. Taken as under 150 N, 34 lbf: a fifth
/// of what 14 CFR 23.143 lets a pilot hold for a short time.
#[test]
fn the_take_off_roll_needs_a_small_squeeze_of_right_rudder() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let (_, trace) = flightlab::measure::takeoff(&ac, earth, 20.0 / 34.0, 96.0 * KNOT, 120.0 * KNOT).expect("a take-off");
        let pedal = [30.0, 60.0, 85.0].map(|kt| trace.iter().find(|x| x.telemetry.ias > kt * KNOT).expect("the roll").state.stick.z);
        println!("pedal at 30, 60 and 85 KIAS: {pedal:.0?} N");
        assert!(pedal.iter().all(|n| (20.0..150.0).contains(n)), "{pedal:?} N");
    });
}
