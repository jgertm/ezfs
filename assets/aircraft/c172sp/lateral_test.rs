//! The 172S hands off: rigged for cruise, it flies there with the
//! wheel and pedals free; away from it the propeller's tendencies are
//! left for the pilot, as in the real airplane, which has no aileron or
//! rudder trim in the cockpit.
//!
//! - H. D. Greer, J. P. Shivers, M. P. Fink and C. R. Carter,
//!   "Wind-tunnel investigation of static longitudinal and lateral
//!   characteristics of a full-scale mockup of a light single-engine
//!   high-wing airplane", NASA TN D-7149, 1973: what power does to the
//!   yawing and rolling moments of an airplane of this kind.
//! - M. R. Barber and others, NASA TN D-3726, 1966 (controls_test.rs):
//!   seven light aircraft with the controls let go. Those with only a
//!   pitch trim enter "an apparent spiral motion that is more divergent
//!   than the aerodynamic spiral mode", from the change of directional
//!   trim with speed.
//!
//! **Tolerances.** At the rigging condition the tab and the wings'
//! rigging are set to the trim solver's accuracy, so what is left is the
//! slow spiral mode working on a residual of a part in ten thousand.
//! Over five minutes the bank is held to 1 degree, a tenth of the first
//! mark of the attitude indicator, and the heading to 5 degrees, a
//! degree a minute: a bank of a tenth of a degree turns a fast aircraft
//! that much, and a pilot sees it only on the heading indicator, after
//! minutes.

#[path = "rigging.rs"]
mod rigging;

use flightlab::lateral::{breakdown, hands_off, held, untrimmed};
use flightlab::measure::true_airspeed;
use flightlab::trim::{Problem, settle, trim};
use flightlab::{Day, FOOT, KNOT};
use sim::{Aircraft, Controls};

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/c172sp/flight.json")
}

#[test]
fn rigged_for_cruise_it_flies_hands_off_for_five_minutes() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let t = trim(&ac, earth, &rigging::rigging(earth).cruise);
        assert!(t.converged);
        // The rigging is in the flight model: nothing is held.
        let (aileron, rudder) = held(&ac, earth, &t);
        assert!(aileron.abs() < 1e-3 && rudder.abs() < 1e-3, "holding {aileron} aileron, {rudder} rudder");
        assert!(t.state.stick.length() < 0.1, "holding {} N", t.state.stick);
        let free = Controls { roll: 0.0, yaw: 0.0, by_position: false, ..t.controls };
        let h = hands_off(&ac, earth, &t.state, &free, 300.0);
        assert!(h.most_bank < 1f64.to_radians(), "banked {} degrees", h.most_bank.to_degrees());
        assert!(h.heading_change.abs() < 5f64.to_radians(), "turned {} degrees", h.heading_change.to_degrees());
    });
}

#[test]
fn at_full_power_in_the_climb_it_wants_right_rudder_and_rolls_left_without() {
    // Every 172 pilot is taught it, and the FAA's Airplane Flying
    // Handbook (FAA-H-8083-3C, chapter 3, "left-turning tendencies")
    // explains it: at full power and low speed the slipstream's swirl on
    // the fin, the down-going blade's thrust and the engine's torque turn
    // and roll the airplane left, and the pilot holds right rudder, with
    // "light" pressure on a 172. No figure is published: right rudder of
    // 1 to 6 degrees (of 17.7), and without it a roll to the left at 0.5
    // to 5 degrees a second, are what that is taken to mean.
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let p = Problem::at_throttle(1500.0, true_airspeed(74.0 * KNOT, 1500.0, earth), 1.0);
        let t = trim(&ac, earth, &p);
        assert!(t.converged);
        let degrees = t.steady.rudder * ac.rudder_travel.to_degrees();
        assert!((1.0..6.0).contains(&degrees), "right rudder of {degrees} degrees");
        let free = Controls { roll: 0.0, yaw: 0.0, by_position: false, ..t.controls };
        let h = hands_off(&ac, earth, &t.state, &free, 10.0);
        let rate = h.early_roll_rate.to_degrees();
        assert!((-5.0..-0.5).contains(&rate), "rolls at {rate} degrees a second");
        // Where it comes from: with the controls centred and no
        // sideslip, the torque rolls it left, and the swirl on the fin and
        // the P-factor yaw it left.
        let (s, c) = untrimmed(&ac, earth, &p, &t);
        let m = breakdown(&ac, earth, &s, &c);
        assert!(m.torque.x < 0.0 && m.swirl.z < 0.0 && m.p_factor.z < 0.0, "{m:?}");
    });
}

#[test]
fn power_yaws_it_as_it_yaws_a_like_airplane_in_the_wind_tunnel() {
    // TN D-7149, figures 59 and 60: no flap, no sideslip, 5 degrees of
    // angle of attack. From no thrust to a thrust coefficient of 0.30 the
    // yawing moment coefficient goes from -0.0015 to -0.0105, and full
    // right rudder then takes it to 0.0225: power takes 0.27 of a full
    // rudder. The rolling moment coefficient does not change with power
    // to 0.002, about what can be read.
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let p = Problem::at_throttle(300.0, true_airspeed(54.0 * KNOT, 300.0, earth), 1.0);
        let t = trim(&ac, earth, &p);
        assert!(t.converged);
        let (s, c) = untrimmed(&ac, earth, &p, &t);
        let at = |yaw: f64| {
            let c = Controls { yaw, by_position: true, ..c };
            let rudder = -yaw;
            let s = settle(&ac, earth, sim::State { rudder, ..s }, &c, 600);
            sim::rates(&ac, earth, &s, &c).evaluation
        };
        let qs = sim::aero::air_at(&ac, earth, &s, &sim::geodesy::local(s.pos)).qbar * ac.wing_area;
        let thrust = at(0.0).rotor.thrust / qs;
        assert!((0.2..0.4).contains(&thrust), "a thrust coefficient of {thrust}");
        let m = breakdown(&ac, earth, &s, &c);
        let power = -(m.swirl.z + m.p_factor.z) * 0.30 / thrust;
        let rudder = at(1.0).loads.moment.z - at(0.0).loads.moment.z;
        println!("thrust coefficient {thrust:.2}; power yaws by {:.2} of a full rudder", power / rudder);
        assert!((power / rudder - 0.27).abs() < 0.10, "{} of a full rudder", power / rudder);
        let roll = (m.torque.x + m.swirl.x) / (qs * ac.wing_span);
        assert!(roll.abs() < 0.002, "power rolls it by {roll}");
    });
}

#[test]
fn trimmed_slow_in_pitch_alone_it_rolls_away_slowly() {
    // TN D-3726, figure 22: an airplane without lateral trim, let go at
    // 80 kt, is at 20 degrees of left bank after 21 s, the worst of the
    // seven. The rigging of a 172 is for cruise, so it does the same.
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let height = 5000.0 * FOOT;
        let banks = [80.0, 90.0, 100.0].map(|kt| {
            let t = trim(&ac, earth, &Problem::level(height, true_airspeed(kt * KNOT, height, earth)));
            assert!(t.converged);
            let free = Controls { roll: 0.0, yaw: 0.0, by_position: false, ..t.controls };
            hands_off(&ac, earth, &t.state, &free, 20.0).bank.to_degrees()
        });
        println!("bank after 20 s from 80, 90 and 100 KEAS: {banks:.1?} degrees");
        assert!(banks[0] > -22.0, "{banks:?}");
        assert!(banks[0] < banks[1] && banks[1] < banks[2] && banks[2] < 0.0, "{banks:?}");
    });
}
