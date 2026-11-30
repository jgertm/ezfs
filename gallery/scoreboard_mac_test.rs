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

/// This shard's views of the board: those marked `alone` a shard each,
/// the last ones; the rest shared among the others in order.
fn of_board(board: &Value, shard: usize, shards: usize) -> Vec<String> {
    let scenes = board["scenes"].as_array().expect("scenes");
    let name = |v: &Value| v["name"].as_str().expect("a name").to_string();
    let alone: Vec<String> = scenes.iter().filter(|v| v["alone"] == true).map(name).collect();
    let together: Vec<String> = scenes.iter().filter(|v| v["alone"] != true).map(name).collect();
    let shared = shards - alone.len();
    if shard < shared { share(&together, shard, shared) } else { alone.get(shard - shared).cloned().into_iter().collect() }
}

#[test]
fn a_view_marked_alone_has_a_shard_of_its_own() {
    let board: Value = serde_json::from_str(r#"{"scenes": [{"name": "a"}, {"name": "b", "alone": true}, {"name": "c"}, {"name": "d"}]}"#).unwrap();
    let shards: Vec<Vec<String>> = (0..3).map(|k| of_board(&board, k, 3)).collect();
    assert_eq!(shards, vec![vec!["a".to_string()], vec!["c".to_string(), "d".to_string()], vec!["b".to_string()]]);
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
    // `VIEWS` names the views to time, for `//gallery:mac -- time`; else
    // this shard's share of the board, `REPEAT` times each.
    let mine: Vec<String> = match env::var("VIEWS").ok().filter(|v| !v.is_empty()) {
        Some(views) => views.split(',').map(String::from).collect(),
        None => of_board(&board, shard, shards),
    };
    let repeat: usize = setting("REPEAT", "1").parse().expect("REPEAT is a number");
    let started = std::time::Instant::now();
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
    println!("lap: chrome {:.1} s", started.elapsed().as_secs_f64());
    let host = perf::Host {
        name: format!("the user's MacBook Pro (Apple M1 Pro), {WIDTH}x{HEIGHT} at {SCALE}x"),
        gpu: gpu.device.clone(),
        driver: gpu.driver.clone(),
        browser: chrome.version().expect("Chrome's version"),
        extra: String::new(),
    };
    let host = serde_json::to_string(&host).expect("JSON");
    // All of them in one /bench, each set in the page that is loaded
    // (`samepage`: the pipelines and the terrain stay), timed for
    // `SECONDS` once warm, `REPEAT` rounds (the median kept, each round's
    // beside it: the noise), a view that will not complete given up after
    // 5 minutes (on 2026-11-30 broken cumulus at the full canvas held a
    // page of the old kind for over 15) and the rest timed.
    let seconds = setting("SECONDS", "8");
    // Each view also with each of these settings (`-- time --step`).
    let steps = env::var("STEPS").unwrap_or_default();
    let variants = 1 + env::var("STEPS").unwrap_or_default().split(';').filter(|s| !s.is_empty()).count();
    let limit = Duration::from_secs(60 + 330 * (mine.len() * repeat * variants) as u64);
    let outcome = chrome
        .open(&format!(
            "http://localhost:{}/bench?set=scoreboard&samepage&frames={frames}&seconds={seconds}&timeout=300&rounds={repeat}&scenes={}&steps={}&sizes=screen&host={}",
            server.port,
            mine.join(","),
            escaped(&steps),
            escaped(&host)
        ))
        .and_then(|()| chrome.wait_for("document.body?.dataset.saved || document.body?.dataset.failed", limit));
    println!("lap: views {:.1} s", started.elapsed().as_secs_f64());
    if let Err(e) = &outcome {
        // A page that did not answer: given up with its Chrome at once,
        // asked nothing more (each question would wait out its patience).
        println!("the board's page did not finish: {e}");
        drop(chrome);
        browser::mac::say_measured();
        panic!("views not timed: {}", mine.join(", "));
    }
    if let Ok(laps) = chrome.evaluate("document.body?.dataset.laps") {
        for lap in serde_json::from_str::<Vec<Value>>(laps.as_str().unwrap_or("[]")).unwrap_or_default() {
            println!(
                "lap: view {} load {:.1} s, complete {:.1} s, timed {:.1} s",
                lap["scene"].as_str().unwrap_or("?"),
                lap["load_s"].as_f64().unwrap_or(f64::NAN),
                lap["complete_s"].as_f64().unwrap_or(f64::NAN),
                lap["timed_s"].as_f64().unwrap_or(f64::NAN)
            );
        }
    }
    let failed: Vec<String> = match &outcome {
        Ok(said) if said.as_str().is_some_and(|o| o.starts_with("saved ")) => vec![],
        other => vec![format!("{other:?}")],
    };
    browser::mac::say_measured();
    let after = browser::mac::Conditions::read().expect("the Mac's conditions");
    println!("mac conditions at end: {}", after.json());
    for file in fs::read_dir(&saved).expect("the directory").flatten() {
        let report = perf::parse(&fs::read(file.path()).expect("the file")).expect("a report");
        println!("build: {}", report.build.id.as_deref().unwrap_or("unknown"));
        for run in &report.runs {
            let r = &run.result;
            println!(
                "{:<24} {}x{}  GPU ms {}  frame ms {:.2}  {} frames",
                run.scene,
                r.counts.width,
                r.counts.height,
                r.gpu_ms.map_or("-".into(), |d| format!("{:.2} {:.2} {:.2}", d.median, d.p95, d.max)),
                r.throughput_ms.median,
                r.frames,
            );
        }
    }
    let problems = gallery::problems(&chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    assert!(failed.is_empty(), "the board: {failed:?}");
}
