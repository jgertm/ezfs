//! How the 172S handles: what its handbook does not give.
//!
//! **Sources.**
//!
//! - Flight: R. Clarke and D. Shane, "Progress report on phase III:
//!   development of a simple, self-contained flight test data
//!   acquisition system", University of Kansas Flight Research
//!   Laboratory KU-FRL-407-7, NASA grant NSG-4019, April 1982 (NTRS
//!   19820015371): the longitudinal derivatives of a 1974 172M, N12800,
//!   identified by maximum likelihood from 18 flown manoeuvres, table 6.3,
//!   at 2158 lb and FS 40.2 (24.3 % of the mean aerodynamic chord, table
//!   6.1). Its figure 6.17 puts NASA Langley's own flight-identified
//!   figures for a 172 (Suit and Cannaday, its reference 4) on the same
//!   lines. The model is flown at that loading and compared with the mean
//!   of the eight cruise cases (lift coefficients 0.30 to 0.37).
//! - Flight: W. T. Suit and R. L. Cannaday, "Comparison of stability
//!   and control parameters for a light, single-engine, high-winged
//!   aircraft using different flight test and parameter estimation
//!   techniques", NASA TM-80163, September 1979 (NTRS 19800001985): a
//!   172 at 838 kg and 28.8 % of the mean aerodynamic chord (table I and
//!   the text), its derivatives by maximum likelihood, table IV. The
//!   model is compared with its cruise, 54.2 m/s with trim power: the
//!   mean of its two runs. Its Cm_q is with Cm_alpha_dot held at -4.
//! - The derivatives of the Cessna 172 linear model of NASA's LaRCsim
//!   (`c172_aero.c`), as tabulated by J. Scott and M. Selig, "Cessna 172
//!   -- Linear Model", UIUC Applied Aerodynamics Group, 2000. They are
//!   estimates by handbook methods for the power-off aircraft, with no
//!   flight condition stated, and are the figures given for the 172 in
//!   Roskam's "Airplane Flight Dynamics", Part I, appendix B, as far as
//!   could be told without the book; for a cruise at 25 % of the mean
//!   aerodynamic chord (as quoted with them on sci.aeronautics). The
//!   simulation's own derivatives, measured about a trimmed cruise with
//!   power on at that centre of gravity, are held to them within 30 %,
//!   with the exceptions listed where they are checked.
//! - For the modes, textbook approximations from the flight condition,
//!   stated at each check. These are estimates, not measurements, and
//!   the checks against them are UNVERIFIED against the real aircraft.
//! - For stall, spin and trim behaviour, what the handbook says in words
//!   and what every 172 pilot knows; stated at each check.

use flightlab::measure::{self, oscillation};
use flightlab::trim::{Problem, Trimmed, trim};
use flightlab::{Day, KNOT, Sample, Straight, fly};
use glam::DQuat;
use sim::{Aircraft, Controls, Earth, State, Telemetry, rates, telemetry};

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/c172sp/flight.json")
}

/// Height the manoeuvres are flown at, m, over ground at sea level.
const ALTITUDE: f64 = 1500.0;

fn cruise(ac: &Aircraft, earth: &Earth, kt: f64) -> (Problem, Trimmed) {
    let p = Problem::level(ALTITUDE, kt * KNOT);
    let t = trim(ac, earth, &p);
    assert!(t.converged, "no trim at {kt} kt");
    (p, t)
}

fn series(trace: &[Sample], f: impl Fn(&Sample) -> f64) -> (Vec<f64>, Vec<f64>) {
    (trace.iter().map(|x| x.state.time).collect(), trace.iter().map(f).collect())
}

/// The aircraft at `pounds` with its centre of gravity `fraction` of
/// the way along the mean aerodynamic chord: 58.8 in from FS 25.9
/// (airframe.toml `[mac]`), the reference loading being at FS 44.0.
fn at_mac(ac: &Aircraft, pounds: f64, fraction: f64) -> Aircraft {
    let station = 25.9 + fraction * 58.8;
    ac.loaded(pounds * flightlab::POUND, (44.0 - station) * 0.0254)
}

