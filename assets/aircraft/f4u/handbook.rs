//! AN 01-45HA-1 and the Navy's military-power sheet, at their respective
//! gross weights and the model's reference CG. See reference/performance.toml.
use flightlab::fitting::Check;
use flightlab::measure;
use flightlab::reference::Reference;
use flightlab::trim::{Problem, Trimmed, trim};
use flightlab::{Day, FEET_PER_MINUTE, FOOT, KNOT};
use sim::{Controls, State, Telemetry};

const LB: f64 = 0.45359237;
const HP: f64 = 745.7;

/// The trim in which the propeller takes `watts` from the engine, by
/// bisection on the throttle.
fn at_power(ac: &sim::Aircraft, earth: &sim::Earth, watts: f64, fly: impl Fn(f64) -> Problem) -> Option<Trimmed> {
    let (mut low, mut high) = (0.4, 1.0);
    let mut best = None;
    for _ in 0..12 {
        let throttle = 0.5 * (low + high);
        let t = trim(ac, earth, &fly(throttle));
        if !t.converged {
            return None;
        }
        if shaft_power(ac, earth, &t) < watts { low = throttle } else { high = throttle }
        best = Some(t);
    }
    best
}

/// The propeller shaft's power, W.
fn shaft_power(ac: &sim::Aircraft, earth: &sim::Earth, t: &Trimmed) -> f64 {
    sim::dynamics::rates(ac, earth, &t.state, &t.controls).evaluation.rotor.torque * t.steady.engine_speed
}

/// The trim at the speed where `excess` falls through zero, by bisection
/// about `guess`. A trim that solves for the speed can stop at a much slower
/// speed, with the engine almost stalled. A trim at a given speed cannot.
fn at_speed(guess: f64, fly: impl Fn(f64) -> Trimmed, excess: impl Fn(&Trimmed) -> f64) -> Option<Trimmed> {
    let (mut low, mut high) = (0.75 * guess, 1.25 * guess);
    let mut best = None;
    for _ in 0..12 {
        let speed = 0.5 * (low + high);
        let t = fly(speed);
        // No trim: more than the engine has, at a speed too high for it.
        if t.converged && excess(&t) > 0.0 { low = speed } else { high = speed }
        best = Some(t);
    }
    best.filter(|t| t.converged)
}

