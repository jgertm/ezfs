//! AN 01-45HA-1 and the Navy's military-power sheet, at their respective
//! gross weights and the model's reference CG. See reference/performance.toml.
use flightlab::fitting::Check;
use flightlab::measure;
use flightlab::reference::Reference;
use flightlab::trim::{Problem, Trimmed, trim};
use flightlab::{Day, FEET_PER_MINUTE, FOOT, KNOT};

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
        if !t.converged {
            return None;
        }
        if excess(&t) > 0.0 { low = speed } else { high = speed }
        best = Some(t);
    }
    best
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
    checks
}