/// A derivative the model is known to miss: `(name, simulated,
/// measured or published, the most the gap may be, as a fraction)`. The bound is the gap when it was
/// found, so that it does not grow unseen; it is a finding, in the
/// README, not a tolerance.
fn findings(checks: &[(&str, f64, f64, f64)]) {
    for (name, simulated, measured, most) in checks {
        let gap = simulated / measured - 1.0;
        println!("FINDING {name}: {simulated:.3} against {measured}, {:+.0} %", 100.0 * gap);
        assert!(gap.abs() <= *most, "{name}: {simulated:.4} against {measured}, {:+.0} %: the gap has grown past {:.0} %", 100.0 * gap, 100.0 * most);
    }
}

#[test]
fn pitch_derivatives_against_flight() {
    // Clarke and Shane's 172M: 2158 lb at 24.3 % of the chord, at cruise.
    let ac = at_mac(&aircraft(), 2158.0, 0.243);
    Day::STANDARD.earth(|earth| {
        let (p, t) = cruise(&ac, earth, 110.0);
        let d = measure::derivatives(&ac, earth, &p, &t);
        println!("CL {:.3}: {d:#?}", d.lift);
        // The mean of the eight cruise cases of table 6.3. CL_alpha is
        // their -C_Z_alpha.
        let (cl_alpha, cm_alpha, cm_elevator, cm_q) = (4.48, -0.510, -0.985, -18.5);
        assert!((d.lift / 0.344 - 1.0).abs() < 0.15, "flown at CL {} against 0.344", d.lift);
        assert!((d.lift_alpha / cl_alpha - 1.0).abs() < 0.3, "CL_alpha {} against {cl_alpha}", d.lift_alpha);
        // FINDING: the model's tail is far stiffer in pitch and its
        // elevator far stronger than flight says, though its pitch damping
        // is a quarter weaker, between Langley's and Roskam's (README, "Performance and handling").
        findings(&[
            ("Cm_alpha", d.pitch_alpha, cm_alpha, CM_ALPHA_GAP),
            ("Cm_elevator", d.pitch_elevator, cm_elevator, CM_ELEVATOR_GAP),
            ("Cm_q", d.pitch_q, cm_q, CM_Q_GAP),
        ]);
    });
}

#[test]
fn pitch_derivatives_against_langley() {
    // Suit and Cannaday's 172: 838 kg at 28.8 % of the chord, 54.2 m/s.
    let ac = at_mac(&aircraft(), 838.0 / flightlab::POUND, 0.288);
    Day::STANDARD.earth(|earth| {
        let p = Problem::level(1000.0, measure::true_airspeed(54.2, 1000.0, earth));
        let t = trim(&ac, earth, &p);
        assert!(t.converged);
        let d = measure::derivatives(&ac, earth, &p, &t);
        println!("CL {:.3}: {d:#?}", d.lift);
        // Table IV, trim power at 54.2 m/s: -C_Z_alpha 5.18 and 5.27,
        // Cm_alpha -0.68 and -0.676, Cm_elevator -1.19 and -1.17, Cm_q
        // -15.34 and -15.35.
        let (cl_alpha, cm_alpha, cm_elevator, cm_q) = (5.23, -0.678, -1.18, -15.35);
        assert!((d.lift_alpha / cl_alpha - 1.0).abs() < 0.3, "CL_alpha {} against {cl_alpha}", d.lift_alpha);
        assert!((d.pitch_q / cm_q - 1.0).abs() < 0.3, "Cm_q {} against {cm_q}", d.pitch_q);
        // FINDING, as against Clarke and Shane's: the tail too stiff in
        // pitch, the elevator too strong (README, "Performance and
        // handling").
        findings(&[("Cm_alpha", d.pitch_alpha, cm_alpha, 0.64), ("Cm_elevator", d.pitch_elevator, cm_elevator, 0.34)]);
        // Table VII, the lateral derivatives of its cruise runs 24, 25 and
        // 31 (CL 0.34 to 0.39): CY_beta -0.595, -0.563, -0.59; Cn_beta
        // 0.044, 0.042, 0.051; Cl_p -0.404, -0.44, -0.477; Cn_r -0.098,
        // -0.095, -0.105.
        let (cy_beta, cn_beta, cl_p, cn_r) = (-0.583, 0.046, -0.440, -0.099);
        // FINDING: less side force and more weathercock stability than
        // flight, even with DATCOM's sidewash at the fin (aircraft.rs,
        // `Aircraft::sidewash`); more roll damping than Langley's, though
        // Clarke and Shane's 172M had as much (-0.61).
        findings(&[
            ("CY_beta", d.side_beta, cy_beta, LATERAL_GAPS[0]),
            ("Cn_beta", d.yaw_beta, cn_beta, LATERAL_GAPS[1]),
            ("Cl_p", d.roll_p, cl_p, LATERAL_GAPS[2]),
        ]);
        assert!((d.yaw_r / cn_r - 1.0).abs() < 0.3, "Cn_r {} against {cn_r}", d.yaw_r);
    });
}

