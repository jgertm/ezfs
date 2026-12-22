//! The PC-21 against what Pilatus and the type certificate publish: every
//! figure in `reference/` that the simulation can be asked for, with how
//! to measure it and how far off it may be.
//!
//! The tests hold the flight model to all of these
//! (`performance_test.rs`); the fit adjusts `flight.toml` to the ones
//! marked for it (`fit.rs`).
//!
//! **Which figure.** The flight manual is not public; these are headline
//! figures from three Pilatus documents that disagree with each other
//! (`reference/performance.toml`). Each check names the one it uses:
//! the factsheet (2019) where it gives the figure, since it is the newer
//! of the two printed documents and the only one that states the weight
//! (maximum take-off, 3100 kg, acrobatic configuration); the brochure
//! (2017) for what only it gives, the climb and speed at altitude and
//! the sustained load factors, taken at the same weight. The web page's
//! figures are not used: it labels an equivalent airspeed as true and
//! gives a landing distance a third shorter than either document.
//!
//! **How flown.** Pilatus does not say how its figures were flown. Speeds
//! and turns are at full power, the gear and flaps up. Climbs are at the
//! engine's climb rating (`CLIMB_POWER`). Take-off is with take-off flap
//! (20 degrees, the data sheet) and the gear left down to 50 ft: rotation
//! at 92 kt, acceleration to 120 kt and the final approach at 110 kt are
//! the speeds of Flight International's test pilot
//! (`reference/performance.toml`). The 3 degree glide slope with power (a turboprop
//! at flight idle on its low pitch stop comes down at 7 m/s with full
//! flap) and the power closed in the flare are estimates.
//!
//! **Tolerances.** Pilatus gives no accuracy, and rounds to a knot or ten
//! feet. Speeds are held to 5 % (stalls) and 4 % (the top speeds, where
//! the two documents differ by 2 knots), climb rates and load factors to
//! 10 %, times to 15 %, distances to 15 % in the air and 20 % on the
//! runway, where technique counts for most and Pilatus does not publish
//! its technique.
//!
//! **Airspeeds.** The simulation's indicated airspeed is equivalent
//! airspeed. The published stall speeds are calibrated airspeeds, which
//! below 100 knots at sea level differ from equivalent ones by much less
//! than the tolerance.
//!
//! Not checked: the range (720 nm), since fuel burnt does not lighten the
//! aircraft and the cruise profile is not published; the limit load
//! factors (+8 g, -4 g) and speeds (Vmo, Mmo), which are structural
//! limits the simulation has no structure for.

use flightlab::fitting::Check;
use flightlab::measure;
use flightlab::reference::Reference;
use flightlab::trim::{Problem, trim};
use flightlab::{Day, FEET_PER_MINUTE, FOOT, KNOT, fly};
use sim::{Aircraft, Controls, State, Telemetry};

/// The flap lever for a flap angle, of the 34 degrees there are.
fn flap(degrees: f64) -> f64 {
    degrees / 34.0
}

/// A day aloft: the air of a pressure altitude on a standard day, with
/// the ground far below. Returns the day and the height to fly at, m.
fn aloft(pressure_altitude_ft: f64) -> (Day, f64) {
    let height = pressure_altitude_ft * FOOT;
    (Day { elevation: height - 1000.0, ..Day::STANDARD }, height)
}

/// Equivalent airspeeds, kt, among which the best climb and the best
/// sustained turn are looked for.
const CLIMB_SPEEDS: [f64; 6] = [130.0, 150.0, 170.0, 190.0, 210.0, 230.0];

/// The lever for the engine's climb rating. The data sheet limits the
/// PC-21 in the climb to 1425 shp, and 962 at low airspeed, against 1600
/// and 1080 for take-off and maximum continuous power (tcds:p1): 0.89 of
/// it at every airspeed. The brochure heads its climbs "at maximum power
/// available", and does not say which rating that is: that the climb
/// rating is meant is an estimate.
/// The lever runs from flight idle, 5 % of the rating, so 0.89 of the
/// power is 0.884 of its travel.
const CLIMB_POWER: f64 = 0.884;

