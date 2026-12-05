//! Every target of a frame, read back and summed up on the CPU
//! (`?telemetry&inspect`, `render::inspect`), end to end on the GPU
//! worker: by day and by night at Palo Alto at a quarter of the scale,
//! as the iPhone drew it, the atmosphere's tables and the scene are
//! finite, the tables hold light, and the exposure is metered. What a
//! device nobody here holds sends is read against this run's values,
//! which the test prints (`--test_output=all`) and keeps with its
//! outputs (bazel-testlogs/app/inspect_test/test.outputs).

mod page;

use std::io;
use std::path::{Path, PathBuf};

use browser::Chrome;
use telemetry::{Body, Inspected, Record};

/// The records of the one session in `dir`, in the order sent.
fn session(dir: &Path) -> Vec<Record> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    files.sort();
    let file = files.pop().expect("a session");
    let mut records: Vec<Record> = std::fs::read_to_string(&file)
        .expect("the session's file")
        .lines()
        .map(|line| Record::from_json(line).unwrap_or_else(|e| panic!("{e}: {line}")))
        .collect();
    records.sort_by_key(|r| r.n);
    records
}

/// The targets as the page's last inspection (at `settled`) read them.
fn last_inspection(records: &[Record]) -> Vec<Inspected> {
    let all: Vec<&Inspected> = records.iter().filter_map(|r| if let Body::Second(s) = &r.body { Some(&s.inspected) } else { None }).flatten().collect();
    let last = all.iter().map(|t| t.frame).max().expect("targets inspected");
    all.into_iter().filter(|t| t.frame == last).cloned().collect()
}

/// Sets a scene in the page (the first opens it), waits for it to
/// settle and for its last inspection, and checks it.
fn check(name: &str, query: &str, dir: &Path, server: &gallery::Server, chrome: &mut Chrome, first: bool) -> io::Result<()> {
    let query = format!("?telemetry&inspect&scale=0.25&{query}");
    if first {
        chrome.open(&format!("http://localhost:{}/{query}", server.port))?;
    } else {
        chrome.evaluate(&format!("window.ezfsScene('{query}'); true"))?;
    }
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    // The last inspection, asked for at `settled`, comes back some
    // frames later; then three of some forty targets each, a few to a
    // record, sent at once rather than waited for a second each.
    chrome.evaluate("new Promise(done => setTimeout(() => done(true), 1500))")?;
    chrome.evaluate("new Promise(done => { let n = 0; const go = () => { window.ezfsTelemetry(); if (++n < 40) setTimeout(go, 50); else done(true); }; go(); })")?;
    chrome.evaluate("new Promise(done => setTimeout(() => done(true), 1000))")?;
    let records = session(dir);
    if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        let lines: Vec<String> = records.iter().map(|r| serde_json::to_string(r).expect("a record")).collect();
        std::fs::write(Path::new(&out).join(format!("{name}.jsonl")), lines.join("\n"))?;
    }
    let targets = last_inspection(&records);
    println!("{name}: {} targets at frame {}", targets.len(), targets[0].frame);
    for t in &targets {
        println!("  {} ({}, {}x{}x{}){}", t.label, t.format, t.size[0], t.size[1], t.size[2], t.failed.as_deref().map_or(String::new(), |f| format!(": {f}")));
        for (i, c) in t.channels.iter().enumerate() {
            println!("    {i}: min {:?} max {:?} mean {:?} nan {} inf {} zero {}", c.min, c.max, c.mean, c.nan, c.inf, c.zero);
        }
    }
    let target = |label: &str| targets.iter().find(|t| t.label == label).unwrap_or_else(|| panic!("{name}: no {label}"));
    // The atmosphere's tables hold light, and nothing that is not a
    // number, by day and by night alike.
    for label in ["transmittance", "multiple scattering", "irradiance", "sky view", "aerial perspective", "water sky", "scene", "scene solid"] {
        let t = target(label);
        assert!(t.failed.is_none(), "{name}: {label}: {:?}", t.failed);
        for (i, c) in t.channels.iter().enumerate() {
            assert_eq!((c.nan, c.inf), (0, 0), "{name}: {label}, channel {i}: {c:?}");
        }
        assert!(t.channels[..3].iter().all(|c| c.mean.is_some_and(|m| m > 0.0)), "{name}: {label} is black: {:?}", t.channels);
    }
    // The exposure, metered from readings that came.
    let exposure = records.iter().rev().find_map(|r| if let Body::Second(s) = &r.body { s.exposure.clone() } else { None }).expect("the exposure");
    assert!(exposure.metered && exposure.ev100.is_finite() && exposure.factor > 0.0, "{name}: {exposure:?}");
    assert!(exposure.reading.is_some(), "{name}: no reading: {exposure:?}");
    assert_eq!(exposure.failed, 0, "{name}: {exposure:?}");
    Ok(())
}

#[test]
fn every_target_is_read_back_finite() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("telemetry");
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let served = gallery::serve(Path::new(&server), &["--telemetry-dir", dir.to_str().expect("a path")])?;
    let chrome = &mut Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    // One page: the night set in it after the day.
    check("day", page::DAY, &dir, &served, chrome, true)?;
    check("night", page::NIGHT, &dir, &served, chrome, false)?;
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