/// Maximum relative differences from the Langley flight measurements for CY_beta, Cn_beta, and Cl_p.
const LATERAL_GAPS: [f64; 3] = [0.36, 0.63, 0.33];

/// Maximum relative differences from the measured pitching moment derivatives.
const CM_ALPHA_GAP: f64 = 1.77;
const CM_ELEVATOR_GAP: f64 = 0.65;
const CM_Q_GAP: f64 = 0.26;

#[test]
fn stability_derivatives_are_those_published_for_the_type() {
    // Roskam's set is for 25 % of the chord.
    let ac = at_mac(&aircraft(), 2550.0, 0.25);
    Day::STANDARD.earth(|earth| {
        let (p, t) = cruise(&ac, earth, 110.0);
        let d = measure::derivatives(&ac, earth, &p, &t);
        println!("{d:#?}");
        // (name, simulated, published, tolerance as a fraction)
        let checks = [
            ("CL_alpha", d.lift_alpha, 5.143, 0.3),
            ("CL_q", d.lift_q, 3.9, 0.3),
            ("Cm_q", d.pitch_q, -12.4, 0.3),
            ("Cl_beta", d.roll_beta, -0.089, 0.3),
            ("Cl_p", d.roll_p, -0.47, 0.3),
            ("Cn_p", d.yaw_p, -0.03, 0.3),
            ("Cl_r", d.roll_r, 0.096, 0.3),
            ("Cn_r", d.yaw_r, -0.099, 0.3),
            ("Cl_aileron", d.roll_aileron, 0.178, 0.3),
            ("CY_rudder", d.side_rudder, 0.187, 0.3),
            ("CY_beta", d.side_beta, -0.31, 0.3),
            ("Cn_beta", d.yaw_beta, 0.065, 0.3),
        ];
        let out: Vec<String> = checks
            .iter()
            .filter(|(_, simulated, published, tolerance)| (simulated - published).abs() > tolerance * published.abs())
            .map(|(name, simulated, published, _)| format!("{name}: {simulated:.4} against {published}"))
            .collect();
        assert!(out.is_empty(), "{out:#?}");
        // FINDINGS, with the gap when found as the most it may be. The
        // tail is stiffer in pitch and the elevator stronger than both
        // these estimates and flight (pitch_derivatives_against_flight)
        // say; so is the rudder, with the effectiveness Lowry and
        // Polhamus's chart gives its chord ratio (flight.toml).
        findings(&[
            ("Cm_alpha", d.pitch_alpha, -0.89, 0.61),
            ("CL_elevator", d.lift_elevator, 0.43, 0.29),
            ("Cm_elevator", d.pitch_elevator, -1.28, 0.28),
            ("Cn_rudder", d.yaw_rudder, -0.0657, 0.43),
        ]);
        // Published with either sign of little weight: the rudder rolls
        // the aircraft a little the way it yaws it. The ailerons' yaw is
        // nearly nothing held still, because they are differential (20
        // degrees up, 15 down); it shows once the aircraft rolls, below.
        assert!(d.roll_rudder > 0.0 && d.roll_rudder < 0.03, "Cl_rudder {}", d.roll_rudder);
        // In trim the drag is the published polar's within a third:
        // 0.031 + 0.054 CL^2, plus the propeller's wash on what is behind it.
        let polar = 0.031 + 0.054 * d.lift * d.lift;
        assert!((d.drag / polar - 1.0).abs() < 0.35, "CD {} against {polar}", d.drag);
    });
}

