//! The scoreboard on the user's Mac (README, "The Mac worker"): the views
//! of `gallery/scoreboard.json`, as the user flies them, timed by
//! `/bench?set=scoreboard` at the user's canvas, 3024 by 1724 (a window
//! of 1512 by 862 points at two pixels a point). A shard times its share
//! of the views, in order, one page load each, `FRAMES` frames (40) a
//! view, and leaves /bench's report in its outputs, `perf/*.json`.
//! `bazelisk run //gallery:mac -- scoreboard` runs every shard, one at a
//! time on the Mac, and joins them into one table.

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs};

use serde_json::{Value, json};

const WIDTH: u32 = 1512;
const HEIGHT: u32 = 862;
const SCALE: f64 = 2.0;

fn setting(name: &str, default: &str) -> String {
    env::var(name).ok().filter(|value| !value.is_empty()).unwrap_or_else(|| default.to_string())
}

/// Every byte but letters and digits as %XX: for a query string.
fn escaped(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// This shard's share of `views`: the k-th of n parts, in order.
fn share<T: Clone>(views: &[T], shard: usize, shards: usize) -> Vec<T> {
    views[shard * views.len() / shards..(shard + 1) * views.len() / shards].to_vec()
}

#[test]
fn shares_are_whole_and_apart() {
    let views: Vec<u32> = (0..25).collect();
    let shares: Vec<Vec<u32>> = (0..7).map(|k| share(&views, k, 7)).collect();
    assert_eq!(shares.concat(), views);
    assert!(shares.iter().all(|s| (3..=4).contains(&s.len())), "{shares:?}");
}

#[test]
fn times_its_share_of_the_scoreboard() {
    let shards: usize = setting("TEST_TOTAL_SHARDS", "1").parse().expect("a number of shards");
    let shard: usize = setting("TEST_SHARD_INDEX", "0").parse().expect("a shard");
    if let Ok(status) = env::var("TEST_SHARD_STATUS_FILE") {
        fs::write(status, "").expect("the shard status file");
    }
    // The views from the board the test was built with, at the runfiles'
    // root as the server serves it.
    let board: Value = serde_json::from_str(&fs::read_to_string("gallery/scoreboard.json").expect("gallery/scoreboard.json")).expect("JSON");
    let names: Vec<String> = board["scenes"].as_array().expect("scenes").iter().map(|v| v["name"].as_str().expect("a name").to_string()).collect();
    let mine = share(&names, shard, shards);
    println!("shard {shard} of {shards}: {}", mine.join(", "));
    if mine.is_empty() {
        return;
    }
    let frames = setting("FRAMES", "40");
    let saved = PathBuf::from(env::var("TEST_UNDECLARED_OUTPUTS_DIR").expect("run by bazel")).join("perf");
    let server = gallery::serve(Path::new(&env::var("SERVER").expect("SERVER")), &["--perf-dir", saved.to_str().expect("a path")])
        .expect("the server");
    let (mut chrome, gpu) = gallery::launch(WIDTH, HEIGHT, browser::Renderer::of_test().expect("a renderer")).expect("Chrome on the Mac's GPU");
    chrome
        .devtools(
            "Emulation.setDeviceMetricsOverride",
            json!({"width": WIDTH, "height": HEIGHT, "deviceScaleFactor": SCALE, "mobile": false}),
        )
        .expect("the window's scale");
    println!("gpu: {gpu:?}");
    let host = perf::Host {
        name: format!("the user's MacBook Pro (Apple M1 Pro), {WIDTH}x{HEIGHT} at {SCALE}x"),
        gpu: gpu.device.clone(),
        driver: gpu.driver.clone(),
        browser: chrome.version().expect("Chrome's version"),
        extra: String::new(),
    };
    let host = serde_json::to_string(&host).expect("JSON");
    chrome
        .open(&format!(
            "http://localhost:{}/bench?set=scoreboard&frames={frames}&rounds=1&scenes={}&sizes=screen&host={}",
            server.port,
            mine.join(","),
            escaped(&host)
        ))
        .expect("the page");
    let outcome = chrome
        .wait_for("document.body?.dataset.saved || document.body?.dataset.failed", Duration::from_secs(10_000))
        .expect("the board to finish");
    browser::mac::say_measured();
    let after = browser::mac::Conditions::read().expect("the Mac's conditions");
    println!("mac conditions at end: {}", after.json());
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
            "{:<24} {}x{}  GPU ms {}  frame ms {:.2}",
            run.scene,
            r.counts.width,
            r.counts.height,
            r.gpu_ms.map_or("-".into(), |d| format!("{:.2} {:.2} {:.2}", d.median, d.p95, d.max)),
            r.throughput_ms.median,
        );
    }
}
