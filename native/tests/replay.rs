//! A recorded flight replays to the same pictures (record/README.md,
//! "Replay"), on SwiftShader.
//!
//! 1. The program flies a scene with no window for 10 s at 60 Hz,
//!    recording, and writes the pictures of two frames, each more than
//!    `replay::WARM` (5 s) after the start.
//! 2. The program replays the record with no window and writes the
//!    stills of the same frames, by their recorded times.
//! 3. The program replays the record a second time. The two replays'
//!    stills are the same, pixel for pixel: a replay for pictures draws
//!    the frames the flight drew, and only those. The replayed aircraft
//!    is where the recorded one was in every frame.
//! 4. Each still is the picture flown within `FLOWN`, and its mean
//!    moved less than `gallery::SHIFT`.
//!
//! The pictures need a GPU: the headless test of the same replay
//! (app/tests/headless_replay.rs) holds the flight with input in the
//! suite. Manual: the action carries the site.

#[path = "launch.rs"]
#[allow(dead_code)]
mod launch;

use std::fs;

/// The most pixels of a still that may differ from the flight's picture
/// (`gallery::CHANNEL_TOLERANCE`): five times `gallery::SAME`. Tiles
/// come in another order in a replay, and coplanar surfaces of two tiles
/// (a roof and a terrain patch) are then drawn in another order: on
/// 2026-12-13 some 40 single pixels of 230 400 differed, 0.018 to
/// 0.030 %, and none between two replays (README.md, "Limits").
const FLOWN: f64 = 5.0 * gallery::SAME;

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
    launch::run(&["--headless", "--query", QUERY, "--size", "640x360", "--fly-frames", "600", "--pictures-at", "330,590", "--record-dir", &s(&records), "--out", &s(&flown), "--timeout", "240"]);
    let pictures: serde_json::Value = serde_json::from_slice(&fs::read(flown.join("pictures.json")).unwrap()).unwrap();
    let pictures = pictures["pictures"].as_object().unwrap().clone();
    assert_eq!(pictures.len(), 2, "{pictures:?}");
    let stills: Vec<String> = pictures.values().map(|t| t.as_i64().unwrap().to_string()).collect();
    let said = launch::run(&["--headless", "--replay", &s(&records), "--stills", &stills.join(","), "--out", &s(&replayed), "--timeout", "240"]);
    eprintln!("{said}");
    let report: serde_json::Value = serde_json::from_slice(&fs::read(replayed.join("replay.json")).unwrap()).unwrap();
    assert_eq!(report["most_distance_m"], 0.0, "{report}");
    assert!(report["notes"].as_array().unwrap().is_empty(), "{report}");
    let again = out.join("again");
    launch::run(&["--headless", "--replay", &s(&records), "--stills", &stills.join(","), "--video", &s(&out.join("window.mp4")), "--out", &s(&again), "--timeout", "240"]);
    // The video lasts as long as the record by its clock, which is the
    // machine's: here longer than the 10 s flown.
    let video = fs::read(out.join("window.mp4")).unwrap();
    let frames = video::read(&video).unwrap().frames.len();
    assert!(frames > 300, "{frames} frames");
    // The terrain tiles each still was drawn with, by each replay, for
    // the message.
    let tiles = |dir: &std::path::Path| -> serde_json::Map<String, serde_json::Value> {
        let report: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("replay.json")).unwrap()).unwrap();
        report["stills"].as_array().unwrap().iter().map(|s| (s["still"].as_str().unwrap().to_string(), s.clone())).collect()
    };
    let (tiles_replayed, tiles_again) = (tiles(&replayed), tiles(&again));
    let mut failures = Vec::new();
    for utc in pictures.values() {
        let name = format!("still-{}.png", utc.as_i64().unwrap());
        let (r, a) = (&tiles_replayed[&name], &tiles_again[&name]);
        let d = gallery::difference(&fs::read(replayed.join(&name)).unwrap(), &fs::read(again.join(&name)).unwrap()).unwrap();
        eprintln!("{name}, replayed twice: {:.4}% of pixels differ; tiles {} and {}, recorded {}", d.share * 100.0, r["tiles"], a["tiles"], r["recorded_tiles"]);
        if d.share > 0.0 {
            failures.push(format!("{name}: two replays differ in {:.4}% of pixels", d.share * 100.0));
        }
    }
    for (name, utc) in &pictures {
        let still = format!("still-{}.png", utc.as_i64().unwrap());
        let a = fs::read(flown.join(name)).unwrap();
        let b = fs::read(replayed.join(still)).unwrap();
        let d = gallery::difference(&a, &b).unwrap();
        let line = format!("{name}: {:.4}% of pixels differ, the mean moved {:+.3} {:+.3} {:+.3}", d.share * 100.0, d.shift[0], d.shift[1], d.shift[2]);
        eprintln!("{line}");
        if d.share > FLOWN || d.shift.iter().any(|s| s.abs() > gallery::SHIFT) {
            failures.push(line);
            write_difference(&a, &b, &out.join(format!("difference-{name}")));
        }
    }
    assert!(failures.is_empty(), "not the same pictures:\n{}", failures.join("\n"));
}

/// The pixels that differ, magenta on the first picture darkened.
fn write_difference(a: &[u8], b: &[u8], path: &std::path::Path) {
    let ((width, a), (_, b)) = (gallery::pixels(a).unwrap(), gallery::pixels(b).unwrap());
    let rgba: Vec<u8> = a
        .iter()
        .zip(&b)
        .flat_map(|(p, q)| if p.iter().zip(q).any(|(x, y)| x.abs_diff(*y) > gallery::CHANNEL_TOLERANCE) { [255, 0, 255, 255] } else { [p[0] / 3, p[1] / 3, p[2] / 3, 255] })
        .collect();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(fs::File::create(path).unwrap()), width as u32, (a.len() / width) as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&rgba).unwrap();
}