#[test]
fn the_short_period_is_nearly_dead_beat() {
    // Light aircraft with the centre of gravity in the middle of its
    // range have a short period damped at 0.6 to 0.9 of critical: after
    // a jab at the stick the angle of attack is back within a second or
    // two with at most one small overshoot. UNVERIFIED against the 172.
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let (_, t) = cruise(&ac, earth, 110.0);
        let (_, trace) = fly(&ac, earth, t.state, 6.0, 1, |s: &State, _: &Telemetry| Controls {
            pitch: if s.time < 0.3 { 0.3 } else { 0.0 },
            ..t.controls
        });
        let (times, alpha) = series(&trace, |x| x.telemetry.alpha - t.steady.alpha);
        let peak = alpha.iter().fold(0.0f64, |m, a| m.max(*a));
        assert!(peak > 0.02, "the jab raised the angle of attack by {peak}");
        let undershoot = alpha.iter().fold(0.0f64, |m, a| m.min(*a));
        assert!(undershoot > -0.25 * peak, "overshoots by {} of {peak}", -undershoot);
        let settled = times.iter().zip(&alpha).rev().find(|(_, a)| a.abs() > 0.1 * peak).map(|(time, _)| *time).unwrap();
        assert!(settled < 2.5, "takes {settled} s to settle");
    });
}

#[test]
fn the_phugoid_is_lanchesters() {
    // Lanchester: period pi sqrt(2) V / g, damping ratio 1 / (sqrt(2) L/D)
    // (Etkin and Reid, "Dynamics of Flight", section 6.3). The stick is
    // free, which the approximation does not know, and it holds within a
    // third. UNVERIFIED against the 172.
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let (p, t) = cruise(&ac, earth, 110.0);
        let d = measure::derivatives(&ac, earth, &p, &t);
        let start = State { vel: t.state.vel * 1.08, ..t.state };
        let mut straight = Straight::new(&t.controls, 0.0);
        let (_, trace) = fly(&ac, earth, start, 240.0, 25, |s: &State, tel: &Telemetry| {
            let (roll, yaw) = straight.fly(s, tel);
            Controls { roll, yaw, ..t.controls }
        });
        let trimmed = telemetry(&ac, earth, &t.state).ias;
        let (times, speed) = series(&trace, |x| x.telemetry.ias);
        let (period, damping) = oscillation(&times, &speed, trimmed).expect("the speed swings");
        let lanchester = std::f64::consts::PI * 2f64.sqrt() * t.steady.speed / 9.806_65;
        assert!((period / lanchester - 1.0).abs() < 0.33, "period {period} s against {lanchester}");
        let expected = d.drag / (2f64.sqrt() * d.lift);
        assert!((damping / expected - 1.0).abs() < 0.5, "damping {damping} against {expected}");
        // And it dies away: the trimmed speed comes back.
        let last = trace.last().unwrap().telemetry.ias;
        assert!((last - trimmed).abs() < 0.5, "ends at {last} m/s, trimmed at {trimmed}");
    });
}

