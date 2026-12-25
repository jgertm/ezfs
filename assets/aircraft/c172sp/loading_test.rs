//! The 172S's weight and balance: the loading data in its flight model
//! file against the handbook's worked example, and a different loading
//! flown.

use sim::loading::{Loading, balance, loads};
use sim::{Aircraft, Controls, DT, Earth, Geodetic, State, step, telemetry};

const POUND: f64 = 0.453_592_37;
const INCH: f64 = 0.0254;
const GALLON: f64 = 6.0 * POUND;

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/c172sp/flight.json")
}

fn loading(ac: &Aircraft) -> &Loading {
    ac.description.loading.as_ref().expect("the 172S has loading data")
}

/// Front seats, rear seats, baggage areas 1 and 2 (lb), fuel (gal).
fn stations(front: f64, rear: f64, baggage_1: f64, baggage_2: f64, fuel_gal: f64) -> sim::loading::Loads {
    loads(&[front * POUND, rear * POUND, baggage_1 * POUND, baggage_2 * POUND, 0.5 * fuel_gal * GALLON, 0.5 * fuel_gal * GALLON])
}

#[test]
fn the_handbook_sample_loading_problem() {
    // Information Manual figure 6-5, sheet 1 (page 6-12): basic empty
    // weight 1642 lb (moment 62.6 thousand lb in), 30 gal of fuel (8.6),
    // 340 lb in the front seats (12.6), 340 lb in the rear (24.8): 2502 lb
    // and 108.6 thousand lb in, before the baggage.
    let ac = aircraft();
    let l = loading(&ac);
    let names: Vec<&str> = l.stations.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Pilot and front passenger", "Rear passengers", "Baggage area 1", "Baggage area 2", "Left fuel", "Right fuel"]);
    let datum = ac.description.datum;
    let moment = |b: sim::loading::Balance| b.mass / POUND * b.arm / INCH / 1000.0;
    let b = balance(l, datum, &stations(340.0, 340.0, 0.0, 0.0, 30.0));
    assert!((b.mass / POUND - 2502.0).abs() < 1e-6, "{} lb", b.mass / POUND);
    assert!((moment(b) - 108.6).abs() < 0.1, "{} thousand lb in", moment(b));
    assert!(b.centre.y.abs() < 1e-12, "off the centreline by {} m", b.centre.y);

    // Its 56 lb of baggage are printed at moment 4.6, an arm of 82 in, the
    // forward edge of area 1 (weight_balance.toml says so); in the middle
    // of the area, at 95 in, they add 5.32. That is the ramp weight, 2558
    // lb, over the 2550 lb a takeoff allows.
    let ramp = balance(l, datum, &stations(340.0, 340.0, 56.0, 0.0, 30.0));
    assert!((ramp.mass / POUND - 2558.0).abs() < 1e-6);
    assert!((moment(ramp) - (108.64 + 5.32)).abs() < 0.05, "{}", moment(ramp));
    let (normal, utility) = (&l.envelopes[0], &l.envelopes[1]);
    assert_eq!((normal.name.as_str(), utility.name.as_str()), ("normal", "utility"));
    assert!(!normal.holds(&ramp), "2558 lb is over the takeoff weight");

    // Less the 8 lb of fuel for start, taxi and runup: 2550 lb at FS 44.5,
    // inside the normal category's limits (41.0 to 47.3 in at 2550 lb,
    // type certificate data sheet page 20) and outside the utility's.
    let takeoff = balance(l, datum, &stations(340.0, 340.0, 56.0, 0.0, 30.0 - 8.0 / 6.0));
    assert!((takeoff.mass / POUND - 2550.0).abs() < 1e-6);
    assert!((takeoff.arm / INCH - 44.54).abs() < 0.02, "FS {}", takeoff.arm / INCH);
    assert!(normal.holds(&takeoff) && !utility.holds(&takeoff));

    // The baggage areas' limits: 120 lb in area 1, 50 in area 2, 120 in
    // both together.
    assert!(sim::loading::overloads(l, &stations(340.0, 0.0, 120.0, 0.0, 53.0)).is_empty());
    assert_eq!(sim::loading::overloads(l, &stations(340.0, 0.0, 100.0, 40.0, 53.0)), ["Baggage areas 1 and 2 together"]);
    assert_eq!(sim::loading::overloads(l, &stations(340.0, 0.0, 0.0, 60.0, 53.0)), ["Baggage area 2"]);
}

#[test]
fn the_reference_loading_is_the_aircraft_as_built() {
    let ac = aircraft();
    let reference = loads(&loading(&ac).reference);
    let loaded = ac.load(&reference).unwrap();
    assert!((loaded.mass - ac.mass).abs() < 0.05);
    assert!(loaded.cg.length() < 1e-3, "{}", loaded.cg);
    assert!(loaded.inertia.abs_diff_eq(ac.inertia, 1e-6), "{} against {}", loaded.inertia, ac.inertia);
}

/// Parks `ac`, lets it settle, and says how high its datum (the firewall
/// at WL 0) is above the ground, m, and how it is pitched, rad.
fn settled(ac: &Aircraft) -> (f64, f64) {
    let site = Geodetic::from_degrees(37.4585, -122.1120, 0.0);
    let earth = &Earth::SMOOTH;
    let brakes = Controls { brake: 1.0, ..Controls::default() };
    let start = State::parked(ac, earth, site.lat, site.lon, 0.0);
    let end = (0..(10.0 / DT) as usize).fold(start, |s, _| step(ac, earth, &s, &brakes, DT));
    // A point of the airframe, whatever the loading: the reference
    // loading's centre of gravity, which is between the wheels.
    let point = end.pos - end.att * ac.cg;
    (sim::geodesy::from_ecef(point).height, telemetry(ac, earth, &end).pitch)
}

#[test]
fn a_heavier_loading_sits_lower_and_one_further_aft_sits_tail_down() {
    let ac = aircraft();
    // A pilot alone with half tanks: 1980 lb at FS 39.4.
    let light = ac.load(&stations(170.0, 0.0, 0.0, 0.0, 26.5)).unwrap();
    // Four people and full tanks: 2550 lb further aft.
    let full = ac.load(&stations(340.0, 250.0, 0.0, 0.0, 53.0)).unwrap();
    assert!(light.mass < ac.mass && (full.mass - ac.mass).abs() < 0.5);
    assert!(light.cg.x > full.cg.x, "the light loading's centre is ahead");
    // Lighter inertia in pitch and roll; roll loses the fuel in the wings.
    assert!(light.inertia.x_axis.x < ac.inertia.x_axis.x && light.inertia.y_axis.y < ac.inertia.y_axis.y);
    let ((light_height, light_pitch), (full_height, full_pitch)) = (settled(&light), settled(&full));
    assert!(light_height > full_height + 0.001, "the airframe sits {light_height} m up light and {full_height} m full");
    assert!(full_pitch > light_pitch, "pitch {full_pitch} full, {light_pitch} light");

    // The drawing goes with the airframe: in the reference's axes, the
    // datum is where it was.
    let datum = |a: &Aircraft| a.description.datum + a.cg;
    assert!((datum(&light) - datum(&ac)).length() < 1e-12);
    assert!((datum(&full) - ac.description.datum).length() < 1e-12);
}
