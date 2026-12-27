//! The controls and the slats against the handling trials of the RAE (reference/handling.toml).

use flightlab::measure::{self, true_airspeed};
use flightlab::reference::Reference;
use flightlab::trim::{Problem, trim};
use flightlab::{Day, fly};
use sim::aircraft::Input;
use sim::controls::{Axis, POUND_FORCE};
use sim::{Aircraft, Controls};

const MPH: f64 = 0.44704;
const LB: f64 = 0.45359237;
/// The height for the trials that give none, m.
const HEIGHT: f64 = 3000.0;

fn aircraft() -> Aircraft {
    let book = reference();
    flightlab::load("assets/aircraft/bf109/flight.json").loaded(book.value("stall", "weight_lb") * LB, 0.0)
}

fn reference() -> Reference {
    Reference::load("assets/aircraft/bf109/reference")
}

#[test]
fn the_rudder_for_full_power_against_flight() {
    let (book, ac) = (reference(), aircraft());
    let points: Vec<[f64; 2]> = book.table("rudder").rows().map(|r| [r.get("mph"), r.get("rudder_deg")]).collect();
    let flown = laps::parallel::map_singly(&points, |_, &[mph, _]| {
        Day::STANDARD.earth(|earth| {
            let t = trim(&ac, earth, &Problem::at_throttle(HEIGHT, true_airspeed(mph * MPH, HEIGHT, earth), 1.0));
            assert!(t.converged, "{mph} mph");
            let inputs = sim::rates(&ac, earth, &t.state, &t.controls).evaluation.inputs;
            -inputs[Input::Rudder as usize] * ac.rudder_travel.to_degrees()
        })
    });
    for ([mph, book], rudder) in points.iter().zip(&flown) {
        println!("{mph} mph: rudder {rudder:+.1} degrees, flight {book:+.1}");
    }
    for ([mph, book], rudder) in points.iter().zip(&flown) {
        assert!((rudder - book).abs() < 3.0, "{rudder:.1} degrees at {mph} mph, {book:.1} in flight");
    }
}

/// The slats come out by themselves as the aircraft slows down. Only the
/// speed with the flaps up is in the fit of the two angles in `flight.toml`.
#[test]
fn the_slats_open_at_the_speeds_of_the_trial() {
    let (book, ac) = (reference(), aircraft());
    for (key, flap) in [("clean_mph", 0.0), ("landing_mph", 1.0)] {
        let speed = book.value("slats", key);
        let (_, trace) = Day { elevation: 0.0, ..Day::STANDARD }.earth(|earth| measure::stall_flown(&ac, earth, 1000.0, flap, 1.25 * speed * MPH));
        let first = |out: f64| trace.iter().find(|x| x.state.slats[0].min(x.state.slats[1]) > out).map_or(0.0, |x| x.telemetry.ias / MPH);
        println!("flap {flap}: slats a tenth out at {:.0} mph, half at {:.0}, nine tenths at {:.0}; flight {speed}", first(0.1), first(0.5), first(0.9));
        assert!((first(0.5) / speed - 1.0).abs() < 0.08, "{:.0} mph, {speed} in flight", first(0.5));
    }
}

/// The pilot of the French trial had the radiators open in the climb. The top
/// speeds are with the flaps shut.
#[test]
fn the_radiators_open_in_the_climb_and_shut_at_speed() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let at = |kmh: f64, throttle: f64| {
            let t = trim(&ac, earth, &Problem::at_throttle(HEIGHT, true_airspeed(kmh / 3.6, HEIGHT, earth), throttle));
            assert!(t.converged, "{kmh} km/h");
            t
        };
        let (climb, fast, glide) = (at(240.0, 1.0), at(470.0, 1.0), at(240.0, 0.0));
        println!("open: climb {:.2}, fast {:.2}, glide {:.2}", climb.state.cooling, fast.state.cooling, glide.state.cooling);
        assert!(climb.state.cooling > 0.6 && fast.state.cooling < 0.3 && glide.state.cooling == 0.0);

        // They take their time when the power comes on.
        let open = |seconds: f64| {
            let steps = (seconds / sim::DT) as usize;
            (0..steps).fold(glide.state, |s, _| sim::step(&ac, earth, &s, &Controls { throttle: 1.0, ..glide.controls }, sim::DT)).cooling
        };
        assert!((open(2.0) - 0.2).abs() < 0.02, "{:.2} after 2 s", open(2.0));
    });
}