pub fn checks(r: &Reference) -> Vec<Check> {
    let mut checks = Vec::new();
    let mass = r.value("stall", "weight_lb") * LB;
    let calibrated = |flaps: f64, kias: f64| {
        r.table("airspeed_calibration")
            .interpolate(|row| row.get("flaps_deg") == flaps, "kias", kias, "kcas")
    };
    // Treat calibrated knots as equivalent at low speed. Hold the nearest
    // clean correction below 90 KIAS and interpolate the landing column.
    for (angle, key, fit) in [
        (0, "clean_kias", true),
        (20, "flaps20_kias", false),
        (30, "flaps30_kias", false),
        (50, "flaps50_kias", true),
    ] {
        let indicated = r.value("stall", key);
        let speed = if angle == 0 {
            indicated + calibrated(0.0, 90.0) - 90.0
        } else {
            calibrated(50.0, indicated)
        };
        checks.push(Check::new(
            format!("idle stall, {angle} deg flap"),
            "KCAS",
            speed,
            0.05 * speed,
            fit,
            move |ac, _| {
                let ac = ac.loaded(mass, 0.0);
                let h = 3000.0 * FOOT;
                Day {
                    elevation: h - 1000.0,
                    ..Day::STANDARD
                }
                .earth(|earth| Some(measure::stall_flown(&ac, earth, h, angle as f64 / 50.0, 1.3 * speed * KNOT).0 / KNOT))
            },
        ));
    }

    let mass = r.value("military", "weight_lb") * LB;
    let sea = Day {
        elevation: -1000.0,
        ..Day::STANDARD
    };
    let speed = r.value("military", "level_mph") * 0.44704;
    checks.push(Check::new(
        "military level, SL",
        "KTAS",
        speed / KNOT,
        0.04 * speed / KNOT,
        true,
        move |ac, flown| {
            let ac = ac.loaded(mass, 0.0);
            sea.earth(|earth| {
                let t = at_speed(speed, |v| trim(&ac, earth, &Problem::at_throttle(0.0, v, 1.0)), |t| t.steady.gamma)?;
                let value = if flown {
                    measure::fly_on(&ac, earth, &t, 20.0).true_airspeed
                } else {
                    t.steady.speed
                };
                Some(value / KNOT)
            })
        },
    ));
    let climb = r.value("military", "climb_fpm");
    let vy = calibrated(0.0, r.value("climb", "best_kias"));
    checks.push(Check::new(
        "military climb, SL",
        "ft/min",
        climb,
        0.10 * climb,
        true,
        move |ac, flown| {
            let ac = ac.loaded(mass, 0.0);
            sea.earth(|earth| {
                let t = measure::climb(&ac, earth, 0.0, vy * KNOT, 1.0, 0.0);
                if !t.converged {
                    return None;
                }
                let value = if flown {
                    measure::fly_on(&ac, earth, &t, 20.0).rate_of_climb
                } else {
                    measure::rate_of_climb(&t)
                };
                Some(value / FEET_PER_MINUTE)
            })
        },
    ));

    // Normal power: a lower engine speed and a part throttle.
    let mass = r.value("normal", "weight_lb") * LB;
    let watts = r.value("normal", "power_hp") * HP;
    let rpm = r.value("normal", "rpm") / r.value("engine", "gear_ratio");
    let governed = move |ac: &sim::Aircraft| {
        let mut ac = ac.loaded(mass, 0.0);
        ac.rotor.governor.as_mut().expect("a governor").rpm = rpm;
        ac
    };
    let speed = r.value("normal", "level_mph") * 0.44704;
    checks.push(Check::new("normal level, SL", "KTAS", speed / KNOT, 0.04 * speed / KNOT, true, move |ac, flown| {
        let ac = governed(ac);
        sea.earth(|earth| {
            let t = at_speed(speed, |v| trim(&ac, earth, &Problem::level(0.0, v)), |t| watts - shaft_power(&ac, earth, t))?;
            let v = if flown { measure::fly_on(&ac, earth, &t, 20.0).true_airspeed } else { t.steady.speed };
            Some(v / KNOT)
        })
    }));
    let climb = r.value("normal", "climb_fpm");
    checks.push(Check::new("normal climb, SL", "ft/min", climb, 0.10 * climb, true, move |ac, flown| {
        let ac = governed(ac);
        sea.earth(|earth| {
            let t = at_power(&ac, earth, watts, |throttle| Problem::at_throttle(0.0, vy * KNOT, throttle))?;
            let rate = if flown { measure::fly_on(&ac, earth, &t, 20.0).rate_of_climb } else { measure::rate_of_climb(&t) };
            Some(rate / FEET_PER_MINUTE)
        })
    }));

    // Military power with height, where the supercharger's gears are.
    let mass = r.value("military", "weight_lb") * LB;
    for row in r.table("altitude").rows() {
        let (feet, mph, fpm) = (row.get("altitude_ft"), row.get("level_mph"), row.get("climb_fpm"));
        let (h, speed) = (feet * FOOT, mph * 0.44704);
        checks.push(Check::new(format!("military level, {feet:.0} ft"), "KTAS", speed / KNOT, 0.05 * speed / KNOT, feet == 15700.0 || feet == 23900.0, move |ac, _| {
            let ac = ac.loaded(mass, 0.0);
            sea.earth(|earth| Some(at_speed(speed, |v| trim(&ac, earth, &Problem::at_throttle(h, v, 1.0)), |t| t.steady.gamma)?.steady.speed / KNOT))
        }));
        checks.push(Check::new(format!("military climb, {feet:.0} ft"), "ft/min", fpm, 0.20 * fpm, feet == 15700.0 || feet == 23900.0, move |ac, _| {
            sea.earth(|earth| Some(best_climb(&ac.loaded(mass, 0.0), earth, h)? / FEET_PER_MINUTE))
        }));
    }
    for (feet, key) in [(10000.0, "to_10000_ft_min"), (20000.0, "to_20000_ft_min")] {
        let minutes = r.value("military_climb", key);
        checks.push(Check::new(format!("military climb to {feet:.0} ft"), "min", minutes, 0.10 * minutes, false, move |ac, _| {
            let ac = ac.loaded(mass, 0.0);
            sea.earth(|earth| {
                let steps = (feet / 2000.0) as usize;
                let rates: Option<Vec<f64>> = (0..steps).map(|i| best_climb(&ac, earth, (i as f64 + 0.5) * 2000.0 * FOOT)).collect();
                Some(rates?.iter().map(|r| 2000.0 * FOOT / r).sum::<f64>() / 60.0)
            })
        }));
    }
    let ceiling = r.value("military_climb", "service_ceiling_ft");
    checks.push(Check::new("service ceiling, military power", "ft", ceiling, 0.12 * ceiling, false, move |ac, _| {
        let ac = ac.loaded(mass, 0.0);
        sea.earth(|earth| {
            let (mut low, mut high) = (25000.0, 45000.0);
            for _ in 0..7 {
                let h = 0.5 * (low + high);
                if best_climb(&ac, earth, h * FOOT).is_some_and(|r| r > 100.0 * FEET_PER_MINUTE) { low = h } else { high = h }
            }
            Some(low)
        })
    }));

    // The shortest run, with full flaps, in each wind and in the trial.
    let calibrated_full = calibrated(50.0, r.value("minimum_run", "liftoff_kias"));
    let tab = r.value("minimum_run", "rudder_tab_deg");
    let mass = r.table("deck_takeoff").condition("weight_lb") * LB;
    let deck = r.table("deck_takeoff").rows().into_iter().map(|row| (row.get("wind_kt"), row.get("run_ft"), mass));
    let trial = [(0.0, r.value("trial_takeoff", "run_ft"), r.value("trial_takeoff", "weight_lb") * LB)];
    for (name, (wind, run, mass)) in deck.map(|d| ("take-off run", d)).chain(trial.map(|t| ("trial take-off run", t))) {
        checks.push(Check::new(format!("{name}, {wind:.0} kt wind"), "ft", run, 0.15 * run, false, move |ac, _| {
            Some(takeoff(&ac.loaded(mass, 0.0), Day::STANDARD, wind * KNOT, 1.0, calibrated_full * KNOT, tab)?.0 / FOOT)
        }));
    }
    let speed = r.value("trial_takeoff", "liftoff_mph") * 0.44704 / KNOT;
    checks.push(Check::new("take-off speed", "KTAS", speed, 0.05 * speed, false, move |ac, _| {
        Some(takeoff(&ac.loaded(trial[0].2, 0.0), Day::STANDARD, 0.0, 1.0, calibrated_full * KNOT, tab)?.1 / KNOT)
    }));
    for row in r.table("takeoff").rows() {
        let (lb, feet, run) = (row.get("weight_lb"), row.get("altitude_ft"), row.get("run_ft"));
        let day = Day::at_temperature(feet, 0.0);
        // The speed over the ground at lift-off with no wind, and that in the air of this day.
        let density = sim::atmosphere::air(day.elevation, day.temperature_offset).density / sim::atmosphere::air(0.0, 0.0).density;
        let speed = 45.0 * KNOT / (1.0 - (row.get("run_45_kt_ft") / run).sqrt()) * density.sqrt();
        checks.push(Check::new(format!("take-off run, 30 deg flap, {lb:.0} lb, {feet:.0} ft"), "ft", run, 0.15 * run, false, move |ac, _| {
            Some(takeoff(&ac.loaded(lb * LB, 0.0), day, 0.0, 0.6, speed, tab)?.0 / FOOT)
        }));
    }

    // The most range: miles to the gallon. The simulation has no propeller
    // lever, so its engine turns twice as fast as the Navy's in this cruise.
    let far = r.value("range", "miles") / r.value("range", "us_gal");
    let speed = r.value("range", "mph") * 0.44704;
    checks.push(Check::new("range in the slowest cruise", "mi/US gal", far, 0.35 * far, false, move |ac, _| {
        let ac = ac.loaded(mass, 0.0);
        sea.earth(|earth| {
            let t = trim(&ac, earth, &Problem::level(1500.0 * FOOT, speed));
            let flow = sim::telemetry::powerplant(&ac, earth, &t.state, &t.controls).fuel_flow;
            t.converged.then(|| speed / 1609.344 / (flow / (6.0 * LB)))
        })
    }));

    // Fuel at a power and an engine speed, near sea level.
    for row in r.table("fuel_flow").rows() {
        let (hp, crank, gallons) = (row.get("power_hp"), row.get("rpm"), row.get("us_gal_per_hour"));
        let speed = sim::propulsion::rad_per_s(crank / r.value("engine", "gear_ratio"));
        checks.push(Check::new(format!("fuel flow, {hp:.0} hp"), "US gal/h", gallons, 0.10 * gallons, false, move |ac, _| {
            let Some(sim::propulsion::Engine::Piston(engine)) = ac.engine else { return None };
            let air = sim::atmosphere::air(0.0, 0.0);
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..30 {
                let t = 0.5 * (low + high);
                if engine.torque(t, speed, &air, 0.0, true) * speed < hp * HP { low = t } else { high = t }
            }
            Some(engine.fuel_flow(high, speed, &air, 0.0) * 3600.0 / (6.0 * LB))
        }));
    }
    checks
}

