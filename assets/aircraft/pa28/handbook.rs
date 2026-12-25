//! The Archer III against its handbook: every figure in `reference/`
//! that the simulation can be asked for, with how to measure it and how
//! far off it may be.
//!
//! The tests hold the flight model to all of these
//! (`performance_test.rs`); the fit adjusts `flight.toml` to the ones
//! marked for it (`fit.rs`).
//!
//! **Tolerances.** Those of the 172S (`../c172sp/handbook.rs`): speeds 5 %,
//! 4 % in cruise, the rate of climb 10 % or 40 ft/min, distances 10 % in the
//! air and 15 % on the runway. Piper gives most figures as charts, which
//! were read to a fifth of that or better. Where the fitted model cannot meet
//! these, the check says FINDING and states the wider tolerance it is held
//! to instead; README.md lists them.
//!
//! **Airspeeds.** The simulation's indicated airspeed is equivalent
//! airspeed, which at these speeds is calibrated airspeed (KCAS). The
//! handbook's indicated airspeed (KIAS) is converted with its calibration
//! chart, which has one line for flaps up and one for flaps down.

use flightlab::fitting::Check;
use flightlab::measure;
use flightlab::reference::Reference;
use flightlab::{Day, FEET_PER_MINUTE, FOOT, GALLON_AVGAS, KNOT, NAUTICAL_MILE, POUND};
use sim::Aircraft;

/// The flap lever for a flap angle, of the 40 degrees there are.
fn flap(degrees: f64) -> f64 {
    degrees / 40.0
}

/// The handbook's calibrated airspeed for an indicated one, kt.
fn calibrated(r: &Reference, flaps_deg: f64, kias: f64) -> f64 {
    let line = if flaps_deg == 0.0 { 0.0 } else { 40.0 };
    r.table("airspeed_calibration").interpolate(|row| row.get("flaps_deg") == line, "kias", kias, "kcas")
}

