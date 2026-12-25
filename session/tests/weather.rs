//! Flights in the living air (`sim::wind`), through the page's own frame
//! step: a calm is the still air of the flight model's tests to the bit,
//! the same flight repeats to the bit, a parked aircraft stays put, the
//! autopilot and the level trim hold, and a final approach meets the wind
//! falling off towards the ground.

use input::{Command, Keys};
use session::flight::{self, Flight};
use session::pilot::{FRAME, Hand, Seen, Straight, Wanted, World, fly, see, wait};
use sim::atmosphere::{Turbulence, Weather};
use sim::{Aircraft, Earth};

const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;
const AIRCRAFT: [&str; 4] = ["c172sp", "pc21", "f4u", "t38a"];
/// 2026-04-20, 14:00 in Palo Alto.
const AFTERNOON: f64 = 1_776_718_800.0;

fn aircraft(id: &str) -> Aircraft {
    Aircraft::from_json(&std::fs::read_to_string(format!("assets/aircraft/{id}/flight.json")).unwrap()).unwrap()
}

fn site() -> session::airport::Site {
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    airport.site("31").unwrap()
}

/// A plain 5 m above the sea, in a wind of `knots` from `from` degrees
/// off the runway's heading: the living air, or the still model of it.
fn plain(from: f64, knots: f64, living: bool) -> Earth<'static> {
    let wind = Weather::wind_from(site().heading + from.to_radians(), knots * KNOT);
    Earth { ground: &|_, _| 5.0, weather: Weather { wind, ..Weather::STANDARD }, utc: living.then_some(AFTERNOON), ..Earth::SMOOTH }
}

