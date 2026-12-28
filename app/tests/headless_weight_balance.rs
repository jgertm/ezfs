//! The weight and balance menu: opened with its key, filled in and
//! applied; the aircraft standing on the runway then has the mass and
//! centre of gravity of its new loading, and sits lower at its datum.
//! The flight is held while the menu is open, and a discard changes
//! nothing.

use headless::{discard, fill, flight, frames, menu, pause, press, resume, settled, step};
use serde_json::json;

const POUND: f64 = 0.453_592_37;
const INCH: f64 = 0.0254;

/// The height of the airframe's datum once it has come to rest on its
/// springs: within a tenth of a millimetre over two seconds of the
/// simulation's clock. Two readings a second apart are not enough: a
/// newly loaded aircraft swings on its gear with a period of about
/// 1.6 s, slowly damped, and two readings either side of a trough are
/// the same while it is still moving.
fn at_rest(sim: &mut headless::Sim) -> f64 {
    const SPAN: f64 = 2.0;
    let mut seen: Vec<(f64, f64)> = Vec::new();
    for _ in 0..6000 {
        step(sim);
        let now = flight(sim);
        let (utc, height) = (now["utc"].as_f64().unwrap(), now["datum_height"].as_f64().unwrap());
        seen.push((utc, height));
        seen.retain(|&(t, _)| utc - t <= SPAN);
        if utc - seen[0].0 >= SPAN * 0.95 {
            let (low, high) = seen.iter().fold((f64::MAX, f64::MIN), |(l, h), &(_, v)| (l.min(v), h.max(v)));
            if high - low < 1e-4 {
                return height;
            }
        }
    }
    panic!("the aircraft did not come to rest: {}", flight(sim));
}

fn loading(sim: &headless::Sim) -> (f64, f64) {
    let l = &pause(sim)["loading"];
    (l["mass"].as_f64().unwrap(), l["arm"].as_f64().unwrap())
}

#[test]
fn a_new_loading_is_judged_and_flown() {
    // In smooth air: it comes to rest soon, before the fuel it burns counts.
    let sim = &mut settled(&format!("?still&stepped&turbulence=off&date=2026-04-20&time=17:30&{}", headless::PLAIN), headless::SMALL);
    let height = at_rest(sim);
    let before = flight(sim);
    assert_eq!(before["aircraft"], "Cessna 172S Skyhawk SP");
    // The reference loading: 2550 lb at FS 44.0.
    assert!((before["mass"].as_f64().unwrap() / POUND - 2550.0).abs() < 0.1, "{before}");
    assert!((before["arm"].as_f64().unwrap() / INCH - 44.0).abs() < 0.01, "{before}");

    // B opens it, with a field for each of the 172S's stations, from its
    // flight model file.
    press(sim, "KeyB", "b");
    assert_eq!(menu(sim), "Weight & balance");
    assert_eq!(
        pause(sim)["loading"]["stations"],
        json!(["Pilot and front passenger", "Rear passengers", "Baggage area 1", "Baggage area 2", "Left fuel", "Right fuel"])
    );
    // The flight is held while it is open, whatever steps are asked.
    let utc = flight(sim)["utc"].clone();
    sim.set_body("data-steps", "5");
    frames(sim, 8);
    assert_eq!(flight(sim)["utc"], utc, "the clock ran with the menu open");
    sim.set_body("data-steps", "0");

    // A discard closes it, and nothing changes.
    fill(sim, "load-0", "100");
    discard(sim);
    assert_eq!(menu(sim), "");
    frames(sim, 2);
    assert_eq!(flight(sim)["mass"], before["mass"]);

    // Four people of 170 lb, 100 lb of baggage in area 1 and full tanks:
    // 1642 + 680 + 100 + 318 = 2740 lb, and 62.6 + 12.58 + 24.82 + 9.5 +
    // 15.26 = 124.76 thousand lb in, FS 45.53: over the weight, within
    // the arms.
    press(sim, "KeyB", "b");
    for (field, value) in [("load-0", "340"), ("load-1", "340"), ("load-2", "100"), ("load-3", "0"), ("load-4", "26.5"), ("load-5", "26.5")] {
        fill(sim, field, value);
    }
    let (total, arm) = loading(sim);
    assert!((total / POUND - 2740.0).abs() < 0.01, "{} lb", total / POUND);
    assert!((arm / INCH - 45.53).abs() < 0.01, "FS {}", arm / INCH);
    assert_eq!(pause(sim)["loading"]["within"], json!([false, false]));
    let verdict = pause(sim)["rows"].to_string();
    // One verdict: how far it is outside the first category, the
    // normal (the utility's 540 lb over is the chart's to show).
    assert!(verdict.contains("Limits   190 lb too heavy"), "{verdict}");

    // A pilot alone with 20 gal: 1642 + 170 + 120 = 1932 lb, and 62.6 +
    // 6.29 + 5.76 = 74.65 thousand lb in, FS 38.64: within both
    // categories.
    for (field, value) in [("load-0", "170"), ("load-1", "0"), ("load-2", "0"), ("load-4", "10"), ("load-5", "10")] {
        fill(sim, field, value);
    }
    let (total, arm) = loading(sim);
    assert!((total / POUND - 1932.0).abs() < 0.01, "{} lb", total / POUND);
    assert!((arm / INCH - 38.64).abs() < 0.01, "FS {}", arm / INCH);
    assert_eq!(pause(sim)["loading"]["within"], json!([true, true]));

    // Applied: the menu closes and the aircraft is loaded.
    resume(sim);
    frames(sim, 1);
    let after = flight(sim);
    assert!((after["mass"].as_f64().unwrap() - total).abs() < 0.01, "{after}");
    assert!((after["arm"].as_f64().unwrap() - arm).abs() < 1e-4, "{after}");

    // 618 lb lighter, and the weight 5.4 in further forward. The main
    // gear carries 670 lb less and lets the tail up; the nose gear
    // carries 50 lb more, and the datum, at the firewall just behind
    // it, comes down 8 mm and rests there: the aircraft stands, its
    // parking brake set (`//assets/airports:kpao_model_test`).
    let lighter = at_rest(sim);
    assert!((-0.0095..-0.006).contains(&(lighter - height)), "the datum went from {height} m to {lighter} m");
    assert!(flight(sim)["ground_speed"].as_f64().unwrap() < 0.05);

    // And it says so when the menu is opened again.
    press(sim, "KeyB", "b");
    assert!((pause(sim)["loading"]["mass"].as_f64().unwrap() / POUND - 1932.0).abs() < 0.1);
    discard(sim);
}
