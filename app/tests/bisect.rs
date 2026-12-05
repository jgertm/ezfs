//! A frame brought in a pass at a time (`?telemetry&bisect`,
//! app/src/bisect.rs): every step, the canvas alone, each pass added,
//! the whole frame read back, is a stage begun before it is drawn and
//! ended once the GPU has finished it, in order; and the page then goes
//! on to its picture.

mod page;

use std::io;
use std::path::{Path, PathBuf};

use browser::Chrome;
use telemetry::{Body, Phase, Record};

#[test]
fn every_step_is_said_before_and_after() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("telemetry");
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let served = gallery::serve(Path::new(&server), &["--telemetry-dir", dir.to_str().expect("a path")])?;
    let chrome = &mut Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    chrome.open(&format!("http://localhost:{}/?telemetry&bisect&{}&{}", served.port, page::SCALE, page::DAY))?;
    chrome.wait_for("performance.getEntriesByName('ezfs:settled').length > 0", chrome.patience())?;
    chrome.evaluate("new Promise(done => setTimeout(() => done(true), 1000))")?;
    let file = std::fs::read_dir(&dir)?.flatten().map(|e| e.path()).next().expect("a session");
    let mut records: Vec<Record> = std::fs::read_to_string(&file)?.lines().map(|l| Record::from_json(l).expect("a record")).collect();
    records.sort_by_key(|r| r.n);
    let steps: Vec<(String, Phase)> = records
        .iter()
        .filter_map(|r| match &r.body {
            Body::Stage(s) if s.name.starts_with("step ") || s.name == "bisect" => Some((s.name.clone(), s.phase)),
            _ => None,
        })
        .collect();
    for (name, phase) in &steps {
        println!("{phase:?} {name}");
    }
    // Each step begun, then ended, before the next begins.
    let mut k = 0;
    for pair in steps.chunks(2) {
        if pair[0].0 == "bisect" {
            break;
        }
        assert!(pair[0].0.starts_with(&format!("step {k}: ")) && pair[0].1 == Phase::Began, "{pair:?}");
        assert!(pair.len() == 2 && pair[1].0 == pair[0].0 && pair[1].1 == Phase::Ended, "{pair:?}");
        k += 1;
    }
    assert!(k > 20, "{k} steps");
    assert_eq!(steps.last().map(|s| s.0.as_str()), Some("bisect"), "the bisect ends");
    // The start's own steps, each ended with a texel read back after
    // it: the canvas cleared and presented, the tables, the uploads.
    let start: Vec<(String, String)> = records
        .iter()
        .filter_map(|r| match &r.body {
            Body::Stage(s) if s.phase == Phase::Ended && (s.name.starts_with("table ") || s.name.starts_with("upload ") || s.name == "present a clear") => {
                Some((s.name.clone(), s.detail.clone()))
            }
            _ => None,
        })
        .collect();
    println!("{start:#?}");
    assert_eq!(start.len(), 11, "{start:?}");
    assert!(start.iter().all(|(_, detail)| detail.starts_with("read back ")), "{start:?}");
    // The transmittance holds light where it was read (the multiple
    // scattering's middle texel is of the sun far below the horizon,
    // and none).
    assert!(start.iter().any(|(name, detail)| name == "table transmittance" && detail.trim_end_matches('0') != "read back "), "{start:?}");
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
