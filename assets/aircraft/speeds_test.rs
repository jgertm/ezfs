//! Each aircraft's speeds for the pilot, as the page's list of aircraft
//! has them (`aircraft.json`, from each airframe file's `[speeds]`), held
//! to its flight model where the model can say something about them:
//!
//! - every speed: one of each kind, of a known provenance (published,
//!   reported, by rule, from the model); one with `compare` within its
//!   tolerance of that other source's figure.
//! - best climb (Vy): flown at it, the model climbs within 2 % of the
//!   fastest it climbs at any speed, at full throttle, flaps up, at sea
//!   level on a standard day and its reference loading
//!   (`measure::best_climb`). The curve of climb against speed is flat
//!   at its top, so that the speed of the fastest climb is ill
//!   determined and a few knots either way cost little: what a pilot
//!   flying the handbook's Vy must get is the climb, and that is what is
//!   held. A Vy from the model is the speed of its fastest climb, to
//!   the knot.
//! - rotation (Vr): no less than the model's stall with the flap the
//!   speed is flown with, as 14 CFR 23.51(a) has it (VR not less than
//!   VS1), and no more than 1.3 times it.
//! - approach: no less than 1.25 times the model's stall with the flaps of the landing,
//!   and no more than 1.6 times it: about the 1.3 times the rule asks of
//!   a reference approach speed (14 CFR 23.73), and an approach that is
//!   still an approach at the top of a published range. A transport's is
//!   1.23 times it (14 CFR 25.125), less 4 % for the model's stall.
//! - cruise: the model reaches it in level flight at full throttle at its
//!   altitude, to within 4 %, the handbook tests' tolerance for top speeds.
//! - never exceed: above the model's greatest speed in level flight at
//!   sea level. The model has no structure, and so no structural limit to
//!   hold the figure to; only that level flight does not pass it.
//!
//! A helicopter has no rotation and no stall to hold a speed to. Its best
//! climb is where level flight takes the least power, to within 3 % of that
//! power; its continuous power holds the cruise, and not the speed never to
//! exceed; and its approach is no faster than its cruise, and no slower than
//! the speed at which level flight takes 1.1 times the least power.
//!
//! An aircraft's own airspeed calibration (`airspeed_calibration` in its
//! reference data) takes indicated airspeeds to calibrated ones; without
//! one they are taken as calibrated. The table is extended along its
//! last two points past its end: the 172S's goes to 160 KIAS, its Vne
//! is 163, and the handbook's own figure 2-1 puts that at 160 KCAS,
//! which the extension gives. At these heights calibrated and
//! equivalent airspeeds are the same to well under a knot, and the
//! simulation's indicated airspeed is equivalent airspeed.
//!
//! Stalls are flown as a handbook's are: power off, slowing a knot a
//! second (`measure::stall_flown`), at 3000 ft.

use flightlab::reference::Reference;
use flightlab::{Day, FEET_PER_MINUTE, FOOT, KNOT, measure};
use serde_json::Value;
use sim::Aircraft;


/// One of an aircraft's speeds in the list.
struct Speed {
    unit: String,
    low: f64,
    high: f64,
    altitude_ft: Option<f64>,
    flap: Option<f64>,
}

/// Where one of an aircraft's speeds comes from.
fn speed_provenance(entry: &Value, kind: &str) -> String {
    let s = entry["speeds"].as_array().and_then(|l| l.iter().find(|s| s["kind"] == kind));
    s.and_then(|s| s["provenance"].as_str()).unwrap_or("").to_string()
}

fn speed(entry: &Value, kind: &str) -> Option<Speed> {
    let s = entry["speeds"].as_array()?.iter().find(|s| s["kind"] == kind)?;
    Some(Speed {
        unit: s["unit"].as_str()?.to_string(),
        low: s["low"].as_f64()?,
        high: s["high"].as_f64()?,
        altitude_ft: s["altitude_ft"].as_f64(),
        flap: s["flap"].as_f64(),
    })
}

fn symbol(entry: &Value, kind: &str) -> String {
    let s = entry["speeds"].as_array().and_then(|all| all.iter().find(|s| s["kind"] == kind));
    s.and_then(|s| s["symbol"].as_str()).unwrap_or("").to_string()
}

/// An aircraft of the list, with what it needs to read its airspeeds.
struct Flown {
    id: String,
    ac: Aircraft,
    reference: Reference,
}

