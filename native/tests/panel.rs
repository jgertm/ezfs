//! The cockpit panels' attitude faces have no gap at any bank as Vulkan
//! draws them: the native program's `--panel-sweep` draws each panel
//! alone by the overlay's own pipeline on SwiftShader, at the Deck's
//! screen size and at 1080p and 4K, and counts the face's pixels that its
//! sky and ground leave uncovered.
//!
//! `//app:instruments_unit_test` holds the same property with a
//! rasteriser of its own. This holds the pipeline.
//!
//! `BANK_STEP` sets the degrees between banks: 2.5 by default, 0.5 for
//! the whole sweep. Each size's face, at its bank with the most gaps,
//! is kept with the test's outputs, its gaps magenta.

use std::env;
use std::path::Path;

#[path = "launch.rs"]
#[allow(dead_code)]
mod launch;

#[test]
fn attitude_faces_have_no_gap() {
    let out = launch::outputs();
    let step = env::var("BANK_STEP").unwrap_or_else(|_| "2.5".into());
    // Each of Bazel's shards draws its share of the panels and sizes at
    // once, a program to each: with four, the largest of up to
    // four panels are apart.
    if let Some(file) = env::var_os("TEST_SHARD_STATUS_FILE") {
        std::fs::write(file, "").unwrap();
    }
    let number = |name: &str, or: usize| env::var(name).map_or(or, |n| n.parse().expect("a number"));
    let (shards, shard) = (number("TEST_TOTAL_SHARDS", 1), number("TEST_SHARD_INDEX", 0));
    let found: Vec<String> = std::thread::scope(|scope| {
        let sweeps: Vec<_> = fleet::AIRCRAFT
            .iter()
            .filter(|a| a.panel.is_some())
            .map(|a| a.id)
            .flat_map(|aircraft| ["1280x800", "1920x1080", "3840x2160"].map(|size| (aircraft, size)))
            .enumerate()
            .filter(|(n, _)| n % shards == shard)
            .map(|(_, sweep)| sweep)
            .map(|(aircraft, size)| {
                let mut program = launch::started(&launch::runfile("PROGRAM"), Path::new("."));
                program.args(["--panel-sweep", aircraft, "--size", size, "--bank-step", &step, "--out"]).arg(&out);
                scope.spawn(move || {
                    let began = std::time::Instant::now();
                    let output = program.output().expect("the program starts");
                    eprint!("{}", String::from_utf8_lossy(&output.stderr));
                    assert!(output.status.success(), "{aircraft} {size}: {}", output.status);
                    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("a JSON report");
                    println!("{aircraft} {size}, {:.1} s: {report}", began.elapsed().as_secs_f64());
                    (report["gaps"].as_u64() != Some(0)).then(|| format!("{aircraft} {size}: {} gap pixels, most {}", report["gaps"], report["worst"]))
                })
            })
            .collect();
        sweeps.into_iter().filter_map(|sweep| sweep.join().expect("a sweep")).collect()
    });
    assert!(found.is_empty(), "the attitude faces have gaps:\n{}", found.join("\n"));
}