/// The best steady climb at full throttle at a height, m/s, about the
/// handbook's speed of climb.
fn best_climb(ac: &sim::Aircraft, earth: &sim::Earth, h: f64) -> Option<f64> {
    [110.0, 125.0, 140.0, 155.0]
        .into_iter()
        .map(|kt| measure::climb(ac, earth, h, kt * KNOT, 1.0, 0.0))
        .filter(|t| t.converged)
        .map(|t| measure::rate_of_climb(&t))
        .max_by(f64::total_cmp)
}

/// The attitude in which the tail rides on the run, "near level flight"
/// (poh:35), and that in which the aircraft leaves the ground, just short of
/// its attitude on three wheels.
const TAIL_UP: f64 = 3.0;
const LIFT_OFF: f64 = 11.0;

/// The share of right rudder that the pilot puts in with the power, and the
/// equivalent airspeed by which it is out again, m/s. The full rudder turns
/// the aircraft right at any speed, but a swing that has begun pulls the main
/// wheels round ahead of the centre of gravity, and is then hard to stop.
const LEAD: (f64, f64) = (0.8, 80.0 * KNOT);

/// The most that the heading may leave the runway's, rad.
const SWING: f64 = 5.0 * std::f64::consts::PI / 180.0;

/// A take-off as poh:35 has it: the power comes up as the aircraft rolls, the
/// tail rises at once, and the stick comes back for lift-off at about `speed`, m/s of
/// equivalent airspeed. The rudder tab is `tab` degrees nose right. The run,
/// m, and the true airspeed at its end, m/s; none if the aircraft swings.
fn takeoff(ac: &sim::Aircraft, day: Day, wind: f64, flap: f64, speed: f64, tab: f64) -> Option<(f64, f64)> {
    day.earth(|earth| {
        let weather = sim::atmosphere::Weather { wind: sim::atmosphere::Weather::wind_from(0.0, wind), ..earth.weather };
        let earth = &sim::Earth { weather, ..*earth };
        let site = flightlab::site();
        let parked = State { flap, ..State::parked(ac, earth, site.lat, site.lon, 0.0) };
        let held = Controls { throttle: 0.15, brake: 1.0, flaps: flap, pitch: 0.3, yaw_trim: tab / 18.0, ..Controls::default() };
        let (start, _) = flightlab::fly(ac, earth, parked, 5.0, 250, |_, _| held);
        // From the runway's heading, north, to the right.
        let swing = |t: &Telemetry| (t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        let mut hand = flightlab::Loop::new(12.0, 8.0, -3.0, (-1.0, 1.0));
        let (_, trace) = flightlab::fly(ac, earth, start, 25.0, 5, |s: &State, t: &Telemetry| {
            let attitude = if t.ias > speed { LIFT_OFF } else { TAIL_UP };
            let throttle = (0.5 + 0.25 * (s.time - start.time)).min(1.0);
            let lead = LEAD.0 * throttle * (1.0 - t.ias / LEAD.1).max(0.0);
            Controls {
                throttle,
                brake: 0.0,
                pitch: hand.output(attitude.to_radians() - t.pitch, s.omega.y),
                roll: (-15.0 * t.roll - 3.0 * s.omega.x).clamp(-1.0, 1.0),
                yaw: (lead - 6.0 * swing(t) - 6.0 * s.omega.z).clamp(-1.0, 1.0),
                ..held
            }
        });
        let off = trace.iter().position(|x| !x.telemetry.on_ground)?;
        let straight = trace[..off].iter().all(|x| swing(&x.telemetry).abs() < SWING);
        let off = &trace[off];
        straight.then(|| (flightlab::ground_track(&start, &off.state, 0.0).0, off.telemetry.tas))
    })
}
