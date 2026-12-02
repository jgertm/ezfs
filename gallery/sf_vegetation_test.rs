//! Compare the same flight view with the corridor population loaded and omitted.
use std::{env, fs, path::Path};
#[test]
fn richmond_low_pass() {
    let saved = env::var("TEST_UNDECLARED_OUTPUTS_DIR").unwrap();
    let server = gallery::serve(
        Path::new(&env::var("SERVER").unwrap()),
        &["--perf-dir", &saved],
    )
    .unwrap();
    let mut chrome =
        browser::Chrome::launch(1280, 800, browser::Renderer::of_test().unwrap()).unwrap();
    let query = "set=sf-vegetation&scenes=richmond-pass&steps=vegetation%3Dnone&sizes=screen&frames=12&seconds=3";
    chrome
        .open(&format!("http://localhost:{}/bench?{query}", server.port))
        .unwrap();
    let state = chrome
        .wait_for(
            "document.body?.dataset.saved || document.body?.dataset.failed",
            chrome.patience(),
        )
        .unwrap();
    assert!(state.as_str().unwrap().starts_with("saved "), "{state}");
    let path = fs::read_dir(saved).unwrap().next().unwrap().unwrap().path();
    let report = perf::parse(&fs::read(path).unwrap()).unwrap();
    assert_eq!(report.runs.len(), 2);
    let on = &report.runs[0].result;
    let off = &report.runs[1].result;
    assert!(on.counts.triangles() > off.counts.triangles());
    for run in report.runs {
        println!(
            "{}: CPU {:?}, GPU {:?}, frame {:?}",
            run.scene, run.result.cpu_ms, run.result.gpu_ms, run.result.throughput_ms
        );
    }
}