#[test]
fn the_dutch_roll_is_quick_and_damped() {
    // A light single's Dutch roll has a period of 2 to 4 s and a damping
    // ratio of 0.1 to 0.3; the approximation w^2 = q S b Cn_beta / Izz
    // with the simulation's own derivative gives the period. FAR 23.181
    // asks that it damp to a tenth in 7 cycles, a ratio of 0.052.
    // UNVERIFIED against the 172.
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let (p, t) = cruise(&ac, earth, 110.0);
        let d = measure::derivatives(&ac, earth, &p, &t);
        let (_, trace) = fly(&ac, earth, t.state, 15.0, 5, |s: &State, _: &Telemetry| Controls {
            yaw: t.controls.yaw + if s.time < 0.5 { 0.5 } else if s.time < 1.0 { -0.5 } else { 0.0 },
            ..t.controls
        });
        let (times, beta) = series(&trace[60..], |x| x.telemetry.beta);
        let (period, damping) = oscillation(&times, &beta, t.steady.beta).expect("the sideslip swings");
        let air = sim::atmosphere::air(ALTITUDE, 0.0);
        let q = 0.5 * air.density * t.steady.speed.powi(2);
        let frequency = (q * ac.wing_area * ac.wing_span * d.yaw_beta / ac.description.inertia.zz).sqrt();
        let expected = std::f64::consts::TAU / frequency;
        assert!((period / expected - 1.0).abs() < 0.25, "period {period} s against {expected}");
        assert!((1.5..4.0).contains(&period), "period {period} s");
        assert!((0.08..0.4).contains(&damping), "damping {damping}");
    });
}

#[test]
fn it_rolls_briskly_with_adverse_yaw_and_spirals_slowly() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let (p, t) = cruise(&ac, earth, 110.0);
        let d = measure::derivatives(&ac, earth, &p, &t);
        // Full aileron: the steady rate is where aileron and damping
        // balance, p b / 2V = Cl_aileron delta / -Cl_p, reached with the
        // time constant Ixx / (q S b^2 -Cl_p / 2V). Light aircraft make
        // p b / 2V of 0.07 to 0.11 (Perkins and Hage, "Airplane
        // Performance, Stability and Control", section 9-2, give 0.07 as
        // the least acceptable). UNVERIFIED against the 172.
        // That is of a step of the aileron, so it starts at its stop: the
        // wheel's own travel there is not the airframe's.
        let over = State { aileron: 1.0, ..t.state };
        let (_, trace) = fly(&ac, earth, over, 3.0, 1, |_: &State, _: &Telemetry| Controls { roll: 1.0, ..t.controls });
        let rate = trace.iter().map(|x| x.state.omega.x).fold(0.0, f64::max);
        let helix = rate * ac.wing_span / (2.0 * t.steady.speed);
        assert!((0.07..0.12).contains(&helix), "p b / 2V = {helix}");
        let travel = 0.5 * (20f64 + 15.0).to_radians();
        let expected = d.roll_aileron * travel / -d.roll_p;
        assert!((helix / expected - 1.0).abs() < 0.2, "p b / 2V {helix} against {expected} from the derivatives");
        let tau = trace.iter().find(|x| x.state.omega.x > 0.632 * rate).unwrap().state.time;
        assert!((0.03..0.25).contains(&tau), "roll time constant {tau} s");
        // Rolling right, the nose at first swings left of the turn.
        let slip = trace.iter().map(|x| x.telemetry.beta - t.steady.beta).fold(f64::MIN, f64::max);
        assert!((1.0..8.0).contains(&slip.to_degrees()), "adverse yaw: {} degrees of sideslip", slip.to_degrees());

        // Banked ten degrees and left alone, it neither rights itself
        // smartly nor falls off: the spiral takes more than 20 s to
        // double, which is all MIL-F-8785C asks of it (3.3.1.3, level 1).
        let banked = State { att: t.state.att * DQuat::from_rotation_x(10f64.to_radians()), ..t.state };
        let (end, _) = fly(&ac, earth, banked, 20.0, 250, |_: &State, _: &Telemetry| t.controls);
        let bank = telemetry(&ac, earth, &end).roll.to_degrees();
        assert!((3.0..20.0).contains(&bank), "after 20 s the bank is {bank} degrees");
    });
}

