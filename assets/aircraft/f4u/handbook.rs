//! AN 01-45HA-1 and the Navy's military-power sheet, at their respective
//! gross weights and the model's reference CG. See reference/performance.toml.
use flightlab::fitting::Check;
use flightlab::measure;
use flightlab::reference::Reference;
use flightlab::{Day, FEET_PER_MINUTE, FOOT, KNOT};

const LB: f64 = 0.45359237;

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
                let t = measure::full_throttle_level(&ac, earth, 0.0, speed);
                if !t.converged {
                    return None;
                }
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
    checks
}
