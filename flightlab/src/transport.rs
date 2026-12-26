//! What the published figures of a transport aircraft with two jets come
//! from, flown: the speeds of 14 CFR 25, its take-off and landing field
//! lengths, and how it handles. The `check_` functions fail as a test does.

use sim::aircraft::Input;
use sim::atmosphere::{G0, SEA_LEVEL_DENSITY};
use sim::{Aircraft, Controls, Earth, Part, State, Telemetry, powerplant, telemetry};

use crate::fitting::Check;
use crate::reference::Reference;
use crate::trim::{self, Problem, Steady, Trimmed, trim};
use crate::{Day, FOOT, KNOT, Loop, Sample, Straight, fly, ground_track, measure};

/// The flap lever's place for a setting in degrees.
pub fn flap(ac: &Aircraft, name: &str) -> f64 {
    ac.flap_positions().iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("flaps {name}")).1
}

/// A standard day with the ground out of the way.
pub fn aloft() -> Day {
    Day { elevation: -1000.0, ..Day::STANDARD }
}

/// The lift coefficient and the moment coefficient about the centre of
/// gravity at an angle of attack of the body, deg, with the flow settled.
pub fn settled(ac: &Aircraft, flap: f64, degrees: f64) -> measure::Coefficients {
    aloft().earth(|earth| {
        let level = Problem::level(1500.0, 120.0 * KNOT);
        let p = Problem { flap, tab: 0.3, stick_free: false, ..level };
        let x = Steady { alpha: degrees.to_radians(), throttle: 0.0, ..level.start };
        let c = trim::controls(&p, &x);
        let s = trim::state(&p, &x, &State::at(crate::site(), 0.0, 60.0));
        let s = trim::settle(ac, earth, s, &c, 400);
        measure::coefficients(ac, earth, &s, &c).0
    })
}

/// The lift coefficient of the complete aircraft at an angle of attack of
/// the body, deg.
pub fn lift(ac: &Aircraft, flap: f64, degrees: f64) -> f64 {
    settled(ac, flap, degrees).lift
}