/// The elevator angles say how stable the aircraft is with the stick held.
#[test]
fn the_elevator_for_straight_flight_against_flight() {
    let (book, ac) = (reference(), aircraft());
    // The model's tailplane is one degree nose up of the thrust line at rest.
    let tab = -1.0 / 9.4;
    let angles: Vec<[f64; 4]> = book.table("elevator").rows().map(|r| {
        Day::STANDARD.earth(|earth| {
            let speed = (2.0 * ac.mass * 9.80665 / (sim::atmosphere::air(HEIGHT, 0.0).density * ac.wing_area * r.get("lift"))).sqrt();
            let [glide, power] = [0.0, 1.0].map(|throttle| {
                let t = trim(&ac, earth, &Problem { stick_free: false, tab, ..Problem::at_throttle(HEIGHT, speed, throttle) });
                assert!(t.converged);
                let inputs = sim::rates(&ac, earth, &t.state, &t.controls).evaluation.inputs;
                println!("lift {}: tailplane {:.3}", r.get("lift"), inputs[Input::ElevatorTrim as usize]);
                31.6 * inputs[Input::Elevator as usize]
            });
            [glide, r.get("glide_deg"), power, r.get("power_deg")]
        })
    }).collect();
    for a in &angles {
        println!("elevator, degrees down: glide {:.1}, flight {:.1}; full throttle {:.1}, flight {:.1}", a[0], a[1], a[2], a[3]);
    }
    let slope = |i: usize| angles[0][i] - angles[angles.len() - 1][i];
    println!("from lift 0.2 to 0.9: glide {:.1}, flight {:.1}; full throttle {:.1}, flight {:.1}", slope(0), slope(1), slope(2), slope(3));
    // The angles themselves are 10 degrees from the trial's, whose zero of the tailplane is not known.
    assert!((slope(0) / slope(1) - 1.0).abs() < 0.3 && (slope(2) / slope(3) - 1.0).abs() < 0.35);
}

/// The forces that the pilots used, and the banks that they gave. The trial's
/// pilot moved the stick more slowly at the high speeds: by how much is not given.
#[test]
fn the_ailerons_are_solid_in_a_fast_dive() {
    let (book, ac) = (reference(), aircraft());
    assert!((ac.controls.strength(Axis::Roll) / POUND_FORCE - book.value("roll", "force_lb")).abs() < 0.1);
    for r in book.table("bank").rows() {
        let mph = r.get("mph");
        let (aileron, time) = Day::STANDARD.earth(|earth| {
            let t = trim(&ac, earth, &Problem::at_throttle(HEIGHT, true_airspeed(mph * MPH, HEIGHT, earth), 1.0));
            assert!(t.converged, "{mph} mph");
            let c = Controls { roll: r.get("force_lb") / book.value("roll", "force_lb"), ..measure::forces(&ac, &t) };
            // The trial's pilot took "about 1 sec" to apply them.
            let still = measure::forces(&ac, &t);
            let (_, trace) = fly(&ac, earth, t.state, 8.0, 1, |s, _| Controls { roll: still.roll + (c.roll - still.roll) * (s.time - t.state.time).min(1.0), ..c });
            let start = trace[0].telemetry.roll;
            let time = trace.iter().find(|x| x.telemetry.roll - start > 45f64.to_radians()).map_or(f64::INFINITY, |x| x.state.time - t.state.time);
            println!("{mph} mph: {:.0} deg/s with all the force", measure::roll_rate(&ac, earth, &t, 1.0));
            (trace.iter().map(|x| x.state.aileron).fold(0.0, f64::max), time)
        });
        println!("{mph} mph: {aileron:.2} of the aileron, flight {}; 45 degrees in {time:.2} s, flight {}", r.get("aileron"), r.get("seconds"));
        // The trial's text calls its times "of comparative value only". A third of the ailerons
        // cannot bank any wing by 45 degrees in the second that its figure gives at 200 mph.
        assert!((aileron / r.get("aileron") - 1.0).abs() < 0.3, "{aileron}");
        assert!(mph == 200.0 || (0.5..1.5).contains(&(time / r.get("seconds"))), "{time} s");
    }
}

