//! Telemetry from the page to the server it was loaded from
//! (`app/src/beacon.rs`, `telemetry::Record`), end to end: the page
//! opened without `telemetry` posts nothing; opened with it, it says so
//! in its panel, and the server's file has a start record naming the
//! adapter and a record for each second whose frames, steps and counts
//! agree with what the page itself shows.

mod page;

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use browser::Chrome;
use page::{number, text};
use telemetry::{Body, Record};

/// The records of every session in `dir`, file by file.
fn sessions(dir: &Path) -> Vec<Vec<Record>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    files.sort();
    files
        .iter()
        .map(|file| {
            std::fs::read_to_string(file)
                .unwrap_or_else(|e| panic!("{}: {e}", file.display()))
                .lines()
                .map(|line| Record::from_json(line).unwrap_or_else(|e| panic!("{}: {e}: {line}", file.display())))
                .collect()
        })
        .collect()
}

/// Lets the page run `seconds` of real time.
fn run(chrome: &mut Chrome, seconds: f64) -> io::Result<()> {
    chrome.evaluate(&format!("new Promise(done => setTimeout(() => done(true), {}))", seconds * 1000.0))?;
    Ok(())
}

/// Requests the page has made to the telemetry's address.
fn posted(chrome: &mut Chrome) -> io::Result<f64> {
    number(chrome, "performance.getEntriesByType('resource').filter(e => new URL(e.name).pathname === '/telemetry').length")
}

#[test]
fn the_page_streams_telemetry_only_when_asked() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("telemetry");
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let _server = gallery::serve(Path::new(&server), &["--telemetry-dir", dir.to_str().expect("a path")])?;
    let chrome = &mut Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    let complete = "performance.getEntriesByName('flightsim:complete').length > 0";

    // Without the setting: nothing is posted, nothing is kept, and the
    // panel says nothing of it.
    chrome.open(&format!("http://localhost:{}/?{}", _server.port, page::DAY))?;
    chrome.wait_for(complete, chrome.patience())?;
    run(chrome, 2.5)?;
    assert_eq!(posted(chrome)?, 0.0, "posted without telemetry");
    assert_eq!(text(chrome, "telemetry")?, "");
    assert!(sessions(&dir).is_empty(), "kept without telemetry");

    // With it.
    chrome.open(&format!("http://localhost:{}/?telemetry&{}", _server.port, page::DAY))?;
    chrome.wait_for(complete, chrome.patience())?;
    assert_eq!(text(chrome, "telemetry")?, "telemetry");
    chrome.wait_for("document.getElementById('fps').textContent !== '–'", Duration::from_secs(30))?;
    run(chrome, 4.5)?;
    // What the page shows now, and the record of the second it is in
    // (the server has it a moment later).
    let shown = (number(chrome, "Number(document.getElementById('fps').textContent)")?, text(chrome, "draws")?, text(chrome, "triangles")?);
    run(chrome, 1.5)?;
    let sessions = sessions(&dir);
    // The session's file, kept with the test's outputs to read
    // (bazel-testlogs/app/telemetry_test/test.outputs).
    if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        for file in std::fs::read_dir(&dir)?.flatten() {
            std::fs::copy(file.path(), Path::new(&out).join(file.file_name()))?;
        }
    }
    assert_eq!(sessions.len(), 1, "one session");
    let records = &sessions[0];
    let Body::Start(start) = &records[0].body else { panic!("the first record is not the start: {:?}", records[0]) };
    let adapter = start.adapter.as_ref().expect("the start names the adapter");
    assert!(!(adapter.vendor.is_empty() && adapter.description.is_empty()), "an adapter with no name: {adapter:?}");
    assert!(adapter.limits.contains_key("maxTextureDimension2D"), "{adapter:?}");
    assert!(start.user_agent.contains("Chrome"), "{}", start.user_agent);
    assert!(start.settings.contains("telemetry"));
    assert!(start.canvas[0] > 0 && start.device_pixel_ratio > 0.0);
    assert_eq!(start.build["hot_reload"], serde_json::Value::Bool(false), "{}", start.build);
    for (n, record) in records.iter().enumerate() {
        assert_eq!(record.n, n as u64, "records in order");
        assert_eq!(record.session, records[0].session);
    }
    let seconds: Vec<&telemetry::Second> = records.iter().filter_map(|r| if let Body::Second(s) = &r.body { Some(s) } else { None }).collect();
    assert!(seconds.len() >= 4, "{} seconds recorded", seconds.len());
    for s in &seconds {
        assert!((0.9..1.5).contains(&s.seconds), "a record of {} s", s.seconds);
        assert!(s.calls >= s.frames_rendered && s.frames_rendered > 0, "{s:?}");
        assert!(s.most_in_flight as usize <= 4, "{s:?}");
        // The steps the page times, and their sum.
        for step in ["hud", "the rest", "render: view", "total"] {
            assert!(s.laps.contains_key(step), "no {step} in {:?}", s.laps);
        }
        let sum: f64 = s.laps.iter().filter(|(name, _)| *name != "total").map(|(_, ms)| ms).sum();
        assert!((sum - s.laps["total"]).abs() < 0.01 * s.laps.len() as f64, "{:?}", s.laps);
        // The camera stands at Palo Alto's runway.
        assert!((s.camera[0] - 37.46).abs() < 0.01 && (s.camera[1] + 122.115).abs() < 0.01, "{:?}", s.camera);
        assert!(s.sim_rate > 0.0 && s.sim_rate < 1.1, "{}", s.sim_rate);
        assert!(s.messages.is_empty(), "{:?}", s.messages);
    }
    // The GPU's time where the worker's Chrome measures it, by pass,
    // once frames' times come back; and where it is not, why not.
    for s in &seconds {
        assert_eq!(s.gpu.is_none(), s.gpu_unmeasured.is_some(), "{s:?}");
    }
    assert!(start.timestamp_query, "the worker's Chrome measures the GPU's time");
    let gpu = seconds.last().and_then(|s| s.gpu.as_ref()).expect("the GPU's time in the last second");
    assert!(gpu.contains_key("scene") && gpu["frame"] > 0.0, "{gpu:?}");
    // The last second against what the page showed in it: its frame
    // rate, and its counts of the frame drawn.
    let last = seconds.last().expect("a second");
    let rate = last.frames_drawn as f64 / last.seconds;
    assert!((rate - shown.0).abs() <= 0.3 * shown.0.max(rate) + 2.0, "{rate:.1} frames a second recorded, {} shown", shown.0);
    assert_eq!(last.draws.to_string(), shown.1, "draws");
    assert_eq!(format!("{:.0}", last.triangles as f64 / 1000.0), shown.2, "thousands of triangles");
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