impl Flown {
    /// A calibrated airspeed, kt, for an indicated, calibrated or
    /// equivalent one, with the flaps at `flaps_deg` (0 up; f64::MAX for
    /// the most the calibration table has).
    fn calibrated(&self, unit: &str, kt: f64, flaps_deg: f64) -> f64 {
        let Some(table) = self.reference.find("airspeed_calibration").filter(|_| unit == "KIAS") else {
            assert!(matches!(unit, "KIAS" | "KCAS" | "KEAS"), "{}: {unit} is not an airspeed the pilot reads", self.id);
            return kt;
        };
        let flaps = table.rows().map(|r| r.get("flaps_deg")).filter(|&f| f <= flaps_deg).fold(0.0, f64::max);
        let points: Vec<(f64, f64)> = table
            .rows()
            .filter(|r| r.text("static_source") == "normal" && r.get("flaps_deg") == flaps)
            .map(|r| (r.get("kias"), r.get("kcas")))
            .collect();
        // Straight lines between the table's points, and on past its last
        // two: a never exceed speed may lie a little beyond the table.
        let i = points.windows(2).position(|w| kt <= w[1].0).unwrap_or(points.len() - 2);
        let ((x0, y0), (x1, y1)) = (points[i], points[i + 1]);
        y0 + (y1 - y0) * (kt - x0) / (x1 - x0)
    }

    /// The model's stall, KEAS, flown at 3000 ft with the flap lever at
    /// `flap`, 0 to 1.
    fn stall(&self, flap: f64) -> f64 {
        // As far above the ground as in tools/aircraft/model_speeds.rs.
        let height = 3000.0 * FOOT;
        Day { elevation: height - 4000.0, ..Day::STANDARD }.earth(|earth| {
            let steady = measure::stall_speed_steady(&self.ac, earth, height, flap);
            measure::stall_flown(&self.ac, earth, height, flap, 1.3 * steady).0 / KNOT
        })
    }
}

/// `low` or `low–high`, to `places` decimals.
fn range(low: f64, high: f64, places: usize) -> String {
    if low == high { format!("{low:.places$}") } else { format!("{low:.places$}–{high:.places$}") }
}

/// A day aloft: a standard day with the ground far below the height to
/// fly at, m.
fn aloft(pressure_altitude_ft: f64) -> (Day, f64) {
    let height = pressure_altitude_ft * FOOT;
    (Day { elevation: height - 1000.0, ..Day::STANDARD }, height)
}

fn aircraft() -> Vec<(Value, Flown)> {
    // The list with the aircraft under test alone (aircraft.bzl).
    let manifest = std::env::var("MANIFEST").expect("MANIFEST, the list of aircraft");
    let text = std::fs::read_to_string(&manifest).unwrap_or_else(|e| panic!("{manifest}: {e}"));
    let list: Vec<Value> = serde_json::from_str(&text).expect("a list of aircraft");
    list.into_iter()
        .map(|entry| {
            let id = entry["id"].as_str().expect("an id").to_string();
            let ac = flightlab::load(entry["flight"].as_str().expect("a flight model"));
            let reference = Reference::load(format!("assets/aircraft/{id}/reference"));
            (entry, Flown { id, ac, reference })
        })
        .collect()
}

/// What each check found, for the log, and what was wrong.
#[derive(Default)]
struct Findings {
    lines: Vec<String>,
    wrong: Vec<String>,
}

impl Findings {
    fn check(&mut self, ok: bool, line: String) {
        println!("{line}");
        if !ok {
            self.wrong.push(line.clone());
        }
        self.lines.push(line);
    }
}

#[test]
fn every_aircraft_has_its_speeds() {
    for (entry, f) in aircraft() {
        let speeds = entry["speeds"].as_array().cloned().unwrap_or_default();
        let kinds: Vec<&str> = speeds.iter().filter_map(|s| s["kind"].as_str()).collect();
        let all = ["rotation", "best_climb", "approach", "cruise", "never_exceed"];
        assert_eq!(kinds, all[usize::from(f.ac.helicopter.is_some())..], "{}", f.id);
        for s in &speeds {
            let provenance = s["provenance"].as_str().unwrap_or("");
            assert!(["published", "reported", "rule", "model"].contains(&provenance), "{}: {s}", f.id);
            assert!(!s["source"].as_str().unwrap_or("").is_empty(), "{}: no source for {s}", f.id);
        }
    }
}

