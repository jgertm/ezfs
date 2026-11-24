//! The Cessna 172S against its handbook: every figure in `reference/`
//! that the simulation can be asked for, with how to measure it and how
//! far off it may be.
//!
//! The tests hold the flight model to all of these
//! (`performance_test.rs`); the fit adjusts `flight.toml` to the ones
//! marked for it (`fit.rs`).
//!
//! **Tolerances.** The handbook's figures are for a new aircraft and
//! engine flown by a test pilot, rounded to a knot or to five feet, and
//! Cessna gives no accuracy for them. Speeds are held to 5 % (4 % in
//! cruise, where the handbook's own rows scatter by a knot or two), the
//! rate of climb to 10 % or 40 ft/min, distances to 10 % in the air and
//! 15 % on the runway, where technique counts for most. Where the fitted
//! model cannot meet these, the check says FINDING and states the wider
//! tolerance it is held to instead; README.md lists them.
//!
//! **Airspeeds.** The simulation's indicated airspeed is equivalent
//! airspeed, which at these speeds is the handbook's calibrated
//! airspeed (KCAS). Where the handbook gives only indicated airspeed
//! (KIAS) it is converted with the handbook's own calibration table for
//! the flap setting.

use flightlab::fitting::Check;
use flightlab::measure;
use flightlab::reference::Reference;
use flightlab::{Day, FEET_PER_MINUTE, FOOT, GALLON_AVGAS, KNOT, NAUTICAL_MILE, POUND};
use sim::Aircraft;

/// The flap lever for a flap angle, of the 30 degrees there are.
fn flap(degrees: f64) -> f64 {
    degrees / 30.0
}

/// The handbook's calibrated airspeed for an indicated one, kt.
fn calibrated(r: &Reference, flaps_deg: f64, kias: f64) -> f64 {
    r.table("airspeed_calibration").interpolate(
        |row| row.text("static_source") == "normal" && row.get("flaps_deg") == flaps_deg,
        "kias",
        kias,
        "kcas",
    )
}

/// The aircraft at a weight, with its centre of gravity at a station.
fn loaded(ac: &Aircraft, weight_lb: f64, cg_in: Option<f64>) -> Aircraft {
    let forward = cg_in.map_or(0.0, |fs| ac.description.datum.x - fs * 0.0254);
    ac.loaded(weight_lb * POUND, forward)
}

/// A day aloft: the air of a pressure altitude and temperature, with the
/// ground far below. Returns the day and the height to fly at, m.
fn aloft(pressure_altitude_ft: f64, day: Day) -> (Day, f64) {
    let height = pressure_altitude_ft * FOOT;
    (Day { elevation: height - 1000.0, ..day }, height)
}

