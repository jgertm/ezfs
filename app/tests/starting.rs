//! The page's start, observed (`app/src/loading.rs`, `app/src/beacon.rs`,
//! `render::Renderer::new_observed`): with `telemetry` it is sent stage
//! by stage from the moment the page's code runs, each pipeline by name
//! and time, to `settled`; and a start made to fail, by a shader that
//! does not compile (`break-shader`), is sent with why and shown as the
//! page's fatal status, never left behind the loading screen.

mod page;

use std::io;
use std::path::{Path, PathBuf};

use browser::Chrome;
use telemetry::{Body, Phase, Record};

/// The records of the one session in `dir`.
fn session(dir: &Path) -> Vec<Record> {
    let files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    // The session's file, kept with the test's outputs to read
    // (bazel-testlogs/app/starting_test/test.outputs).
    if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        let _ = std::fs::copy(&files[0], Path::new(&out).join(files[0].file_name().expect("a name")));
    }
    // In the order the page sent them, which the server may have taken
    // otherwise.
    let mut records: Vec<Record> = std::fs::read_to_string(&files[0])
        .expect("the session's file")
        .lines()
        .map(|line| Record::from_json(line).unwrap_or_else(|e| panic!("{e}: {line}")))
        .collect();
    records.sort_by_key(|r| r.n);
    records
}

/// The stages that ended, with how long each took, ms, in order.
fn ended(records: &[Record]) -> Vec<(String, f64)> {
    records
        .iter()
        .filter_map(|r| match &r.body {
            Body::Stage(s) if s.phase == Phase::Ended => Some((s.name.clone(), s.ms.unwrap_or(f64::NAN))),
            _ => None,
        })
        .collect()
}

/// Opens the page with `query` on a server keeping its telemetry in a
/// directory of the test's own.
fn open(query: &str, dir: &Path) -> io::Result<(gallery::Server, Chrome)> {
    page::fixed(query);
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &["--telemetry-dir", dir.to_str().expect("a path")])?;
    let mut chrome = Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    Ok((server, chrome))
}

/// Lets the page run, and its beacons reach the server.
fn wait(chrome: &mut Chrome, seconds: f64) -> io::Result<()> {
    chrome.evaluate(&format!("new Promise(done => setTimeout(() => done(true), {}))", seconds * 1000.0))?;
    Ok(())
}

#[test]
fn the_start_is_sent_stage_by_stage_and_settles() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("settles");
    let (_server, mut chrome) = open(&format!("telemetry&{}&{}", page::SCALE, page::DAY), &dir)?;
    let chrome = &mut chrome;
    chrome.wait_for("performance.getEntriesByName('ezfs:settled').length > 0", chrome.patience())?;
    // The loading screen's line said what the start was at, not
    // "Starting" for ever: by now, its last stage.
    assert_eq!(chrome.evaluate("document.getElementById('loading-stage').textContent")?, "drawing");
    wait(chrome, 1.5)?;
    let records = session(&dir);
    let Body::Boot(boot) = &records[0].body else { panic!("the first record is not the boot: {:?}", records[0]) };
    assert!(boot.webgpu && boot.secure_context, "{boot:?}");
    assert!(boot.user_agent.contains("Chrome") && boot.canvas[0] > 0, "{boot:?}");
    assert_eq!(telemetry::stopped(&records), Ok(None), "the start did not settle");
    let ended = ended(&records);
    let names: Vec<&str> = ended.iter().map(|(name, _)| name.as_str()).collect();
    // The page's marks, in order, and inside the renderer's start the
    // adapter, the device and every pipeline, then the first frame.
    let at = |name: &str| names.iter().position(|n| *n == name).unwrap_or_else(|| panic!("no {name} in {names:?}"));
    for pair in [["webgpu", "assets"], ["assets", "adapter"], ["adapter", "device"], ["device", "renderer"], ["renderer", "first frame"], ["renderer", "ground"], ["ground", "complete"], ["complete", "settled"]] {
        assert!(at(pair[0]) < at(pair[1]), "{} after {} in {names:?}", pair[0], pair[1]);
    }
    let pipelines: Vec<&(String, f64)> = ended.iter().filter(|(name, _)| name.starts_with("pipeline ")).collect();
    assert!(pipelines.len() >= 20 && pipelines.iter().all(|(_, ms)| ms.is_finite() && *ms >= 0.0), "{pipelines:?}");
    assert!(pipelines.iter().all(|(name, _)| at("device") < at(name) && at(name) < at("renderer")));
    // Every stage begun ended, once.
    for record in &records {
        if let Body::Stage(s) = &record.body {
            assert_ne!(s.phase, Phase::Failed, "{s:?}");
            if s.phase == Phase::Began {
                assert_eq!(names.iter().filter(|n| **n == s.name).count(), 1, "{} began and did not end once", s.name);
            }
        }
    }
    // The adapter asked for on the side, with its details.
    let adapter = records.iter().find_map(|r| match &r.body {
        Body::Stage(s) if s.name == "adapter info" && s.phase == Phase::Ended => s.adapter.clone(),
        _ => None,
    });
    assert!(adapter.is_some_and(|a| !a.description.is_empty() || !a.vendor.is_empty()), "no adapter's details");
    let mut slowest: Vec<&&(String, f64)> = pipelines.iter().collect();
    slowest.sort_by(|a, b| b.1.total_cmp(&a.1));
    println!("pipelines, slowest first: {slowest:?}");
    Ok(())
}

#[test]
fn a_shader_that_does_not_compile_stops_the_start_and_says_so() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("broken");
    let (_server, mut chrome) = open(&format!("telemetry&break-shader=terrain&{}&{}", page::SCALE, page::DAY), &dir)?;
    let chrome = &mut chrome;
    // Shown as the page's fatal status, the loading screen gone.
    let shown = chrome.wait_for("document.querySelector('#status.fatal')?.textContent", chrome.patience())?;
    let shown = shown.as_str().unwrap_or_default().to_string();
    // Every pipeline the browser refused is named, each with why.
    assert!(shown.contains("pipelines the browser cannot make:") && shown.contains("\nterrain: "), "{shown}");
    assert_eq!(chrome.evaluate("document.body.classList.contains('loading')")?, false);
    assert_eq!(chrome.evaluate("getComputedStyle(document.getElementById('loading')).display")?, "none");
    wait(chrome, 1.0)?;
    let records = session(&dir);
    let failed = telemetry::stopped(&records).expect_err("the start failed");
    assert!(failed.contains("pipelines the browser cannot make:") && failed.contains("\nterrain: "), "{failed}");
    // The terrain's pipeline is among those refused; those before it
    // were made.
    assert!(ended(&records).iter().any(|(name, _)| name.starts_with("pipeline ")), "no pipeline made before it");
    Ok(())
}
