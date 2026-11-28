//! Times scenes of the gallery on the renderer's GPU and prints what
//! each frame took: the benchmark page (`web/bench.html`), run where
//! the browser tests run. Under the `gpu` renderer that is the RTX 3060
//! of the GPU worker, so this is how a change's cost is measured there
//! without a device of one's own:
//!
//!     bazelisk test //gallery:gpu_time --config=bench --test_output=streamed \
//!         --test_env=SCENES=kpao-runway,roads-101-pattern --test_env=FRAMES=300
//!
//! `--config=bench` sends it to the bench worker, which runs it alone:
//! on the shared worker other checkouts' scenes and tests would be
//! timed with it (README, "The GPU worker", Timing runs).
//!
//! `SCENES` (the default, the start on runway 31 and a road scene),
//! `FRAMES` (300), `WIDTH` and `HEIGHT`, the window, which the scenes
//! are drawn at as well as at the gallery's size (`SIZES`, `screen` and
//! `picture`, either or both), and `EXTRA`, settings added to every
//! scene's own: `clouds=&marine=none` times the scenes without their
//! clouds, so that what the clouds cost is the difference.
//! What is measured is printed and nothing is kept: a report for
//! `perf/` comes from a device one flies on (README, Performance).
//! Under `software` the times are of a CPU and mean nothing.

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs};

fn input(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is set by the build"))
}

fn setting(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_string())
}

#[test]
fn times_the_scenes() {
    let scenes = setting("SCENES", "kpao-runway,roads-101-pattern");
    let frames: u32 = setting("FRAMES", "300").parse().expect("FRAMES is a number");
    let width: u32 = setting("WIDTH", "640").parse().expect("WIDTH is a number");
    let height: u32 = setting("HEIGHT", "480").parse().expect("HEIGHT is a number");
    let sizes = setting("SIZES", "screen,picture");
    let extra: String = setting("EXTRA", "").bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect();
    let saved = PathBuf::from(input("TEST_TMPDIR")).join("perf");
    let server = gallery::serve(Path::new(&input("SERVER")), &["--perf-dir", saved.to_str().expect("a path")])
        .expect("the server");
    let mut chrome = browser::Chrome::launch(width, height, browser::Renderer::of_test().expect("a renderer")).expect("Chrome");
    chrome
        .open(&format!("http://localhost:{}/bench?frames={frames}&scenes={scenes}&sizes={sizes}&extra={extra}", server.port))
        .expect("the page");
    let outcome = chrome
        .wait_for("document.body?.dataset.saved || document.body?.dataset.failed", Duration::from_secs(3000))
        .expect("the benchmark to finish");
    assert!(outcome.as_str().is_some_and(|o| o.starts_with("saved ")), "{outcome}");
    let files: Vec<PathBuf> = fs::read_dir(&saved).expect("the directory").map(|e| e.unwrap().path()).collect();
    let report = perf::parse(&fs::read(&files[0]).expect("the file")).expect("a report");
    println!("{:?}", report.adapter);
    println!("{:<24} {:>10}  {:>8} {:>8} {:>8}   passes, median ms", "scene", "size", "median", "p95", "max");
    for run in &report.runs {
        let counts = &run.result.counts;
        let total = run.result.gpu_total_ms.expect("timestamp queries on the worker's GPU");
        let passes: Vec<String> = run.result.gpu_ms.iter().map(|pass| format!("{} {:.2}", pass.name, pass.ms.median)).collect();
        println!(
            "{:<24} {:>4}x{:<5}  {:>8.2} {:>8.2} {:>8.2}   {}",
            run.scene,
            counts.width,
            counts.height,
            total.median,
            total.p95,
            total.max,
            passes.join(", ")
        );
    }
}