#[test]
fn all_the_pilots_strength_gives_little_in_a_fast_dive() {
    let (book, ac) = (reference(), aircraft());
    Day::STANDARD.earth(|earth| {
        let pull = |mph: f64| {
            let t = trim(&ac, earth, &Problem::at_throttle(HEIGHT, true_airspeed(mph * MPH, HEIGHT, earth), 1.0));
            assert!(t.converged);
            let c = Controls { pitch: 1.0, ..measure::forces(&ac, &t) };
            let (_, trace) = fly(&ac, earth, t.state, 2.0, 1, |_, _| c);
            let most = trace.iter().map(|x| x.state.load_factor).fold(0.0, f64::max);
            println!("{mph} mph: {most:.1} g with all the force, {:.1} lbf/g", measure::force_per_g(&ac, earth, &t, 0.2) / POUND_FORCE);
            most
        };
        pull(200.0);
        pull(250.0);
        pull(300.0);
        let most = pull(book.value("dive_pull", "mph"));
        assert!(most < book.value("dive_pull", "most_g"), "{most} g");
    });
}

/// In a dive with the feet off, the aircraft slips and its dihedral rolls it to the right, against the
/// ailerons: "lack of [a rudder trimmer] is severely felt at high speeds, and limits a pilot's ability to
/// turn left when diving" (R&M 2361). The left pedal gives the roll of the trial back.
#[test]
fn a_fast_dive_needs_the_left_pedal_to_roll_left() {
    let ac = aircraft();
    let bank = |roll: f64, pedal: bool| {
        Day::STANDARD.earth(|earth| {
            let t = trim(&ac, earth, &Problem::at_throttle(1500.0, true_airspeed(380.0 * MPH, 1500.0, earth), 1.0));
            assert!(t.converged);
            let c = measure::forces(&ac, &t);
            let feet = |s: &sim::State| if pedal { (c.yaw + 12.0 * sim::telemetry(&ac, earth, s).beta).clamp(-1.0, 1.0) } else { 0.0 };
            // The wings level until the slip has settled, then all the force.
            let level = |s: &sim::State| (c.roll - 4.0 * sim::telemetry(&ac, earth, s).roll - 1.5 * s.omega.x).clamp(-1.0, 1.0);
            let (_, before) = fly(&ac, earth, t.state, 4.0, 1, |s, _| Controls { roll: level(s), yaw: feet(s), ..c });
            let (_, trace) = fly(&ac, earth, before[before.len() - 1].state, 3.0, 1, |s, _| Controls { roll, yaw: feet(s), ..c });
            let bank: f64 = trace.iter().map(|x| x.state.omega.x * sim::DT).sum();
            println!("stick {roll:+}, pedal {pedal}: {:+.0} degrees in 3 s, slip {:+.1}", bank.to_degrees(), trace[0].telemetry.beta.to_degrees());
            bank.to_degrees()
        })
    };
    let runs = laps::parallel::map_singly(&[(-1.0, false), (1.0, false), (-1.0, true)], |_, &(roll, pedal)| bank(roll, pedal));
    let [left, right, helped] = runs[..] else { unreachable!() };
    assert!(left < -10.0 && right > 2.0 * -left, "{left:.0} degrees to the left, {right:.0} to the right");
    assert!(helped < -45.0, "{helped:.0} degrees with the pedal");
}
