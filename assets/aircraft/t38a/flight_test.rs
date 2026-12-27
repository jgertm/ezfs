//! The T-38A flown: its stability against NASA CR-96008, its take-off and
//! landing against T.O. 1T-38A-1, and its controls.

use flightlab::reference::Reference;
use flightlab::trim::{Problem, Trimmed, trim};
use flightlab::measure::Derivatives;
use flightlab::{Day, FOOT, KNOT, Loop, POUND, fly, measure};
use sim::aircraft::Input;
use sim::controls::{Axis, POUND_FORCE};
use sim::{Aircraft, Controls, Earth, State, Telemetry, telemetry};

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/t38a/flight.json")
}

fn book() -> Reference {
    Reference::load("assets/aircraft/t38a/reference")
}

fn aloft<R>(f: impl FnOnce(&Earth) -> R) -> R {
    Day { elevation: -1000.0, ..Day::STANDARD }.earth(f)
}

/// Level flight at a height, ft, and a Mach number.
fn level(ac: &Aircraft, earth: &Earth, feet: f64, mach: f64) -> (Problem, Trimmed) {
    let h = feet * FOOT;
    let p = Problem::level(h, mach * earth.weather.air(h).speed_of_sound);
    let t = trim(ac, earth, &p);
    assert!(t.converged, "no trim at {feet} ft and Mach {mach}");
    (p, t)
}

#[test]
fn has_the_published_dimensions() {
    let (ac, book) = (aircraft(), book());
    let is = |got: f64, want: f64, tolerance: f64| assert!((got - want).abs() < tolerance, "{got} against {want}");
    is(ac.wing_span, book.value("t38a", "span_ft") * FOOT, 0.001);
    is(ac.wing_area, book.value("reference", "area_ft2") * FOOT * FOOT, 0.01);
    is(ac.chord, book.value("reference", "chord_ft") * FOOT, 0.01);
    // The plan of the wing as it is drawn gives the same area.
    let area: f64 = ac.strips.iter().filter(|s| s.main).map(|s| s.area).sum();
    is(area / ac.wing_area, 1.0, 0.01);
    let wheel = |name: &str| ac.contacts.iter().find(|c| c.name == name).unwrap().pos;
    is(wheel("right main").y - wheel("left main").y, book.value("t38a", "tread_ft") * FOOT, 0.01);
    is(wheel("nose").x - wheel("left main").x, book.value("t38a", "wheelbase_ft") * FOOT, 0.01);
}

/// The derivatives of NASA CR-96008, table V-B, which are from wind tunnels,
/// and how far the simulation may be from each. The yaw from a roll rate
/// (`cn_p`) and the roll damping are the poor ones. The report's aileron is
/// the sum of the two ailerons, and the simulation's is their mean.
const LATERAL: [(&str, fn(&Derivatives) -> f64, f64); 9] = [
    ("cl_beta", |d| d.roll_beta, 0.035),
    ("cl_p", |d| d.roll_p, 0.23),
    ("cl_r", |d| d.roll_r, 0.065),
    ("cl_aileron", |d| 0.5 * d.roll_aileron, 0.015),
    ("cl_rudder", |d| d.roll_rudder, 0.006),
    ("cn_beta", |d| d.yaw_beta, 0.045),
    ("cn_p", |d| d.yaw_p, 0.09),
    ("cn_r", |d| d.yaw_r, 0.11),
    ("cn_rudder", |d| d.yaw_rudder, 0.03),
];