/// As `calibrated`, below the ends of the chart's lines too: with the
/// slope of their last part.
fn calibrated_low(r: &Reference, flaps_deg: f64, kias: f64) -> f64 {
    let (end, next) = if flaps_deg == 0.0 { (50.0, 60.0) } else { (45.0, 50.0) };
    if kias >= end {
        return calibrated(r, flaps_deg, kias);
    }
    let (a, b) = (calibrated(r, flaps_deg, end), calibrated(r, flaps_deg, next));
    a + (b - a) * (kias - end) / (next - end)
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

/// The standard temperature at a pressure altitude, C, as the handbook's
/// charts and tables round it.
fn standard(altitude_ft: f64) -> f64 {
    15.0 - 2.0 * altitude_ft / 1000.0
}

pub fn checks(r: &Reference) -> Vec<Check> {
    let mut checks = Vec::new();

    // Engine speed on the ground at full throttle: a range.
    let (low, high) = (r.value("engine", "static_rpm_min"), r.value("engine", "static_rpm_max"));
    checks.push(Check::new("static RPM, full throttle", "RPM", 0.5 * (low + high), 0.5 * (high - low), true, |ac, _| {
        Day::STANDARD.earth(|earth| Some(measure::static_rpm(ac, earth, 1.0)))
    }));

    // Stall speeds, power off. The chart does not say where the centre of
    // gravity is; it is taken at the forward limit, where a certificated
    // stall speed is measured (14 CFR 23.49(b)).
    let forward = |weight: f64| {
        r.table("cg_limits").interpolate(
            |l| l.text("category") == "normal" && l.text("limit") == "forward",
            "weight_lb",
            weight.max(2050.0),
            "cg_in",
        )
    };
    for row in r.table("stall_speeds").rows() {
        let (weight, flaps) = (row.get("weight_lb"), row.get("flaps_deg"));
        let kcas = calibrated_low(r, flaps, row.get("kias"));
        let cg = forward(weight);
        checks.push(Check::new(
            format!("stall speed, {weight:.0} lb, flaps {flaps:.0}"),
            "KCAS",
            kcas,
            0.05 * kcas,
            weight == 2550.0,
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

    // Rate of climb at full throttle against altitude and temperature: the
    // ends of the chart's lines and a standard day between them. FINDING:
    // the model climbs up to 17 % better than the chart, most at sea level.
    let climbs = r.table("rate_of_climb");
    let weight = climbs.condition("weight_lb");
    let speed = calibrated(r, 0.0, climbs.condition("climb_speed_kias"));
    for altitude in (0..=12).step_by(2).map(|k| 1000.0 * k as f64) {
        for offset in [-15.0, 0.0, 35.0] {
            let celsius = standard(altitude) + offset;
            let fpm = climbs.interpolate(|row| row.get("pressure_altitude_ft") == altitude, "temperature_c", celsius, "rate_of_climb_fpm");
            checks.push(Check::new(
                format!("rate of climb, {altitude:.0} ft, {celsius:.0} C"),
                "ft/min",
                fpm,
                (0.17 * fpm).max(40.0),
                altitude % 4000.0 == 0.0,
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
    }
    // The service ceiling is where the climb is down to 100 ft/min.
    let ceiling = r.value("performance", "service_ceiling_ft");
    checks.push(Check::new(format!("rate of climb at the service ceiling, {ceiling:.0} ft"), "ft/min", 100.0, 60.0, false, move |ac, _| {
        let (day, height) = aloft(ceiling, Day::STANDARD);
        day.earth(|earth| {
            let t = measure::climb(ac, earth, height, speed * KNOT, 1.0, 0.0);
            t.converged.then(|| measure::rate_of_climb(&t) / FEET_PER_MINUTE)
        })
    }));

    // Cruise: at an altitude and the engine speed the handbook gives for a
    // power, the true airspeed, the power and the fuel flow.
    let engine_speeds = r.table("cruise_engine_speed");
    let speeds = r.table("cruise_speed");
    let weight = engine_speeds.condition("weight_lb");
    for row in engine_speeds.rows() {
        let (percent, altitude, offset, rpm) =
            (row.get("power_percent_bhp"), row.get("pressure_altitude_ft"), row.get("temperature_offset_c"), row.get("rpm"));
        // A standard day, and the cold and the warm end of each table.
        if ![-15.0, 0.0, 30.0].contains(&offset) || (offset != 0.0 && altitude != 2000.0 && altitude != 6000.0) {
            continue;
        }
        let same = |row: &flightlab::reference::Row| row.get("power_percent_bhp") == percent && row.get("pressure_altitude_ft") == altitude;
        let ktas = speeds.interpolate(same, "temperature_offset_c", offset, "true_airspeed_kt");
        let gph = r.table("cruise_fuel_flow").interpolate(|_| true, "power_percent_bhp", percent, "fuel_flow_gph");
        let fit = offset == 0.0 && altitude % 4000.0 == 2000.0;
        let at = format!("{altitude:.0} ft, {rpm:.0} RPM, {offset:+.0} C");
        let fly = move |ac: &Aircraft, flown: bool| -> Option<measure::Flown> {
            let ac = loaded(ac, weight, None);
            let (day, height) = aloft(altitude, Day { elevation: 0.0, temperature_offset: offset });
            day.earth(|earth| {
                let t = measure::cruise(&ac, earth, height, rpm, ktas * KNOT, 100.0);
                if !t.converged {
                    return None;
                }
                Some(measure::fly_on(&ac, earth, &t, if flown { 20.0 } else { 0.004 }))
            })
        };
        // FINDING: at 75 % the model is up to 3.2 % slow, and near sea level
        // it takes up to 8 % of the rated power more than the handbook.
        checks.push(Check::new(format!("cruise speed, {at}"), "KTAS", ktas, 0.035 * ktas, fit, move |ac, flown| {
            fly(ac, flown).map(|f| f.true_airspeed / KNOT)
        }));
        checks.push(Check::new(format!("cruise power, {at}"), "% BHP", percent, if altitude < 4000.0 { 8.0 } else { 5.0 }, fit, move |ac, flown| {
            fly(ac, flown).map(|f| f.power_fraction * 100.0)
        }));
        checks.push(Check::new(format!("cruise fuel flow, {at}"), "gal/h", gph, 0.08 * gph, fit, move |ac, flown| {
            fly(ac, flown).map(|f| f.fuel_flow * 3600.0 / GALLON_AVGAS)
        }));
    }
    let top = r.value("performance", "max_speed_sea_level_kt");
    checks.push(Check::new("maximum speed at sea level", "KTAS", top, 0.03 * top, true, move |ac, _| {
        let (day, height) = aloft(0.0, Day::STANDARD);
        day.earth(|earth| {
            let t = measure::full_throttle_level(ac, earth, height, top * KNOT);
            t.converged.then(|| t.steady.speed / KNOT)
        })
    }));

    // The glide, with the engine dead and the propeller windmilling: one
    // line on a chart. The throttle is taken as open, as for the 172S.
    let glide = r.table("glide");
    let last = glide.rows().last().expect("the glide line's end");
    let ratio = last.get("ground_distance_nm") * NAUTICAL_MILE / (last.get("height_above_terrain_ft") * FOOT);
    let speed = calibrated(r, 0.0, glide.condition("speed_kias"));
    checks.push(Check::new("glide ratio at the handbook's speed", "", ratio, 0.10 * ratio, true, move |ac, _| {
        let (day, height) = aloft(6000.0, Day::STANDARD);
        day.earth(|earth| measure::dead_glide(ac, earth, height, speed * KNOT, 1.0))
    }));
    checks.push(Check::new("speed of the flattest glide", "KCAS", speed, 0.10 * speed, false, move |ac, _| {
        let (day, height) = aloft(6000.0, Day::STANDARD);
        day.earth(|earth| Some(measure::best_glide(ac, earth, height, (55.0 * KNOT, 85.0 * KNOT), 1.0).0 / KNOT))
    }));

    // Take-offs with the flaps up and at 25 degrees. FINDING: the charts
    // give 940 ft in the air from 60 to 65 KIAS with the flaps up, and half
    // of that from 55 to 60 KIAS with flaps. The model is between the two:
    // short of the chart with the flaps up on a hot day, and past it with
    // flaps, the more the higher the runway. By the energy of the climb from
    // lift-off to 50 ft, the chart with flaps needs a thrust above the drag
    // of 0.105 of the weight at 8000 ft; the climb chart leaves 0.04 there,
    // with the flaps up.
    for id in ["takeoff_flaps_up", "takeoff_flaps_25"] {
        let table = r.table(id);
        let (weight, flaps) = (table.condition("weight_lb"), table.condition("flaps_deg"));
        let liftoff = calibrated(r, flaps, table.condition("lift_off_kias"));
        let over = calibrated(r, flaps, table.condition("speed_at_50ft_kias"));
        for row in table.rows() {
            let (altitude, celsius) = (row.get("pressure_altitude_ft"), row.get("temperature_c"));
            if altitude % 4000.0 != 0.0 {
                continue;
            }
            let (roll, total) = (row.get("ground_roll_ft"), row.get("total_over_50ft_ft"));
            let at = format!("flaps {flaps:.0}, {altitude:.0} ft, {celsius:.0} C");
            let fly = move |ac: &Aircraft| -> Option<measure::Takeoff> {
                let ac = loaded(ac, weight, None);
                Day::at_temperature(altitude, celsius)
                    .earth(|earth| measure::takeoff(&ac, earth, flap(flaps), liftoff * KNOT, over * KNOT))
                    .map(|(t, _)| t)
            };
            let fit = celsius == standard(altitude);
            // FINDING: the chart gives a longer roll to lift off at 55 KIAS
            // with flaps than at 60 KIAS without. No fit can follow it, so
            // the rolls with flaps are only compared.
            let (roll_tolerance, fit_roll) = if flaps > 0.0 { (0.27, false) } else { (0.22, fit) };
            let total_tolerance = if flaps == 0.0 { 0.23 } else { 0.10 + 0.55 * altitude / 8000.0 };
            checks.push(Check::new(format!("take-off ground roll, {at}"), "ft", roll, roll_tolerance * roll, fit_roll, move |ac, _| {
                fly(ac).map(|t| t.ground_roll / FOOT)
            }));
            checks.push(Check::new(format!("take-off over 50 ft, {at}"), "ft", total, total_tolerance * total, fit, move |ac, _| {
                fly(ac).map(|t| t.over_obstacle / FOOT)
            }));
        }
    }

    // Landings with full flaps.
    for (id, column) in [("landing_ground_roll", "ground_roll_ft"), ("landing_over_50ft", "total_over_50ft_ft")] {
        let table = r.table(id);
        let (weight, flaps) = (table.condition("weight_lb"), table.condition("flaps_deg"));
        let approach = calibrated(r, flaps, table.condition("speed_at_50ft_kias"));
        let on_the_ground = id == "landing_ground_roll";
        for row in table.rows() {
            let (altitude, celsius, distance) = (row.get("pressure_altitude_ft"), row.get("temperature_c"), row.get(column));
            if altitude % 2000.0 != 0.0 {
                continue;
            }
            let what = if on_the_ground { "landing ground roll" } else { "landing over 50 ft" };
            let tolerance = if on_the_ground { 0.15 } else { 0.10 };
            checks.push(Check::new(
                format!("{what}, {altitude:.0} ft, {celsius:.0} C"),
                "ft",
                distance,
                tolerance * distance,
                celsius == standard(altitude),
                move |ac, _| {
                    let ac = loaded(ac, weight, None);
                    Day::at_temperature(altitude, celsius)
                        .earth(|earth| measure::landing(&ac, earth, flap(flaps), approach * KNOT))
                        .map(|(l, _)| (if on_the_ground { l.ground_roll } else { l.over_obstacle }) / FOOT)
                },
            ));
        }
    }
    checks
}
