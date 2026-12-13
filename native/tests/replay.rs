//! A recorded flight replays to the same pictures (record/README.md,
//! "Replay"), on the GPU worker's NVIDIA card and Vulkan driver, or on
//! SwiftShader with `--renderer=software`.
//!
//! 1. The program flies a scene with no window for 4 s at 60 Hz,
//!    recording, and writes the pictures of two frames.
//! 2. The program replays the record with no window and writes the
//!    stills of the same frames, by their recorded times.
//! 3. Each still is the same picture as the one flown, within the
//!    gallery's limit (`gallery::Difference::same`); the replayed
//!    aircraft is where the recorded one was in every frame.
//!
//! The pictures need a GPU: the headless test of the same replay
//! (app/tests/headless_replay.rs) holds the flight with input in the
//! suite. Manual: the action carries the site.

#[path = "launch.rs"]
#[allow(dead_code)]
mod launch;

use std::fs;

/// A scene with the ground, buildings and water in it, by day, moving.
const QUERY: &str = "?lat=37.79&lon=-122.39&agl=300&heading=250&date=2026-04-20&time=17:30&camera=chase";

#[test]
fn a_recorded_flight_replays_to_the_same_pictures() {
    let out = launch::outputs();
    let records = out.join("records");
    let flown = out.join("flown");
    let replayed = out.join("replayed");
    let _ = fs::remove_dir_all(&records);
    let s = |p: &std::path::Path| p.to_str().unwrap().to_string();
    launch::run(&["--headless", "--query", QUERY, "--size", "640x360", "--fly-frames", "240", "--pictures-at", "60,230", "--record-dir", &s(&records), "--out", &s(&flown), "--timeout", "240"]);
    let pictures: serde_json::Value = serde_json::from_slice(&fs::read(flown.join("pictures.json")).unwrap()).unwrap();
    let pictures = pictures["pictures"].as_object().unwrap().clone();
    assert_eq!(pictures.len(), 2, "{pictures:?}");
    let stills: Vec<String> = pictures.values().map(|t| t.as_i64().unwrap().to_string()).collect();
    let said = launch::run(&["--headless", "--replay", &s(&records), "--stills", &stills.join(","), "--out", &s(&replayed), "--timeout", "240"]);
    eprintln!("{said}");
    let report: serde_json::Value = serde_json::from_slice(&fs::read(replayed.join("replay.json")).unwrap()).unwrap();
    assert_eq!(report["most_distance_m"], 0.0, "{report}");
    assert!(report["notes"].as_array().unwrap().is_empty(), "{report}");
    let mut failures = Vec::new();
    for (name, utc) in &pictures {
        let a = fs::read(flown.join(name)).unwrap();
        let b = fs::read(replayed.join(format!("still-{}.png", utc.as_i64().unwrap()))).unwrap();
        let d = gallery::difference(&a, &b).unwrap();
        let line = format!("{name}: {:.4}% of pixels differ, the mean moved {:+.3} {:+.3} {:+.3}", d.share * 100.0, d.shift[0], d.shift[1], d.shift[2]);
        eprintln!("{line}");
        if !d.same() {
            failures.push(line);
        }
    }
    assert!(failures.is_empty(), "not the same pictures:\n{}", failures.join("\n"));
}