#[test]
fn the_lateral_derivatives_against_the_wind_tunnel() {
    let (ac, book) = (aircraft(), book());
    let rows: Vec<_> = book.table("lateral").rows().collect();
    let found = laps::parallel::map_singly(&rows, |_, row| {
        aloft(|earth| {
            // At a throttle setting if level flight needs more than the
            // engines have: the angle of attack is almost the same.
            let h = row.get("altitude_ft") * FOOT;
            let v = row.get("mach") * earth.weather.air(h).speed_of_sound;
            let level = Problem::level(h, v);
            let t = trim(&ac, earth, &level);
            let (p, t) = if t.converged { (level, t) } else {
                let p = Problem::at_throttle(h, v, 1.0);
                (p, trim(&ac, earth, &p))
            };
            assert!(t.converged, "no trim");
            (t.steady.alpha.to_degrees(), measure::derivatives(&ac, earth, &p, &t))
        })
    });
    let mut wrong = Vec::new();
    for (row, (alpha, d)) in rows.iter().zip(&found) {
        let at = format!("{} ft, Mach {}", row.get("altitude_ft"), row.get("mach"));
        let checks = LATERAL.iter().map(|&(name, of, tolerance)| (name, of(d), tolerance)).chain([("alpha_deg", *alpha, 1.5)]);
        for (name, got, tolerance) in checks {
            let want = row.get(name);
            println!("{at}: {name:11} {got:8.4}, book {want:8.4}");
            if (got - want).abs() > tolerance {
                wrong.push(format!("{at}: {name} {got:.4} against {want}"));
            }
        }
        // The nose goes back by itself, and the tail turns it.
        let margin = -d.pitch_alpha / d.lift_alpha;
        println!("{at}: static margin {margin:.3}");
        if !(0.05..0.45).contains(&margin) {
            wrong.push(format!("{at}: static margin {margin}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn near(what: &str, got: f64, want: f64, tolerance: f64) {
    println!("{what}: {got:.0}, book {want:.0}");
    assert!((got / want - 1.0).abs() < tolerance, "{what}: {got} against {want}");
}

#[test]
fn takes_off_and_lands_in_the_published_distances() {
    let (ac, book) = (aircraft(), book());
    let t = |k| book.value("takeoff", k);
    let l = |k| book.value("landing", k);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let ac = ac.loaded(t("weight_lb") * POUND, 0.0);
            Day::at_temperature(t("altitude_ft"), t("celsius")).earth(|earth| {
                let rotation = measure::Rotation {
                    speed: 140.0 * KNOT, // manual p. 9-1
                    attitude: 12f64.to_radians(),
                    stick: Loop::new(2.0, 1.5, -2.0, (-1.0, 1.0)),
                };
                let (run, _) = measure::takeoff_rotated(&ac, earth, 0.6, rotation, 1.1 * t("liftoff_kias") * KNOT).expect("a take-off");
                near("lift-off", run.liftoff_speed / KNOT, t("liftoff_kias"), 0.06);
                near("take-off run", run.ground_roll / FOOT, t("ground_run_ft"), 0.08);
                near("take-off to 50 ft", run.over_obstacle / FOOT, t("obstacle_ft"), 0.08);
            })
        });
        scope.spawn(|| {
            let ac = ac.loaded(l("weight_lb") * POUND, 0.0);
            Day::at_temperature(l("altitude_ft"), l("celsius")).earth(|earth| {
                let flare = measure::Flare { height: 10.0, settle: 1.0, stick: Loop::new(0.15, 0.1, -2.0, (0.0, 1.0)) };
                let (run, _) = measure::landing_flared(&ac, earth, 1.0, l("obstacle_kias") * KNOT, 3f64.to_radians(), flare).expect("a landing");
                near("touchdown", run.touchdown_speed / KNOT, l("touchdown_kias"), 0.05);
                near("landing roll", run.ground_roll / FOOT, l("ground_run_ft"), 0.08);
                near("landing from 50 ft", run.over_obstacle / FOOT, l("obstacle_ft"), 0.08);
                assert!(run.touchdown_sink < 2.0, "{} m/s", run.touchdown_sink);
            })
        });
    });
}

