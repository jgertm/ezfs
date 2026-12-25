//! What every light single does in the air, whatever its handbook says:
//! the manoeuvres that the handling and the control tests of an aircraft
//! fly, with what is asked of it. Each function flies one and panics where
//! the aircraft does otherwise.
//!
//! The requirements are those of 14 CFR part 23 (amendment 23-50) and of
//! MIL-F-8785, or textbook approximations from the flight condition,
//! stated at each. What was measured of one type is checked by its own
//! tests.

use glam::DQuat;
use sim::controls::POUND_FORCE;
use sim::{Aircraft, Controls, Earth, State, Telemetry, telemetry};

use crate::measure::{self, oscillation};
use crate::trim::{Problem, Trimmed, trim};
use crate::{KNOT, POUND, Sample, Straight, fly};

/// Height the manoeuvres are flown at, m, over ground at sea level.
pub const ALTITUDE: f64 = 1500.0;

/// The speeds, knots, equivalent but for the cruise's, and the limits an
/// aircraft is flown to.
#[derive(Clone, Copy, Debug)]
pub struct Light {
    /// The best rate of climb.
    pub climb: f64,
    /// A true airspeed in cruise that it holds level at `ALTITUDE`.
    pub cruise: f64,
    /// The approach with full flaps.
    pub approach: f64,
    /// Manoeuvring, and never to be exceeded.
    pub manoeuvring: f64,
    pub never_exceed: f64,
    /// The load factor of its category and the weight that goes with it, lb.
    pub limit: f64,
    pub weight: f64,
}

/// Level flight at a true airspeed, kt.
pub fn level(ac: &Aircraft, earth: &Earth, kt: f64) -> (Problem, Trimmed) {
    let p = Problem::level(ALTITUDE, kt * KNOT);
    let t = trim(ac, earth, &p);
    assert!(t.converged, "no trim at {kt} kt");
    (p, t)
}

/// Steady flight at an equivalent airspeed, kt: level if the engine can
/// hold it there, otherwise descending with the throttle at three
/// quarters.
pub fn steady(ac: &Aircraft, earth: &Earth, kt: f64) -> Trimmed {
    let level = trim(ac, earth, &Problem::level(ALTITUDE, measure::true_airspeed(kt * KNOT, ALTITUDE, earth)));
    if level.converged {
        return level;
    }
    let t = measure::climb(ac, earth, ALTITUDE, kt * KNOT, 0.75, 0.0);
    assert!(t.converged, "no trim at {kt} KEAS");
    t
}

fn series(trace: &[Sample], f: impl Fn(&Sample) -> f64) -> (Vec<f64>, Vec<f64>) {
    (trace.iter().map(|x| x.state.time).collect(), trace.iter().map(f).collect())
}

/// Holds each derivative to a measured one: `(name, simulated, measured,
/// the most the gap may be, as a fraction)`. All are printed.
pub fn compare(checks: &[(&str, f64, f64, f64)]) {
    let mut out = Vec::new();
    for (name, simulated, measured, most) in checks {
        let gap = simulated / measured - 1.0;
        let line = format!("{name}: {simulated:.4} against {measured}, {:+.0} %, at most {:.0}", 100.0 * gap, 100.0 * most);
        println!("{line}");
        if gap.abs() > *most {
            out.push(line);
        }
    }
    assert!(out.is_empty(), "{out:#?}");
}

