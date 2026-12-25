//! The 737-800 flown: its lift against Boeing's curve, its take-offs and
//! landings against Boeing's field lengths, a recorded go-around, and the
//! systems of a transport.

use flightlab::reference::Reference;
use flightlab::transport::{self, stop_from};
use flightlab::trim::{Problem, Steady};
use flightlab::{Day, FOOT, KNOT, Loop, POUND, Sample, Straight, fly, measure};
use sim::{Aircraft, Controls, State, Telemetry};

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
    let (greatest, at) = transport::greatest_lift(&ac, 1.0);
    println!("greatest lift {greatest:.2} at {at} deg");
    assert!((at - book.table("lift").condition("greatest_deg")).abs() < 2.0);
    for row in book.table("lift").rows() {
        let (alpha, want) = (row.get("alpha_deg"), row.get("of_greatest"));
        let got = transport::lift(&ac, 1.0, alpha) / greatest;
        println!("{alpha} deg: {got:.2}, published {want:.2}");
        // Past the stall the lift falls, but not as far as the curve does.
        assert!(if alpha > at { got < 0.95 } else { (got - want).abs() < 0.05 }, "{alpha} deg: {got} against {want}");
    }
}

/// The go-around that the flight recorder of A6-FDN has: thrust from the
/// approach to the go-around, the flaps from 30 to 15, then the gear.
#[test]
fn goes_around_as_the_flight_recorder_has_it() {
    let (ac, book) = (aircraft(), book());
    let v = |k: &str| book.value("flight", k);
    let ac = ac.loaded(v("weight_kg"), 0.0);
    let (landing, away) = (transport::flap(&ac, "30"), transport::flap(&ac, "15"));
    transport::aloft().earth(|earth| {
        let speed = v("approach_kias") * KNOT;
        let rate = v("approach_ft_min") * FOOT / 60.0;
        let level = Problem::level(350.0, measure::true_airspeed(speed, 350.0, earth));
        let p = Problem { start: Steady { gamma: (rate / speed).asin(), ..level.start }, ..level };
        let start = transport::steady(&ac, earth, p, landing).expect("an approach");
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

/// The autobrake holds the deceleration of its setting whatever the
/// reversers do, and the reversers shorten a stop that has no autobrake.
#[test]
fn the_brakes_the_spoilers_and_the_reversers_stop_it() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let landed = Controls { flaps: transport::flap(&ac, "30"), spoilers_armed: true, ..Controls::held() };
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

#[test]
fn a_stall_flown_is_at_the_speed_of_the_steady_lift() {
    transport::check_stalls(&aircraft(), &["up", "5", "15", "30", "40"]);
}

/// The weights, kg, and the lengths, m, of a table of field lengths.
fn lengths(table: &str) -> Vec<(f64, f64)> {
    book().table(table).rows().map(|r| (r.get("weight_lb") * POUND, r.get("field_ft") * FOOT)).collect()
}

#[test]
fn takes_off_in_the_published_field_lengths() {
    transport::check_take_offs(&aircraft(), &lengths("takeoff"), &["15", "25"], 0.12);
}

#[test]
fn lands_in_the_published_field_lengths() {
    transport::check_landings(&aircraft(), &lengths("landing"), "30", 14.0, 0.12);
}

#[test]
fn climbs_on_one_engine() {
    let heaviest = lengths("takeoff").iter().map(|r| r.0).fold(0.0, f64::max);
    transport::check_climb_on_one_engine(&aircraft().loaded(heaviest, 0.0), "5");
}

/// It cruises at its greatest operating Mach number, and holds the
/// certified ceiling of 41,000 ft (TCDS A16WE).
#[test]
fn cruises_at_its_limits() {
    transport::check_cruise(&aircraft(), &[(35000.0, 0.82, 65000.0), (41000.0, 0.785, 62000.0), (28000.0, 0.81, 65000.0)]);
}

#[test]
fn the_oscillations_die_away() {
    let points = [(1500.0, 0.30, 65000.0), (5000.0, 0.45, 65000.0), (20000.0, 0.65, 65000.0), (35000.0, 0.785, 65000.0), (41000.0, 0.78, 60000.0)];
    transport::check_oscillations(&aircraft(), &points);
}

#[test]
fn it_flies_hands_off() {
    let points = [(1500.0, 150.0, 1.0), (1500.0, 160.0, 0.75), (3000.0, 190.0, 0.125), (3000.0, 250.0, 0.0), (10000.0, 320.0, 0.0), (35000.0, 265.0, 0.0)];
    transport::check_hands_off(&aircraft(), &points);
}

#[test]
fn the_wheel_and_the_column_move_it() {
    transport::check_wheel_and_column(&aircraft(), &[(3000.0, 0.38), (20000.0, 0.65), (35000.0, 0.78)]);
}

#[test]
fn the_speed_brakes_steepen_the_descent() {
    transport::check_speed_brakes(&aircraft());
}

/// The take-off trim of the start against Boeing's table. It is an estimate
/// that a unit of the indicator is one degree of the stabiliser, and that zero
/// is the end that is nose down: the indicator has 17 units, the travel 17.1
/// degrees.
#[test]
fn starts_with_boeings_stabiliser_trim() {
    let (ac, book) = (aircraft(), book());
    // The leading edge of the chord is at station 17.8 (airframe.toml, `[cg]`).
    let percent = 100.0 * (18.60 - 17.8) / ac.chord;
    let table = book.table("stab_trim");
    let at = |column: &str| table.interpolate(|_| true, "weight_kg", ac.mass, column);
    let want = at("at_20") + (at("at_24") - at("at_20")) * (percent - 20.0) / 4.0;
    let tail = ac.strips.iter().flat_map(|s| s.controls.iter().flatten()).find(|c| c.input == sim::aircraft::Input::ElevatorTrim).unwrap();
    let (up, down) = (tail.max.max(-tail.min).to_degrees(), tail.max.min(-tail.min).to_degrees());
    let units = down + ac.takeoff_trim.pitch * up;
    println!("{units:.2} units, Boeing {want:.2} at {:.0} kg and {percent:.1} %", ac.mass);
    assert!((units - want).abs() < 0.1, "{units} units, Boeing {want}");
}