#[test]
fn it_trims_hands_off_in_climb_cruise_and_approach() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let climb = Problem::at_throttle(ALTITUDE, 74.0 * KNOT, 1.0);
        let cruise = Problem::level(ALTITUDE, 110.0 * KNOT);
        let approach = Problem { flap: 1.0, ..Problem::at_throttle(ALTITUDE, 65.0 * KNOT, 0.25) };
        for (name, problem) in [("climb", climb), ("cruise", cruise), ("approach", approach)] {
            let t = trim(&ac, earth, &problem);
            assert!(t.converged, "{name}: no trim");
            // The tab has travel to spare, and the stick is centred.
            assert!(t.steady.pitch.abs() < 0.8, "{name}: trim tab at {}", t.steady.pitch);
            assert_eq!(t.controls.pitch, 0.0);
            // Let go for half a minute, wings held level: speed and path stay.
            let flown = measure::fly_on(&ac, earth, &t, 30.0);
            assert!((flown.true_airspeed / t.steady.speed - 1.0).abs() < 0.01, "{name}: speed {} from {}", flown.true_airspeed, t.steady.speed);
            let rate = measure::rate_of_climb(&t);
            assert!((flown.rate_of_climb - rate).abs() < 0.3, "{name}: climbing at {} from {rate}", flown.rate_of_climb);
            if name == "climb" {
                // At full power and low speed the propeller's wash and the
                // down-going blade swing the nose left: right rudder.
                // A degree at least, as in lateral_test.rs.
                let degrees = t.steady.rudder * ac.rudder_travel.to_degrees();
                assert!((1.0..10.6).contains(&degrees), "right rudder in the climb: {degrees} degrees");
                assert!(t.steady.rudder > 1.5 * trim(&ac, earth, &cruise).steady.rudder);
            }
        }
    });
}

#[test]
fn a_power_off_stall_breaks_and_recovers_with_the_stick_forward() {
    // The handbook: stall characteristics are conventional; altitude
    // loss during a stall recovery may be as much as 230 feet.
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let (speed, trace) = measure::stall_flown(&ac, earth, ALTITUDE, 0.0, 65.0 * KNOT);
        let at = trace.iter().position(|x| x.state.omega.y < -0.05 && x.telemetry.ias < 60.0 * KNOT).expect("the nose never fell");
        let stalled = &trace[at];
        // The break: the nose falls although the stick is still coming
        // back, the wing past its stalling angle, wings still level.
        assert!(stalled.controls.pitch < 0.9, "the stick was already at its stop");
        assert!((14.0..22.0).contains(&stalled.telemetry.alpha.to_degrees()), "alpha {}", stalled.telemetry.alpha.to_degrees());
        assert!(stalled.telemetry.roll.abs() < 0.1);
        let before = trace[at.saturating_sub(10)].telemetry;
        let after = trace[(at + 15).min(trace.len() - 1)].telemetry;
        assert!(before.pitch - after.pitch > 4f64.to_radians(), "the nose fell only {} degrees", (before.pitch - after.pitch).to_degrees());
        assert!(after.vertical_speed < before.vertical_speed - 1.5, "the sink went from {} to {}", before.vertical_speed, after.vertical_speed);

        // Recovery from that moment: stick forward of centre until the
        // wing flies again, then the nose brought up to the climb, full
        // power.
        let mut straight = Straight::new(&stalled.controls, 0.0);
        let from = stalled.state.time;
        let mut flying = false;
        let (end, recovery) = fly(&ac, earth, stalled.state, 15.0, 25, |s: &State, t: &Telemetry| {
            let (roll, yaw) = straight.fly(s, t);
            flying |= t.alpha < 10f64.to_radians();
            let pitch = if flying { (3.0 * (6f64.to_radians() - t.pitch) - 1.0 * s.omega.y).clamp(-0.3, 0.5) } else { -0.2 };
            Controls { pitch, roll, yaw, throttle: 1.0, ..stalled.controls }
        });
        assert!(!end.crashed);
        let unstalled = recovery.iter().position(|x| x.telemetry.alpha < 12f64.to_radians()).expect("never unstalled");
        println!("unstalled after {} s", recovery[unstalled].state.time - from);
        assert!(recovery[unstalled].state.time - from < 3.0, "took {} s to unstall", recovery[unstalled].state.time - from);
        let lowest = recovery.iter().map(|x| x.telemetry.altitude).fold(f64::MAX, f64::min);
        let lost = (stalled.telemetry.altitude - lowest) / 0.3048;
        assert!((20.0..300.0).contains(&lost), "lost {lost} ft in the recovery");
        let t = telemetry(&ac, earth, &end);
        assert!(t.vertical_speed > -0.5 && !t.stalled && t.ias > speed, "ends at {} m/s, {} m/s vertical", t.ias, t.vertical_speed);
    });
}