/// A jab at the stick: the angle of attack is back within a few seconds
/// with at most one small overshoot. Light aircraft with the centre of
/// gravity in the middle of its range have a short period damped at 0.6 to
/// 0.9 of critical.
pub fn the_short_period_is_nearly_dead_beat(ac: &Aircraft, earth: &Earth, of: &Light) {
    let (_, t) = level(ac, earth, of.cruise);
    let (_, trace) = fly(ac, earth, t.state, 6.0, 1, |s: &State, _: &Telemetry| Controls {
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
}

/// Lanchester: period pi sqrt(2) V / g, damping ratio 1 / (sqrt(2) L/D)
/// (Etkin and Reid, "Dynamics of Flight", section 6.3). The stick is free,
/// which the approximation does not know, and it holds within a third.
pub fn the_phugoid_is_lanchesters(ac: &Aircraft, earth: &Earth, of: &Light) {
    let (p, t) = level(ac, earth, of.cruise);
    let d = measure::derivatives(ac, earth, &p, &t);
    let start = State { vel: t.state.vel * 1.08, ..t.state };
    let mut straight = Straight::new(&t.controls, 0.0);
    let (_, trace) = fly(ac, earth, start, 240.0, 25, |s: &State, tel: &Telemetry| {
        let (roll, yaw) = straight.fly(s, tel);
        Controls { roll, yaw, ..t.controls }
    });
    let trimmed = telemetry(ac, earth, &t.state).ias;
    let (times, speed) = series(&trace, |x| x.telemetry.ias);
    let (period, damping) = oscillation(&times, &speed, trimmed).expect("the speed swings");
    let lanchester = std::f64::consts::PI * 2f64.sqrt() * t.steady.speed / 9.806_65;
    let expected = d.drag / (2f64.sqrt() * d.lift);
    println!("phugoid: {period:.1} s against {lanchester:.1}, damping {damping:.3} against {expected:.3}");
    assert!((period / lanchester - 1.0).abs() < 0.33, "period {period} s against {lanchester}");
    assert!((damping / expected - 1.0).abs() < 0.5, "damping {damping} against {expected}");
    let last = trace.last().unwrap().telemetry.ias;
    assert!((last - trimmed).abs() < 0.5, "ends at {last} m/s, trimmed at {trimmed}");
}

/// A light single's Dutch roll has a period of 2 to 4 s and a damping ratio
/// of 0.1 to 0.3; w^2 = q S b Cn_beta / Izz with the simulation's own
/// derivative gives the period. 14 CFR 23.181 asks that it damp to a tenth
/// in 7 cycles, a ratio of 0.052.
pub fn the_dutch_roll_is_quick_and_damped(ac: &Aircraft, earth: &Earth, of: &Light) {
    let (p, t) = level(ac, earth, of.cruise);
    let d = measure::derivatives(ac, earth, &p, &t);
    let (_, trace) = fly(ac, earth, t.state, 15.0, 5, |s: &State, _: &Telemetry| Controls {
        yaw: t.controls.yaw + if s.time < 0.5 { 0.5 } else if s.time < 1.0 { -0.5 } else { 0.0 },
        ..t.controls
    });
    let (times, beta) = series(&trace[60..], |x| x.telemetry.beta);
    let (period, damping) = oscillation(&times, &beta, t.steady.beta).expect("the sideslip swings");
    let q = 0.5 * sim::atmosphere::air(ALTITUDE, 0.0).density * t.steady.speed.powi(2);
    let frequency = (q * ac.wing_area * ac.wing_span * d.yaw_beta / ac.description.inertia.zz).sqrt();
    let expected = std::f64::consts::TAU / frequency;
    println!("Dutch roll: {period:.2} s against {expected:.2}, damping {damping:.3}");
    assert!((period / expected - 1.0).abs() < 0.25, "period {period} s against {expected}");
    assert!((1.5..4.0).contains(&period), "period {period} s");
    assert!((0.08..0.4).contains(&damping), "damping {damping}");
}

/// Full aileron: the steady rate is where aileron and damping balance, p b /
/// 2V = Cl_aileron delta / -Cl_p. Light aircraft make p b / 2V of 0.07 to
/// 0.11 (Perkins and Hage, "Airplane Performance, Stability and Control",
/// section 9-2, give 0.07 as the least acceptable). The derivatives that
/// NASA TP-1306 measured give 0.14 with the ailerons of a PA-28. `least` is 0.07, or the
/// aircraft's own where its ailerons give less. `travel` is the mean of
/// the ailerons' travel up and down, rad. It rolls with adverse yaw.
///
/// Banked ten degrees and left alone, it neither rights itself smartly nor
/// falls off: the spiral takes more than 20 s to double, which is all
/// MIL-F-8785C asks (3.3.1.3, level 1).
pub fn it_rolls_briskly_with_adverse_yaw_and_spirals_slowly(ac: &Aircraft, earth: &Earth, of: &Light, travel: f64, least: f64) {
    let (p, t) = level(ac, earth, of.cruise);
    let d = measure::derivatives(ac, earth, &p, &t);
    // A step of the aileron, so it starts at its stop.
    let over = State { aileron: 1.0, ..t.state };
    let (_, trace) = fly(ac, earth, over, 3.0, 1, |_: &State, _: &Telemetry| Controls { roll: 1.0, ..t.controls });
    let rate = trace.iter().map(|x| x.state.omega.x).fold(0.0, f64::max);
    let helix = rate * ac.wing_span / (2.0 * t.steady.speed);
    let expected = d.roll_aileron * travel / -d.roll_p;
    let tau = trace.iter().find(|x| x.state.omega.x > 0.632 * rate).unwrap().state.time;
    // Rolling right, the nose at first swings left of the turn.
    let slip = trace.iter().map(|x| x.telemetry.beta - t.steady.beta).fold(f64::MIN, f64::max).to_degrees();
    let banked = State { att: t.state.att * DQuat::from_rotation_x(10f64.to_radians()), ..t.state };
    let (end, _) = fly(ac, earth, banked, 20.0, 250, |_: &State, _: &Telemetry| t.controls);
    let bank = telemetry(ac, earth, &end).roll.to_degrees();
    println!("p b / 2V {helix:.3} against {expected:.3}, {tau:.2} s, {slip:.1} deg of slip; {bank:.1} deg of bank after 20 s");
    assert!((least..0.14).contains(&helix), "p b / 2V = {helix}");
    assert!((helix / expected - 1.0).abs() < 0.2, "p b / 2V {helix} against {expected} from the derivatives");
    assert!((0.03..0.25).contains(&tau), "roll time constant {tau} s");
    assert!((1.0..8.0).contains(&slip), "adverse yaw: {slip} degrees of sideslip");
    assert!((3.0..20.0).contains(&bank), "after 20 s the bank is {bank} degrees");
}

/// On the approach, with full flaps, full aileron turns a bank of 30 degrees
/// into one of 30 degrees the other way within 4 s: 14 CFR 23.157(c),
/// amendment 23-50, for an airplane of 6000 lb or less.
pub fn it_reverses_a_bank_on_the_approach_in_4_seconds(ac: &Aircraft, earth: &Earth, of: &Light) {
    let speed = measure::true_airspeed(of.approach * KNOT, ALTITUDE, earth);
    let t = trim(ac, earth, &Problem { flap: 1.0, ..Problem::at_throttle(ALTITUDE, speed, 0.25) });
    assert!(t.converged, "no trim on the approach");
    let banked = State { att: t.state.att * DQuat::from_rotation_x(-30f64.to_radians()), ..t.state };
    let (_, trace) = fly(ac, earth, banked, 6.0, 1, |_: &State, _: &Telemetry| Controls { roll: 1.0, ..t.controls });
    let over = trace.iter().find(|x| x.telemetry.roll > 30f64.to_radians()).expect("never rolled over").state.time;
    println!("60 degrees of bank in {over:.1} s");
    assert!(over < 4.0, "took {over} s");
}

/// Trimmed in climb, cruise and approach, with trim to spare, it flies on
/// hands off for half a minute, wings held level. In the climb it takes
/// right rudder, more than in cruise.
pub fn it_trims_hands_off_in_climb_cruise_and_approach(ac: &Aircraft, earth: &Earth, of: &Light) {
    let climb = Problem::at_throttle(ALTITUDE, measure::true_airspeed(of.climb * KNOT, ALTITUDE, earth), 1.0);
    let cruise = Problem::level(ALTITUDE, of.cruise * KNOT);
    let approach =
        Problem { flap: 1.0, ..Problem::at_throttle(ALTITUDE, measure::true_airspeed(of.approach * KNOT, ALTITUDE, earth), 0.25) };
    for (name, problem) in [("climb", climb), ("cruise", cruise), ("approach", approach)] {
        let t = trim(ac, earth, &problem);
        assert!(t.converged, "{name}: no trim");
        println!("{name}: trim at {:+.2} of its travel, rudder at {:+.1} deg", t.steady.pitch, t.steady.rudder * ac.rudder_travel.to_degrees());
        assert!(t.steady.pitch.abs() < 0.9, "{name}: trim at {}", t.steady.pitch);
        assert_eq!(t.controls.pitch, 0.0);
        let flown = measure::fly_on(ac, earth, &t, 30.0);
        assert!((flown.true_airspeed / t.steady.speed - 1.0).abs() < 0.01, "{name}: speed {} from {}", flown.true_airspeed, t.steady.speed);
        let rate = measure::rate_of_climb(&t);
        assert!((flown.rate_of_climb - rate).abs() < 0.3, "{name}: climbing at {} from {rate}", flown.rate_of_climb);
        if name == "climb" {
            let degrees = t.steady.rudder * ac.rudder_travel.to_degrees();
            assert!((1.0..10.0).contains(&degrees), "right rudder in the climb: {degrees} degrees");
            assert!(t.steady.rudder > 1.5 * trim(ac, earth, &cruise).steady.rudder);
        }
    }
}

/// Slowed with the power off until the wing lets go: the nose falls
/// although the stick still comes back, wings level. Stick forward and full
/// power, it flies again within `most_ft` of height.
pub fn a_power_off_stall_breaks_and_recovers(ac: &Aircraft, earth: &Earth, of: &Light, most_ft: f64) {
    let (speed, trace) = measure::stall_flown(ac, earth, ALTITUDE, 0.0, of.approach * KNOT);
    let at = trace.iter().position(|x| x.state.omega.y < -0.05 && x.telemetry.ias < of.approach * KNOT).expect("the nose never fell");
    let stalled = &trace[at];
    assert!((12.0..22.0).contains(&stalled.telemetry.alpha.to_degrees()), "alpha {}", stalled.telemetry.alpha.to_degrees());
    assert!(stalled.telemetry.roll.abs() < 0.1, "rolled to {} rad", stalled.telemetry.roll);
    let before = trace[at.saturating_sub(10)].telemetry;
    let after = trace[(at + 15).min(trace.len() - 1)].telemetry;
    let fell = (before.pitch - after.pitch).to_degrees();
    assert!(fell > 2.0, "the nose fell only {fell} degrees");
    assert!(after.vertical_speed < before.vertical_speed - 1.0, "the sink went from {} to {}", before.vertical_speed, after.vertical_speed);

    let mut straight = Straight::new(&stalled.controls, 0.0);
    let from = stalled.state.time;
    let mut flying = false;
    let (end, recovery) = fly(ac, earth, stalled.state, 15.0, 25, |s: &State, t: &Telemetry| {
        let (roll, yaw) = straight.fly(s, t);
        flying |= t.alpha < 10f64.to_radians();
        let pitch = if flying { (3.0 * (6f64.to_radians() - t.pitch) - 1.0 * s.omega.y).clamp(-0.3, 0.5) } else { -0.2 };
        Controls { pitch, roll, yaw, throttle: 1.0, ..stalled.controls }
    });
    assert!(!end.crashed);
    let unstalled = recovery.iter().find(|x| x.telemetry.alpha < 12f64.to_radians()).expect("never unstalled").state.time - from;
    let lowest = recovery.iter().map(|x| x.telemetry.altitude).fold(f64::MAX, f64::min);
    let lost = (stalled.telemetry.altitude - lowest) / 0.3048;
    println!("stalled at {:.1} KEAS, the nose fell {fell:.1} deg; unstalled after {unstalled:.1} s, {lost:.0} ft lost", speed / KNOT);
    assert!(unstalled < 3.0, "took {unstalled} s to unstall");
    assert!((20.0..most_ft).contains(&lost), "lost {lost} ft in the recovery");
    let t = telemetry(ac, earth, &end);
    assert!(t.vertical_speed > -0.5 && !t.stalled && t.ias > speed, "ends at {} m/s, {} m/s vertical", t.ias, t.vertical_speed);
}

/// The pull a g takes at the manoeuvring speed and faster, lbf: at least
/// 14 CFR 23.155(a)'s W/100 over the g to the limit, `most` at most. Both
/// hands' full pull reaches the limit or the stall.
pub fn the_pull_for_a_g(ac: &Aircraft, earth: &Earth, of: &Light, most: f64) {
    let least = of.weight / 100.0 / (of.limit - 1.0);
    for kt in [of.manoeuvring, 0.5 * (of.manoeuvring + of.never_exceed)] {
        let t = steady(ac, earth, kt);
        let per_g = measure::force_per_g(ac, earth, &t, 0.1) / POUND_FORCE;
        let (n, _) = measure::pull(ac, earth, &t, 1.0, 3.0);
        println!("{kt:.0} KEAS: {per_g:.1} lbf/g, full pull {n:.2} g");
        assert!((least..most).contains(&per_g), "{per_g} lbf/g at {kt} KEAS, {least} to {most}");
        assert!(n > 0.85 * of.limit, "{n} g with a full pull at {kt} KEAS");
    }
}

/// 14 CFR 23.173(a) and (c): a pull to fly slower than trimmed and a push
/// to fly faster, clearly perceptible, and short of 40 lb.
pub fn trimmed_it_takes_a_pull_to_fly_slower_and_a_push_to_fly_faster(ac: &Aircraft, earth: &Earth, kt: f64) {
    let p = Problem::level(ALTITUDE, measure::true_airspeed(kt * KNOT, ALTITUDE, earth));
    let t = trim(ac, earth, &p);
    assert!(t.converged);
    assert!(t.state.stick.x.abs() < 0.1, "trimmed with {} N of pull", t.state.stick.x);
    let at = |other: f64| measure::force_off_trim(ac, earth, &p, &t, other * KNOT).unwrap() / POUND_FORCE;
    let (slow, fast) = (at(0.8 * kt), at(1.2 * kt));
    println!("trimmed at {kt:.0} KEAS: {slow:+.1} lbf 20 % slower, {fast:+.1} lbf 20 % faster");
    assert!((2.0..40.0).contains(&slow) && (-40.0..-2.0).contains(&fast), "{slow} and {fast} lbf");
}

/// Slowed by a pull that is trimmed out, it stays slow once let go: 14 CFR
/// 23.173(b) allows 10 %; it holds its speed within a few knots.
pub fn a_held_force_trimmed_out_leaves_it_where_it_was(ac: &Aircraft, earth: &Earth, kt: f64) {
    let t = trim(ac, earth, &Problem::level(ALTITUDE, measure::true_airspeed(kt * KNOT, ALTITUDE, earth)));
    assert!(t.converged);
    let (force, at, later) = measure::trim_out(ac, earth, &t, 0.8 * kt * KNOT, 0.1, 60.0, 20.0);
    println!("let go with {:.2} lbf held at {:.1} KEAS; {:.1} KEAS 20 s later", force / POUND_FORCE, at / KNOT, later / KNOT);
    assert!(force.abs() < 2.0 * POUND_FORCE, "{} lbf still held", force / POUND_FORCE);
    assert!((at / KNOT - 0.8 * kt).abs() < 2.0);
    assert!((later - at).abs() < 3.0 * KNOT, "from {} to {} KEAS", at / KNOT, later / KNOT);
}

/// Full wheel or stick rolls it faster the faster it flies, up to the
/// manoeuvring speed at least; a full pedal holds less slip fast than slow.
pub fn it_rolls_faster_with_speed_and_slips_less(ac: &Aircraft, earth: &Earth, of: &Light) {
    let speeds = [1.1 * of.approach, of.manoeuvring, of.never_exceed];
    let flights = speeds.map(|kt| steady(ac, earth, kt));
    let rates = flights.map(|t| measure::roll_rate(ac, earth, &t, 1.0));
    let slips = flights.map(|t| 0.5 * (measure::pedal_sideslip(ac, earth, &t, 1.0, 4.0) - measure::pedal_sideslip(ac, earth, &t, -1.0, 4.0)));
    println!("roll rates {rates:.1?} deg/s, sideslips {slips:.1?} deg at {speeds:.0?} KEAS");
    assert!(rates[1] > 1.2 * rates[0] && rates[2] > 0.8 * rates[1], "{rates:?}");
    assert!(slips[0].abs() > slips[2].abs(), "{slips:?}");
    assert!(slips.iter().all(|s| (3.0..25.0).contains(&s.abs())), "{slips:?}");
}

/// The pull a g takes at the ends of the centre of gravity's range:
/// `(weight, lb, forward limit, aft limit)`, both m ahead of the reference
/// loading's. It stays above 14 CFR 23.155(a)'s least, and is heavier at
/// the forward end.
pub fn the_force_a_g_holds_at_the_limits_of_the_centre_of_gravity(ac: &Aircraft, earth: &Earth, of: &Light, limits: &[(f64, f64, f64)]) {
    let least = of.weight / 100.0 / (of.limit - 1.0);
    for &(pounds, forward, aft) in limits {
        let [front, rear] = [forward, aft].map(|ahead| {
            let ac = ac.loaded(pounds * POUND, ahead);
            measure::force_per_g(&ac, earth, &steady(&ac, earth, of.manoeuvring), 0.1) / POUND_FORCE
        });
        println!("{pounds:.0} lb: {front:.1} lbf/g at the forward limit, {rear:.1} at the aft");
        assert!(rear > least && front > rear, "{front} and {rear} lbf/g, at least {least}");
    }
}

/// One step of the cockpit's pitch trim, `step`, moves the steady vertical
/// speed in cruise, the throttle held, by less than the 50 ft/min a pilot
/// holds level to.
pub fn one_step_of_pitch_trim_moves_a_cruise_by_less_than_50_fpm(ac: &Aircraft, earth: &Earth, of: &Light, step: f64) {
    let (p, t) = level(ac, earth, of.cruise);
    let (climb, speed) = measure::per_trim_step(ac, earth, &p, &t, step);
    let fpm = climb / crate::FEET_PER_MINUTE;
    println!("one step: {fpm:+.1} fpm, {:+.2} kt", speed / KNOT);
    assert!(fpm.abs() < 50.0, "{fpm} fpm");
}
