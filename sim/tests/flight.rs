//! Scripted flights through the whole simulation, over an earth with no
//! terrain, in the Cessna 172S: the things that must hold for any
//! aircraft anywhere. What is particular to the 172 is tested beside its
//! files, in assets/aircraft/c172sp/.

use flightlab::trim::{Problem, trim};
use flightlab::{Sample, Straight, fly, ground_track};
use glam::DVec3;
use sim::geodesy;
use sim::{Aircraft, Controls, Earth, Geodetic, State, Telemetry, rates, telemetry};

/// Sea level on the ellipsoid, and nothing but sea.
const EARTH: Earth = Earth::SMOOTH;

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/c172sp/flight.json")
}

/// Palo Alto, and somewhere in the other two hemispheres.
fn palo_alto() -> Geodetic {
    Geodetic::from_degrees(37.4585, -122.1120, 0.0)
}

fn sydney() -> Geodetic {
    Geodetic::from_degrees(-33.9461, 151.1772, 0.0)
}

fn parked(ac: &Aircraft, site: Geodetic, heading: f64) -> State {
    State::parked(ac, &EARTH, site.lat, site.lon, heading)
}

fn airborne(site: Geodetic, altitude: f64, speed: f64, heading: f64) -> State {
    State::at(Geodetic { height: altitude, ..site }, heading, speed)
}

/// The samples of a flight one second apart.
fn each_second(trace: &[Sample]) -> impl Iterator<Item = &Sample> {
    trace.iter().step_by(250)
}