#[test]
fn the_speeds_agree_with_the_flight_model() {
    // Each aircraft on a thread of its own, and so each of its stalls,
    // which are flown and are most of the time this takes.
    let aircraft = aircraft();
    let found: Vec<Findings> = std::thread::scope(|scope| {
        let flying: Vec<_> = aircraft.iter().map(|(entry, f)| scope.spawn(move || agrees(entry, f))).collect();
        flying.into_iter().map(|thread| thread.join().expect("an aircraft's checks")).collect()
    });
    let wrong: Vec<String> = found.into_iter().flat_map(|findings| findings.wrong).collect();
    assert!(wrong.is_empty(), "the flight model disagrees with the book:\n{}", wrong.join("\n"));
}

/// The same of a helicopter's.
fn agrees_hovering(entry: &Value, f: &Flown) -> Findings {
    let mut findings = Findings::default();
    let kt = |kind: &str| {
        let s = speed(entry, kind).unwrap_or_else(|| panic!("{}: no {kind}", f.id));
        // A cruise is a true airspeed at its altitude.
        if s.unit == "KTAS" { s.low } else { f.calibrated(&s.unit, s.low, 0.0) }
    };
    let power = |altitude: f64, kt: f64| {
        let (day, height) = aloft(altitude);
        day.earth(|earth| flightlab::hover::power(&f.ac, earth, height, kt * KNOT, 0.0)).map_or(f64::INFINITY, |found| found.0)
    };
    let (slowest, least) = (30..90).step_by(3).map(|kt| (f64::from(kt), power(0.0, f64::from(kt)))).min_by(|a, b| a.1.total_cmp(&b.1)).expect("a speed");
    let vy = kt("best_climb");
    findings.check(power(0.0, vy) <= 1.03 * least, format!("{}: at Vy, {vy:.0} KCAS, level flight takes {:.0} kW; the least is {:.0} kW at {slowest:.0}", f.id, power(0.0, vy) / 1e3, least / 1e3));
    let approach = kt("approach");
    findings.check(approach <= kt("cruise") && power(0.0, approach) <= 1.1 * least, format!("{}: approach at {approach:.0} KCAS takes {:.0} kW", f.id, power(0.0, approach) / 1e3));
    let most = f.ac.description.engine.as_ref().expect("an engine").continuous_power();
    let altitude = speed(entry, "cruise").and_then(|s| s.altitude_ft).expect("a cruise's altitude");
    let cruise = power(altitude, kt("cruise"));
    findings.check(cruise <= most, format!("{}: cruise {:.0} KTAS at {altitude:.0} ft takes {:.0} kW of {:.0}", f.id, kt("cruise"), cruise / 1e3, most / 1e3));
    let vne = kt("never_exceed");
    findings.check(power(0.0, vne) > most, format!("{}: level flight at {vne:.0} KCAS, never to be exceeded, takes {:.0} kW of {:.0}", f.id, power(0.0, vne) / 1e3, most / 1e3));
    findings
}

