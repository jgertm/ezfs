//! The survey (`?telemetry&survey`, `SURVEY` in app/src/lib.rs), in full,
//! on the user's Mac (README, "The Mac worker"): the page's start view
//! held and every setting stepped through, each drawn for 1.5 s and
//! timed for 3.5. At the user's canvas, a window of 1512 by 862 points
//! at two pixels a point, 3024 by 1724, and at one, 1512 by 862: each a
//! test case and an action of its own.
//!
//! `bazelisk run //gallery:mac -- survey` runs it and prints the tables;
//! the server's telemetry is left in the test's outputs, `survey-<width>x<height>.jsonl`,
//! with the Mac's conditions as the action began and ended, which the
//! test prints (`browser::mac`).

mod page;

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use browser::Chrome;
use serde_json::json;

/// The user's MacBook's window, in points (2026-11-30: a canvas of 3024
/// by 1726 pixels in Firefox; 1724 here, Chrome's window being two
/// pixels shorter).
const WIDTH: u32 = 1512;
const HEIGHT: u32 = 862;

#[test]
fn the_survey_at_the_users_canvas() -> io::Result<()> {
    survey(2.0)
}

#[test]
fn the_survey_at_one_pixel_a_point() -> io::Result<()> {
    survey(1.0)
}

fn survey(scale: f64) -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("telemetry");
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &["--telemetry-dir", dir.to_str().expect("a path")])?;
    let chrome = &mut Chrome::launch(WIDTH, HEIGHT, browser::Renderer::of_test()?)?;
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({"width": WIDTH, "height": HEIGHT, "deviceScaleFactor": scale, "mobile": false}),
    )?;
    println!("gpu: {:?}", chrome.gpu()?);
    println!("browser: {}", chrome.version()?);
    // Where: the start view, or the view `//gallery:mac -- survey --scene`
    // gives, which says its own date and time.
    let query = match std::env::var("SURVEY_QUERY").ok().filter(|q| !q.is_empty()) {
        Some(view) => format!("telemetry&survey&{view}"),
        None => format!("telemetry&survey&{}", page::DAY),
    };
    println!("view: ?{query}");
    page::dated(&query);
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    // 28 steps of 5 s, after the picture is complete, which at a few
    // frames a second takes minutes.
    chrome.wait_for("document.body?.dataset.survey === 'done'", chrome.patience() + Duration::from_secs(900))?;
    browser::mac::say_measured();
    let build = chrome.evaluate("document.querySelector('meta[name=flightsim-build]')?.content")?;
    println!("build: {}", build.as_str().unwrap_or("unknown"));
    let canvas = chrome.evaluate("(c => [c.width, c.height])(document.querySelector('canvas'))")?;
    println!("canvas: {canvas}");
    let (width, height) = ((WIDTH as f64 * scale) as u64, (HEIGHT as f64 * scale) as u64);
    assert_eq!(canvas, json!([width, height]), "the canvas is not the size asked for");
    // The last records reach the server.
    chrome.evaluate("new Promise(done => setTimeout(() => done(true), 1500))")?;
    let after = browser::mac::Conditions::read()?;
    println!("mac conditions at end: {}", after.json());
    let out = PathBuf::from(std::env::var("TEST_UNDECLARED_OUTPUTS_DIR").expect("run by bazel"));
    let mut copied = 0;
    for file in std::fs::read_dir(&dir)?.flatten() {
        std::fs::copy(file.path(), out.join(format!("survey-{width}x{height}.jsonl")))?;
        copied += 1;
    }
    assert_eq!(copied, 1, "one session's telemetry in {}", dir.display());
    Ok(())
}
