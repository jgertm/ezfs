//! The 737-800 flown: its lift against Boeing's curve, its take-offs and
//! landings against Boeing's field lengths, a recorded go-around, and the
//! systems of a transport.

#[path = "handbook.rs"]
mod handbook;

use flightlab::reference::Reference;
use flightlab::trim::{Problem, Steady, Trimmed};
use flightlab::{Day, FOOT, KNOT, Loop, POUND, Sample, Straight, fly, ground_track, measure};
use sim::aircraft::Input;
use sim::{Aircraft, Controls, Earth, State, Telemetry, telemetry};

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/b738/flight.json")
}

fn book() -> Reference {
    Reference::load("assets/aircraft/b738/reference")
}

fn near(what: &str, got: f64, want: f64, tolerance: f64) {
    println!("{what}: {got:.2}, published {want:.2}");
    assert!((got / want - 1.0).abs() < tolerance, "{what}: {got} against {want}");
}

/// Level flight at a height, ft, and a Mach number.
fn level(ac: &Aircraft, earth: &Earth, feet: f64, mach: f64) -> Trimmed {
    let h = feet * FOOT;
    let p = Problem::level(h, mach * earth.weather.air(h).speed_of_sound);
    handbook::steady(ac, earth, p, 0.0).unwrap_or_else(|| panic!("no trim at {feet} ft and Mach {mach}"))
}

#[test]
fn has_the_published_dimensions() {
    let (ac, book) = (aircraft(), book());
    let is = |got: f64, want: f64, tolerance: f64| assert!((got - want).abs() < tolerance, "{got} against {want}");
    let area: f64 = ac.strips.iter().filter(|s| s.main).map(|s| s.area).sum();
    is(area / ac.wing_area, 1.0, 0.02);
    let wheel = |name: &str| ac.contacts.iter().find(|c| c.name == name).unwrap().pos;
    is(wheel("right main").y - wheel("left main").y, book.value("b738", "tread_m"), 0.01);
    is(wheel("nose").x - wheel("left main").x, book.value("b738", "wheelbase_m"), 0.01);
}

/// Boeing's curve of lift with flaps 40, to its greatest value.
#[test]
fn stalls_at_the_angles_of_boeings_curve() {
    let (ac, book) = (aircraft(), book());
    let (greatest, at) = handbook::greatest_lift(&ac, 1.0);
    println!("greatest lift {greatest:.2} at {at} deg");
    assert!((at - book.table("lift").condition("greatest_deg")).abs() < 2.0);
    for row in book.table("lift").rows() {
        let (alpha, want) = (row.get("alpha_deg"), row.get("of_greatest"));
        let got = handbook::lift(&ac, 1.0, alpha) / greatest;
        println!("{alpha} deg: {got:.2}, published {want:.2}");
        // Past the stall the lift falls, but not as far as the curve does.
        assert!(if alpha > at { got < 0.95 } else { (got - want).abs() < 0.05 }, "{alpha} deg: {got} against {want}");
    }
}

