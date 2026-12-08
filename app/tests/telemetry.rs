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

/// The records of every session in `dir`, file by file, each in the
/// order the page sent them (`n`): the server keeps them in the order
/// they came, and two beacons in flight may come either way round.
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
                .collect::<Vec<Record>>()
        })
        .map(|mut records| {
            records.sort_by_key(|r| r.n);
            records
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
    let complete = "performance.getEntriesByName('ezfs:complete').length > 0";

    // Without the setting: nothing is posted, nothing is kept, and the
    // panel says nothing of it.
    chrome.open(&format!("http://localhost:{}/?{}&{}", _server.port, page::COARSE, page::DAY))?;
    chrome.wait_for(complete, chrome.patience())?;
    run(chrome, 2.5)?;
    assert_eq!(posted(chrome)?, 0.0, "posted without telemetry");
    assert_eq!(text(chrome, "telemetry")?, "");
    assert!(sessions(&dir).is_empty(), "kept without telemetry");

    // With it.
    chrome.open(&format!("http://localhost:{}/?telemetry&{}&{}", _server.port, page::COARSE, page::DAY))?;
    chrome.wait_for(complete, chrome.patience())?;
    assert_eq!(text(chrome, "telemetry")?, "telemetry");
    chrome.wait_for("document.getElementById('fps').textContent !== '–'", Duration::from_secs(30))?;
    run(chrome, 4.5)?;
    // What the panel shows now and a record sent now, in one task of
    // the page, with no frame between them (`beacon::expose`); the
    // server has the record a moment later.
    let now = chrome.evaluate(
        "(() => { const panel = ['draws', 'triangles'].map(id => document.getElementById(id).textContent); \
         return [panel, JSON.parse(window.ezfsTelemetry())]; })()",
    )?;
    let (panel, sent) = (&now[0], &now[1]);
    let sent_record: Record = serde_json::from_value(sent["record"].clone()).expect("the record sent");
    let counted = sent["counted"].as_u64().expect("the frames the panel counted");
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
    // The watchdog's own records (web/watchdog.js) are numbered down from
    // the last a session may have: it says it listens, and nothing more.
    let (watchdog, records): (Vec<Record>, Vec<Record>) = sessions[0].iter().cloned().partition(|r| r.n >= 8192);
    assert!(
        matches!(watchdog.as_slice(), [Record { body: Body::Stage(s), .. }] if s.name == "watchdog"),
        "the watchdog's records: {watchdog:?}"
    );
    let records = &records;
    assert!(matches!(records[0].body, Body::Boot(_)), "the first record is not the boot: {:?}", records[0]);
    let start = records.iter().find_map(|r| if let Body::Start(s) = &r.body { Some(s) } else { None }).expect("a start record");
    let adapter = start.adapter.as_ref().expect("the start names the adapter");
    assert!(!(adapter.vendor.is_empty() && adapter.description.is_empty()), "an adapter with no name: {adapter:?}");
    assert!(adapter.limits.contains_key("maxTextureDimension2D"), "{adapter:?}");
    assert!(start.user_agent.contains("Chrome"), "{}", start.user_agent);
    assert!(start.settings.contains("telemetry"));
    assert!(start.canvas[0] > 0 && start.device_pixel_ratio > 0.0);
    assert!(start.build["compilation_mode"].is_string(), "{}", start.build);
    for (n, record) in records.iter().enumerate() {
        assert_eq!(record.n, n as u64, "every record, once");
        assert_eq!(record.session, records[0].session);
    }
    let seconds: Vec<&telemetry::Second> = records.iter().filter_map(|r| if let Body::Second(s) = &r.body { Some(s) } else { None }).collect();
    assert!(seconds.len() >= 4, "{} seconds recorded", seconds.len());
    // Each second's record covers the time since the second before, or
    // the first since the start record, a second at least; more where
    // the browser called for no frame for a while, as on a worker shared
    // by other pages. The start's stages are sent between them.
    let mut since: Option<f64> = None;
    for record in records {
        match &record.body {
            Body::Start(_) => since = Some(record.time),
            Body::Second(s) => {
                let last = since.expect("a second before the start record");
                // The record sent on demand covers what time there was.
                assert!(s.seconds >= 0.99 || record.n == sent_record.n, "a record of {} s", s.seconds);
                assert!((s.seconds * 1000.0 - (record.time - last)).abs() < 5.0, "{} s, and {} ms since the last", s.seconds, record.time - last);
                since = Some(record.time);
            }
            _ => {}
        }
    }
    // A second may render nothing where the browser called for no
    // frame (a worker shared by other pages stalls them for a second or
    // more); the session renders frames, and every second that does
    // has the page's steps.
    assert!(seconds.iter().map(|s| s.frames_rendered).sum::<u32>() >= 10, "{seconds:?}");
    for s in &seconds {
        assert!(s.calls >= s.frames_rendered, "{s:?}");
        assert!(s.most_in_flight as usize <= 4, "{s:?}");
        if s.frames_rendered == 0 {
            assert!(s.laps.is_empty() && s.interval_ms.is_none(), "{s:?}");
            continue;
        }
        // The steps the page times, and their sum.
        for step in ["hud", "the rest", "render: view", "total"] {
            assert!(s.laps.contains_key(step), "no {step} in {:?}", s.laps);
        }
        let sum: f64 = s.laps.iter().filter(|(name, _)| *name != "total").map(|(_, ms)| ms).sum();
        assert!((sum - s.laps["total"]).abs() < 0.01 * s.laps.len() as f64, "{:?}", s.laps);
        // The camera stands at Palo Alto's runway.
        assert!((s.camera[0] - 37.46).abs() < 0.01 && (s.camera[1] + 122.115).abs() < 0.01, "{:?}", s.camera);
        // A second whose one frame was the page's first has no time
        // between frames to rate the simulation by.
        assert!(s.sim_rate < 1.1 && (s.sim_rate > 0.0 || s.frames_rendered < 2), "{s:?}");
        assert!(s.messages.is_empty(), "{:?}", s.messages);
        // The delay from submission to work done, of a frame that was
        // drawn; and on the worker's GPU, which draws this in a few
        // milliseconds, the full scale.
        if let Some(done) = s.submit_to_done_ms {
            assert!(done.median > 0.0 && done.worst >= done.median, "{done:?}");
        }
        assert_eq!(s.scale, 1.0, "{s:?}");
    }
    assert!(seconds.iter().any(|s| s.submit_to_done_ms.is_some()), "no frame's work done timed: {seconds:?}");
    // The GPU's time where the worker's Chrome measures it, by pass,
    // once frames' times come back; and where it is not, why not.
    for s in &seconds {
        assert_eq!(s.gpu.is_none(), s.gpu_unmeasured.is_some(), "{s:?}");
    }
    assert!(start.timestamp_query, "the worker's Chrome measures the GPU's time");
    let gpu = seconds.iter().rev().find_map(|s| s.gpu.as_ref()).expect("the GPU's time in a second");
    // The scene's passes: the hybrid's (`scene solid`, `scene thin`, ...),
    // or the one of `samples=4`.
    assert!(gpu.keys().any(|pass| pass.starts_with("scene")) && gpu["frame"] > 0.0, "{gpu:?}");
    // The record sent as the panel was read, as the server kept it, and
    // against the panel: the counts of the same last frame drawn.
    let kept = records.iter().find(|r| r.n == sent_record.n).expect("the record sent on demand, kept");
    assert_eq!(*kept, sent_record);
    let Body::Second(read) = &kept.body else { panic!("not a second's record: {kept:?}") };
    assert_eq!(read.draws.to_string(), panel[0], "draws");
    assert_eq!(format!("{:.0}", read.triangles as f64 / 1000.0), panel[1], "thousands of triangles");
    // The frames the records counted, every second's up to it, are the
    // frames the panel's rate counted, all told, whatever the rate did
    // from second to second: one count, the same frames.
    let recorded: u64 = records
        .iter()
        .filter(|r| r.n <= kept.n)
        .filter_map(|r| if let Body::Second(s) = &r.body { Some(u64::from(s.frames_drawn)) } else { None })
        .sum();
    assert_eq!(recorded, counted, "frames drawn in the records, and counted for the panel");
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