#[test]
fn a_cross_controlled_stall_departs_towards_the_rudder_and_recovers() {
    // The skidding turn of the base-to-final accident: left rudder to
    // hurry the turn, right aileron to hold the bank off, and the stick
    // coming back. The inside wing stalls first and the aircraft rolls
    // and yaws towards the rudder: the start of a spin. The handbook's
    // spin recovery: ailerons neutral, full opposite rudder, stick
    // briskly forward.
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let entry = measure::climb(&ac, earth, ALTITUDE, 65.0 * KNOT, 0.0, 0.0);
        assert!(entry.converged);
        let held = 14.0;
        let bank = -20f64.to_radians();
        let (end, trace) = fly(&ac, earth, entry.state, held + 6.0, 25, |s: &State, t: &Telemetry| {
            if s.time < held {
                // Holding twenty degrees of left bank with whatever aileron
                // it takes, which with this much left rudder is right aileron.
                let roll = (2.0 * (bank - t.roll) - 0.5 * s.omega.x).clamp(-0.6, 0.6);
                Controls { pitch: (0.08 * s.time).min(1.0), yaw: -0.7, roll, ..entry.controls }
            } else {
                Controls { pitch: -0.3, yaw: 1.0, roll: 0.0, ..entry.controls }
            }
        });
        assert!(!end.crashed);
        let departed: Vec<&Sample> = trace.iter().filter(|x| x.state.time < held).collect();
        let last = departed.last().unwrap();
        println!("at {held} s: roll {} deg, yaw rate {} deg/s, alpha {} deg, attached {}", last.telemetry.roll.to_degrees(), last.state.omega.z.to_degrees(), last.telemetry.alpha.to_degrees(), last.telemetry.attached);
        // Before the stall the aileron holds the bank, and it is right
        // aileron against left rudder...
        let early: Vec<&&Sample> = departed.iter().filter(|x| (3.0..6.0).contains(&x.state.time)).collect();
        assert!(early.iter().all(|x| x.telemetry.roll.abs() < 0.6), "did not hold its bank before the stall");
        assert!(early.iter().any(|x| x.controls.roll > 0.05), "the controls were not crossed");
        // ...then it goes, to the left, the way of the rudder, stalled
        // and turning.
        let steepest = departed.iter().map(|x| x.telemetry.roll).fold(f64::MAX, f64::min);
        assert!(steepest < -60f64.to_radians(), "rolled to {} degrees", steepest.to_degrees());
        let fastest = departed.iter().map(|x| x.state.omega.z).fold(f64::MAX, f64::min);
        assert!(fastest < -20f64.to_radians(), "yawed at {} deg/s", fastest.to_degrees());
        assert!(departed.iter().any(|x| x.telemetry.alpha > 16f64.to_radians() && x.telemetry.attached < 0.9));
        // Recovery controls stop the rotation and unstall the wing.
        let t = telemetry(&ac, earth, &end);
        assert!(end.omega.z.abs() < 10f64.to_radians(), "still yawing at {} deg/s", end.omega.z.to_degrees());
        assert!(t.alpha.abs() < 8f64.to_radians() && t.attached > 0.95, "alpha {} attached {}", t.alpha.to_degrees(), t.attached);
    });
}

