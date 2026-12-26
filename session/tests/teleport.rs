//! A flight taken to another place by the map (`session::teleport`), in each
//! aircraft.

use input::{Inputs, Keys, Tracking};
use session::airport::{Airport, Site};
use session::autopilot;
use session::flight::{self, Flight};
use session::teleport::{self, CLEAR};
use sim::atmosphere::Weather;
use sim::{Aircraft, Earth, Geodetic, Telemetry};

const KNOT: f64 = 1852.0 / 3600.0;
const AIRCRAFT: [&str; 10] = ["c172sp", "pa28", "pc21", "sr22", "f4u", "bf109", "t38a", "b738", "crj7", "r22"];

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> Site {
    Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap().site("31").unwrap()
}

/// `before` taken to a place, degrees, and there.
fn taken(ac: &Aircraft, earth: &Earth, before: &Flight, [lat, lon]: [f64; 2], highest: Option<f64>) -> Flight {
    let made = teleport::begin(ac, earth, before, lat.to_radians(), lon.to_radians(), highest).solved(ac, earth);
    teleport::arrived(ac, earth, before, made)
}

fn told(ac: &Aircraft, earth: &Earth, flight: &Flight) -> Telemetry {
    sim::telemetry(ac, earth, &flight.state)
}

/// Hands off for some seconds, 60 frames each.
fn flown(ac: &Aircraft, earth: &Earth, flight: &Flight, seconds: usize) -> Flight {
    let (keys, tracking) = (Keys::new(), Tracking::default());
    (0..60 * seconds).fold(*flight, |f, _| flight::tick(ac, earth, &f, &Inputs::new(&keys, &tracking), 1.0 / 60.0))
}

/// In cruise at a height, m, and a speed that suits it.
fn cruising(ac: &Aircraft, earth: &Earth, height: f64) -> Flight {
    let at = Geodetic::from_degrees(37.46, -122.11, height);
    let speed = 1.3 * flight::approach_speed(ac) * (1.0 + height / 25_000.0);
    flight::begin_aloft(ac, earth, at, 2.1, speed).solved(ac, earth)
}

/// How far apart two headings are, degrees.
fn turned(a: f64, b: f64) -> f64 {
    ((a - b).to_degrees() + 540.0).rem_euclid(360.0) - 180.0
}

/// Everywhere: the same heading, airspeed and height, level, and after ten
/// seconds hands off still so.
#[test]
fn each_aircraft_flies_on_in_trim() {
    let wind = Weather { wind: Weather::wind_from(1.0, 15.0 * KNOT), ..Weather::STANDARD };
    laps::parallel::map(&AIRCRAFT, |_, id| {
        let ac = aircraft(id);
        for (place, weather) in [([37.8, -122.4], Weather::STANDARD), ([-16.5, 179.999], wind), ([89.97, 20.0], Weather::STANDARD)] {
            let earth = Earth { weather, ..Earth::SMOOTH };
            for height in [1500.0, 6000.0] {
                if height > 4000.0 && matches!(*id, "c172sp" | "pa28" | "r22") {
                    continue;
                }
                let before = cruising(&ac, &earth, height);
                let was = told(&ac, &earth, &before);
                let now = taken(&ac, &earth, &before, place, None);
                let t = told(&ac, &earth, &now);
                let g = sim::geodesy::from_ecef(now.state.pos);
                let off = (sim::geodesy::to_ecef(Geodetic::from_degrees(place[0], place[1], g.height)) - now.state.pos).length();
                assert!(off < 0.01, "{id}: {off} m off {place:?}");
                assert!((t.altitude - was.altitude).abs() < 1.0, "{id}: {} m, from {}", t.altitude, was.altitude);
                assert!((t.ias / was.ias - 1.0).abs() < 0.02, "{id}: {} m/s, from {}", t.ias, was.ias);
                assert!(turned(t.heading, was.heading).abs() < 1.0, "{id}: {} from {}", t.heading, was.heading);
                let later = told(&ac, &earth, &flown(&ac, &earth, &now, 10));
                println!(
                    "{id} at {place:?}, {height} m: throttle {:.2}, trim {:.2}; in 10 s {:+.1} m, {:+.1} KIAS, bank {:.1}, pitch {:+.1} from {:+.1}",
                    now.controls.throttle, now.controls.trim, later.altitude - t.altitude, (later.ias - t.ias) / KNOT, later.roll.to_degrees(), later.pitch.to_degrees(), t.pitch.to_degrees()
                );
                assert!((later.altitude - t.altitude).abs() < 30.0, "{id}: {:+.1} m in 10 s", later.altitude - t.altitude);
                assert!((later.ias / t.ias - 1.0).abs() < 0.06, "{id}: {:.1} m/s after {:.1}", later.ias, t.ias);
                // Nothing trims the ailerons of the Bf 109 in flight. Its tabs are set for
                // 265 km/h; at 6 km this is 190, with more power.
                let least = if *id == "bf109" { 55.0 } else { 10.0 };
                assert!(later.roll.to_degrees().abs() < least, "{id}: a bank of {:.1} degrees", later.roll.to_degrees());
            }
        }
    });
}

