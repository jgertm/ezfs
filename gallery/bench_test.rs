//! Runs the benchmark page from end to end: the dev server, the page at
//! `/bench` in the pinned headless Chrome, one scene of the gallery, and
//! the result saved by the server.
//!
//! The times are not what is tested, and only a few frames are asked
//! for. What is checked is that every part works:
//! the page finds the gallery's scenes, the simulator times its frames,
//! the table is shown, and the server keeps exactly what was measured,
//! in the directory it was told to and nowhere else.

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs};

fn input(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is set by the build"))
}

#[test]
fn the_benchmark_runs_and_is_saved() {
    let saved = PathBuf::from(input("TEST_TMPDIR")).join("perf");
    let server = gallery::serve(Path::new(&input("SERVER")), &["--perf-dir", saved.to_str().expect("a path")])
        .expect("the server");
    let mut chrome = browser::Chrome::launch(1280, 720, browser::Renderer::of_test().expect("a renderer")).expect("Chrome");
    chrome
        .open(&format!("http://localhost:{}/bench?frames=3&scenes=kpao-runway,lake-tahoe&sizes=picture", server.port))
        .expect("the page");
    let outcome = chrome
        .wait_for("document.body?.dataset.saved || document.body?.dataset.failed", chrome.patience())
        .expect("the benchmark to finish");
    let problems = gallery::problems(&chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");

    // The server said where it put the report, and it is there.
    let outcome = outcome.as_str().expect("text");
    assert!(outcome.starts_with("saved "), "{outcome}");
    let files: Vec<PathBuf> = fs::read_dir(&saved).expect("the directory").map(|e| e.unwrap().path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let report = perf::parse(&fs::read(&files[0]).expect("the file")).expect("a report");
    assert_eq!(files[0].file_stem().unwrap().to_str(), Some(perf::slug(&report).as_str()));
    assert!(!report.time.is_empty() && !report.user_agent.is_empty());

    // Two scenes at the gallery's size, each with its own counts: a
    // scene must not be given the numbers of the one before it.
    assert_eq!(report.runs.len(), 2);
    assert_eq!(report.runs[1].scene, "lake-tahoe");
    assert_ne!(
        report.runs[0].result.counts.triangles(),
        report.runs[1].result.counts.triangles(),
        "both scenes report the same frame"
    );
    let run = &report.runs[0];
    assert_eq!((run.scene.as_str(), run.size), ("kpao-runway", perf::Size::Picture));
    let result = &run.result;
    assert_eq!((result.counts.width, result.counts.height), (1280, 720));
    assert_eq!(result.counts.backend, "WebGPU");
    assert!(result.counts.triangles() > 100_000 && result.counts.overdraw().is_some());
    // Three frames timed, each drawn and done; the GPU's time of each
    // where there are timestamp queries, and on the worker exact ones.
    assert_eq!((result.frames, result.throughput_ms.count, result.cpu_ms.count), (3, 3, 3));
    assert_eq!(result.rounds.len(), 1);
    println!("GPU ms: {:?}, throughput ms: {:?}", result.gpu_ms, result.throughput_ms);
    if browser::Renderer::of_test().expect("a renderer") == browser::Renderer::Gpu {
        assert_eq!(result.gpu_ms.map(|ms| ms.count), Some(3));
        assert_eq!(report.timestamp_quantum_ms, None);
    }
    assert!(report.host.is_none() && !report.browser.is_empty());

    // The page shows the run in its table.
    let rows = chrome.evaluate("document.querySelectorAll('#results tbody tr').length").expect("the table");
    assert_eq!(rows, 2);
    let row = chrome.evaluate("document.querySelector('#results tbody tr').textContent").expect("the row");
    assert!(row.as_str().is_some_and(|row| row.contains("kpao-runway") && row.contains("1280")), "{row}");
}