#[test]
fn near_the_ground_it_floats() {
    // Within a wing span of the ground the wing's downwash is blocked:
    // more lift at the same attitude and less induced drag (the
    // handbook's landing technique counts on it; Wieselsberger's factor
    // is checked on a bare wing in sim/tests/wing.rs). The same aircraft
    // at the same speed and attitude, high up and with its wheels a
    // metre off the runway:
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let high = measure::climb(&ac, earth, ALTITUDE, 60.0 * KNOT, 0.0, 0.0);
        assert!(high.converged);
        let wheels = ac.contacts.iter().map(|c| c.pos.z).fold(0.0, f64::max);
        let site = flightlab::site();
        let low_position = sim::Geodetic { height: wheels + 1.0, ..site };
        // Level flight at the glide's angle of attack.
        let level = |position: sim::Geodetic| {
            let s = State::at(position, 0.0, 0.0);
            let att = s.att * DQuat::from_rotation_y(high.steady.alpha);
            let density = sim::atmosphere::air(position.height, 0.0).density / sim::atmosphere::air(ALTITUDE, 0.0).density;
            State { pos: s.pos, att, vel: s.att * glam::DVec3::X * (high.steady.speed / density.sqrt()), ..high.state }
        };
        let accelerations = |s: State| {
            let settled = flightlab::trim::settle(&ac, earth, s, &high.controls, 400);
            let r = rates(&ac, earth, &settled, &high.controls);
            let ned = sim::geodesy::local(s.pos).frame.conjugate() * r.acceleration;
            (ned.x, -ned.z)
        };
        let (forward_high, up_high) = accelerations(level(sim::Geodetic { height: ALTITUDE, ..site }));
        let (forward_low, up_low) = accelerations(level(low_position));
        // More lift: a fiftieth to a fifth of a g.
        assert!((0.2..2.0).contains(&(up_low - up_high)), "lift gained {} m/s^2", up_low - up_high);
        // Less drag: induced drag is some two fifths of the whole here and
        // a fifth of it goes, so it slows at least a twentieth less quickly.
        assert!(forward_high < -0.5, "slowing at {forward_high} m/s^2 up high");
        assert!(forward_low > 0.95 * forward_high, "slowing at {forward_low} m/s^2 low against {forward_high} high");

        // Flown from two metres up: the nose held where it is for two
        // seconds, power off.
        let hold_attitude = |start: State| {
            // With the flow settled to where it starts.
            let start = flightlab::trim::settle(&ac, earth, start, &high.controls, 400);
            let attitude = telemetry(&ac, earth, &start).pitch;
            let mut straight = Straight::new(&high.controls, 0.0);
            let (end, trace) = fly(&ac, earth, start, 2.0, 5, |s: &State, t: &Telemetry| {
                let (roll, yaw) = straight.fly(s, t);
                let pitch = (4.0 * (attitude - t.pitch) - 1.5 * s.omega.y).clamp(-1.0, 1.0);
                Controls { pitch, roll, yaw, ..high.controls }
            });
            assert!(trace.iter().all(|x| !x.telemetry.on_ground));
            let (first, last) = (telemetry(&ac, earth, &start), telemetry(&ac, earth, &end));
            (first.altitude - last.altitude, first.ias - last.ias)
        };
        let (sank_high, slowed_high) = hold_attitude(level(sim::Geodetic { height: ALTITUDE, ..site }));
        let (sank_low, slowed_low) = hold_attitude(level(sim::Geodetic { height: wheels + 2.0, ..site }));
        println!("sank {sank_low} m and slowed {slowed_low} m/s near the ground; {sank_high} m and {slowed_high} m/s high up");
        // It keeps its speed better. (It does not sink less in these two
        // seconds: the ground also takes downwash off the tail, the nose
        // wants to drop, and holding it up costs the lift gained.)
        assert!(slowed_low < 0.95 * slowed_high, "slowed {slowed_low} m/s near the ground against {slowed_high} high up");
        assert!(sank_low < 1.0 && sank_high < 1.0);
    });
}