/// The same with the turbulence asked for.
fn rough(earth: Earth<'static>, turbulence: Turbulence) -> Earth<'static> {
    Earth { weather: Weather { turbulence, ..earth.weather }, ..earth }
}

fn exact(flight: &Flight) -> String {
    serde_json::to_string(flight).expect("a flight writes")
}

/// Level at `knots` true airspeed and `feet` along the runway's heading,
/// moving with the wind there.
fn level(ac: &Aircraft, earth: &Earth, feet: f64, knots: f64) -> Flight {
    let t = flightlab::trim::trim(ac, &Earth::SMOOTH, &flightlab::trim::Problem::level(feet * FOOT, knots * KNOT));
    assert!(t.converged, "no level trim at {knots} kt, {feet} ft");
    let state = sim::State { vel: t.state.vel + earth.wind(t.state.pos), ..t.state };
    Flight { state, controls: flightlab::measure::forces(ac, &t), utc: AFTERNOON, ..Flight::in_air(ac, earth, &site()) }
}

/// A flight that uses the air: a parked start, or a cruise with a key.
fn some_flying(ac: &Aircraft, earth: &Earth, start: Flight) -> Flight {
    let site = site();
    let world = World { aircraft: ac, earth, site: &site };
    let keys: Keys = ["KeyA".to_string()].into();
    let flight = wait(&world, start, 5.0);
    let flight = (0..120).fold(flight, |f, _| session::pilot::frame(&world, &f, &keys));
    wait(&world, flight, 5.0)
}

#[test]
fn a_calm_is_the_still_air_to_the_bit() {
    for id in AIRCRAFT {
        let ac = aircraft(id);
        let flown = |living: bool| {
            let earth = plain(0.0, 0.0, living);
            let start = Flight { utc: AFTERNOON, ..Flight::in_air(&ac, &earth, &site()) };
            exact(&some_flying(&ac, &earth, start))
        };
        assert_eq!(flown(true), flown(false), "{id}");
    }
}

#[test]
fn a_flight_repeats_and_resumes_to_the_bit() {
    let ac = aircraft("pc21");
    let earth = plain(40.0, 20.0, true);
    let half = some_flying(&ac, &earth, level(&ac, &earth, 1500.0, 180.0));
    let resumed: Flight = serde_json::from_str(&exact(&half)).unwrap();
    let again = some_flying(&ac, &earth, level(&ac, &earth, 1500.0, 180.0));
    assert_eq!(exact(&again), exact(&half));
    assert_eq!(exact(&some_flying(&ac, &earth, resumed)), exact(&some_flying(&ac, &earth, half)));
}

#[test]
fn a_parked_aircraft_stays_put_in_a_normal_wind() {
    let site = site();
    let failures = laps::parallel::map(&AIRCRAFT, |_, id| {
        let ac = aircraft(id);
        let stands = |from: f64| {
            let earth = plain(from, 15.0, true);
            let world = World { aircraft: &ac, earth: &earth, site: &site };
            let start = Flight { utc: AFTERNOON, ..Flight::on_runway(&ac, &earth, &site) };
            let (end, most) = (0..(20.0 / FRAME) as usize).fold((start, 0f64), |(flight, most), _| {
                let flight = session::pilot::frame(&world, &flight, &Keys::new());
                (flight, most.max(flight.state.att.angle_between(start.state.att).to_degrees()))
            });
            let moved = (end.state.pos - start.state.pos).length();
            // It rocks on its springs by less than the eye sees.
            (moved >= 0.02 || most >= 0.5).then(|| format!("{id}, {from}°: moved {moved} m, turned {most}°"))
        };
        [0.0, 90.0, 200.0].into_iter().filter_map(stands).collect::<Vec<_>>()
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_autopilot_and_the_level_trim_hold_in_rough_air() {
    let site = site();
    let cases = [("c172sp", 3000.0, 100.0), ("pc21", 3000.0, 200.0), ("f4u", 3000.0, 200.0), ("t38a", 3000.0, 350.0)];
    let failures = laps::parallel::map(&cases, |_, &(id, feet, knots)| {
        let ac = aircraft(id);
        let windy = plain(60.0, 25.0, true);
        let start = level(&ac, &windy, feet, knots);
        // Two minutes on the autopilot: the furthest from the height it
        // was engaged at, ft, and from level wings, degrees. The pilot
        // holds the speed with the throttle.
        let held = |turbulence: Turbulence| {
            let earth = rough(windy, turbulence);
            let world = World { aircraft: &ac, earth: &earth, site: &site };
            let began = see(&world, &start).telemetry;
            // By as much as the aircraft asks: 0.02 a knot at 100 kt.
            let (from, throttle) = (began.altitude, start.controls.throttle);
            let on = flight::apply(&ac, &earth, &site, &start, Command::ToggleAutopilot);
            let (end, off, bank) = (0..(120.0 / FRAME) as usize).fold((on, 0f64, 0f64), |(f, off, bank), _| {
                let f = session::pilot::frame(&world, &f, &Keys::new());
                let t = see(&world, &f).telemetry;
                let throttle = (throttle + 200.0 / began.ias.powi(2) * (began.ias - t.ias)).clamp(0.0, 1.0);
                let f = Flight { controls: sim::Controls { throttle, ..f.controls }, ..f };
                (f, off.max((t.altitude - from).abs() / FOOT), bank.max(t.roll.to_degrees().abs()))
            });
            (end.autopilot.engaged, off, bank)
        };
        // The trim is the one the same wind would want everywhere.
        let trimmed = |earth: &Earth| {
            let world = World { aircraft: &ac, earth, site: &site };
            wait(&world, flight::apply(&ac, earth, &site, &start, Command::LevelTrim), 1.0).controls.trim
        };
        let (usual, moderate) = (held(Turbulence::Auto), held(Turbulence::Moderate));
        let trims = (trimmed(&windy), trimmed(&windy.steady(start.state.pos)));
        println!("{id}: {usual:.1?}, moderate {moderate:.1?}, trims {trims:?}");
        let good = usual.0 && usual.1 < 100.0 && usual.2 < 10.0 && moderate.0 && moderate.1 < 300.0 && moderate.2 < 20.0 && (trims.0 - trims.1).abs() < 1e-3;
        (!good).then(|| format!("{id}: {usual:.1?}, moderate {moderate:.1?}, trims {trims:?}"))
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The standard deviation of the load factor of a rigid aircraft that a
/// turbulence of von Kármán's lifts and drops, g for each m/s of gust: the
/// power-spectral method of Press and Mazelsky (NACA Report 1172, 1954),
/// with the lift that grows as Sears's function has it (Liepmann's
/// 1/(1+2πk) for its square) and Helmbold's lift slope of the wing, at a
/// Mach number by Prandtl and Glauert's rule.
fn shaken(ac: &Aircraft, air: sim::atmosphere::Air, speed: f64, length: f64) -> f64 {
    use std::f64::consts::PI;
    let aspect = ac.wing_span * ac.wing_span / ac.wing_area;
    let mach = speed / air.speed_of_sound;
    let slope = 2.0 * PI * aspect / (2.0 + (4.0 + aspect * aspect * (1.0 - mach * mach)).sqrt());
    // How fast the aircraft follows the gust, 1/s.
    let rate = air.density * speed * ac.wing_area * slope / (2.0 * ac.mass);
    let steps = 2000;
    let sum: f64 = (0..steps)
        .map(|i| {
            // Ω from 1e-5 to 10 rad/m, in even steps of its logarithm.
            let number = 1e-5 * 1e6f64.powf((i as f64 + 0.5) / steps as f64);
            let x = (1.339 * length * number).powi(2);
            let spectrum = length / PI * (1.0 + 8.0 / 3.0 * x) / (1.0 + x).powf(11.0 / 6.0);
            let omega = number * speed;
            let left = omega * omega / (omega * omega + rate * rate) / (1.0 + PI * number * ac.chord);
            spectrum * left * number * 1e6f64.ln() / steps as f64
        })
        .sum();
    rate / 9.80665 * sum.sqrt()
}

#[test]
fn turbulence_shakes_an_aircraft_as_hard_as_the_theory_has_it() {
    let cases = [("c172sp", 105.0), ("pc21", 200.0), ("f4u", 200.0), ("t38a", 350.0)];
    let failures = laps::parallel::map(&cases, |_, &(id, knots)| {
        let ac = aircraft(id);
        // Above 2000 ft the eddies are 2500 ft long all ways.
        let earth = rough(plain(0.0, 0.0, true), Turbulence::Moderate);
        // Free to rise and sink and in no other way, as the theory has it:
        // eight flights of half a minute, each from when the first gust
        // is over.
        let start = level(&ac, &earth, 3500.0, knots);
        let up = start.state.pos.normalize();
        let across = start.state.vel - up * up.dot(start.state.vel);
        let steps = |seconds: f64| (seconds / sim::DT) as usize;
        let flown = |time: usize| -> Vec<f64> {
            let mut s = start.state;
            let loads = (0..steps(33.0)).map(|i| {
                let utc = AFTERNOON + 3600.0 * time as f64 + i as f64 * sim::DT;
                let next = sim::step(&ac, &Earth { utc: Some(utc), ..earth }, &s, &start.controls, sim::DT);
                s = sim::State { att: start.state.att, omega: start.state.omega, vel: across + up * up.dot(next.vel), ..next };
                s.load_factor
            });
            loads.skip(steps(3.0)).collect()
        };
        let loads: Vec<f64> = (0..8).flat_map(flown).collect();
        let mean = loads.iter().sum::<f64>() / loads.len() as f64;
        let got = (loads.iter().map(|n| (n - mean).powi(2)).sum::<f64>() / loads.len() as f64).sqrt();
        let gust = sim::gusts::mil::Severity::Moderate.aloft(3500.0 * FOOT);
        let theory = gust * shaken(&ac, earth.weather.air(3500.0 * FOOT), knots * KNOT, 2500.0 * FOOT);
        println!("{id}: {got:.3} g, theory {theory:.3} g");
        // The theory's is the wing's alone. The tail and the fuselage lift
        // too, most of all the T-38A's, whose tail is a third of its wing.
        (!(1.0..1.45).contains(&(got / theory))).then(|| format!("{id}: {got:.3} g, theory {theory:.3} g"))
    });
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The gusts' standard deviation over a stretch of 40 km, m/s.
fn roughness(earth: &Earth, feet: f64) -> f64 {
    let n = 1500;
    let sum: f64 = (0..n)
        .map(|i| {
            let place = sim::Geodetic::from_degrees(37.4, -121.9 + 0.45 * i as f64 / n as f64, feet * FOOT);
            let local = sim::geodesy::local(sim::geodesy::to_ecef(place));
            let air = sim::wind::at(earth, &Default::default(), 0.0, &local, 0.0);
            let mean = earth.wind(sim::geodesy::to_ecef(place));
            (air.velocity - mean).length_squared() / 3.0
        })
        .sum();
    (sum / n as f64).sqrt()
}

#[test]
fn it_is_rough_in_and_under_cumulus_and_smooth_above_and_at_dawn() {
    clouds::tables::install(&std::fs::read(std::env::var("CLOUD_NOISE").unwrap()).unwrap()).unwrap();
    let mut earth = plain(0.0, 5.0, true);
    earth.weather.clouds.layers = clouds::Clouds::parse_layers("SCT040CU/090").unwrap();
    let (under, inside, above) = (roughness(&earth, 2000.0), roughness(&earth, 6000.0), roughness(&earth, 9500.0));
    println!("under {under:.2}, inside {inside:.2}, above {above:.2} m/s");
    // A third or so of the way through the layer is in cloud.
    assert!((0.7..1.6).contains(&under) && (0.4..1.6).contains(&inside) && above < 0.05, "{under}, {inside}, {above}");
    // 07:00 in Palo Alto, half an hour after sunrise, and no cloud.
    let dawn = Earth { utc: Some(AFTERNOON - 7.0 * 3600.0), ..plain(0.0, 5.0, true) };
    assert!(roughness(&dawn, 1500.0) < 0.1, "{} m/s at dawn", roughness(&dawn, 1500.0));
    assert!(roughness(&plain(0.0, 5.0, true), 1500.0) > 0.5);
}

/// What the air does under a field of cumulus, 40 km across: it rises
/// where a cloud stands and sinks elsewhere, as much in all.
#[test]
fn it_rises_under_each_cumulus_and_sinks_between() {
    clouds::tables::install(&std::fs::read(std::env::var("CLOUD_NOISE").unwrap()).unwrap()).unwrap();
    for text in ["SCT040CU/090", "BKN040CU/090", "FEW040CU/070"] {
        let layers = clouds::Clouds::parse_layers(text).unwrap();
        // How fast it rises 3000 ft up, and whether a cloud is overhead.
        let there = |i: usize, j: usize| {
            let mut earth = plain(0.0, 5.0, true);
            earth.weather.clouds.layers = layers;
            let place = |feet: f64| {
                let g = sim::Geodetic::from_degrees(37.2 + 0.36 * i as f64 / 120.0, -122.2 + 0.45 * j as f64 / 120.0, feet * FOOT);
                sim::geodesy::local(sim::geodesy::to_ecef(g))
            };
            (sim::wind::Slow::at(&earth, &place(3000.0)).lift, sim::wind::Slow::at(&earth, &place(4300.0)).cloud > 0.5)
        };
        let all: Vec<(f64, bool)> = laps::parallel::map(&(0..120).collect::<Vec<_>>(), |_, &i| (0..120).map(|j| there(i, j)).collect::<Vec<_>>()).into_iter().flatten().collect();
        let mean = |x: &mut dyn Iterator<Item = f64>| { let v: Vec<f64> = x.collect(); (v.iter().sum::<f64>() / v.len() as f64, v.len()) };
        let whole = mean(&mut all.iter().map(|a| a.0)).0;
        let (up, risen) = mean(&mut all.iter().map(|a| a.0).filter(|&w| w > 0.0));
        let most = all.iter().map(|a| a.0).fold(0.0, f64::max);
        let clear = all.iter().filter(|a| a.0 > 0.3 && !a.1).count();
        println!("{text}: {whole:.2} m/s in all, {up:.2} rising over {:.2} of it, {most:.2} at most, {clear} without a cloud", risen as f64 / all.len() as f64);
        assert!(whole.abs() < 0.1, "{text}: {whole} m/s in all");
        // A glider sinks at about 0.7 m/s, so it climbs here.
        assert!((1.0..5.0).contains(&most), "{text}: {most} m/s at most");
        assert!((clear as f64) < 0.1 * risen as f64, "{text}: {clear} of {risen} thermals without a cloud");
    }
}

/// A 172 down a 3° final at 65 kt with 15 kt from 60° off the runway, to
/// the wheels on the ground. The wind across it at 100 m is 1.4 times the
/// reported one and further round, and on the ground 0.6 of it.
#[test]
fn a_final_approach_meets_the_wind_falling_off() {
    let (ac, site) = (aircraft("c172sp"), site());
    let earth = plain(60.0, 15.0, true);
    let world = World { aircraft: &ac, earth: &earth, site: &site };
    let start = level(&ac, &earth, 340.0, 68.0);
    let runway = site.heading;
    let wind = |seen: &Seen| {
        let local = sim::geodesy::local(seen.state.pos);
        let w = local.frame.conjugate() * earth.wind(seen.state.pos);
        let (sin, cos) = runway.sin_cos();
        // Against the runway and across it, from the right.
        (-(w.x * cos + w.y * sin), w.x * sin - w.y * cos)
    };
    let high = wind(&see(&world, &start));
    let flight = fly(
        &world,
        start,
        (Hand::on(&start.controls), Straight::from(&start, runway)),
        120.0,
        "a final approach",
        |(hand, straight), seen| {
            let t = &seen.telemetry;
            let flare = t.height < 5.0;
            // Down at 3° over the ground, and the nose up at the bottom.
            let sink = -0.052 * seen.state.vel.length();
            let pitch = if flare { 0.09 } else { t.pitch + 0.02 * (sink - t.vertical_speed) };
            let (hand, stick) = hand.hold(seen, pitch.clamp(-0.12, 0.12));
            let (straight, roll, yaw) = straight.hold(seen);
            let throttle = if flare { 0.0 } else { (0.35 + 0.06 * (65.0 * KNOT - t.ias)).clamp(0.0, 1.0) };
            ((hand, straight), Wanted { pitch: stick, roll, yaw, throttle, brake: false })
        },
        |seen| seen.telemetry.on_ground,
    )
    .unwrap();
    let low = wind(&see(&world, &flight));
    assert!((1.3..1.6).contains(&(high.1 / (15.0 * KNOT * 60f64.to_radians().sin()))), "{high:?} at 100 m");
    assert!((0.35..0.45).contains(&(low.1 / high.1)), "{low:?} on the ground, {high:?} at 100 m");
    let t = see(&world, &flight).telemetry;
    assert!(!flight.state.crashed && t.ias > 40.0 * KNOT, "touched down at {} kt", t.ias / KNOT);
}

/// A stop from a landing roll under a deep sheet, which rains everywhere
/// alike, is longer than on a dry runway, and the more so the faster. A
/// light aircraft's landing distance is 15 % longer (UK Reg (EU) 965/2012,
/// GM1 CAT.POL.A.435): of the 1335 ft from 50 ft in the 172S's handbook,
/// 200 ft on a roll of 575, 1.35 times.
#[test]
fn a_wet_runway_takes_more_stopping() {
    clouds::tables::install(&std::fs::read(std::env::var("CLOUD_NOISE").unwrap()).unwrap()).unwrap();
    let site = site();
    let stop = |id: &str, knots: f64, clouds: &str| {
        let ac = aircraft(id);
        let mut earth = plain(0.0, 0.0, true);
        earth.weather.clouds.layers = clouds::Clouds::parse_layers(clouds).unwrap();
        let world = World { aircraft: &ac, earth: &earth, site: &site };
        let still = Flight { utc: AFTERNOON, ..Flight::on_runway(&ac, &earth, &site) };
        let ahead = sim::geodesy::local(still.state.pos).frame * glam::DVec3::new(site.heading.cos(), site.heading.sin(), 0.0);
        let rolling = Flight { state: sim::State { vel: ahead * knots * KNOT, ..still.state }, ..still };
        let end = wait(&world, rolling, 90.0);
        assert!(!end.state.crashed && end.state.vel.length() < 0.1, "{id}: still at {} m/s", end.state.vel.length());
        end.state.pos.distance(still.state.pos)
    };
    let longer = |id: &str, knots: f64| {
        let (dry, shallow, wet) = (stop(id, knots, ""), stop(id, knots, "OVC030ST/050"), stop(id, knots, "OVC030ST/130"));
        println!("{id} from {knots} kt: {dry:.0} m dry, {wet:.0} m wet");
        assert_eq!(dry, shallow, "{id}: a sheet too thin to rain");
        wet / dry
    };
    let (slow, fast) = (longer("c172sp", 55.0), longer("t38a", 120.0));
    assert!((1.2..1.5).contains(&slow) && (1.4..2.2).contains(&fast) && fast > slow, "{slow} {fast}");
}
