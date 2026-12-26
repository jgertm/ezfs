//! The start on final for a runway (`Flight::in_air`), of each aircraft:
//! clear of the ground on the way, fast enough for its wing to carry it
//! at any height, and in a wind neither slower through the air nor
//! turned in it, and still over the runway's centreline.

use flightlab::measure::stall_flown;
use session::airport::{Airport, Site};
use session::flight::{self, Flight};
use sim::atmosphere::Weather;
use sim::{Aircraft, Earth};

const KNOT: f64 = 1852.0 / 3600.0;
/// Where each is stalled, m: clear of the ground.
const HEIGHT: f64 = 900.0;
/// Each, and the airspeed its stall is entered from, KEAS: about a quarter to a third above
/// that stall.
const AIRCRAFT: [(&str, f64); 9] = [("c172sp", 70.0), ("pa28", 72.0), ("sr22", 90.0), ("pc21", 125.0), ("f4u", 115.0), ("bf109", 115.0), ("t38a", 200.0), ("b738", 200.0), ("crj7", 182.0)];

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> Site {
    Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap().site("31").unwrap()
}

/// Joseph, Oregon (KJSY), runway 33: the ground rises 450 m from the
/// runway's end to 5 km before it.
#[test]
fn the_start_is_above_rising_ground() {
    let (ac, site) = (aircraft("c172sp"), site());
    let end = sim::geodesy::to_ecef(site.on_centreline(-site.length / 2.0));
    let rise = |lat: f64, lon: f64| {
        let away = (sim::geodesy::to_ecef(sim::Geodetic { lat, lon, height: 0.0 }) - end).length();
        450.0 * ((away - 2000.0) / 2000.0).clamp(0.0, 1.0)
    };
    let earth = Earth { ground: &rise, ..Earth::SMOOTH };
    let start = Flight::in_air(&ac, &earth, &site);
    let t = sim::telemetry(&ac, &earth, &start.state);
    assert!(t.height > 100.0, "{:.0} m above the ground", t.height);
    let next = sim::step(&ac, &earth, &start.state, &start.controls, sim::DT);
    assert!(!next.crashed, "crashed at once");
}

/// At 1.2 times the stall flown with the flaps up, or faster, at sea
/// level and at a runway 1,600 m up, as Denver's.
#[test]
fn the_start_is_faster_than_the_stall() {
    laps::parallel::map(&AIRCRAFT, |_, &(id, entry)| {
        let ac = aircraft(id);
        let (_, flown) = stall_flown(&ac, &Earth::SMOOTH, HEIGHT, 0.0, entry * KNOT);
        // At one g (14 CFR 25.103), as the T-38A's nose does not fall.
        let stall = flown.iter().map(|x| x.telemetry.ias / (x.state.load_factor.max(0.1) * x.telemetry.alpha.cos()).sqrt()).fold(f64::MAX, f64::min);
        for ground in [0.0, 1600.0] {
            let up = move |_: f64, _: f64| ground;
            let earth = Earth { ground: &up, ..Earth::SMOOTH };
            let start = Flight::in_air(&ac, &earth, &site());
            let t = sim::telemetry(&ac, &earth, &start.state);
            println!("{id} at {ground} m: {:.0} KEAS, stall {:.0}, {:.0} KTAS", t.ias / KNOT, stall / KNOT, t.tas / KNOT);
            assert!(t.ias > 1.15 * stall, "{id} at {ground} m: {:.0} KEAS, and it stalls at {:.0}", t.ias / KNOT, stall / KNOT);
            assert!(t.ias < 1.8 * stall, "{id} at {ground} m: {:.0} KEAS, and it stalls at {:.0}", t.ias / KNOT, stall / KNOT);
        }
    });
}

/// 20 kt across the runway, and 20 kt behind.
#[test]
fn the_start_is_in_the_wind() {
    let site = site();
    for (id, _) in AIRCRAFT {
        let ac = aircraft(id);
        let calm = sim::telemetry(&ac, &Earth::SMOOTH, &Flight::in_air(&ac, &Earth::SMOOTH, &site).state);
        for from in [90f64, -90.0, 180.0] {
            let wind = Weather::wind_from(site.heading + from.to_radians(), 20.0 * KNOT);
            let earth = Earth { weather: Weather { wind, ..Weather::STANDARD }, ..Earth::SMOOTH };
            let state = Flight::in_air(&ac, &earth, &site).state;
            let t = sim::telemetry(&ac, &earth, &state);
            assert!((t.tas - calm.tas).abs() < 0.1, "{id}, wind {from}: {:.1} m/s, {:.1} in a calm", t.tas, calm.tas);
            assert!((t.beta - calm.beta).abs() < 1e-3, "{id}, wind {from}: {:.1}° of sideslip", t.beta.to_degrees());
            let over = site.frame.conjugate() * state.vel;
            let across = over.y * site.heading.cos() - over.x * site.heading.sin();
            assert!(across.abs() < 0.2, "{id}, wind {from}: {across:.1} m/s off the centreline");

            // A round's start: its true airspeed, its nose where it was put.
            let at = sim::Geodetic { height: 800.0, ..site.on_centreline(0.0) };
            let state = flight::begin_aloft(&ac, &earth, at, site.heading, 120.0).flight.state;
            let t = sim::telemetry(&ac, &earth, &state);
            assert!((t.tas - 120.0).abs() < 0.1 && t.beta.abs() < 1e-3, "{id}, wind {from}, a round: {:.1} m/s, {:.1}° of sideslip", t.tas, t.beta.to_degrees());
            assert!(t.pitch.abs() < 1e-3, "{id}: {:.2}° nose up", t.pitch.to_degrees());
        }
    }
}