fn turned(from: f64, to: f64) -> f64 {
    (to - from + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

#[test]
fn parked_aircraft_stays_put() {
    let ac = aircraft();
    let start = parked(&ac, palo_alto(), 2.0);
    let brakes = Controls { brake: 1.0, ..Controls::default() };
    let (end, _) = fly(&ac, &EARTH, start, 20.0, 1, |_, _| brakes);
    let t = telemetry(&ac, &EARTH, &end);

    assert!(!end.crashed);
    assert!(t.on_ground);
    let (along, across) = ground_track(&start, &end, 2.0);
    assert!(along.hypot(across) < 0.05, "drifted {along} {across}");
    assert!(end.vel.length() < 0.01, "still moving at {}", end.vel);
    assert!((t.heading - 2.0).abs() < 0.001, "heading {}", t.heading);
    let stance = telemetry(&ac, &EARTH, &start).pitch;
    assert!((t.pitch - stance).abs() < 0.01, "sits at pitch {}, put down at {stance}", t.pitch);
    assert!(t.roll.abs() < 0.01, "sits at roll {}", t.roll);
    assert!((0.5..1.5).contains(&t.height), "sits {} m up", t.height);
    // The engine idles.
    assert!((500.0..900.0).contains(&t.rpm), "idles at {} rev/min", t.rpm);
}

#[test]
fn altitude_is_measured_from_sea_level() {
    let ac = aircraft();
    // Sea level 30 m below the ellipsoid, as around San Francisco, and a
    // plateau 500 m above the sea.
    let sea_level = |_: f64, _: f64| -30.0;
    let ground = |_: f64, _: f64| 470.0;
    let earth = Earth { ground: &ground, sea_level: &sea_level, weather: sim::atmosphere::Weather::STANDARD, obstacles: &[] };
    let site = palo_alto();
    let start = State::parked(&ac, &earth, site.lat, site.lon, 1.0);
    let (end, _) = fly(&ac, &earth, start, 10.0, 1, |_, _| Controls { brake: 1.0, ..Controls::default() });
    let t = telemetry(&ac, &earth, &end);

    assert!(t.on_ground && !end.crashed);
    assert!((0.5..1.5).contains(&t.height), "{} m above the ground", t.height);
    assert!((500.5..501.5).contains(&t.altitude), "{} m above sea level", t.altitude);
    let above_ellipsoid = geodesy::from_ecef(end.pos).height;
    assert!((470.5..471.5).contains(&above_ellipsoid), "{above_ellipsoid} m above the ellipsoid");

    // The air thins with altitude above the sea, not above the ellipsoid.
    let cruise = State::at(Geodetic { height: 2970.0, ..site }, 0.0, 50.0);
    let t = telemetry(&ac, &earth, &cruise);
    assert!((t.altitude - 3000.0).abs() < 1e-6);
    let expected = 50.0 * (sim::atmosphere::density(3000.0) / sim::atmosphere::SEA_LEVEL_DENSITY).sqrt();
    // Calibrated airspeed is 0.03 m/s more than equivalent airspeed here.
    assert!((t.ias - expected).abs() < 0.05, "indicated {} m/s", t.ias);
}

#[test]
fn the_wind_carries_the_aircraft_and_not_its_airspeed() {
    // The same flight twice, the second in a 10 m/s wind from the north,
    // the way it flies: the aircraft starts with its airspeed the same and
    // its speed over the ground 10 m/s less, and through the air it flies
    // the same, with no pilot.
    let ac = aircraft();
    let site = palo_alto();
    let calm = EARTH;
    let windy = Earth {
        weather: sim::atmosphere::Weather {
            wind: sim::atmosphere::Weather::wind_from(0.0, 10.0),
            ..sim::atmosphere::Weather::STANDARD
        },
        ..EARTH
    };
    let cruise = |_: &State, _: &Telemetry| Controls { throttle: 0.7, ..Controls::default() };
    let (still, _) = fly(&ac, &calm, airborne(site, 1000.0, 50.0, 0.0), 30.0, 1, cruise);
    let (blown, _) = fly(&ac, &windy, airborne(site, 1000.0, 40.0, 0.0), 30.0, 1, cruise);
    let (a, b) = (telemetry(&ac, &calm, &still), telemetry(&ac, &windy, &blown));
    assert!(!still.crashed && !blown.crashed);
    assert!((a.ias - b.ias).abs() < 0.05, "indicated {} in calm air, {} in the wind", a.ias, b.ias);
    assert!((a.altitude - b.altitude).abs() < 1.0, "{} m against {} m", a.altitude, b.altitude);
    // Left to itself it turns, the same way in both; the wind carries the
    // second along with it, 10 m/s to the south.
    let ned = |s: &State| sim::geodesy::local(s.pos).frame.conjugate() * s.vel;
    let carried = ned(&still) - ned(&blown);
    assert!((carried - DVec3::new(10.0, 0.0, 0.0)).length() < 0.1, "carried at {carried} m/s");
    // 30 s at 10 m/s: 300 m south.
    let (along, across) = ground_track(&still, &blown, 0.0);
    assert!((along + 300.0).abs() < 5.0 && across.abs() < 5.0, "{along} m along, {across} m across");

    // Parked facing into the wind, the airspeed indicator reads the wind.
    let parked = parked(&ac, site, 0.0);
    let t = telemetry(&ac, &windy, &parked);
    assert!((t.tas - 10.0).abs() < 1e-6 && t.ground_speed < 1e-9, "{} m/s through the air", t.tas);
}

#[test]
fn brakes_hold_against_full_power() {
    let ac = aircraft();
    let held = Controls { brake: 1.0, throttle: 1.0, ..Controls::default() };
    let start = parked(&ac, palo_alto(), 5.0);
    let (end, _) = fly(&ac, &EARTH, start, 15.0, 1, |_, _| held);
    assert!(!end.crashed);
    let (along, across) = ground_track(&start, &end, 5.0);
    assert!(along.hypot(across) < 1.0, "moved {along} {across}");
    // Nor does the propeller's wash on the fin swing it round.
    let heading = telemetry(&ac, &EARTH, &end).heading;
    assert!(turned(5.0, heading).abs() < 0.05, "turned to {heading}");
}

#[test]
fn takes_off_and_climbs() {
    let ac = aircraft();
    for (site, heading) in [(palo_alto(), 5.55), (sydney(), 1.0), (palo_alto(), 0.0)] {
        // Full power, the nose up at 28 m/s, then eight degrees nose up,
        // steering along the runway with the feet and then with bank.
        let mut straight = Straight::new(&Controls::default(), heading);
        let pilot = |s: &State, t: &Telemetry| {
            let pitch = if t.ias < 28.0 {
                0.0
            } else {
                let target = if t.on_ground { 6f64 } else { 8f64 }.to_radians();
                (4.0 * (target - t.pitch) - 1.5 * s.omega.y).clamp(-1.0, 1.0)
            };
            let (roll, yaw) = straight.fly(s, t);
            let (roll, yaw) = if t.on_ground {
                (0.0, (3.0 * turned(t.heading, heading) - 1.5 * s.omega.z).clamp(-1.0, 1.0))
            } else {
                (roll, yaw)
            };
            Controls { throttle: 1.0, pitch, roll, yaw, ..Controls::held() }
        };
        let start = parked(&ac, site, heading);
        let (end, trace) = fly(&ac, &EARTH, start, 90.0, 1, pilot);

        assert!(!end.crashed);
        let liftoff = each_second(&trace).position(|x| !x.telemetry.on_ground).expect("never left the ground");
        assert!(liftoff < 30, "took {liftoff} s to lift off");
        let t = telemetry(&ac, &EARTH, &end);
        assert!(t.altitude > 150.0, "only climbed to {} m", t.altitude);
        let (along, across) = ground_track(&start, &end, heading);
        assert!(along > 2000.0, "only covered {along} m");
        assert!(across.abs() < 60.0, "wandered {across} m off the centreline");
        assert!(t.vertical_speed > 2.0, "climbing at {} m/s", t.vertical_speed);
        assert!((30.0..50.0).contains(&t.ias), "climb speed {} m/s", t.ias);
    }
}

#[test]
fn trimmed_and_let_go_it_returns_to_its_speed() {
    let ac = aircraft();
    let cruise = trim(&ac, &EARTH, &Problem::level(1000.0, 50.0));
    assert!(cruise.converged);
    // Ten percent fast, then the stick let go: the pilot only keeps the
    // wings level. The trimmed speed comes back, through a few slow
    // swings of speed against height (the phugoid).
    let start = State { vel: cruise.state.vel * 1.1, ..cruise.state };
    let mut straight = Straight::new(&cruise.controls, 0.0);
    let (end, trace) = fly(&ac, &EARTH, start, 300.0, 1, |s, t| {
        let (roll, yaw) = straight.fly(s, t);
        Controls { roll, yaw, ..cruise.controls }
    });

    assert!(!end.crashed);
    let trimmed = telemetry(&ac, &EARTH, &cruise.state).ias;
    for x in each_second(&trace) {
        let t = &x.telemetry;
        assert!((trimmed - 7.0..trimmed + 7.0).contains(&t.ias), "airspeed {} m/s at {} s", t.ias, x.state.time);
        assert!(t.roll.abs() < 0.1 && !t.stalled);
    }
    let t = telemetry(&ac, &EARTH, &end);
    assert!((t.ias - trimmed).abs() < 1.0, "settled at {} m/s, trimmed at {trimmed}", t.ias);
    assert!((t.altitude - 1000.0).abs() < 150.0, "ended at {} m", t.altitude);
    assert!(t.vertical_speed.abs() < 0.5, "still changing height at {} m/s", t.vertical_speed);
}

#[test]
fn the_g_meter_reads_one_standing_and_in_level_flight() {
    let ac = aircraft();
    // Standing on its wheels: the ground holds it against gravity, which
    // at Palo Alto is 9.7996 m/s^2 against the standard 9.80665.
    let start = parked(&ac, palo_alto(), 2.0);
    let brakes = Controls { brake: 1.0, ..Controls::default() };
    let (stood, _) = fly(&ac, &EARTH, start, 20.0, 1, |_, _| brakes);
    let standing = rates(&ac, &EARTH, &stood, &brakes).load_factor();
    assert!((0.99..1.005).contains(&standing), "{standing} g standing");

    // Trimmed and level: the wing carries the weight. Along the
    // airframe's up that is the weight times the cosine of its pitch.
    let cruise = trim(&ac, &EARTH, &Problem::level(1000.0, 50.0));
    assert!(cruise.converged);
    let pitch = telemetry(&ac, &EARTH, &cruise.state).pitch;
    let level = rates(&ac, &EARTH, &cruise.state, &cruise.controls).load_factor();
    assert!((level - pitch.cos()).abs() < 0.01, "{level} g level at pitch {pitch}");

    // The stick held back for a second: more than one. Forward: less.
    let after = |stick: f64| {
        let held = Controls { pitch: cruise.controls.pitch + stick, ..cruise.controls };
        let (end, _) = fly(&ac, &EARTH, cruise.state, 1.0, 1, |_, _| held);
        rates(&ac, &EARTH, &end, &held).load_factor()
    };
    let (pulled, pushed) = (after(0.3), after(-0.3));
    assert!(pulled > 1.3, "{pulled} g pulled");
    assert!(pushed < 0.7, "{pushed} g pushed");
}

#[test]
fn holds_a_heading_over_a_long_leg() {
    let ac = aircraft();
    let cruise = trim(&ac, &EARTH, &Problem::level(1000.0, 50.0));
    // A pilot keeping the wings level and steering due north for ten
    // minutes, hands off the stick in pitch.
    let mut straight = Straight::new(&cruise.controls, 0.0);
    let (end, trace) = fly(&ac, &EARTH, cruise.state, 600.0, 1, |s, t| {
        let (roll, yaw) = straight.fly(s, t);
        Controls { roll, yaw, ..cruise.controls }
    });
    let t = telemetry(&ac, &EARTH, &end);

    assert!(!end.crashed);
    let site = flightlab::site();
    let north = (t.lat - site.lat) * geodesy::meridian_radius(t.lat);
    let east = (t.lon - site.lon) * geodesy::normal_radius(t.lat) * t.lat.cos();
    assert!((28_000.0..32_000.0).contains(&north), "flew {north} m north");
    // Half a degree over the leg: the pilot holds a heading, not a track.
    assert!(east.abs() < 300.0, "drifted {east} m east");
    // The earth curves away by some 70 m over this leg; level flight
    // follows it instead of climbing away along the tangent.
    for x in each_second(&trace).skip(60) {
        assert!(x.telemetry.vertical_speed.abs() < 1.0, "vertical speed {}", x.telemetry.vertical_speed);
    }
    assert!((t.altitude - 1000.0).abs() < 60.0, "ended at {} m", t.altitude);
}

#[test]
fn flying_east_is_lighter_than_flying_west() {
    // The Eotvos effect, which is the vertical part of the Coriolis
    // acceleration: at a ground speed V the upward acceleration differs
    // by 4 W V cos(latitude) between the two.
    let ac = aircraft();
    let site = palo_alto();
    let up = |heading: f64| {
        let s = airborne(site, 1000.0, 60.0, heading);
        let r = rates(&ac, &EARTH, &s, &Controls::default());
        -(geodesy::local(s.pos).frame.conjugate() * r.acceleration).z
    };
    let expected = 4.0 * geodesy::gravity::ROTATION_RATE * 60.0 * site.lat.cos();
    let (east, west) = (up(std::f64::consts::FRAC_PI_2), up(-std::f64::consts::FRAC_PI_2));
    assert!((east - west - expected).abs() < 1e-6, "{} against {expected}", east - west);
}

#[test]
fn hard_landing_crashes() {
    let ac = aircraft();
    let level = airborne(palo_alto(), 20.0, 30.0, 0.0);
    let start = State { vel: level.att * DVec3::new(30.0, 0.0, 12.0), ..level };
    let (end, _) = fly(&ac, &EARTH, start, 10.0, 1, |_, _| Controls::default());
    assert!(end.crashed);
}

#[test]
fn state_survives_a_snapshot() {
    let ac = aircraft();
    let (mid, _) = fly(&ac, &EARTH, airborne(palo_alto(), 800.0, 50.0, 1.0), 5.0, 1, |_, _| Controls::default());
    let restored: State = serde_json::from_str(&serde_json::to_string(&mid).unwrap()).unwrap();
    assert_eq!(mid, restored);
}

#[test]
fn the_step_is_deterministic() {
    let ac = aircraft();
    let c = Controls { throttle: 0.7, pitch: 0.1, roll: -0.2, ..Controls::default() };
    let run = || fly(&ac, &EARTH, airborne(palo_alto(), 800.0, 50.0, 1.0), 20.0, 1, |_, _| c).0;
    assert_eq!(run(), run());
}

#[test]
fn the_controls_travel_to_where_a_sudden_input_sends_them() {
    // A gamepad's stick thrown over, held, and let go: the surfaces go
    // there and back over many frames of the picture, parked and flying.
    for name in ["c172sp", "f4u", "pc21"] {
        let ac = flightlab::load(&format!("assets/aircraft/{name}/flight.json"));
        let site = palo_alto();
        for (place, start) in [("parked", parked(&ac, site, 0.0)), ("flying", airborne(site, 1000.0, 65.0, 0.0))] {
            let hands_off = Controls { brake: 1.0, ..Controls::default() };
            let (rest, _) = fly(&ac, &EARTH, start, 1.0, 1, |_, _| hands_off);
            let thrown = Controls { pitch: 0.5, roll: 1.0, yaw: 1.0, ..hands_off };
            let (over, there) = fly(&ac, &EARTH, rest, 1.0, 1, |_, _| thrown);
            let (_, back) = fly(&ac, &EARTH, over, 1.0, 1, |_, _| hands_off);
            // At speed a foot's force may hold less than full rudder.
            assert!(over.aileron > 0.98 && over.rudder < -0.3, "{name} {place}: aileron {}, rudder {}", over.aileron, over.rudder);

            let travel = ac.pitch_travel.1 - ac.pitch_travel.0;
            let surfaces: [(&str, fn(&State) -> f64, f64); 3] =
                [("aileron", |s| s.aileron, 1.0), ("rudder", |s| s.rudder, 1.0), ("elevator", |s| s.elevator, travel / 2.0)];
            for (surface, at, scale) in surfaces {
                for (way, trace) in [("there", &there), ("back", &back)] {
                    let most = trace.windows(2).map(|w| (at(&w[1].state) - at(&w[0].state)).abs() / scale).fold(0.0, f64::max);
                    // A step is 4 ms: at most 2 % of the travel to a stop.
                    assert!(most < 0.02, "{name} {place}: the {surface} jumps {most:.3} of its travel in a step, {way}");
                }
            }
            let taken = there.iter().position(|x| x.state.aileron > 0.98).unwrap() as f64 / 250.0;
            println!("{name} {place}: full aileron in {taken:.2} s");
            assert!((0.2..0.7).contains(&taken), "{name} {place}: full aileron in {taken} s");
        }
    }
}
