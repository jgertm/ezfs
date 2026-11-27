//! Each aircraft's speeds for the pilot, as the page's list of aircraft
//! has them (`aircraft.json`, from each airframe file's `[speeds]`), held
//! to its flight model where the model can say something about them:
//!
//! - best climb (Vy): within 10 % of the speed at which the model climbs
//!   fastest, at full throttle, flaps up, at sea level on a standard day
//!   and its reference loading. The curve of climb against speed is flat
//!   at its top, so that a few knots either way cost little.
//! - rotation (Vr): 5 to 30 % above the model's stall with flaps up,
//!   the margin a handbook's rotation speed has over the stall.
//! - approach: no less than 1.25 times the model's stall with full flap,
//!   and no more than 1.6 times it: about the 1.3 times the rule asks of
//!   a reference approach speed (14 CFR 23.73), and an approach that is
//!   still an approach at the top of a published range.
//! - cruise: the model reaches it in level flight at full throttle at its
//!   altitude, to within 4 %, the handbook tests' tolerance for top speeds.
//! - never exceed: above the model's greatest speed in level flight at
//!   sea level. The model has no structure, and so no structural limit to
//!   hold the figure to; only that level flight does not pass it.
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

const MANIFEST: &str = "assets/aircraft.json";

/// One of an aircraft's speeds in the list.
struct Speed {
    unit: String,
    low: f64,
    high: f64,
    altitude_ft: Option<f64>,
}

fn speed(entry: &Value, kind: &str) -> Option<Speed> {
    let s = entry["speeds"].as_array()?.iter().find(|s| s["kind"] == kind)?;
    Some(Speed {
        unit: s["unit"].as_str()?.to_string(),
        low: s["low"].as_f64()?,
        high: s["high"].as_f64()?,
        altitude_ft: s["altitude_ft"].as_f64(),
    })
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
        let (day, height) = aloft(3000.0);
        day.earth(|earth| {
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
    let text = std::fs::read_to_string(MANIFEST).unwrap_or_else(|e| panic!("{MANIFEST}: {e}"));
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
        let listed = entry["speeds"].as_array().map_or(0, Vec::len);
        let why = entry["speeds_unpublished"].as_str().unwrap_or("");
        assert!(listed == 5 || !why.is_empty(), "{}: {listed} of 5 speeds, and no word of why", f.id);
        for kind in ["cruise", "never_exceed"] {
            assert!(speed(&entry, kind).is_some(), "{}: no {kind} speed", f.id);
        }
    }
}

#[test]
fn the_speeds_agree_with_the_flight_model() {
    let mut findings = Findings::default();
    for (entry, f) in aircraft() {
        let stall_clean = f.stall(0.0);
        let stall_full = f.stall(1.0);
        println!("{}: {:.0} kg, stalls at {stall_clean:.1} KEAS flaps up, {stall_full:.1} KEAS full flap", f.id, f.ac.mass);

        if let Some(vy) = speed(&entry, "best_climb") {
            let published = f.calibrated(&vy.unit, vy.low, 0.0);
            let (day, height) = aloft(0.0);
            let best = day.earth(|earth| {
                let speeds = (1.05 * stall_clean).ceil() as i32..=(3.0 * stall_clean) as i32;
                speeds
                    .filter_map(|kt| {
                        let t = measure::climb(&f.ac, earth, height, kt as f64 * KNOT, 1.0, 0.0);
                        t.converged.then(|| (kt as f64, measure::rate_of_climb(&t) / FEET_PER_MINUTE))
                    })
                    .fold((0.0, f64::MIN), |a, b| if b.1 > a.1 { b } else { a })
            });
            findings.check(
                (published - best.0).abs() <= 0.10 * best.0,
                format!(
                    "{}: Vy {:.0} {} is {published:.1} KCAS; the model climbs fastest at {:.0} KEAS, {:.0} ft/min",
                    f.id, vy.low, vy.unit, best.0, best.1
                ),
            );
        }
        if let Some(vr) = speed(&entry, "rotation") {
            let published = f.calibrated(&vr.unit, vr.low, 0.0);
            let margin = published / stall_clean;
            findings.check(
                (1.05..=1.30).contains(&margin),
                format!("{}: Vr {:.0} {} is {published:.1} KCAS, {margin:.2} times the model's stall flaps up", f.id, vr.low, vr.unit),
            );
        }
        if let Some(app) = speed(&entry, "approach") {
            let (low, high) = (f.calibrated(&app.unit, app.low, f64::MAX), f.calibrated(&app.unit, app.high, f64::MAX));
            let (low_margin, high_margin) = (low / stall_full, high / stall_full);
            findings.check(
                low_margin >= 1.25 && high_margin <= 1.6,
                format!(
                    "{}: approach {} {} is {} KCAS, {} times the model's stall with full flap",
                    f.id,
                    range(app.low, app.high, 0),
                    app.unit,
                    range(low, high, 1),
                    range(low_margin, high_margin, 2)
                ),
            );
        }
        let cruise = speed(&entry, "cruise").expect("a cruise speed");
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

        let vne = speed(&entry, "never_exceed").expect("a never exceed speed");
        let limit = f.calibrated(&vne.unit, vne.low, 0.0);
        let (day, height) = aloft(0.0);
        let level = day.earth(|earth| {
            let t = measure::full_throttle_level(&f.ac, earth, height, 0.8 * limit * KNOT);
            assert!(t.converged, "{}: no level flight at full throttle at sea level", f.id);
            t.steady.speed / KNOT
        });
        findings.check(
            level < limit,
            format!("{}: never exceed {:.0} {} is {limit:.0} KCAS; the model's top speed level at sea level is {level:.0} KEAS", f.id, vne.low, vne.unit),
        );
    }
    assert!(findings.wrong.is_empty(), "the flight model disagrees with the book:\n{}", findings.wrong.join("\n"));
}
