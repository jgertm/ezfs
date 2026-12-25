//! The Corsair's control forces and roll rates against the flight tests
//! of NACA RM A7C05 (reference/handling.toml). The pilot's force is 60
//! lbf in pitch (`sim::controls`) and 45 lbf in roll (flight.toml), so
//! these forces set how much the aircraft does with the stick at its stop.

use flightlab::lateral::{breakdown, untrimmed};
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

/// What a degree of the elevator's trim tab is worth at the stick, in one
/// and the same steady flight.
#[test]
fn the_elevator_tab_against_flight() {
    let (book, ac) = (reference(), aircraft());
    Day::STANDARD.earth(|earth| {
        for row in book.table("elevator_tab").rows() {
            let v = row.get("mph") * MPH;
            let level = Problem::level(0.0, v);
            let t = trim(&ac, earth, &level);
            let force = |tab: f64| {
                let p = Problem { stick_free: false, tab, start: sim_start(&t), ..level };
                let held = trim(&ac, earth, &p);
                assert!(held.converged);
                held.state.stick.x / POUND_FORCE
            };
            // The tab goes down 20 degrees with the trim at its nose-up end.
            let degrees = 0.06 * 20.0;
            // Inches of mercury at 32 F.
            let pressure = 0.5 * sim::atmosphere::SEA_LEVEL_DENSITY * v * v / 3386.39;
            let effect = (force(0.02) - force(0.08)) / degrees / pressure;
            println!("{} mph: {effect:.2} lb/in Hg/deg, flight {}", row.get("mph"), row.get("effect"));
            assert!((effect / row.get("effect") - 1.0).abs() < 0.15, "{effect}");
        }
    });
}

/// A trim to start another from, with the stick at rest.
fn sim_start(t: &flightlab::trim::Trimmed) -> flightlab::trim::Steady {
    flightlab::trim::Steady { pitch: 0.0, ..t.steady }
}

/// A tenth of a percent of the pitch trim, a step of the cockpit's
/// (`input::trim::STEP`), at the rate the trim has at that speed: less
/// than the 50 ft/min a pilot holds level to, up to near the top speed.
#[test]
fn a_step_of_pitch_trim_moves_a_fast_cruise_by_less_than_50_fpm() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        for (feet, knots) in [(0.0, 280.0), (10_000.0, 300.0)] {
            let p = Problem::level(feet * FOOT, knots * flightlab::KNOT);
            let t = trim(&ac, earth, &p);
            assert!(t.converged);
            let rate = ac.controls.pitch.trim_rate(sim::aero::air_at(&ac, earth, &t.state, &sim::geodesy::local(t.state.pos)).qbar);
            // Ten steps at once: the trim does not solve for the least of moves.
            let (climb, _) = measure::per_trim_step(&ac, earth, &p, &t, 0.01);
            let fpm = 0.1 * rate * climb / flightlab::FEET_PER_MINUTE;
            println!("{feet} ft, {knots} kt: one step {fpm:+.0} fpm, {:+.0} at the full rate", fpm / rate);
            assert!(fpm.abs() < 50.0, "{fpm} fpm");
        }
    });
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

/// The rudder that full power needs, and the ailerons' part: the
/// slipstream turns about as much out of the wing and tailplane as the
/// torque puts in (`sim::propulsion::WING_SWIRL`).
#[test]
fn the_rudder_for_full_power_against_flight() {
    let (book, ac) = (reference(), aircraft());
    let table = book.table("rudder");
    let ac = ac.loaded(table.condition("weight_lb") * POUND, 0.0);
    // Without a supercharger the model has the power of the test, 1750 hp
    // at 8000 ft, at 4500 ft (README.md, limits).
    let height = 4500.0 * FOOT;
    let points: Vec<[f64; 2]> = table.rows().map(|r| [r.get("mph"), r.get("rudder_deg")]).collect();
    let flown = laps::parallel::map_singly(&points, |_, &[mph, _]| {
        Day::STANDARD.earth(|earth| {
            let p = Problem::at_throttle(height, true_airspeed(mph * MPH, height, earth), 1.0);
            let t = trim(&ac, earth, &p);
            assert!(t.converged, "{mph} mph");
            let (s, c) = untrimmed(&ac, earth, &p, &t);
            let m = breakdown(&ac, earth, &s, &c);
            let inputs = sim::rates(&ac, earth, &t.state, &t.controls).evaluation.inputs;
            let rudder = -inputs[sim::aircraft::Input::Rudder as usize] * ac.rudder_travel.to_degrees();
            (rudder, -m.swirl.x / m.torque.x)
        })
    });
    for ([mph, book], (rudder, recovered)) in points.iter().zip(&flown) {
        println!("{mph} mph: rudder {rudder:+.1} degrees, flight {book:+.1}; {recovered:.2} of the torque recovered");
    }
    for ([mph, book], (rudder, recovered)) in points.iter().zip(&flown) {
        // Slow, a degree of rudder is a small part of what is there.
        let tolerance = if *mph < 120.0 { 4.0 } else { 2.0 };
        assert!((rudder - book).abs() < tolerance, "{rudder:.1} degrees at {mph} mph, {book:.1} in flight");
        assert!((0.7..1.1).contains(recovered), "{recovered:.2} of the torque recovered at {mph} mph");
    }
    let squares: f64 = points.iter().zip(&flown).map(|(p, (rudder, _))| (rudder - p[1]).powi(2)).sum();
    let rms = (squares / points.len() as f64).sqrt();
    assert!(rms < 2.0, "{rms:.1} degrees rms from flight");
}

