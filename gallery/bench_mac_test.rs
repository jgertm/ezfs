//! `/bench` (`web/bench.html`) on the user's Mac (README, "The Mac
//! worker"): the scenes `SCENES` names, at the user's window, 1512 by 862
//! points, at two pixels a point (its canvas, 3024 by 1724) and at one,
//! each a test case and an action of its own. `bazelisk run //gallery:mac
//! -- bench --scenes ...` runs it and prints the tables; the report is
//! left in the test's outputs, `perf/<name>.json`, with the Mac's
//! conditions as the action began and ended (`browser::mac`), which say
//! whether the timing is the Mac's (README, "The Mac worker").

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs};

use serde_json::json;

const WIDTH: u32 = 1512;
const HEIGHT: u32 = 862;

fn setting(name: &str, default: &str) -> String {
    env::var(name).ok().filter(|value| !value.is_empty()).unwrap_or_else(|| default.to_string())
}

/// Every byte but letters and digits as %XX: for a query string.
fn escaped(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

#[test]
fn benchmarks_the_mac_at_its_canvas() {
    bench(2.0);
}

#[test]
fn benchmarks_the_mac_at_one_pixel_a_point() {
    bench(1.0);
}

fn bench(scale: f64) {
    let frames = setting("FRAMES", "300");
    let scenes = env::var("SCENES").expect("SCENES: which scenes to time (//gallery:mac -- bench --scenes)");
    let saved = PathBuf::from(env::var("TEST_UNDECLARED_OUTPUTS_DIR").expect("run by bazel")).join("perf");
    let server = gallery::serve(Path::new(&env::var("SERVER").expect("SERVER")), &["--perf-dir", saved.to_str().expect("a path")])
        .expect("the server");
    let (mut chrome, gpu) = gallery::launch(WIDTH, HEIGHT, browser::Renderer::of_test().expect("a renderer")).expect("Chrome on the Mac's GPU");
    chrome
        .devtools(
            "Emulation.setDeviceMetricsOverride",
            json!({"width": WIDTH, "height": HEIGHT, "deviceScaleFactor": scale, "mobile": false}),
        )
        .expect("the window's scale");
    println!("gpu: {gpu:?}");
    let host = perf::Host {
        name: format!("the user's MacBook Pro (Apple M1 Pro), {WIDTH}x{HEIGHT} at {scale}x"),
        gpu: gpu.device.clone(),
        driver: gpu.driver.clone(),
        browser: chrome.version().expect("Chrome's version"),
        extra: String::new(),
    };
    let host = serde_json::to_string(&host).expect("JSON");
    chrome
        .open(&format!(
            "http://localhost:{}/bench?frames={frames}&rounds=1&scenes={scenes}&sizes=screen&host={}",
            server.port,
            escaped(&host)
        ))
        .expect("the page");
    let outcome = chrome
        .wait_for("document.body?.dataset.saved || document.body?.dataset.failed", Duration::from_secs(10_000))
        .expect("the benchmark to finish");
    browser::mac::say_measured();
    let after = browser::mac::Conditions::read().expect("the Mac's conditions");
    println!("mac conditions at end: {}", after.json());
    let table = chrome.evaluate("document.querySelector('#results tbody')?.innerText").unwrap_or_default();
    println!("{}", table.as_str().unwrap_or(""));
    let problems = gallery::problems(&chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    assert!(outcome.as_str().is_some_and(|o| o.starts_with("saved ")), "{outcome}");
    let files: Vec<PathBuf> = fs::read_dir(&saved).expect("the directory").map(|e| e.expect("an entry").path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let report = perf::parse(&fs::read(&files[0]).expect("the file")).expect("a report");
    println!("build: {}", report.build.id.as_deref().unwrap_or("unknown"));
    for run in &report.runs {
        let r = &run.result;
        println!(
            "{:<26} {:>10}  GPU ms {}  throughput ms {:.2} {:.2} {:.2}",
            run.scene,
            format!("{}x{}", r.counts.width, r.counts.height),
            r.gpu_ms.map_or("-".into(), |d| format!("{:.2} {:.2} {:.2}", d.median, d.p95, d.max)),
            r.throughput_ms.median,
            r.throughput_ms.p95,
            r.throughput_ms.max,
        );
    }
}