/// The stick force for each g, the load factor of a full pull, and the rate
/// of a full roll.
#[test]
fn the_stick_moves_the_aircraft() {
    let ac = aircraft();
    let points = [(0.0, 0.4), (0.0, 0.6), (0.0, 0.9), (20000.0, 0.8), (20000.0, 0.95), (36000.0, 0.9), (36000.0, 1.1)];
    let flown = laps::parallel::map_singly(&points, |_, &(feet, mach)| {
        aloft(|earth| {
            let (_, t) = level(&ac, earth, feet, mach);
            let strength = ac.controls.strength(Axis::Pitch);
            let light = 15.0 * POUND_FORCE / strength;
            let (most, soon) = measure::pull(&ac, earth, &t, 1.0, 2.0);
            [
                measure::force_per_g(&ac, earth, &t, light) / POUND_FORCE,
                most,
                soon,
                measure::roll_rate(&ac, earth, &t, 1.0),
                measure::roll_rate(&ac, earth, &t, 0.5),
            ]
        })
    });
    for ((feet, mach), [force, most, soon, roll, half]) in points.iter().zip(&flown) {
        println!("{feet} ft, Mach {mach}: {force:.1} lbf/g, full pull {most:.1} g in {soon:.2} s, roll {roll:.0} deg/s, half {half:.0}");
        // MIL-F-8785B, 3.2.2.2.1, for a stick and a load limit of 7.33 g.
        assert!((3.3..28.0).contains(force), "{force} lbf/g");
        assert!(*most > 5.5, "{most} g");
        // Manual, p. 6-4: the roll rates are extremely high.
        assert!(*roll > 130.0 && half < roll, "{half} and {roll} deg/s");
    }
}

/// The oscillations in pitch and yaw, with the controls held.
#[test]
fn the_oscillations_die_away() {
    let ac = aircraft();
    let points = [(5000.0, 0.35), (0.0, 0.6), (0.0, 0.9), (20000.0, 0.8), (36000.0, 0.9), (36000.0, 1.1)];
    let flown = laps::parallel::map_singly(&points, |_, &(feet, mach)| {
        aloft(|earth| {
            let (_, t) = level(&ac, earth, feet, mach);
            let c = measure::forces(&ac, &t);
            let ring = |start: State, seconds: f64, of: &dyn Fn(&State, &Telemetry) -> f64| {
                let (_, trace) = fly(&ac, earth, start, seconds, 2, |_, _| Controls { damper_off: true, ..c });
                let times: Vec<f64> = trace.iter().map(|x| x.state.time).collect();
                let values: Vec<f64> = trace.iter().map(|x| of(&x.state, &x.telemetry)).collect();
                measure::oscillation(&times, &values, 0.0)
            };
            let pitching = State { omega: t.state.omega + glam::DVec3::Y * 0.1, ..t.state };
            let yawing = State { omega: t.state.omega + glam::DVec3::Z * 0.1, ..t.state };
            // What is left of the yaw rate from 2 s to 8 s, rms about the
            // rate it ends with.
            let left = |damper_off: bool| {
                let (_, trace) = fly(&ac, earth, yawing, 15.0, 2, |_, _| Controls { damper_off, ..c });
                let last = trace.last().unwrap().state.omega.z;
                let start = trace[0].state.time;
                let part: Vec<f64> = trace.iter().filter(|x| (2.0..8.0).contains(&(x.state.time - start))).map(|x| (x.state.omega.z - last).powi(2)).collect();
                (part.iter().sum::<f64>() / part.len() as f64).sqrt().to_degrees()
            };
            (ring(pitching, 6.0, &|s, _| s.omega.y), ring(yawing, 15.0, &|s, _| s.omega.z), [left(true), left(false)])
        })
    });
    for ((feet, mach), (pitch, yaw, [without, with])) in points.iter().zip(&flown) {
        println!("{feet} ft, Mach {mach}: short period {pitch:.2?} (s, damping), Dutch roll {yaw:.2?}, yaw rate left {without:.2} deg/s, with the damper {with:.2}");
        // MIL-F-8785B, 3.2.2.1.2 and 3.3.1.1: level 2 without the yaw
        // damper.
        assert!(pitch.is_some_and(|(_, damping)| damping > 0.20), "{pitch:?}");
        assert!(yaw.is_some_and(|(_, damping)| damping > 0.02), "{yaw:?}");
        assert!(*with < 0.5 * without, "{with} of {without}");
    }
}