/// What `measure` makes of each of `CLIMB_SPEEDS`, kt, in their order:
/// each on a thread of its own, a climb being a trim that takes most of
/// a second and the sustained turn eleven rounds of them.
fn at_each_climb_speed<T: Send>(measure: impl Fn(f64) -> T + Sync) -> Vec<T> {
    std::thread::scope(|scope| {
        let measure = &measure;
        let climbs: Vec<_> = CLIMB_SPEEDS.iter().map(|&kt| scope.spawn(move || measure(kt))).collect();
        climbs.into_iter().map(|climb| climb.join().expect("a climb")).collect()
    })
}

/// The best rate of climb at the climb rating, m/s, gear and flaps up: the
/// fastest of the climbs at `CLIMB_SPEEDS`, refined about the best by a
/// parabola. With `flown`, the best is flown on from its trim.
fn best_climb(ac: &Aircraft, height: f64, day: Day, flown: bool) -> Option<f64> {
    // Each thread has an earth of its own: an earth is not shared.
    let rates: Vec<Option<(f64, measure::Flown, f64)>> = at_each_climb_speed(|kt| {
        day.earth(|earth| {
            let t = measure::climb(ac, earth, height, kt * KNOT, CLIMB_POWER, 0.0);
            t.converged.then(|| (measure::rate_of_climb(&t), measure::fly_on(ac, earth, &t, if flown { 20.0 } else { 0.004 }), kt))
        })
    });
    let (i, best) = rates.iter().enumerate().filter_map(|(i, r)| r.map(|r| (i, r))).max_by(|a, b| a.1.0.total_cmp(&b.1.0))?;
    let rate = if flown { best.1.rate_of_climb } else { best.0 };
    // A parabola through the best and its neighbours.
    let refined = match (i.checked_sub(1).and_then(|j| rates[j]), rates.get(i + 1).copied().flatten()) {
        (Some(a), Some(c)) => {
            let (ya, yb, yc) = (a.0, best.0, c.0);
            let curve = ya - 2.0 * yb + yc;
            if curve < 0.0 { yb - (yc - ya) * (yc - ya) / (8.0 * curve) } else { yb }
        }
        _ => best.0,
    };
    Some(rate + (refined - best.0))
}

/// Time to climb from sea level to `top_ft` at the best rate, s: the
/// integral of 1 / rate over height, by the trapezoidal rule on 5000 ft
/// steps.
fn time_to_climb(ac: &Aircraft, top_ft: f64) -> Option<f64> {
    let steps = (top_ft / 5000.0).round() as usize;
    let mut slowness = Vec::new();
    for k in 0..=steps {
        let altitude = top_ft * k as f64 / steps as f64;
        let (day, height) = aloft(altitude);
        slowness.push(1.0 / best_climb(ac, height, day, false)?.max(0.1));
    }
    let dh = top_ft * FOOT / steps as f64;
    Some(dh * (slowness.iter().sum::<f64>() - 0.5 * (slowness[0] + slowness[steps])))
}

/// The largest load factor that can be sustained at full power in level
/// flight at a height, at the best of `CLIMB_SPEEDS`. A steady level
/// turn at n g asks of the wing and the engine what level flight asks
/// at n times the weight; the rates of turn and pitch, which add a
/// little tail drag, are left out. So: the weight, as a multiple, at
/// which the best full-power climb comes to nothing.
fn sustained_load_factor(ac: &Aircraft, height: f64, day: Day) -> Option<f64> {
    let climbs = |n: f64| {
        let heavier = ac.loaded(ac.mass * n, 0.0);
        at_each_climb_speed(|kt| {
            day.earth(|earth| {
                let t = measure::climb(&heavier, earth, height, kt * KNOT, 1.0, 0.0);
                t.converged.then(|| measure::rate_of_climb(&t))
            })
        })
        .into_iter()
        .flatten()
        .fold(None, |best: Option<f64>, r| Some(best.map_or(r, |b| b.max(r))))
    };
    let (mut low, mut high) = (1.0, 6.0);
    if climbs(low)? <= 0.0 {
        return None;
    }
    for _ in 0..10 {
        let mid = 0.5 * (low + high);
        if climbs(mid).is_some_and(|r| r > 0.0) {
            low = mid;
        } else {
            high = mid;
        }
    }
    Some(0.5 * (low + high))
}