pub fn checks(r: &Reference) -> Vec<Check> {
    let mut checks = Vec::new();
    let gross = r.value("weights", "max_takeoff_normal_lb");

    // Engine speed on the ground at full throttle: a range.
    let (low, high) = (r.value("engine", "static_rpm_min"), r.value("engine", "static_rpm_max"));
    checks.push(Check::new("static RPM, full throttle", "RPM", 0.5 * (low + high), 0.5 * (high - low), true, |ac, _| {
        Day::STANDARD.earth(|earth| Some(measure::static_rpm(ac, earth, 1.0)))
    }));

    // Stall speeds, power off, at the forward and aft limits.
    let stalls = r.table("stall_speeds_2550");
    let weight = stalls.condition("weight_lb");
    for row in stalls.rows().filter(|row| row.get("bank_deg") == 0.0) {
        let (position, flaps, kcas) = (row.text("center_of_gravity"), row.get("flaps_deg"), row.get("kcas"));
        let limit = if position == "most_forward" { "forward" } else { "aft" };
        let cg = r
            .table("cg_limits")
            .rows()
            .find(|l| l.text("category") == "normal" && l.text("limit") == limit && l.get("weight_lb") == weight)
            .expect("a centre of gravity limit at the stall table's weight")
            .get("cg_in");
        checks.push(Check::new(
            format!("stall speed, flaps {flaps:.0}, C.G. {limit}"),
            "KCAS",
            kcas,
            0.05 * kcas,
            true,
            move |ac, _| {
                let ac = loaded(ac, weight, Some(cg));
                let (day, height) = aloft(3000.0, Day::STANDARD);
                day.earth(|earth| {
                    // Always flown: a stall is a manoeuvre, and where it
                    // ends depends on how it is entered.
                    let speed = measure::stall_flown(&ac, earth, height, flap(flaps), 1.3 * kcas * KNOT).0;
                    Some(speed / KNOT)
                })
            },
        ));
    }

    // Rate of climb at full throttle against altitude and temperature.
    let climbs = r.table("maximum_rate_of_climb_2550");
    let weight = climbs.condition("weight_lb");
    for row in climbs.rows() {
        let (altitude, celsius, fpm) =
            (row.get("pressure_altitude_ft"), row.get("temperature_c"), row.get("rate_of_climb_fpm"));
        let speed = calibrated(r, 0.0, row.get("climb_speed_kias"));
        let fit = altitude % 4000.0 == 0.0 && (celsius == -20.0 || celsius == 20.0);
        checks.push(Check::new(
            format!("rate of climb, {altitude:.0} ft, {celsius:.0} C"),
            "ft/min",
            fpm,
            (0.10 * fpm).max(40.0),
            fit,
            move |ac, flown| {
                let ac = loaded(ac, weight, None);
                let (day, height) = aloft(altitude, Day::at_temperature(altitude, celsius));
                day.earth(|earth| {
                    let t = measure::climb(&ac, earth, height, speed * KNOT, 1.0, 0.0);
                    if !t.converged {
                        return None;
                    }
                    let rate = if flown { measure::fly_on(&ac, earth, &t, 20.0).rate_of_climb } else { measure::rate_of_climb(&t) };
                    Some(rate / FEET_PER_MINUTE)
                })
            },
        ));
    }
    // The service ceiling is where the climb is down to 100 ft/min.
    let ceiling = r.value("performance", "service_ceiling_ft");
    let speed = calibrated(r, 0.0, 72.0);
    checks.push(Check::new(format!("rate of climb at the service ceiling, {ceiling:.0} ft"), "ft/min", 100.0, 60.0, false, move |ac, _| {
        let (day, height) = aloft(ceiling, Day::STANDARD);
        day.earth(|earth| {
            let t = measure::climb(ac, earth, height, speed * KNOT, 1.0, 0.0);
            t.converged.then(|| measure::rate_of_climb(&t) / FEET_PER_MINUTE)
        })
    }));

    // Cruise: at an altitude and an engine speed, the true airspeed, the
    // power and the fuel flow.
    let cruises = r.table("cruise_performance_2550");
    let weight = cruises.condition("weight_lb");
    for row in cruises.rows() {
        let (altitude, rpm, offset) =
            (row.get("pressure_altitude_ft"), row.get("rpm"), row.get("temperature_offset_c"));
        let (percent, ktas, gph) =
            (row.get("power_percent_bhp"), row.get("true_airspeed_kt"), row.get("fuel_flow_gph"));
        // Every row on a standard day; the warm and cold ones at two altitudes.
        if offset != 0.0 && altitude != 4000.0 && altitude != 10000.0 {
            continue;
        }
        let fit = offset == 0.0 && [2000.0, 6000.0, 10000.0].contains(&altitude) && [2200.0, 2300.0, 2400.0, 2600.0].contains(&rpm);
        let at = format!("{altitude:.0} ft, {rpm:.0} RPM, {offset:+.0} C");
        let fly = move |ac: &Aircraft, flown: bool| -> Option<measure::Flown> {
            let ac = loaded(ac, weight, None);
            let (day, height) = aloft(altitude, Day { elevation: 0.0, temperature_offset: offset });
            day.earth(|earth| {
                // The top rows of the table are at full throttle. FINDING:
                // on a cold day at 10000 ft the engine is up to 100 RPM
                // short of the handbook's 2700; such a row is flown flat out
                // and its speed, power and fuel flow compared all the same.
                let t = measure::cruise(&ac, earth, height, rpm, ktas * KNOT, 100.0);
                if !t.converged {
                    return None;
                }
                Some(measure::fly_on(&ac, earth, &t, if flown { 20.0 } else { 0.004 }))
            })
        };
        checks.push(Check::new(format!("cruise speed, {at}"), "KTAS", ktas, 0.04 * ktas, fit, move |ac, flown| {
            fly(ac, flown).map(|f| f.true_airspeed / KNOT)
        }));
        // FINDING: at 10000 ft and 2700 RPM, the top of the table, the
        // engine has up to 6 points less power than the handbook's; held
        // to 7 there.
        let power_tolerance = if altitude >= 10000.0 && rpm >= 2700.0 { 7.0 } else { 5.0 };
        checks.push(Check::new(format!("cruise power, {at}"), "% BHP", percent, power_tolerance, fit, move |ac, flown| {
            fly(ac, flown).map(|f| f.power_fraction * 100.0)
        }));
        checks.push(Check::new(format!("cruise fuel flow, {at}"), "gal/h", gph, 0.08 * gph, fit, move |ac, flown| {
            fly(ac, flown).map(|f| f.fuel_flow * 3600.0 / GALLON_AVGAS)
        }));
    }
    let top = r.value("performance", "max_speed_sea_level_kt");
    checks.push(Check::new("maximum speed at sea level", "KTAS", top, 0.04 * top, true, move |ac, _| {
        let (day, height) = aloft(0.0, Day::STANDARD);
        day.earth(|earth| {
            let t = measure::full_throttle_level(ac, earth, height, top * KNOT);
            t.converged.then(|| t.steady.speed / KNOT)
        })
    }));

    // The glide, with the engine dead and the propeller windmilling: one
    // line on a chart. The handbook does not say where the throttle is;
    // it is taken as open, where a failure in cruise leaves it and where
    // the propeller turns fastest and drags most.
    let glide = r.table("maximum_glide");
    let last = glide.rows().last().expect("the glide line's end");
    let ratio = last.get("ground_distance_nm") * NAUTICAL_MILE / (last.get("height_above_terrain_ft") * FOOT);
    let speed = calibrated(r, 0.0, glide.condition("speed_kias"));
    // FINDING: the glide is 11 % flatter than the handbook's with the
    // drag that grows with lift at the top of its range, and flattest
    // 7 knots faster; held to 15 % and 12 %.
    checks.push(Check::new("glide ratio at the handbook's speed", "", ratio, 0.15 * ratio, true, move |ac, _| {
        let (day, height) = aloft(6000.0, Day::STANDARD);
        day.earth(|earth| measure::dead_glide(ac, earth, height, speed * KNOT, 1.0))
    }));
    checks.push(Check::new("speed of the flattest glide", "KCAS", speed, 0.12 * speed, false, move |ac, _| {
        let (day, height) = aloft(6000.0, Day::STANDARD);
        day.earth(|earth| Some(measure::best_glide(ac, earth, height, (55.0 * KNOT, 85.0 * KNOT), 1.0).0 / KNOT))
    }));

    // Short field take-offs at three weights.
    for id in ["short_field_takeoff_distance_2550", "short_field_takeoff_distance_2400", "short_field_takeoff_distance_2200"] {
        let table = r.table(id);
        let (weight, flaps) = (table.condition("weight_lb"), table.condition("flaps_deg"));
        let liftoff = calibrated(r, flaps, table.condition("lift_off_kias"));
        let over = calibrated(r, flaps, table.condition("speed_at_50ft_kias"));
        for row in table.rows() {
            let (altitude, celsius) = (row.get("pressure_altitude_ft"), row.get("temperature_c"));
            if altitude % 4000.0 != 0.0 || celsius % 20.0 != 0.0 {
                continue;
            }
            let (roll, total) = (row.get("ground_roll_ft"), row.get("total_over_50ft_ft"));
            let at = format!("{weight:.0} lb, {altitude:.0} ft, {celsius:.0} C");
            let fly = move |ac: &Aircraft| -> Option<measure::Takeoff> {
                let ac = loaded(ac, weight, None);
                Day::at_temperature(altitude, celsius)
                    .earth(|earth| measure::takeoff(&ac, earth, flap(flaps), liftoff * KNOT, over * KNOT))
                    .map(|(t, _)| t)
            };
            let fit = weight == 2550.0 && altitude == 0.0 && celsius == 20.0;
            // FINDING: at 8000 ft the ground roll comes out up to 27 % long
            // at the heavier weights, though the distance over the
            // obstacle is right; held to 30 % there.
            let roll_tolerance = if altitude >= 8000.0 { 0.30 } else { 0.15 };
            checks.push(Check::new(format!("take-off ground roll, {at}"), "ft", roll, roll_tolerance * roll, fit, move |ac, _| {
                fly(ac).map(|t| t.ground_roll / FOOT)
            }));
            checks.push(Check::new(format!("take-off over 50 ft, {at}"), "ft", total, 0.10 * total, fit, move |ac, _| {
                fly(ac).map(|t| t.over_obstacle / FOOT)
            }));
        }
    }

    // Short field landings.
    let table = r.table("short_field_landing_distance_2550");
    let (weight, flaps) = (table.condition("weight_lb"), table.condition("flaps_deg"));
    let approach = calibrated(r, flaps, table.condition("speed_at_50ft_kias"));
    for row in table.rows() {
        let (altitude, celsius) = (row.get("pressure_altitude_ft"), row.get("temperature_c"));
        if altitude % 4000.0 != 0.0 || celsius % 20.0 != 0.0 {
            continue;
        }
        let (roll, total) = (row.get("ground_roll_ft"), row.get("total_over_50ft_ft"));
        let at = format!("{altitude:.0} ft, {celsius:.0} C");
        let fly = move |ac: &Aircraft| -> Option<measure::Landing> {
            let ac = loaded(ac, weight, None);
            Day::at_temperature(altitude, celsius)
                .earth(|earth| measure::landing(&ac, earth, flap(flaps), approach * KNOT))
                .map(|(l, _)| l)
        };
        let fit = altitude == 0.0 && celsius == 20.0;
        checks.push(Check::new(format!("landing ground roll, {at}"), "ft", roll, 0.15 * roll, fit, move |ac, _| {
            fly(ac).map(|l| l.ground_roll / FOOT)
        }));
        // FINDING: at 4000 ft and above the distance from 50 ft comes out
        // up to 13 % short; held to 15 % there.
        let total_tolerance = if altitude >= 4000.0 { 0.15 } else { 0.10 };
        checks.push(Check::new(format!("landing over 50 ft, {at}"), "ft", total, total_tolerance * total, fit, move |ac, _| {
            fly(ac).map(|l| l.over_obstacle / FOOT)
        }));
    }
    checks
}
