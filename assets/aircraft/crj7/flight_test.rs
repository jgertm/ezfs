//! The CRJ-700 flown: its take-offs and landings against Bombardier's field
//! lengths, and the systems of a transport.

use flightlab::reference::Reference;
use flightlab::transport::{self, stop_from};
use flightlab::{Day, FOOT, POUND};
use sim::{Aircraft, Controls};

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/crj7/flight.json")
}

fn book() -> Reference {
    Reference::load("assets/aircraft/crj7/reference")
}

#[test]
fn has_the_published_dimensions() {
    let (ac, book) = (aircraft(), book());
    let is = |got: f64, want: f64, tolerance: f64| assert!((got - want).abs() < tolerance, "{got} against {want}");
    let area: f64 = ac.strips.iter().filter(|s| s.main).map(|s| s.area).sum();
    is(area / ac.wing_area, 1.0, 0.03);
    let wheel = |name: &str| ac.contacts.iter().find(|c| c.name == name).unwrap().pos;
    is(wheel("right main").y - wheel("left main").y, book.value("crj7", "tread_m"), 0.01);
    is(wheel("nose").x - wheel("left main").x, book.value("crj7", "wheelbase_m"), 0.01);
}

#[test]
fn a_stall_flown_is_at_the_speed_of_the_steady_lift() {
    transport::check_stalls(&aircraft(), &["up", "8", "20", "30", "45"]);
}

#[test]
fn takes_off_in_the_published_field_lengths() {
    let rows: Vec<_> = book().table("takeoff").rows().map(|r| (r.get("weight_lb") * POUND, r.get("field_ft") * FOOT)).collect();
    transport::check_take_offs(&aircraft(), &rows, &["20"], 0.12);
}

#[test]
fn lands_in_the_published_field_lengths() {
    let rows: Vec<_> = book().table("landing").rows().map(|r| (r.get("weight_kg"), r.get("field_m"))).collect();
    transport::check_landings(&aircraft(), &rows, "45", 12.0, 0.12);
}

#[test]
fn climbs_on_one_engine() {
    transport::check_climb_on_one_engine(&aircraft().loaded(book().value("crj7", "takeoff_kg"), 0.0), "8");
}

/// It cruises near its design Mach number, and holds the certified ceiling of 41,000 ft.
#[test]
fn cruises_at_its_limits() {
    transport::check_cruise(&aircraft(), &[(33000.0, 0.82, 30000.0), (41000.0, 0.77, 26500.0), (27000.0, 0.80, 30000.0)]);
}

#[test]
fn the_oscillations_die_away() {
    let points = [(1500.0, 0.30, 30000.0), (5000.0, 0.45, 30000.0), (20000.0, 0.65, 30000.0), (35000.0, 0.78, 30000.0), (41000.0, 0.77, 26500.0)];
    transport::check_oscillations(&aircraft(), &points);
}

#[test]
fn it_flies_hands_off() {
    let points = [(1500.0, 145.0, 1.0), (1500.0, 160.0, 0.6667), (3000.0, 180.0, 0.1778), (3000.0, 250.0, 0.0), (10000.0, 310.0, 0.0), (35000.0, 255.0, 0.0)];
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

/// It has no autobrake. The spoilers and the reversers each shorten a stop.
#[test]
fn the_brakes_the_spoilers_and_the_reversers_stop_it() {
    let ac = aircraft();
    assert!(ac.description.autobrake.is_empty());
    Day::STANDARD.earth(|earth| {
        let landed = Controls { flaps: 1.0, spoilers_armed: true, ..Controls::held() };
        let stop = |c: Controls| stop_from(&ac, earth, 130.0, c).0;
        let light = Controls { brake: 0.3, ..landed };
        let (idle, reversed) = (stop(light), stop(Controls { reverse: 1.0, ..light }));
        let hard = Controls { brake: 1.0, ..landed };
        let (up, down) = (stop(hard), stop(Controls { spoilers_armed: false, ..hard }));
        println!("light brakes: {idle:.0} m, with reverse {reversed:.0} m; hard: {up:.0} m, with the spoilers down {down:.0} m");
        assert!(reversed < 0.85 * idle && up < 0.93 * down);
    });
}