/// The yaw damper has no more of the rudder than the trim does, leaves a
/// rate that lasts alone, and takes the rudder's trim along when it is
/// switched off (T.O. 1T-38A-1, p. 1-21).
#[test]
fn the_yaw_damper_works_through_the_trim() {
    let ac = aircraft();
    aloft(|earth| {
        let (_, t) = level(&ac, earth, 5000.0, 0.6);
        let rudder = |yawing: f64, lasting: f64, c: Controls| {
            let s = State { omega: glam::DVec3::Z * yawing, yaw_lasting: lasting, ..t.state };
            (sim::rates(&ac, earth, &s, &Controls { yaw: 0.0, ..c }).evaluation.inputs[Input::Rudder as usize] * ac.rudder_travel).to_degrees()
        };
        let on = measure::forces(&ac, &t);
        let off = Controls { damper_off: true, ..on };
        // What the damper adds to where the rudder floats in the same flow.
        let adds = |yawing, lasting| rudder(yawing, lasting, on) - rudder(yawing, lasting, off);
        let (slow, fast) = (adds(0.01, 0.0), adds(0.5, 0.0));
        println!("rudder of the damper: {slow:.2} degrees at 0.6 deg/s, {fast:.2} at 29");
        // Nose right asks for the trailing edge left, which is positive.
        assert!(slow > 0.3 && fast > slow && fast < 2.1, "{slow} {fast}");
        assert!(adds(0.2, 0.2).abs() < 1e-9 && (adds(-0.5, 0.0) + fast).abs() < 0.1);
        let trimmed = |c: Controls| rudder(0.0, 0.0, Controls { yaw_trim: 1.0, ..c });
        assert!((trimmed(on) - rudder(0.0, 0.0, on)).abs() > 1.0 && trimmed(off) == rudder(0.0, 0.0, off));
    });
}

/// A dive at 60 degrees with maximum thrust, and the recovery.
#[test]
fn a_dive_goes_supersonic_and_recovers() {
    let (ac, book) = (aircraft(), book());
    let v = |k| book.value("dive", k);
    let ac = ac.loaded(v("weight_lb") * POUND, 0.0);
    aloft(|earth| {
        let (_, t) = level(&ac, earth, v("altitude_ft"), 0.9);
        // Straight into the dive: how the pilot gets there is not in the manual.
        let axis = t.state.att * glam::DVec3::Y;
        let turn = glam::DQuat::from_axis_angle(axis, -60f64.to_radians());
        let start = State { att: turn * t.state.att, vel: turn * t.state.vel, ..t.state };
        let mut wings = Loop::new(1.5, 0.0, -0.4, (-1.0, 1.0));
        let mut pull = Loop::new(0.03, 0.15, 0.0, (-1.0, 1.0));
        let mut recovering = false;
        let (end, trace) = fly(&ac, earth, start, 60.0, 25, |s: &State, x: &Telemetry| {
            recovering |= x.altitude < 25000.0 * FOOT;
            let dive = -60f64.to_radians();
            let g = if recovering { if x.pitch < 0.0 { 4.0 } else { 1.0 } } else { (0.5 + 4.0 * (dive - (x.pitch - x.alpha))).clamp(0.0, 1.5) };
            let roll = wings.output(-x.roll, s.omega.x);
            Controls { throttle: if recovering { 0.0 } else { 1.0 }, gear: 1.0, pitch: pull.output(g - s.load_factor, 0.0), roll, trim: t.controls.trim, ..Controls::default() }
        });
        let fastest = trace.iter().map(|x| x.telemetry.mach).fold(0.0, f64::max);
        let x = telemetry(&ac, earth, &end);
        near("Mach number of the dive, hundredths", 100.0 * fastest, 100.0 * v("mach"), 0.09);
        let most = trace.iter().map(|x| x.state.load_factor).fold(0.0, f64::max);
        assert!(most < 6.0 && x.altitude > 10000.0 * FOOT, "{most} g, {} m", x.altitude);
        assert!(!end.crashed);
    });
}

