//! The weight and balance menu in the real page, in the pinned headless
//! Chrome: opened with its key, filled in with the mouse and keyboard,
//! and applied; the aircraft standing on the runway then has the mass
//! and centre of gravity of its new loading, and sits higher, lighter.
//! Also that the flight is held while the menu is open, and that Escape
//! closes it without changing anything.

mod page;

use std::io;
use std::time::Duration;

use page::{fill, flight, frames, menu, number, open, press};

const POUND: f64 = 0.453_592_37;
const INCH: f64 = 0.0254;

/// The height of the airframe's datum once it has come to rest on its
/// springs: within a tenth of a millimetre over the last two seconds of
/// the simulation's clock. Two readings a second apart are not enough:
/// a newly loaded aircraft swings on its gear with a period of about
/// 1.6 s, slowly damped, and two readings either side of a trough are
/// the same while it is still moving (2026-11-29: 1.2507 m at a trough,
/// at rest 1.2518 m, by where the page's frames fell). The picture
/// settles when the terrain and the exposure have, which on a fast GPU
/// is before the aircraft dropped at the start has stopped bouncing.
fn at_rest(chrome: &mut browser::Chrome) -> io::Result<f64> {
    const SPAN: f64 = 2.0;
    let start = std::time::Instant::now();
    let mut seen: Vec<(f64, f64)> = Vec::new();
    loop {
        frames(chrome, 1)?;
        let now = flight(chrome)?;
        let (utc, height) = (
            now["utc"].as_f64().unwrap(),
            now["datum_height"].as_f64().unwrap(),
        );
        seen.push((utc, height));
        seen.retain(|&(t, _)| utc - t <= SPAN);
        if utc - seen[0].0 >= SPAN * 0.95 {
            let (low, high) = seen
                .iter()
                .fold((f64::MAX, f64::MIN), |(l, h), &(_, v)| (l.min(v), h.max(v)));
            if high - low < 1e-4 {
                return Ok(height);
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(600),
            "the aircraft did not come to rest: {now}"
        );
    }
}

#[test]
fn a_new_loading_is_judged_and_flown() -> io::Result<()> {
    let (_server, chrome) = &mut open(&format!("still&{}", page::DAY))?;
    let height = at_rest(chrome)?;
    let before = flight(chrome)?;
    assert_eq!(before["aircraft"], "Cessna 172S Skyhawk SP");
    // The reference loading: 2550 lb at FS 44.0.
    assert!(
        (before["mass"].as_f64().unwrap() / POUND - 2550.0).abs() < 0.1,
        "{before}"
    );
    assert!(
        (before["arm"].as_f64().unwrap() / INCH - 44.0).abs() < 0.01,
        "{before}"
    );

    // B opens it, with a field for each of the 172S's stations, from its
    // flight model file.
    press(chrome, "KeyB")?;
    assert_eq!(menu(chrome)?, "Weight & balance");
    let labels = chrome.evaluate("JSON.parse(document.body.dataset.pause).loading.stations")?;
    assert_eq!(
        labels,
        serde_json::json!([
            "Pilot and front passenger",
            "Rear passengers",
            "Baggage area 1",
            "Baggage area 2",
            "Fuel"
        ])
    );
    // The flight is held while it is open.
    let utc = flight(chrome)?["utc"].clone();
    frames(chrome, 5)?;
    assert_eq!(
        flight(chrome)?["utc"],
        utc,
        "the clock ran with the menu open"
    );

    // Escape closes it, and nothing changes.
    fill(chrome, "load-0", "100")?;
    page::pause_discard(chrome)?;
    assert_eq!(menu(chrome)?, "");
    frames(chrome, 2)?;
    assert_eq!(flight(chrome)?["mass"], before["mass"]);

    // Four people of 170 lb, 100 lb of baggage in area 1 and full tanks:
    // 1642 + 680 + 100 + 318 = 2740 lb, and 62.6 + 12.58 + 24.82 + 9.5 +
    // 15.26 = 124.76 thousand lb in, FS 45.53: over the weight, within
    // the arms.
    press(chrome, "KeyB")?;
    for (field, value) in [
        ("load-0", "340"),
        ("load-1", "340"),
        ("load-2", "100"),
        ("load-3", "0"),
        ("load-4", "53"),
    ] {
        fill(chrome, field, value)?;
    }
    let total = number(
        chrome,
        "JSON.parse(document.body.dataset.pause).loading.mass",
    )?;
    let arm = number(
        chrome,
        "JSON.parse(document.body.dataset.pause).loading.arm",
    )?;
    assert!(
        (total / POUND - 2740.0).abs() < 0.01,
        "{} lb",
        total / POUND
    );
    assert!((arm / INCH - 45.53).abs() < 0.01, "FS {}", arm / INCH);
    assert_eq!(
        page::pause(chrome)?["loading"]["within"],
        serde_json::json!([false, false])
    );
    let verdict = page::pause(chrome)?["rows"].to_string();
    // One verdict: how far it is outside the first category, the
    // normal (the utility's 540 lb over is the chart's to show).
    assert!(verdict.contains("Limits   190 lb over normal"), "{verdict}");

    // A pilot alone with 20 gal: 1642 + 170 + 120 = 1932 lb, and 62.6 +
    // 6.29 + 5.76 = 74.65 thousand lb in, FS 38.64: within both
    // categories.
    for (field, value) in [
        ("load-0", "170"),
        ("load-1", "0"),
        ("load-2", "0"),
        ("load-4", "20"),
    ] {
        fill(chrome, field, value)?;
    }
    let total = number(
        chrome,
        "JSON.parse(document.body.dataset.pause).loading.mass",
    )?;
    let arm = number(
        chrome,
        "JSON.parse(document.body.dataset.pause).loading.arm",
    )?;
    assert!(
        (total / POUND - 1932.0).abs() < 0.01,
        "{} lb",
        total / POUND
    );
    assert!((arm / INCH - 38.64).abs() < 0.01, "FS {}", arm / INCH);
    assert_eq!(
        page::pause(chrome)?["loading"]["within"],
        serde_json::json!([true, true])
    );

    // Applied with the mouse: the menu closes and the aircraft is loaded.
    page::pause_resume(chrome)?;
    assert_eq!(menu(chrome)?, "");
    // The page says what flies as it draws the next frame.
    frames(chrome, 1)?;
    let after = flight(chrome)?;
    assert!(
        (after["mass"].as_f64().unwrap() - total).abs() < 0.01,
        "{after}"
    );
    assert!(
        (after["arm"].as_f64().unwrap() - arm).abs() < 1e-4,
        "{after}"
    );

    // 618 lb lighter, and the weight 5.4 in further forward. The main
    // gear carries 640 lb less and lets the tail up; the nose gear
    // carries 22 lb more, and the datum, at the firewall just behind
    // it, comes down 3 mm and rests there: the aircraft stands, its
    // parking brake set. (`//assets/airports:kpao_model_test` has the
    // same without a browser. Before flights started with the brake
    // set, this waited for the datum to be 2 mm higher, which it was
    // only once the lighter aircraft had rolled off over the ground.)
    let lighter = at_rest(chrome)?;
    assert!(
        (-0.0045..-0.0015).contains(&(lighter - height)),
        "the datum went from {height} m to {lighter} m"
    );
    assert!(flight(chrome)?["ground_speed"].as_f64().unwrap() < 0.05);

    // And it says so when the menu is opened again.
    press(chrome, "KeyB")?;
    let now = page::pause(chrome)?;
    assert!((now["loading"]["mass"].as_f64().unwrap() / POUND - 1932.0).abs() < 0.1);
    page::pause_discard(chrome)?;

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
