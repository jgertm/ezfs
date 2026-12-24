//! The level a flight settles at is where the next one starts (app/src/fidelity.rs, "Saved"): in the native program,
//! whose window comes to its size only after it has opened. The controller is fed (`fidelity=fed`).

use serde_json::{Value, json};

/// The Deck's picture, and the window's size before it has that.
const SIZE: (u32, u32) = (1280, 800);
const BEFORE: (u32, u32) = (800, 600);
const QUERY: &str = "?agl=900&speed=60&heading=310&date=2026-04-20&time=17:30&fidelity=fed";

#[test]
fn a_flight_starts_at_the_level_of_the_last() {
    let file = std::path::PathBuf::from(std::env::var("TEST_TMPDIR").expect("TEST_TMPDIR")).join("data/fidelity.json");
    app::native::keep_level_in(file.clone());
    let query = format!("{QUERY}&{}", headless::PLAIN);
    // A GPU that takes 19 ms at full scale, for 20 s at 60 Hz.
    let mut sim = headless::start(&query, SIZE);
    headless::frames(&mut sim, 1);
    assert_eq!(headless::json(&sim, "data-fidelity")["first"]["saved"], false);
    let mut settled = Value::Null;
    for n in 0..1200 {
        let now = n as f64 * 1000.0 / 60.0;
        let scale = settled["scale"].as_f64().unwrap_or(1.0);
        let gpu = 19.0 * scale * scale;
        let said = sim.feed_fidelity(&json!([{"tick": now}, {"frame": [now, gpu.max(1000.0 / 60.0), 5.0, gpu]}]).to_string()).expect("fed");
        settled = serde_json::from_str(&said).expect("data-fidelity is JSON");
    }
    assert!(settled["scale"].as_f64().unwrap() < 1.0, "{settled}");
    let kept = std::time::Instant::now();
    while !std::fs::read(&file).is_ok_and(|b| serde_json::from_slice::<Value>(&b).is_ok_and(|v| v["scale"] == settled["scale"])) {
        assert!(kept.elapsed().as_secs() < 20, "the level was not kept in {}", file.display());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    drop(sim);

    let mut next = headless::start(&query, BEFORE);
    headless::frames(&mut next, 1);
    assert_eq!(headless::json(&next, "data-fidelity")["first"]["saved"], false, "another size has no level kept");
    next.resize(SIZE.0, SIZE.1);
    headless::frames(&mut next, 1);
    let first = &headless::json(&next, "data-fidelity")["first"];
    assert_eq!((&first["saved"], &first["scale"], &first["rung"]), (&json!(true), &settled["scale"], &settled["rung"]), "{first}");
}