/// T.O. 1T-38A-1, p. 1-20: 30 degrees with the nose gear down and 6 with it up.
#[test]
fn the_rudder_stop_follows_the_nose_gear() {
    let (ac, book) = (aircraft(), book());
    aloft(|earth| {
        let (_, t) = level(&ac, earth, 5000.0, 0.35);
        let most = |gear: f64| {
            let s = State { gear, ..t.state };
            let c = Controls { yaw: 1.0, gear, ..measure::forces(&ac, &t) };
            (sim::rates(&ac, earth, &s, &c).evaluation.inputs[Input::Rudder as usize] * ac.rudder_travel).to_degrees().abs()
        };
        assert!((most(0.0) - book.value("controls", "rudder_deg")).abs() < 0.1, "{}", most(0.0));
        assert!((most(1.0) - book.value("controls", "rudder_gear_up_deg")).abs() < 0.1, "{}", most(1.0));
    });
}

/// Manual p. 6-4: the first 4.5 of 6 inches give half of the aileron. The
/// springs are straight, so three quarters of the force do.
#[test]
fn the_first_part_of_the_stick_gives_half_of_the_aileron() {
    let (ac, book) = (aircraft(), book());
    aloft(|earth| {
        let (_, t) = level(&ac, earth, 20000.0, 0.8);
        let aileron = |roll: f64| sim::rates(&ac, earth, &t.state, &Controls { roll, by_position: false, ..t.controls }).evaluation.inputs[Input::Aileron as usize];
        let sim::controls::Drive::Powered(d) = ac.controls.roll.drive else { panic!("the ailerons are not powered") };
        let part = book.value("controls", "half_aileron_in") / book.value("controls", "stick_in");
        let all = d.feel / ac.controls.strength(Axis::Roll);
        assert!((aileron(part * all) - 0.5).abs() < 0.01, "{}", aileron(part * all));
        assert!((aileron(all) - 1.0).abs() < 0.01, "{}", aileron(all));
    });
}

/// The trim takes the force off the stick from the approach to Mach 1, and
/// the aircraft then flies on by itself.
#[test]
fn it_flies_hands_off() {
    let ac = aircraft();
    let points = [(1000.0, 0.25, 1.0), (1000.0, 0.45, 0.0), (0.0, 0.9, 0.0), (20000.0, 0.8, 0.0), (36000.0, 1.05, 0.0)];
    laps::parallel::map_singly(&points, |_, &(feet, mach, flap)| {
        aloft(|earth| {
            let h = feet * FOOT;
            let p = Problem { flap, ..Problem::level(h, mach * earth.weather.air(h).speed_of_sound) };
            let t = trim(&ac, earth, &p);
            assert!(t.converged, "{feet} ft, Mach {mach}");
            println!("{feet} ft, Mach {mach}: stick {:.3}, trim {:.2}", t.controls.pitch, t.controls.trim);
            assert!(t.controls.pitch.abs() < 1e-6 && t.controls.trim.abs() < 1.0, "stick {}, trim {}", t.controls.pitch, t.controls.trim);
            let flown = measure::fly_on(&ac, earth, &t, 20.0);
            assert!((flown.rate_of_climb).abs() < 3.0, "{feet} ft, Mach {mach}: {} m/s", flown.rate_of_climb);
        })
    });
}
