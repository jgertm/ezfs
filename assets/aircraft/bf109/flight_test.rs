use flightlab::reference::Reference;
use flightlab::trim::{Problem, trim};
use flightlab::{Day, Straight, fly, load};
use sim::{Aircraft, Controls, State, Telemetry};

const DEGREE: f64 = std::f64::consts::PI / 180.0;
const KMH: f64 = 1.0 / 3.6;

fn aircraft() -> Aircraft {
    load("assets/aircraft/bf109/flight.json")
}

/// From the runway's heading, north, to the right.
fn swing(t: &Telemetry) -> f64 {
    (t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// A take-off at full power with the flaps at 20 degrees. The tail stays on the ground up to `hold`,
/// m/s, because the tail wheel helps the rudder against the swing. The most that the nose leaves the
/// runway's heading on the run, rad, and the run, m; and the aircraft after a minute.
fn takeoff(ac: &Aircraft, hold: f64) -> (f64, f64, State, Telemetry) {
    Day::STANDARD.earth(|earth| {
        let site = flightlab::site();
        let parked = State { flap: ac.takeoff_flaps, ..State::parked(ac, earth, site.lat, site.lon, 0.0) };
        let mut straight = Straight::new(&Controls::default(), 0.0);
        let mut hand = flightlab::Loop::new(12.0, 8.0, -3.0, (-1.0, 1.0));
        let mut gear = 0.0;
        let (_, trace) = fly(ac, earth, parked, 60.0, 5, |s, t| {
            if !t.on_ground && t.height > 20.0 && t.vertical_speed > 2.0 {
                gear = 1.0;
            }
            let attitude = if t.ias < 145.0 * KMH { 4.0 } else { 12.0 } * DEGREE;
            let pitch = if t.ias < hold { 0.5 } else { hand.output(attitude - t.pitch, s.omega.y) };
            let (roll, yaw) = if t.on_ground {
                let lead = 0.8 * (1.0 - t.ias / (150.0 * KMH)).max(0.0);
                ((-15.0 * t.roll - 3.0 * s.omega.x).clamp(-1.0, 1.0), (lead - 6.0 * swing(t) - 6.0 * s.omega.z).clamp(-1.0, 1.0))
            } else {
                straight.fly(s, t)
            };
            Controls { throttle: (0.2 + 0.25 * s.time).min(1.0), pitch, roll, yaw, gear, flaps: ac.takeoff_flaps, ..Controls::held() }
        });
        let off = trace.iter().position(|x| !x.telemetry.on_ground).unwrap_or(trace.len() - 1);
        let most = trace[..off].iter().map(|x| swing(&x.telemetry).abs()).fold(0.0, f64::max);
        let last = trace.last().unwrap();
        (most, flightlab::ground_track(&trace[0].state, &trace[off].state, 0.0).0, last.state.clone(), last.telemetry)
    })
}

#[test]
fn takes_off_raises_the_gear_and_climbs() {
    let (most, run, end, t) = takeoff(&aircraft(), 80.0 * KMH);
    println!("swing {:.1} degrees, run {run:.0} m; after 60 s: {:.0} m, {:+.1} m/s, {:.0} km/h", most / DEGREE, t.altitude, t.vertical_speed, t.ias / KMH);
    assert!(!end.crashed);
    assert_eq!(end.gear, 1.0, "the gear is up");
    assert!(most < 8.0 * DEGREE, "it swings {:.0} degrees", most / DEGREE);
    assert!(t.altitude > 250.0, "only climbed to {} m", t.altitude);
}

/// The full rudder alone does not hold the propeller at a low speed.
#[test]
fn a_tail_that_comes_up_too_soon_lets_it_swing() {
    let (most, ..) = takeoff(&aircraft(), 45.0 * KMH);
    println!("swing {:.1} degrees with the tail up at once", most / DEGREE);
    assert!(most > 15.0 * DEGREE, "it swings {:.0} degrees", most / DEGREE);
}

/// The gauges: 1.30 ata at full throttle up to about 5 km and less above it, and the pitch clock at the time
/// of the handbook's economical flight, 9:20 at 1 km (page 18). `HOUR` is that of the panel in airframe.toml.
#[test]
fn the_engine_gauges_agree_with_the_handbook() {
    const HOUR: f64 = 7.6;
    let ac = aircraft();
    let seen = |p: Problem| {
        Day::STANDARD.earth(|earth| {
            let flight = trim(&ac, earth, &p);
            assert!(flight.converged, "{} m", p.altitude);
            let drive = sim::telemetry::drive(&ac, earth, &flight.state, &flight.controls).unwrap();
            println!("{} m: {:.2} ata, blades {:.3} rad", p.altitude, drive.manifold / 98066.5, drive.blades);
            (drive.manifold / 98066.5, 12.0 - HOUR * drive.blades)
        })
    };
    let full = |height: f64| seen(Problem::at_throttle(height, 300.0 * KMH, 1.0)).0;
    assert!((full(3000.0) - 1.30).abs() < 0.01);
    assert!((full(5000.0) - 1.30).abs() < 0.06);
    assert!(full(7000.0) < 1.05);
    let book = Reference::load("assets/aircraft/bf109/reference");
    let (_, clock) = seen(Problem::level(1000.0, book.value("cruise", "speed_kmh") * KMH));
    assert!((clock - 9.33).abs() < 0.3, "the clock is at {clock:.2}");
}

#[test]
fn matches_the_reference_dimensions_and_power() {
    let ac = aircraft();
    let book = Reference::load("assets/aircraft/bf109/reference");
    assert!((ac.wing_span - book.value("bf109", "span_m")).abs() < 0.001);
    assert!((ac.wing_area - book.value("bf109", "wing_area_m2")).abs() < 0.001);
    let propeller_rpm = book.value("engine", "rpm") / book.value("engine", "gear_ratio");
    assert!((ac.rotor.governor.unwrap().rpm - propeller_rpm).abs() < 0.1);
    assert!((ac.engine.unwrap().rated_power() - book.value("engine", "power_ps") * 735.49875).abs() < 100.0);
    let limits = |key| book.value("limits", key) * KMH;
    let s = ac.structure.as_ref().unwrap();
    assert!((s.never_exceed - limits("dive_kmh")).abs() < 0.1);
    assert!((s.gear.unwrap() - limits("gear_kmh")).abs() < 0.1);
}
