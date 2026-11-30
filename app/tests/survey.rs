//! The survey (`?telemetry&survey`, `SURVEY` in app/src/lib.rs), end to
//! end: the page holds the start view once its picture is complete and
//! steps through every setting by itself, the panel says when it is
//! done, and the server's file has whole seconds labelled with each step,
//! each with the GPU's time and the delay to its work done.

mod page;

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use browser::Chrome;
use telemetry::{Body, Record};

/// The steps, as app/src/lib.rs's `SURVEY` names them.
const STEPS: [&str; 35] = [
    "plain",
    "scale=0.5",
    "water=flat",
    "waves=off",
    "terrain=flat",
    "terrain=off",
    "mottle=off",
    "spot=off",
    "roads=far",
    "roads=matt",
    "roads=off",
    "pavement=off",
    "landmarks=off",
    "buildings=hidden",
    "decks=off",
    "lamps=off",
    "casters=off",
    "shadows=off",
    "shadow=no-hills",
    "shadow=no-aircraft",
    "shadow=no-landmarks",
    "shadow=no-clouds",
    "night=no-points",
    "night=no-pools",
    "night=no-windows",
    "aerial=off",
    "glare=off",
    "tables=off",
    "meter=off",
    "all off",
    "all off, scale=0.5",
    "pavement=flat",
    "pavement=nopaint",
    "a2c=off",
    "plain again",
];

/// The survey's steps are taken in two halves, each in a page of its
/// own and a test case apart (`apart` in app/BUILD.bazel), every second
/// step from the first and from the second: together, every step.
#[test]
fn the_survey_times_the_first_half_of_its_steps() -> io::Result<()> {
    survey(1)
}

#[test]
fn the_survey_times_the_second_half_of_its_steps() -> io::Result<()> {
    survey(2)
}

fn survey(part: usize) -> io::Result<()> {
    let steps: Vec<&str> = STEPS.iter().copied().enumerate().filter(|(i, _)| i % 2 == part - 1).map(|(_, s)| s).collect();
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("telemetry");
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &["--telemetry-dir", dir.to_str().expect("a path")])?;
    let chrome = &mut Chrome::launch(640, 360, browser::Renderer::of_test()?)?;
    let query = format!("telemetry&survey=quick:{part}/2&{}", page::DAY);
    page::dated(&query);
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    // 17 steps of 1.2 s, after the picture is complete.
    chrome.wait_for("document.body?.dataset.survey === 'done'", chrome.patience() + Duration::from_secs(90))?;
    assert_eq!(chrome.evaluate("document.getElementById('telemetry').textContent")?, "telemetry · survey done");
    // The last records reach the server.
    chrome.evaluate("new Promise(done => setTimeout(() => done(true), 1500))")?;
    let mut labelled: Vec<(String, f64, Option<f64>)> = Vec::new();
    for file in std::fs::read_dir(&dir)?.flatten() {
        if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            std::fs::copy(file.path(), Path::new(&out).join(file.file_name()))?;
        }
        for line in std::fs::read_to_string(file.path())?.lines() {
            let record = Record::from_json(line).map_err(io::Error::other)?;
            if let Body::Second(s) = record.body {
                if let Some(label) = s.survey {
                    let gpu = s.gpu.as_ref().and_then(|g| g.get("frame").copied()).unwrap_or(f64::NAN);
                    labelled.push((label, gpu, s.submit_to_done_ms.map(|d| d.median)));
                }
            }
        }
    }
    for (label, gpu, done) in &labelled {
        println!("{label:<22} GPU {gpu:.2} ms, submitted to done {done:?}");
    }
    for &step in &steps {
        let seconds: Vec<_> = labelled.iter().filter(|(label, ..)| label == step).collect();
        assert!(!seconds.is_empty(), "no second labelled {step}: {labelled:?}");
        assert!(seconds.iter().all(|(_, gpu, done)| *gpu > 0.0 && done.is_some_and(|d| d > 0.0)), "{step}: {seconds:?}");
    }
    assert!(labelled.iter().all(|(label, ..)| steps.contains(&label.as_str())), "{labelled:?}");
    Ok(())
}