/// What the checks of one aircraft's speeds found.
fn agrees(entry: &Value, f: &Flown) -> Findings {
    if f.ac.helicopter.is_some() {
        return agrees_hovering(entry, f);
    }
    let mut findings = Findings::default();
    {
        let vr = speed(entry, "rotation").expect("a rotation speed");
        let flap = vr.flap.unwrap_or(0.0);
        // The approach's flaps, or all of them.
        let landing_flap = speed(entry, "approach").and_then(|s| s.flap).unwrap_or(1.0);
        let (stall_clean, stall_full, stall_takeoff) = std::thread::scope(|scope| {
            let clean = scope.spawn(|| f.stall(0.0));
            let full = scope.spawn(|| f.stall(landing_flap));
            let takeoff = (flap != 0.0).then(|| scope.spawn(|| f.stall(flap)));
            let clean = clean.join().expect("a stall");
            (clean, full.join().expect("a stall"), takeoff.map_or(clean, |thread| thread.join().expect("a stall")))
        });
        println!("{}: {:.0} kg, stalls at {stall_clean:.1} KEAS flaps up, {stall_full:.1} KEAS with the flap lever at {landing_flap:.2}", f.id, f.ac.mass);

        for s in entry["speeds"].as_array().into_iter().flatten() {
            let Some(compare) = s.get("compare") else { continue };
            let (value, other) = (s["low"].as_f64().unwrap_or(f64::NAN), compare["value"].as_f64().unwrap_or(f64::NAN));
            let tolerance = compare["tolerance"].as_f64().unwrap_or(0.0);
            findings.check(
                (value - other).abs() <= tolerance * other,
                format!(
                    "{}: {} {value:.0} {} ({}) against {other:.0} {} ({})",
                    f.id, s["kind"].as_str().unwrap_or(""), s["unit"].as_str().unwrap_or(""), s["provenance"].as_str().unwrap_or(""),
                    compare["unit"].as_str().unwrap_or(""), compare["source"].as_str().unwrap_or("")
                ),
            );
        }
        let vy = speed(entry, "best_climb").expect("a best climb speed");
        let published = f.calibrated(&vy.unit, vy.low, 0.0);
        let (day, height) = aloft(0.0);
        let (best, rate) = measure::best_climb(&f.ac, day, height, 1.05 * stall_clean * KNOT, 3.0 * stall_clean * KNOT)
            .map(|(speed, rate)| (speed / KNOT, rate / FEET_PER_MINUTE))
            .expect("a climb that trims");
        let modelled = speed_provenance(entry, "best_climb") == "model";
        let at_vy = day.earth(|earth| {
            let t = measure::climb(&f.ac, earth, height, published * KNOT, 1.0, 0.0);
            t.converged.then(|| measure::rate_of_climb(&t) / FEET_PER_MINUTE)
        });
        findings.check(
            if modelled { (published - best).abs() <= 1.0 } else { at_vy.is_some_and(|at_vy| at_vy >= 0.98 * rate) },
            format!(
                "{}: Vy {:.0} {} is {published:.1} KCAS, where the model climbs at {} ft/min; it climbs fastest at {best:.0} KEAS, {rate:.0} ft/min",
                f.id,
                vy.low,
                vy.unit,
                at_vy.map_or("no trimmed climb,".into(), |r| format!("{r:.0}")),
            ),
        );
        let rotation = f.calibrated(&vr.unit, vr.low, 0.0);
        let margin = rotation / stall_takeoff;
        findings.check(
            (1.0..=1.30).contains(&margin),
            format!(
                "{}: Vr {:.0} {} is {rotation:.1} KCAS, {margin:.2} times the model's stall with the flap lever at {flap:.2}, {stall_takeoff:.1} KEAS",
                f.id, vr.low, vr.unit
            ),
        );
        if let Some(app) = speed(entry, "approach") {
            let (low, high) = (f.calibrated(&app.unit, app.low, f64::MAX), f.calibrated(&app.unit, app.high, f64::MAX));
            let (low_margin, high_margin) = (low / stall_full, high / stall_full);
            let transport = f.ac.description.structure.as_ref().is_some_and(|s| s.landing_mass.is_some());
            let least = if transport { 1.18 } else { 1.25 };
            findings.check(
                low_margin >= least && high_margin <= 1.6,
                format!(
                    "{}: approach {} {} is {} KCAS, {} times the model's stall with the flaps of the landing",
                    f.id,
                    range(app.low, app.high, 0),
                    app.unit,
                    range(low, high, 1),
                    range(low_margin, high_margin, 2)
                ),
            );
        }
        let cruise = speed(entry, "cruise").expect("a cruise speed");
        assert_eq!(cruise.unit, "KTAS", "{}: a cruise is a true airspeed", f.id);
        let altitude = cruise.altitude_ft.expect("a cruise's altitude");
        let (day, height) = aloft(altitude);
        let top = day.earth(|earth| {
            let t = measure::full_throttle_level(&f.ac, earth, height, cruise.low * KNOT);
            assert!(t.converged, "{}: no level flight at full throttle at {altitude} ft", f.id);
            t.steady.speed / KNOT
        });
        findings.check(
            top >= 0.96 * cruise.low,
            format!("{}: cruise {:.0} KTAS at {altitude:.0} ft; the model's full throttle there gives {top:.0} KTAS", f.id, cruise.low),
        );
        let vne = speed(entry, "never_exceed").expect("a never exceed speed");
        let limit = f.calibrated(&vne.unit, vne.low, 0.0);
        let (day, height) = aloft(0.0);
        let level = day.earth(|earth| {
            let t = measure::full_throttle_level(&f.ac, earth, height, 0.8 * limit * KNOT);
            assert!(t.converged, "{}: no level flight at full throttle at sea level", f.id);
            t.steady.speed / KNOT
        });
        // A never exceed speed is a dive's. A transport's greatest operating
        // speed is one that its crew keeps, and its thrust can pass it.
        let operating = symbol(entry, "never_exceed") == "Vmo";
        findings.check(
            (level < limit) != operating,
            format!("{}: never exceed {:.0} {} is {limit:.0} KCAS; the model's top speed level at sea level is {level:.0} KEAS", f.id, vne.low, vne.unit),
        );
    }
    findings
}