/// The greatest of a figure over the angles of attack, and its angle, deg.
fn greatest(of: impl Fn(f64) -> f64) -> (f64, f64) {
    (24..50).map(|i| 0.5 * i as f64).map(|a| (of(a), a)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
}

/// The greatest lift coefficient, and its angle of attack, deg.
pub fn greatest_lift(ac: &Aircraft, flap: f64) -> (f64, f64) {
    greatest(|a| lift(ac, flap, a))
}

/// The stall speed at one g (14 CFR 25.103), m/s: from the greatest steady
/// lift, less what the tail gives up to hold the aircraft there.
pub fn stall(ac: &Aircraft, flap: f64) -> f64 {
    let tail = ac.strips.iter().filter(|s| matches!(s.part, Part::LeftTail | Part::RightTail));
    let arm = -tail.map(|s| s.at.x).fold(0.0, f64::min);
    let (most, _) = greatest(|a| {
        let c = settled(ac, flap, a);
        c.lift + c.pitch * ac.chord / arm
    });
    (2.0 * ac.mass * G0 / (SEA_LEVEL_DENSITY * ac.wing_area * most)).sqrt()
}

/// A trim with a path angle or a throttle and any flaps.
pub fn steady(ac: &Aircraft, earth: &Earth, p: Problem, flap: f64) -> Option<Trimmed> {
    [0.05, 0.1, 0.0, 0.15, 0.2].into_iter().find_map(|alpha| {
        let t = trim(ac, earth, &Problem { flap, start: Steady { alpha, ..p.start }, ..p });
        t.converged.then_some(t)
    })
}

/// The fuel for each nautical mile of the table `cruise`, to within a part `tolerance`.
pub fn cruise_checks(r: &Reference, tolerance: f64) -> Vec<Check> {
    let cruise = r.table("cruise");
    let (h, tas) = (cruise.condition("altitude_ft") * FOOT, cruise.condition("ktas") * KNOT);
    let check = |weight: f64, used: f64| {
        Check::new(format!("cruise, {weight} kg"), "kg/nmi", used, tolerance * used, true, move |ac, _| {
            let ac = ac.loaded(weight, 0.0);
            aloft().earth(|earth| {
                let t = steady(&ac, earth, Problem::level(h, tas), 0.0)?;
                Some(powerplant(&ac, earth, &t.state, &t.controls).fuel_flow / tas * 1852.0)
            })
        })
    };
    cruise.rows().map(|row| check(row.get("weight_kg"), row.get("kg_per_nmi"))).collect()
}

/// Level flight at a height, ft, and a Mach number.
pub fn level(ac: &Aircraft, earth: &Earth, feet: f64, mach: f64) -> Trimmed {
    let h = feet * FOOT;
    let p = Problem::level(h, mach * earth.weather.air(h).speed_of_sound);
    steady(ac, earth, p, 0.0).unwrap_or_else(|| panic!("no trim at {feet} ft and Mach {mach}"))
}

/// A stall flown, a knot slower each second (14 CFR 25.103), is where the
/// steady lift puts it.
pub fn check_stalls(ac: &Aircraft, settings: &[&str]) {
    let flown = laps::parallel::map_singly(settings, |_, name| {
        let flap = flap(ac, name);
        let steady = stall(ac, flap);
        let trace = aloft().earth(|earth| measure::stall_flown(ac, earth, 1500.0, flap, 1.25 * steady).1);
        let at_one_g = |x: &Sample| x.telemetry.ias / x.state.load_factor.max(0.1).sqrt();
        // Over a second: a gust of the nose is not a stall.
        let flown = trace.windows(10).map(|w| w.iter().map(at_one_g).sum::<f64>() / 10.0).fold(f64::MAX, f64::min);
        (steady, flown)
    });
    for (name, (steady, flown)) in settings.iter().zip(&flown) {
        println!("flaps {name}: {:.0} kt, flown {:.0} kt", steady / KNOT, flown / KNOT);
    }
    assert!(flown.iter().all(|(steady, flown)| (0.92..1.05).contains(&(flown / steady))));
}

/// What a crew does in a take-off.
#[derive(Clone, Copy)]
struct Departure {
    flap: f64,
    rotate: f64,
    /// The speed after the lift-off, V2.
    climb: f64,
    /// The left engine fails at this speed.
    fails: Option<f64>,
    /// The crew stops at this speed.
    stops: Option<f64>,
}

/// The distance, m, of a take-off to 35 ft or to the stop: 14 CFR 25.109
/// and 25.113. The run of a stop has the two seconds at V1 that the rule
/// adds, and no reverse thrust.
fn departure(ac: &Aircraft, earth: &Earth, how: Departure) -> Option<f64> {
    let site = crate::site();
    let parked = State { flap: how.flap, ..State::parked(ac, earth, site.lat, site.lon, 0.0) };
    let held = Controls { throttle: 1.0, brake: 1.0, flaps: how.flap, ..Controls::held() };
    let ready = fly(ac, earth, parked, 8.0, 250, |_, _| held).0;
    let mut straight = Straight::new(&Controls::default(), 0.0);
    let mut hand = Loop::new(5.0, 3.0, -3.0, (-1.0, 1.0));
    let mut feet = Loop::new(6.0, 4.0, -3.0, (-1.0, 1.0));
    let ground = telemetry(ac, earth, &ready).height;
    let (mut failed, mut stopping, mut airborne) = (false, false, false);
    let (_, trace) = fly(ac, earth, ready, 75.0, 10, |s: &State, t: &Telemetry| {
        airborne |= !t.on_ground && t.pitch > 0.1;
        failed |= how.fails.is_some_and(|v| t.ias >= v);
        stopping |= how.stops.is_some_and(|v| t.ias >= v);
        let shut = std::array::from_fn(|i| failed && i == 0);
        straight.heading = t.heading;
        let (roll, yaw) = straight.fly(s, t);
        let off = (-t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        let c = Controls { shut, roll, flaps: how.flap, trim: 0.1, ..Controls::held() };
        if stopping {
            return Controls { yaw: (3.0 * off - 1.5 * s.omega.z).clamp(-1.0, 1.0), brake: 1.0, spoilers_armed: true, ..c };
        }
        // The attitude that holds the speed, but near the ground no more than
        // the tail has room for.
        let clears = 10f64.to_radians() + 0.05 * (t.height - ground - 0.4).max(0.0);
        let target = if airborne { (0.22 + 0.02 * (t.ias - how.climb)).clamp(0.0, 0.31).min(clears) } else { clears };
        let pitch = if t.ias > how.rotate { hand.output(target - t.pitch, s.omega.y) } else { 0.0 };
        let yaw = if airborne && !failed { yaw } else { feet.output(off, s.omega.z) };
        Controls { throttle: 1.0, pitch, yaw, ..c }
    });
    let along = |x: &Sample| ground_track(&ready, &x.state, 0.0).0;
    match how.stops {
        Some(v) => trace.iter().skip(400).find(|x| x.telemetry.tas < 0.5).map(|x| along(x) + 2.0 * v),
        None => trace.iter().find(|x| x.telemetry.height - ground >= 35.0 * FOOT).map(along),
    }
}

/// The field a take-off needs, m, with the best VR and V1: the longest of
/// 1.15 times the take-off on both engines, the take-off on one, and the
/// stop. The tail's room on the runway sets the least VR that is of use.
fn field(ac: &Aircraft, flap: f64) -> (f64, String) {
    let slowest = stall(ac, flap);
    let tries: Vec<(f64, f64)> = [1.10, 1.14, 1.18].into_iter().flat_map(|vr| [0.96, 1.0].map(|v1| (vr * slowest, v1 * vr * slowest))).collect();
    let flown = laps::parallel::map_singly(&tries, |_, &(rotate, v1)| {
        let how = Departure { flap, rotate, climb: (1.13 * slowest).max(rotate), fails: None, stops: None };
        [Departure { fails: Some(v1), ..how }, Departure { stops: Some(v1), ..how }, how].map(|how| {
            Day::STANDARD.earth(|earth| departure(ac, earth, how)).unwrap_or(f64::INFINITY)
        })
    });
    let needs = |&[one, stop, both]: &[f64; 3]| (1.15 * both).max(one).max(stop);
    let (&(rotate, v1), run) = tries.iter().zip(&flown).min_by(|a, b| needs(a.1).total_cmp(&needs(b.1))).unwrap();
    let [one, stop, both] = run;
    let note = format!("VR {:.0} kt, V1 {:.0} kt, both {:.0} m, one {one:.0} m, stop {stop:.0} m", rotate / KNOT, v1 / KNOT, 1.15 * both);
    (needs(run), note)
}

/// The take-off field lengths, m, of each weight, kg, with the best of the flap settings.
pub fn check_take_offs(ac: &Aircraft, rows: &[(f64, f64)], flaps: &[&str], tolerance: f64) {
    let tries: Vec<_> = rows.iter().flat_map(|&(weight, _)| flaps.iter().map(move |name| (weight, *name))).collect();
    let found = laps::parallel::map_singly(&tries, |_, &(weight, name)| {
        let ac = ac.loaded(weight, 0.0);
        field(&ac, flap(&ac, name))
    });
    let mut worst = 0.0;
    for (&(weight, want), all) in rows.iter().zip(found.chunks(flaps.len())) {
        all.iter().zip(flaps).for_each(|((d, note), flap)| println!("{weight:.0} kg, flaps {flap}: {:.0} ft, {note}", d / FOOT));
        let best = all.iter().map(|(d, _)| *d).fold(f64::INFINITY, f64::min);
        println!("{weight:.0} kg, field, ft: {:.0}, published {:.0}", best / FOOT, want / FOOT);
        worst = f64::max(worst, (best / want - 1.0).abs());
    }
    assert!(worst < tolerance, "{worst:.2} away");
}

/// The landing field lengths, m, of each weight, kg: the distance from 50 ft
/// to the stop over 0.6 (14 CFR 121.195). `flare` is the height, m, where the pilot starts to flare.
pub fn check_landings(ac: &Aircraft, rows: &[(f64, f64)], name: &str, flare: f64, tolerance: f64) {
    laps::parallel::map_singly(rows, |_, &(weight, want)| {
        let ac = ac.loaded(weight, 0.0);
        let flap = flap(&ac, name);
        let vref = 1.23 * stall(&ac, flap);
        Day::STANDARD.earth(|earth| {
            let flare = measure::Flare { height: flare, settle: 1.2, stick: Loop::new(0.1, 0.1, -5.0, (0.0, 1.0)) };
            let (run, _) = measure::landing_flared(&ac, earth, flap, vref, 3f64.to_radians(), flare).expect("a landing");
            let needs = run.over_obstacle / 0.6;
            println!("{weight:.0} kg, field, ft: {:.0}, published {:.0}, VREF {:.0} kt, {run:.1?}", needs / FOOT, want / FOOT, vref / KNOT);
            assert!((needs / want - 1.0).abs() < tolerance, "{needs} against {want}");
            assert!(run.touchdown_sink < 2.0, "{} m/s", run.touchdown_sink);
        })
    });
}

/// On one engine with the gear up, the aircraft climbs by the 2.4 % of
/// 14 CFR 25.121(b), at the weight `ac` has and at V2.
/// The upper limit of 7 % is a limit of sense, not a published figure.
pub fn check_climb_on_one_engine(ac: &Aircraft, name: &str) {
    let flap = flap(ac, name);
    let v2 = 1.13 * stall(ac, flap);
    aloft().earth(|earth| {
        let start = steady(ac, earth, Problem::level(120.0, v2), flap).expect("level at V2");
        let mut straight = Straight::new(&Controls::default(), 0.0);
        let mut hand = Loop::new(2.0, 0.6, -2.5, (-1.0, 1.0));
        let from = State { gear: 1.0, ..start.state };
        let (_, trace) = fly(ac, earth, from, 60.0, 25, |s: &State, t: &Telemetry| {
            straight.heading = t.heading;
            let (roll, _) = straight.fly(s, t);
            let off = (-t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            let target = (start.steady.alpha + 0.03 + 0.02 * (t.ias - v2)).clamp(0.0, 0.3);
            let mut shut = [false; sim::jet::MAX_JETS];
            shut[0] = true;
            Controls {
                shut, roll, throttle: 1.0, gear: 1.0, flaps: flap,
                trim: start.controls.trim,
                pitch: hand.output(target - t.pitch, s.omega.y),
                yaw: (6.0 * off - 3.0 * s.omega.z).clamp(-1.0, 1.0),
                ..Controls::held()
            }
        });
        let last = &trace[trace.len() * 2 / 3..];
        let climb = last.iter().map(|x| x.telemetry.vertical_speed / x.telemetry.tas).sum::<f64>() / last.len() as f64;
        let x = &trace.last().unwrap().telemetry;
        println!("one engine: {:.1} %, {:.0} kt, heading {:.1}, bank {:.1}", 100.0 * climb, x.ias / KNOT, x.heading.to_degrees(), x.roll.to_degrees());
        assert!((0.024..0.07).contains(&climb), "{climb}");
        assert!((x.ias / v2 - 1.0).abs() < 0.05 && x.roll.abs() < 0.15);
    });
}

/// It holds each height, ft, and Mach number at a weight, kg.
pub fn check_cruise(ac: &Aircraft, points: &[(f64, f64, f64)]) {
    aloft().earth(|earth| {
        for &(feet, mach, weight) in points {
            let t = level(&ac.loaded(weight, 0.0), earth, feet, mach);
            println!("{feet} ft, Mach {mach}: throttle {:.2}, {:.1} deg", t.controls.throttle, t.steady.alpha.to_degrees());
            assert!(t.controls.throttle < 1.0, "{feet} ft, Mach {mach}: throttle {}", t.controls.throttle);
        }
    });
}

/// The oscillations in pitch and yaw, and what the yaw damper takes from
/// the second, at each height, ft, Mach number and weight, kg.
pub fn check_oscillations(ac: &Aircraft, points: &[(f64, f64, f64)]) {
    let flown = laps::parallel::map_singly(points, |_, &(feet, mach, weight)| {
        aloft().earth(|earth| {
            let ac = ac.loaded(weight, 0.0);
            let t = level(&ac, earth, feet, mach);
            let c = measure::forces(&ac, &t);
            let ring = |start: State, damper_off: bool, seconds: f64, of: fn(&State) -> f64| {
                let (_, trace) = fly(&ac, earth, start, seconds, 5, |_, _| Controls { damper_off, ..c });
                let times: Vec<f64> = trace.iter().map(|x| x.state.time).collect();
                let values: Vec<f64> = trace.iter().map(|x| of(&x.state)).collect();
                (measure::oscillation(&times, &values, 0.0), values)
            };
            let pitching = State { omega: t.state.omega + glam::DVec3::Y * 0.03, ..t.state };
            let yawing = State { omega: t.state.omega + glam::DVec3::Z * 0.05, ..t.state };
            let left = |values: &[f64]| {
                let last = &values[values.len() * 2 / 5..];
                let mean = last.iter().sum::<f64>() / last.len() as f64;
                (last.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / last.len() as f64).sqrt().to_degrees()
            };
            let (yaw, free) = ring(yawing, true, 25.0, |s| s.omega.z);
            let (_, damped) = ring(yawing, false, 25.0, |s| s.omega.z);
            (ring(pitching, true, 12.0, |s| s.omega.y).0, yaw, left(&free), left(&damped))
        })
    });
    for ((feet, mach, _), (pitch, yaw, without, with)) in points.iter().zip(&flown) {
        println!("{feet} ft, Mach {mach}: short period {pitch:.2?} (s, damping), Dutch roll {yaw:.2?}, left {without:.3} deg/s, with the damper {with:.3}");
        // MIL-F-8785B, 3.2.2.1.2, level 2, or gone before it can be measured.
        // The Dutch roll dies away without its damper too.
        assert!(pitch.is_none_or(|(_, damping)| damping > 0.20), "{pitch:?}");
        assert!(yaw.is_none_or(|(period, damping)| damping > 0.0 && period > 3.0), "{yaw:?}");
        assert!(*with < (0.6 * without).max(0.02), "{with} of {without}");
    }
}

/// The stabiliser takes the force off the column from the approach to the
/// cruise, within its travel, and the aircraft then flies on by itself. A
/// point is a height, ft, a speed, kt, and the place of the flap lever.
pub fn check_hands_off(ac: &Aircraft, points: &[(f64, f64, f64)]) {
    laps::parallel::map_singly(points, |_, &(feet, knots, flap)| {
        aloft().earth(|earth| {
            let h = feet * FOOT;
            let p = Problem::level(h, measure::true_airspeed(knots * KNOT, h, earth));
            let t = steady(ac, earth, p, flap).unwrap_or_else(|| panic!("no trim at {knots} kt"));
            println!("{feet} ft, {knots} kt, flaps {flap}: column {:.3}, trim {:.2}, throttle {:.2}", t.controls.pitch, t.controls.trim, t.controls.throttle);
            assert!(t.controls.pitch.abs() < 1e-6 && t.controls.trim.abs() < 0.95);
            let flown = measure::fly_on(ac, earth, &t, 30.0);
            assert!(flown.rate_of_climb.abs() < 3.0, "{} m/s", flown.rate_of_climb);
        })
    });
}

/// The wheel and the column move it as they move a transport.
pub fn check_wheel_and_column(ac: &Aircraft, points: &[(f64, f64)]) {
    aloft().earth(|earth| {
        for &(feet, mach) in points {
            let t = level(ac, earth, feet, mach);
            let (full, half) = (measure::roll_rate(ac, earth, &t, 1.0), measure::roll_rate(ac, earth, &t, 0.5));
            let (most, soon) = measure::pull(ac, earth, &t, 0.3, 3.0);
            println!("{feet} ft, Mach {mach}: roll {full:.0} deg/s, half {half:.0}, 0.3 of the pull {most:.1} g in {soon:.1} s");
            // The helix angle of the wing tip, rad: transports have about 0.07.
            let helix = full.to_radians() * 0.5 * ac.wing_span / telemetry(ac, earth, &t.state).tas;
            assert!((0.04..0.09).contains(&helix) && (0.25..0.75).contains(&(half / full)), "{helix} {full} {half}");
            assert!((1.2..3.0).contains(&most), "{most} g");
        }
    });
}

/// How a landing slows the aircraft with one setting of its systems.
pub fn stop_from(ac: &Aircraft, earth: &Earth, knots: f64, c: Controls) -> (f64, Vec<Sample>) {
    let site = crate::site();
    let parked = State::parked(ac, earth, site.lat, site.lon, 0.0);
    // The jets idle, and the wheels already roll.
    let start = State { vel: parked.att * glam::DVec3::X * knots * KNOT, flap: c.flaps, ..parked };
    let mut heading = None;
    let (_, trace) = fly(ac, earth, start, 70.0, 25, |s: &State, t: &Telemetry| {
        let from = *heading.get_or_insert(t.heading);
        let off = (from - t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        Controls { yaw: (3.0 * off - 1.5 * s.omega.z).clamp(-1.0, 1.0), ..c }
    });
    let run = |x: &Sample| ground_track(&start, &x.state, 0.0).0;
    let stopped = trace.iter().find(|x| x.telemetry.tas < 1.0).map_or(f64::INFINITY, run);
    (stopped, trace)
}

/// In the air the speed brakes come up in part, and they slow it down.
pub fn check_speed_brakes(ac: &Aircraft) {
    aloft().earth(|earth| {
        let t = level(ac, earth, 20000.0, 0.6);
        let c = measure::forces(ac, &t);
        let drag = |airbrake: f64| {
            let c = Controls { airbrake, throttle: 0.0, ..c };
            let s = fly(ac, earth, t.state, 4.0, 250, |_, _| c).0;
            let inputs = sim::rates(ac, earth, &s, &c).evaluation.inputs;
            assert!(inputs[Input::GroundSpoiler as usize].abs() < 1e-9, "the ground spoilers came up in the air");
            (telemetry(ac, earth, &s).tas, s)
        };
        let ((clean, _), (braked, s)) = (drag(0.0), drag(1.0));
        println!("after 4 s at idle: {clean:.1} m/s, with the speed brakes {braked:.1}, lever {:.2}", s.airbrake);
        assert!(clean - braked > 1.0, "{clean} {braked}");
    });
}