/// The steady roll rate with full aileron from wings level at an
/// equivalent airspeed and height, deg/s: the most reached in the first
/// three seconds, which is the steady rate once the roll has built up.
fn roll_rate(ac: &Aircraft, height: f64, day: Day, equivalent: f64) -> Option<f64> {
    day.earth(|earth| {
        let speed = measure::true_airspeed(equivalent, height, earth);
        let level = trim(ac, earth, &Problem::level(height, speed));
        if !level.converged {
            return None;
        }
        let (_, trace) = fly(ac, earth, level.state, 3.0, 5, |_: &State, _: &Telemetry| Controls { roll: 1.0, ..level.controls });
        Some(trace.iter().map(|x| x.state.omega.x).fold(0.0, f64::max).to_degrees())
    })
}

pub fn checks(r: &Reference) -> Vec<Check> {
    let mut checks = Vec::new();

    // Stall speeds, power at flight idle, at the maximum take-off weight
    // and the reference centre of gravity (Pilatus does not say where).
    let clean = r.value("factsheet", "stall_flaps_gear_up_kcas");
    checks.push(Check::new("stall speed, flaps and gear up", "KCAS", clean, 0.05 * clean, true, move |ac, _| {
        let (day, height) = aloft(3000.0);
        day.earth(|earth| Some(measure::stall_flown(ac, earth, height, 0.0, 1.3 * clean * KNOT).0 / KNOT))
    }));
    let dirty = r.value("factsheet", "stall_flaps_gear_down_kcas");
    checks.push(Check::new("stall speed, landing flap and gear down", "KCAS", dirty, 0.05 * dirty, true, move |ac, _| {
        let (day, height) = aloft(3000.0);
        day.earth(|earth| Some(measure::stall_flown(ac, earth, height, flap(34.0), 1.3 * dirty * KNOT).0 / KNOT))
    }));

    // The best rate of climb: at sea level from the factsheet, higher up
    // from the brochure (whose own sea-level figure, 4250 ft/min, is 4 %
    // above the factsheet's).
    let sea_level = r.value("factsheet", "rate_of_climb_sea_level_fpm");
    checks.push(Check::new("best rate of climb, sea level", "ft/min", sea_level, 0.10 * sea_level, true, |ac, flown| {
        let (day, height) = aloft(0.0);
        best_climb(ac, height, day, flown).map(|r| r / FEET_PER_MINUTE)
    }));
    for row in r.table("climb_rate").rows().filter(|row| row.get("altitude_ft") > 0.0) {
        let (altitude, fpm) = (row.get("altitude_ft"), row.get("rate_of_climb_fpm"));
        checks.push(Check::new(format!("best rate of climb, {altitude:.0} ft"), "ft/min", fpm, 0.10 * fpm, true, move |ac, flown| {
            let (day, height) = aloft(altitude);
            best_climb(ac, height, day, flown).map(|r| r / FEET_PER_MINUTE)
        }));
    }
    for row in r.table("time_to_climb").rows() {
        let (altitude, seconds) = (row.get("altitude_ft"), row.get("time_s"));
        checks.push(Check::new(format!("time to climb to {altitude:.0} ft"), "s", seconds, 0.15 * seconds, false, move |ac, _| {
            time_to_climb(ac, altitude)
        }));
    }

    // Maximum level speed at full power: sea level and 10000 ft from the
    // factsheet, 20000 ft from the brochure.
    let top = [
        (0.0, r.value("factsheet", "max_level_speed_sea_level_ktas")),
        (10000.0, r.value("factsheet", "max_level_speed_10000ft_ktas")),
        (20000.0, r.table("max_level_speed").row(&[("altitude_ft", 20000.0)]).get("speed_ktas")),
    ];
    for (altitude, ktas) in top {
        checks.push(Check::new(format!("maximum level speed, {altitude:.0} ft"), "KTAS", ktas, 0.04 * ktas, true, move |ac, flown| {
            let (day, height) = aloft(altitude);
            day.earth(|earth| {
                let t = measure::full_throttle_level(ac, earth, height, ktas * KNOT);
                if !t.converged {
                    return None;
                }
                Some(if flown { measure::fly_on(ac, earth, &t, 20.0).true_airspeed } else { t.steady.speed } / KNOT)
            })
        }));
    }

    // Sustained load factor at full power (brochure). The turn at 10000 ft
    // is in the fit: it alone tells the drag at high lift from the rest.
    for row in r.table("sustained_load_factor").rows() {
        let (altitude, g) = (row.get("altitude_ft"), row.get("load_factor_g"));
        checks.push(Check::new(format!("sustained load factor, {altitude:.0} ft"), "g", g, 0.10 * g, altitude == 10000.0, move |ac, _| {
            let (day, height) = aloft(altitude);
            sustained_load_factor(ac, height, day)
        }));
    }

    // Steady roll rate with full aileron at 10000 ft, "at all speeds above
    // 250 KIAS" (brochure): checked at 250.
    let roll = r.value("brochure_field", "roll_rate_deg_per_s");
    checks.push(Check::new("steady roll rate, 250 KEAS, 10000 ft", "deg/s", roll, 0.10 * roll, true, move |ac, _| {
        let (day, height) = aloft(10000.0);
        roll_rate(ac, height, day, 250.0 * KNOT)
    }));

    // Take-off and landing at sea level, standard day: the distance over
    // 50 ft from the factsheet; the ground rolls from the brochure, whose
    // own totals are shorter than the factsheet's (725 and 900 m against
    // 798 and 1031), so they are held more loosely.
    let takeoff_total = r.value("factsheet", "takeoff_over_50ft_m");
    let takeoff_roll = r.value("brochure_field", "takeoff_ground_roll_m");
    // `takeoff` rotates 4 kt short of the speed it lifts off at.
    let rotate = r.value("flight_international", "rotate_kias") * KNOT;
    // The pilot accelerated to the speed at which the flaps come up.
    let climb_out = r.value("flight_international", "flaps_up_kias") * KNOT;
    let fly_takeoff = move |ac: &Aircraft| -> Option<measure::Takeoff> {
        Day::STANDARD.earth(|earth| measure::takeoff(ac, earth, flap(20.0), rotate + 4.0 * KNOT, climb_out)).map(|(t, _)| t)
    };
    checks.push(Check::new("take-off over 50 ft, sea level", "m", takeoff_total, 0.15 * takeoff_total, true, move |ac, _| {
        fly_takeoff(ac).map(|t| t.over_obstacle)
    }));
    checks.push(Check::new("take-off ground roll, sea level", "m", takeoff_roll, 0.20 * takeoff_roll, true, move |ac, _| {
        fly_takeoff(ac).map(|t| t.ground_roll)
    }));
    // The test pilot's time from the release of the brakes to rotation, "about
    // 13 s" at 3043 kg: not in the fit, so it checks the thrust on its own.
    let time = r.value("flight_international", "time_to_rotate_s");
    let weight = r.value("flight_international", "takeoff_weight_kg");
    checks.push(Check::new("time from brake release to rotation, sea level", "s", time, 0.15 * time, false, move |ac, _| {
        let lighter = ac.loaded(weight, 0.0);
        let (_, trace) = Day::STANDARD.earth(|earth| measure::takeoff(&lighter, earth, flap(20.0), rotate + 4.0 * KNOT, climb_out))?;
        let rotated = trace.iter().find(|x| x.telemetry.ias >= rotate)?;
        Some(rotated.state.time - trace[0].state.time)
    }));
    let landing_total = r.value("factsheet", "landing_over_50ft_m");
    let landing_roll = r.value("brochure_field", "landing_ground_roll_m");
    let approach = r.value("flight_international", "final_approach_kias") * KNOT;
    let fly_landing = move |ac: &Aircraft| -> Option<measure::Landing> {
        Day::STANDARD
            .earth(|earth| measure::landing_on_slope(ac, earth, flap(34.0), approach, 3f64.to_radians()))
            .map(|(l, _)| l)
    };
    checks.push(Check::new("landing over 50 ft, sea level", "m", landing_total, 0.15 * landing_total, true, move |ac, _| {
        fly_landing(ac).map(|l| l.over_obstacle)
    }));
    checks.push(Check::new("landing ground roll, sea level", "m", landing_roll, 0.20 * landing_roll, true, move |ac, _| {
        fly_landing(ac).map(|l| l.ground_roll)
    }));

    checks
}