/// Over a mountain ahead, over a tower in a city, and over water.
#[test]
fn it_arrives_clear_of_what_is_there() {
    let ac = aircraft("c172sp");
    let place = [46.0, 7.7];
    // A peak of 4,000 m, 1.5 km ahead of the place, a kilometre wide.
    let before = cruising(&ac, &Earth::SMOOTH, 600.0);
    let heading = autopilot::heading(&before.state);
    let peak = [place[0] + 1500.0 * heading.cos() / 111_000.0, place[1] + 1500.0 * heading.sin() / 77_000.0];
    let mountain = |lat: f64, lon: f64| {
        let (n, e) = ((lat.to_degrees() - peak[0]) * 111_000.0, (lon.to_degrees() - peak[1]) * 77_000.0);
        (4000.0 - n.hypot(e)).max(500.0)
    };
    let earth = Earth { ground: &mountain, ..Earth::SMOOTH };
    let top = teleport::ground(&ac, &before, place[0].to_radians(), place[1].to_radians()).into_iter().flatten().map(|p| mountain(p.lat, p.lon)).fold(0.0, f64::max);
    assert!(top > 3800.0, "the way misses the peak: {top} m");
    let t = told(&ac, &earth, &taken(&ac, &earth, &before, place, None));
    assert!((t.altitude - (top + CLEAR)).abs() < 1.0, "{} m over a top of {top}", t.altitude);

    // A tower of 400 m on level ground.
    let t = told(&ac, &Earth::SMOOTH, &taken(&ac, &Earth::SMOOTH, &before, place, Some(400.0)));
    assert!((t.altitude - (400.0 + CLEAR)).abs() < 1.0, "{} m", t.altitude);
    // Nothing near: the height it had.
    let t = told(&ac, &Earth::SMOOTH, &taken(&ac, &Earth::SMOOTH, &before, place, None));
    assert!((t.altitude - 600.0).abs() < 1.0, "{} m", t.altitude);
}

/// From the runway: a safe height and a speed that carries it.
#[test]
fn from_the_ground_it_arrives_at_a_flying_speed() {
    laps::parallel::map(&AIRCRAFT, |_, id| {
        let ac = aircraft(id);
        let earth = Earth::SMOOTH;
        let parked = Flight::on_runway(&ac, &earth, &site());
        let now = taken(&ac, &earth, &parked, [37.8, -122.4], None);
        let t = told(&ac, &earth, &now);
        assert!((t.height - CLEAR).abs() < 5.0, "{id}: {} m over the ground", t.height);
        assert!(t.ias >= 1.19 * flight::stall_speed(&ac), "{id}: {} m/s", t.ias);
        assert!(!now.parking_brake && now.controls.brake == 0.0);
        let later = told(&ac, &earth, &flown(&ac, &earth, &now, 10));
        assert!((later.height - t.height).abs() < 30.0, "{id}: {:+.1} m in 10 s", later.height - t.height);
    });
}

/// What it keeps and what it does not.
#[test]
fn fuel_damage_and_time_stay() {
    let (ac, earth) = (aircraft("t38a"), Earth::SMOOTH);
    let mut before = flown(&ac, &earth, &cruising(&ac, &earth, 2000.0), 1);
    before.state.used[0] = 300.0;
    before.state.damage.worn[0] = 0.25;
    before.state.time = 1234.0;
    before.controls.shut[1] = true;
    before.controls.gear = 0.0;
    before.state.gear = 0.0;
    before.controls.flaps = 1.0;
    before.state.flap = 1.0;
    before.camera = flight::Camera::Cockpit;
    before.utc = 1.7e9;
    let now = taken(&ac, &earth, &before, [38.0, -122.0], None);
    assert_eq!((now.state.used, now.state.damage.worn, now.state.time), (before.state.used, before.state.damage.worn, 1234.0));
    assert_eq!((now.camera, now.utc, now.controls.shut), (before.camera, before.utc, before.controls.shut));
    assert_eq!((now.controls.gear, now.state.gear, now.controls.flaps, now.state.flap), (1.0, 1.0, 0.0, 0.0));

    // A crash: a whole aircraft, its fuel, and a flying speed.
    before.state.crashed = true;
    let now = taken(&ac, &earth, &before, [38.0, -122.0], None);
    assert_eq!((now.state.used, now.state.damage, now.state.crashed), (Default::default(), Default::default(), false));
    assert!(now.wreck.is_none() && !now.controls.shut[1]);
    assert!(told(&ac, &earth, &now).ias >= 1.19 * flight::stall_speed(&ac));
}

/// The autopilot goes on at the new height and heading, and off stays off.
#[test]
fn the_autopilot_goes_on() {
    laps::parallel::map(&["c172sp", "t38a", "b738"], |_, id| {
        let (ac, earth) = (aircraft(id), Earth::SMOOTH);
        let before = cruising(&ac, &earth, 1000.0);
        assert!(!taken(&ac, &earth, &before, [38.0, -122.0], None).autopilot.engaged);
        let on = autopilot::engage(&ac, &earth, &before.state, &before.controls).unwrap();
        let heading = autopilot::heading(&before.state);
        let throttle = session::autothrottle::toggle(&ac, &earth, &before.autothrottle, &before.state, &before.controls);
        // On its way down to 300 m, and turning: a tower stands there.
        let before = Flight { autopilot: autopilot::Autopilot { heading: Some(heading + 1.0), altitude: Some(300.0), changing: Some(autopilot::Climb::Vs(autopilot::usual_climb(&before.state))), armed: true, levelling: false, ..on }, autothrottle: throttle, ..before };
        let now = taken(&ac, &earth, &before, [38.0, -122.0], Some(1200.0));
        assert!(now.autopilot.engaged && now.autothrottle.engaged(), "{id}");
        let t = told(&ac, &earth, &now);
        let later = told(&ac, &earth, &flown(&ac, &earth, &now, 60));
        assert!((later.altitude - (1200.0 + CLEAR)).abs() < 15.0, "{id}: {} m after a minute", later.altitude);
        assert!(turned(later.heading, heading).abs() < 3.0, "{id}: {} after {heading}", later.heading);
        assert!((later.ias / t.ias - 1.0).abs() < 0.05, "{id}: {} m/s after {}", later.ias, t.ias);
    });
}