/// A stall flown, a knot slower each second (14 CFR 25.103), is where the
/// steady lift puts it.
#[test]
fn a_stall_flown_is_at_the_speed_of_the_steady_lift() {
    let ac = aircraft();
    let settings = ["up", "5", "15", "30", "40"];
    let flown = laps::parallel::map_singly(&settings, |_, name| {
        let flap = handbook::flap(&ac, name);
        let steady = handbook::stall(&ac, flap);
        let trace = handbook::aloft().earth(|earth| measure::stall_flown(&ac, earth, 1500.0, flap, 1.25 * steady).1);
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
    let site = flightlab::site();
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
    let slowest = handbook::stall(ac, flap);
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

/// The settings of the shortest take-offs.
const FLAPS: [&str; 2] = ["15", "25"];

#[test]
fn takes_off_in_the_published_field_lengths() {
    let (ac, book) = (aircraft(), book());
    let rows: Vec<_> = book.table("takeoff").rows().map(|r| (r.get("weight_lb"), r.get("field_ft"))).collect();
    let tries: Vec<_> = rows.iter().flat_map(|&(w, _)| FLAPS.map(|flap| (w, flap))).collect();
    let found = laps::parallel::map_singly(&tries, |_, &(weight, name)| {
        let ac = ac.loaded(weight * POUND, 0.0);
        field(&ac, handbook::flap(&ac, name))
    });
    let mut worst = 0.0;
    for ((weight, want), both) in rows.iter().zip(found.chunks(FLAPS.len())) {
        both.iter().zip(FLAPS).for_each(|((d, note), flap)| println!("{weight} lb, flaps {flap}: {:.0} ft, {note}", d / FOOT));
        let best = both.iter().map(|(d, _)| *d).fold(f64::INFINITY, f64::min);
        println!("{weight} lb, field, ft: {:.0}, published {want}", best / FOOT);
        worst = f64::max(worst, (best / FOOT / want - 1.0).abs());
    }
    assert!(worst < 0.12, "{worst:.2} away");
}

#[test]
fn lands_in_the_published_field_lengths() {
    let (ac, book) = (aircraft(), book());
    let rows: Vec<_> = book.table("landing").rows().map(|r| (r.get("weight_lb"), r.get("field_ft"))).collect();
    laps::parallel::map_singly(&rows, |_, &(weight, want)| {
        let ac = ac.loaded(weight * POUND, 0.0);
        let flap = handbook::flap(&ac, "30");
        let vref = 1.23 * handbook::stall(&ac, flap);
        Day::STANDARD.earth(|earth| {
            let flare = measure::Flare { height: 14.0, settle: 1.2, stick: Loop::new(0.1, 0.1, -5.0, (0.0, 1.0)) };
            let (run, _) = measure::landing_flared(&ac, earth, flap, vref, 3f64.to_radians(), flare).expect("a landing");
            println!("{weight} lb: VREF {:.0} kt, {run:.1?}", vref / KNOT);
            near(&format!("{weight} lb, field, ft"), run.over_obstacle / 0.6 / FOOT, want, 0.12);
            assert!(run.touchdown_sink < 2.0, "{} m/s", run.touchdown_sink);
        })
    });
}

/// On one engine with the gear up, the aircraft climbs by the 2.4 % of
/// 14 CFR 25.121(b) at the greatest weight of Boeing's chart, at V2.
#[test]
fn climbs_on_one_engine() {
    let (ac, book) = (aircraft(), book());
    let heaviest = book.table("takeoff").rows().map(|r| r.get("weight_lb")).fold(0.0, f64::max);
    let ac = ac.loaded(heaviest * POUND, 0.0);
    let flap = handbook::flap(&ac, "5");
    let v2 = 1.13 * handbook::stall(&ac, flap);
    handbook::aloft().earth(|earth| {
        let start = handbook::steady(&ac, earth, Problem::level(120.0, v2), flap).expect("level at V2");
        let mut straight = Straight::new(&Controls::default(), 0.0);
        let mut hand = Loop::new(2.0, 0.6, -2.5, (-1.0, 1.0));
        let from = State { gear: 1.0, ..start.state };
        let (_, trace) = fly(&ac, earth, from, 60.0, 25, |s: &State, t: &Telemetry| {
            straight.heading = t.heading;
            let (roll, _) = straight.fly(s, t);
            let off = (-t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            let target = (0.13 + 0.02 * (t.ias - v2)).clamp(0.0, 0.3);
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
        assert!((0.024..0.055).contains(&climb), "{climb}");
        assert!((x.ias / v2 - 1.0).abs() < 0.05 && x.roll.abs() < 0.15);
    });
}

/// The go-around that the flight recorder of A6-FDN has: thrust from the
/// approach to the go-around, the flaps from 30 to 15, then the gear.
#[test]
fn goes_around_as_the_flight_recorder_has_it() {
    let (ac, book) = (aircraft(), book());
    let v = |k: &str| book.value("flight", k);
    let ac = ac.loaded(v("weight_kg"), 0.0);
    let (landing, away) = (handbook::flap(&ac, "30"), handbook::flap(&ac, "15"));
    handbook::aloft().earth(|earth| {
        let speed = v("approach_kias") * KNOT;
        let rate = v("approach_ft_min") * FOOT / 60.0;
        let level = Problem::level(350.0, measure::true_airspeed(speed, 350.0, earth));
        let p = Problem { start: Steady { gamma: (rate / speed).asin(), ..level.start }, ..level };
        let start = handbook::steady(&ac, earth, p, landing).expect("an approach");
        let mut straight = Straight::new(&start.controls, 0.0);
        let mut hand = Loop::new(2.0, 0.8, -2.5, (-1.0, 1.0));
        let zero = start.state.time;
        let (_, trace) = fly(&ac, earth, start.state, 30.0, 25, |s: &State, t: &Telemetry| {
            let (roll, yaw) = straight.fly(s, t);
            let wanted = (15f64.to_radians() * (s.time - zero) / 6.0).min(15f64.to_radians());
            Controls {
                throttle: 1.0, roll, yaw, flaps: away,
                gear: if s.time - zero > 5.0 { 1.0 } else { 0.0 },
                pitch: hand.output(wanted - t.pitch, s.omega.y),
                trim: start.controls.trim,
                ..Controls::held()
            }
        });
        let after = |seconds: f64| trace.iter().find(|x| x.state.time - zero >= seconds).unwrap();
        for t in [0.0, 2.0, 4.0, 6.0, 10.0, 15.0, 20.0, 29.0] {
            let x = after(t);
            println!("{t} s: {:.0} kt, {:.0} ft/min, N1 {:.0} %", x.telemetry.ias / KNOT, x.telemetry.vertical_speed / FOOT * 60.0, 100.0 * x.state.jets[0].speed);
        }
        let lowest = trace.iter().map(|x| x.telemetry.height).fold(f64::MAX, f64::min);
        assert!(trace[0].telemetry.height - lowest < 15.0, "it sank {} m", trace[0].telemetry.height - lowest);
        near("N1 of the go-around, %", 100.0 * after(15.0).state.jets[0].speed, v("climb_n1"), 0.03);
        // The recorder has 4000 to 6000 ft/min.
        let climb = after(20.0).telemetry.vertical_speed / FOOT * 60.0;
        assert!((3500.0..6000.0).contains(&climb), "{climb} ft/min");
    });
}

/// It cruises at its greatest operating Mach number, and holds the
/// certified ceiling of 41,000 ft (TCDS A16WE).
#[test]
fn cruises_at_its_limits() {
    let ac = aircraft();
    handbook::aloft().earth(|earth| {
        for (feet, mach, weight) in [(35000.0, 0.82, 65000.0), (41000.0, 0.785, 62000.0), (28000.0, 0.81, 65000.0)] {
            let t = level(&ac.loaded(weight, 0.0), earth, feet, mach);
            println!("{feet} ft, Mach {mach}: throttle {:.2}, {:.1} deg", t.controls.throttle, t.steady.alpha.to_degrees());
            assert!(t.controls.throttle < 1.0, "{feet} ft, Mach {mach}: throttle {}", t.controls.throttle);
        }
    });
}

/// The oscillations in pitch and yaw, and what the yaw damper takes from
/// the second.
#[test]
fn the_oscillations_die_away() {
    let ac = aircraft();
    let points = [(1500.0, 0.30), (5000.0, 0.45), (20000.0, 0.65), (35000.0, 0.785), (41000.0, 0.78)];
    let flown = laps::parallel::map_singly(&points, |_, &(feet, mach)| {
        handbook::aloft().earth(|earth| {
            // The highest one is for a light aircraft.
            let ac = if feet > 40000.0 { ac.loaded(60000.0, 0.0) } else { ac.clone() };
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
    for ((feet, mach), (pitch, yaw, without, with)) in points.iter().zip(&flown) {
        println!("{feet} ft, Mach {mach}: short period {pitch:.2?} (s, damping), Dutch roll {yaw:.2?}, left {without:.3} deg/s, with the damper {with:.3}");
        // MIL-F-8785B, 3.2.2.1.2, level 2, or gone before it can be measured.
        // The Dutch roll dies away without its damper too.
        assert!(pitch.is_none_or(|(_, damping)| damping > 0.20), "{pitch:?}");
        assert!(yaw.is_none_or(|(period, damping)| damping > 0.0 && period > 3.0), "{yaw:?}");
        assert!(*with < (0.6 * without).max(0.01), "{with} of {without}");
    }
}

/// The stabiliser takes the force off the column from the approach to the
/// cruise, within its travel, and the aircraft then flies on by itself.
#[test]
fn it_flies_hands_off() {
    let ac = aircraft();
    let points = [(1500.0, 150.0, 1.0), (1500.0, 160.0, 0.75), (3000.0, 190.0, 0.125), (3000.0, 250.0, 0.0), (10000.0, 320.0, 0.0), (35000.0, 265.0, 0.0)];
    laps::parallel::map_singly(&points, |_, &(feet, knots, flap)| {
        handbook::aloft().earth(|earth| {
            let h = feet * FOOT;
            let p = Problem::level(h, measure::true_airspeed(knots * KNOT, h, earth));
            let t = handbook::steady(&ac, earth, p, flap).unwrap_or_else(|| panic!("no trim at {knots} kt"));
            println!("{feet} ft, {knots} kt, flaps {flap}: column {:.3}, trim {:.2}, throttle {:.2}", t.controls.pitch, t.controls.trim, t.controls.throttle);
            assert!(t.controls.pitch.abs() < 1e-6 && t.controls.trim.abs() < 0.95);
            let flown = measure::fly_on(&ac, earth, &t, 30.0);
            assert!(flown.rate_of_climb.abs() < 3.0, "{} m/s", flown.rate_of_climb);
        })
    });
}

/// The wheel and the column move it as they move a transport.
#[test]
fn the_wheel_and_the_column_move_it() {
    let ac = aircraft();
    handbook::aloft().earth(|earth| {
        for (feet, mach) in [(3000.0, 0.38), (20000.0, 0.65), (35000.0, 0.78)] {
            let t = level(&ac, earth, feet, mach);
            let (full, half) = (measure::roll_rate(&ac, earth, &t, 1.0), measure::roll_rate(&ac, earth, &t, 0.5));
            let (most, soon) = measure::pull(&ac, earth, &t, 0.3, 3.0);
            println!("{feet} ft, Mach {mach}: roll {full:.0} deg/s, half {half:.0}, 0.3 of the pull {most:.1} g in {soon:.1} s");
            // The helix angle of the wing tip, rad: transports have about 0.07.
            let helix = full.to_radians() * 0.5 * ac.wing_span / telemetry(&ac, earth, &t.state).tas;
            assert!((0.04..0.09).contains(&helix) && (0.25..0.75).contains(&(half / full)), "{helix} {full} {half}");
            assert!((1.2..3.0).contains(&most), "{most} g");
        }
    });
}

/// How a landing slows the aircraft with one setting of its systems.
fn stop_from(ac: &Aircraft, earth: &Earth, knots: f64, c: Controls) -> (f64, Vec<Sample>) {
    let site = flightlab::site();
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

/// The autobrake holds the deceleration of its setting whatever the
/// reversers do, and the reversers shorten a stop that has no autobrake.
#[test]
fn the_brakes_the_spoilers_and_the_reversers_stop_it() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let landed = Controls { flaps: handbook::flap(&ac, "30"), spoilers_armed: true, ..Controls::held() };
        let slows = |trace: &[Sample]| {
            let part: Vec<_> = trace.iter().filter(|x| (50.0..100.0).contains(&(x.telemetry.tas / KNOT))).collect();
            let (a, b) = (part.first().unwrap(), part.last().unwrap());
            (a.telemetry.tas - b.telemetry.tas) / (b.state.time - a.state.time)
        };
        for (i, asked) in ac.description.autobrake.iter().enumerate().take(3) {
            for reverse in [0.0, 1.0] {
                let (_, trace) = stop_from(&ac, earth, 135.0, Controls { autobrake: i as u8 + 1, reverse, ..landed });
                let got = slows(&trace);
                println!("autobrake {}, reverse {reverse}: {got:.2} m/s2 of {asked:.2}, spoilers {:.1}", i + 1, trace[30].state.airbrake);
                assert!(trace[30].state.airbrake > 0.9, "the spoilers stayed down");
                assert!(got > 0.9 * asked && (reverse > 0.0 || got < 1.1 * asked), "{got} of {asked}");
            }
        }
        let light = Controls { brake: 0.3, ..landed };
        let (idle, _) = stop_from(&ac, earth, 135.0, light);
        let (reversed, _) = stop_from(&ac, earth, 135.0, Controls { reverse: 1.0, ..light });
        println!("light brakes: {idle:.0} m, with reverse {reversed:.0} m");
        assert!(reversed < 0.85 * idle, "{reversed} of {idle}");
        let (hard, _) = stop_from(&ac, earth, 135.0, Controls { brake: 1.0, ..landed });
        let (down, _) = stop_from(&ac, earth, 135.0, Controls { brake: 1.0, spoilers_armed: false, ..landed });
        println!("hard brakes: {hard:.0} m, with the spoilers down {down:.0} m");
        assert!(hard < 0.93 * down, "{hard} of {down}");
    });
}

/// In the air the speed brakes come up in part, and they slow it down.
#[test]
fn the_speed_brakes_steepen_the_descent() {
    let ac = aircraft();
    handbook::aloft().earth(|earth| {
        let t = level(&ac, earth, 20000.0, 0.6);
        let c = measure::forces(&ac, &t);
        let drag = |airbrake: f64| {
            let c = Controls { airbrake, throttle: 0.0, ..c };
            let s = fly(&ac, earth, t.state, 4.0, 250, |_, _| c).0;
            let inputs = sim::rates(&ac, earth, &s, &c).evaluation.inputs;
            assert!(inputs[Input::GroundSpoiler as usize].abs() < 1e-9, "the ground spoilers came up in the air");
            (telemetry(&ac, earth, &s).tas, s)
        };
        let ((clean, _), (braked, s)) = (drag(0.0), drag(1.0));
        println!("after 4 s at idle: {clean:.1} m/s, with the speed brakes {braked:.1}, lever {:.2}", s.airbrake);
        assert!(clean - braked > 1.0, "{clean} {braked}");
    });
}