/// The ailerons that hold the wings level at full power with the flaps and
/// the gear down. The model needs more to the right than the aircraft did.
#[test]
fn the_ailerons_for_full_power_against_flight() {
    let (book, ac) = (reference(), aircraft());
    let table = book.table("wave_off");
    let ac = ac.loaded(table.condition("weight_lb") * POUND, 0.0);
    // The height at which the model has the power of the test: see the rudder's.
    let height = 4500.0 * FOOT;
    let points: Vec<[f64; 2]> = table.rows().map(|r| [r.get("mph"), r.get("aileron_deg")]).collect();
    let flown = laps::parallel::map_singly(&points, |_, &[mph, _]| {
        Day::STANDARD.earth(|earth| {
            let t = trim(&ac, earth, &climbing(1.0, height, true_airspeed(mph * MPH, height, earth)));
            assert!(t.converged, "{mph} mph");
            let inputs = sim::rates(&ac, earth, &t.state, &t.controls).evaluation.inputs;
            2.0 * inputs[sim::aircraft::Input::Aileron as usize] * ac.aileron_travel.to_degrees()
        })
    });
    for ([mph, book], total) in points.iter().zip(&flown) {
        println!("{mph} mph: ailerons {total:+.1} degrees in all, flight {book:+.1}");
        assert!((total - book).abs() < 7.5, "{total:.1} degrees at {mph} mph, {book:.1} in flight");
    }
}

/// A steady climb at full power, the flaps at `flap` and the gear down.
fn climbing(flap: f64, height: f64, speed: f64) -> Problem {
    let p = Problem::at_throttle(height, speed, 1.0);
    let start = flightlab::trim::Steady { alpha: 0.12, gamma: 0.3, ..p.start };
    Problem { flap, start, ..p }
}

/// The handbook's tabs for the take-off balance the propeller near the
/// lift-off: the forces that hold the wings level and the heading, and the
/// bank that develops hands off, at full power in the setting of the start.
#[test]
fn the_takeoff_tabs_balance_near_the_lift_off() {
    let ac = aircraft();
    let tabs = &ac.takeoff_trim;
    let speeds = [80.0, 90.0, 100.0, 110.0, 120.0];
    let flown = laps::parallel::map_singly(&speeds, |_, knots| {
        Day::STANDARD.earth(|earth| {
            // Clear of the ground, where the engine has its take-off power.
            let p = Problem { roll_trim: tabs.roll.unwrap(), yaw_trim: tabs.yaw.unwrap(), ..climbing(ac.takeoff_flaps, 300.0, knots * flightlab::KNOT) };
            let t = trim(&ac, earth, &p);
            assert!(t.converged, "{knots} kt");
            let c = measure::forces(&ac, &t);
            let pounds = |axis, force: f64| force * ac.controls.strength(axis) / POUND_FORCE;
            let after = |c: Controls| fly(&ac, earth, t.state, 1.0, 1, |_, _| c).0.omega.x.to_degrees();
            (pounds(Axis::Roll, c.roll), pounds(Axis::Yaw, c.yaw), after(Controls { roll: 0.0, ..c }), after(Controls { roll: 0.0, yaw: 0.0, ..c }))
        })
    });
    for (knots, (stick, pedals, held, free)) in speeds.iter().zip(&flown) {
        println!("{knots} kt: stick {stick:+.1} lbf, pedals {pedals:+.0} lbf; after 1 s {held:+.1} deg/s with the stick free, {free:+.1} with the pedals free too");
    }
    let (stick, pedals, held, free) = flown[0];
    assert!(stick.abs() < 0.5 && pedals.abs() < 15.0, "stick {stick} lbf, pedals {pedals} lbf");
    assert!(held.abs() < 2.0 && free.abs() < 2.0, "it rolls at {held} and {free} deg/s");
}
