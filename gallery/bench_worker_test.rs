//! The benchmark of `/bench` (`web/bench.html`) on the rented GPU
//! worker's RTX 3060: the same page, scenes and sizes a device of one's
//! own is benchmarked with, in the pinned Chrome on the worker, with
//! the report saved by the dev server as it saves any device's. Run it
//! with `bazelisk run //gallery:bench_worker`, which runs this test and
//! puts the report in `perf/` (README, Performance); by itself it
//! leaves the report in its undeclared outputs, `perf/<name>.json`.
//!
//! The page cannot know it is on a rented machine, nor which driver it
//! draws with, so this tells it (`perf::Host`): the GPU and its driver
//! as Chrome names them, and Chrome's version.
//!
//! A shard times one scene at one size, one page load, so that none sits
//! over a test's allowance by design: `bench_worker` gives the shards
//! the pairs to time, `PAIRS` (`<scene>:<size>,...`), and joins what
//! they save.
//!
//! Five tests for each build, `PART` 0 to 4 of the pairs, 50 shards
//! each: room for 250 pairs, 125 scenes at both sizes:
//! `bench_worker_<part>_test` times the page as the build has it,
//! `bench_worker_opt_<part>_test` the page built with -c opt (`/?opt`, served
//! by `//server:packed_opt`); `BUILD` in the environment says which.
//!
//! `SIZES` (`picture,screen`, either or both), `EXTRA` (settings added to
//! every scene's own, as `clouds=&marine=none`), `SCENES` (all of the
//! gallery's by default), `FRAMES` (300), `ROUNDS`
//! (1: how many times every scene is timed, the median kept; why one is
//! enough is at `rounds` in `src/bench_worker.rs`) and
//! `WIDTH` and `HEIGHT`, the window, the "screen" size the scenes are
//! drawn at as well as at the gallery's (1920 by 1080).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

fn input(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is set by the build"))
}

fn setting(name: &str, default: &str) -> String {
    env::var(name).ok().filter(|value| !value.is_empty()).unwrap_or_else(|| default.to_string())
}

/// Every byte but letters and digits as %XX: for a query string.
fn escaped(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// The parent of a process, from `/proc/<pid>/stat`.
fn parent(pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // After the name, which is in parentheses and may hold anything.
    stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

/// The browsers running on the machine: (this test's own, others').
/// A browser is a process of Chrome's (`chrome-headless-shell`, the
/// pinned Chrome, or `chrome`), its own if this process is among its
/// ancestors. The worker's actions share one container, and another
/// build's scenes or tests draw on the same GPU.
fn browsers() -> (u32, u32) {
    let me = std::process::id();
    let Ok(entries) = fs::read_dir("/proc") else { return (0, 0) };
    let mut counts = (0, 0);
    for pid in entries.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok()) {
        let command = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        let first = command.split(|&b| b == 0).next().unwrap_or_default();
        let name = Path::new(&*String::from_utf8_lossy(first)).file_name().map(|n| n.to_string_lossy().into_owned());
        if !matches!(name.as_deref(), Some("chrome-headless-shell" | "chrome")) {
            continue;
        }
        let mut at = pid;
        let mut mine = false;
        for _ in 0..64 {
            match parent(at) {
                Some(p) if p == me => {
                    mine = true;
                    break;
                }
                Some(p) if p > 1 => at = p,
                _ => break,
            }
        }
        if mine { counts.0 += 1 } else { counts.1 += 1 }
    }
    counts
}

#[test]
fn benchmarks_the_worker() {
    let renderer = browser::Renderer::of_test().expect("a renderer");
    assert_eq!(
        renderer,
        browser::Renderer::Gpu,
        "this benchmarks the rented GPU worker: run it under --renderer=gpu"
    );
    let frames: u32 = setting("FRAMES", "300").parse().expect("FRAMES is a number");
    let rounds: u32 = setting("ROUNDS", "1").parse().expect("ROUNDS is a number");
    let width: u32 = setting("WIDTH", "1920").parse().expect("WIDTH is a number");
    let height: u32 = setting("HEIGHT", "1080").parse().expect("HEIGHT is a number");
    let scenes = env::var("SCENES").ok().filter(|scenes| !scenes.is_empty());
    let sizes = setting("SIZES", "picture,screen");
    // Settings added to every scene's own: `clouds=&marine=none` times the
    // scenes without their clouds.
    let extra = escaped(&setting("EXTRA", ""));
    // A shard times its pair of `PAIRS`, which a sharded run must name:
    // the k-th of as many parts as there are shards, one pair each. A
    // shard with none passes and saves nothing.
    let shards: usize = setting("TEST_TOTAL_SHARDS", "1").parse().expect("a number of shards");
    let shard: usize = setting("TEST_SHARD_INDEX", "0").parse().expect("a shard");
    if let Ok(status) = env::var("TEST_SHARD_STATUS_FILE") {
        fs::write(status, "").expect("the shard status file");
    }
    // And each of `PARTS` tests its part of them first: Bazel allows a
    // test 50 shards.
    let tests: usize = setting("PARTS", "1").parse().expect("a number of parts");
    let test: usize = setting("PART", "0").parse().expect("a part");
    let (scenes, sizes) = if shards > 1 || tests > 1 {
        let pairs = input("PAIRS");
        let every: Vec<&str> = pairs.split(',').collect();
        let all = &every[test * every.len() / tests..(test + 1) * every.len() / tests];
        let (from, to) = (shard * all.len() / shards, (shard + 1) * all.len() / shards);
        assert!(to - from <= 1, "part {test} of {tests}, shard {shard} of {shards}: {} pairs, more than one: give the tests more parts", to - from);
        let Some(pair) = all[from..to].first() else {
            println!("part {test} of {tests}, shard {shard} of {shards}: no pair left to it");
            return;
        };
        let (scene, size) = pair.split_once(':').expect("a pair is <scene>:<size>");
        (Some(scene.to_string()), size.to_string())
    } else {
        (scenes, sizes)
    };
    // The page's build: the build's own, or -c opt from //server:packed_opt.
    let build = input("BUILD");

    let saved = PathBuf::from(input("TEST_UNDECLARED_OUTPUTS_DIR")).join("perf");
    let server = gallery::serve(Path::new(&input("SERVER")), &["--perf-dir", saved.to_str().expect("a path")])
        .expect("the server");
    let (mut chrome, gpu) = gallery::launch(width, height, renderer).expect("Chrome on the worker's GPU");
    let host = perf::Host {
        name: "rented GPU worker (vast.ai)".into(),
        gpu: gpu.device.clone(),
        driver: gpu.driver.clone(),
        browser: chrome.version().expect("Chrome's version"),
        extra: setting("EXTRA", ""),
    };
    let host = serde_json::to_string(&host).expect("JSON");
    let only = scenes.map_or(String::new(), |scenes| format!("&scenes={scenes}"));
    chrome
        .open(&format!(
            "http://localhost:{}/bench?frames={frames}&rounds={rounds}{only}{}&sizes={sizes}&extra={extra}&host={}",
            server.port,
            if build == "opt" { "&opt" } else { "" },
            escaped(&host)
        ))
        .expect("the page");
    // How much of the benchmark another browser shared the worker for,
    // looked at twice a second.
    let over = Arc::new(AtomicBool::new(false));
    let watcher = thread::spawn({
        let over = over.clone();
        move || {
            let (mut looks, mut shared, mut seen_mine) = (0u32, 0u32, 0u32);
            while !over.load(Ordering::Relaxed) {
                let (mine, others) = browsers();
                looks += 1;
                shared += (others > 0) as u32;
                seen_mine += (mine > 0) as u32;
                thread::sleep(Duration::from_millis(500));
            }
            (looks, shared, seen_mine)
        }
    });
    let began = Instant::now();
    let outcome = chrome
        .wait_for("document.body?.dataset.saved || document.body?.dataset.failed", Duration::from_secs(14_000))
        .expect("the benchmark to finish");
    over.store(true, Ordering::Relaxed);
    let (looks, shared, seen_mine) = watcher.join().expect("the watcher");
    // What looks for others' browsers sees this test's own, or it would
    // not see theirs either.
    assert!(seen_mine * 10 >= looks * 9, "the watcher saw this test's own Chrome in {seen_mine} of {looks} looks");
    println!(
        "{:.0} s; another browser drew on the worker in {shared} of {looks} looks, {:.0}% of the time",
        began.elapsed().as_secs_f64(),
        100.0 * shared as f64 / looks.max(1) as f64
    );
    let problems = gallery::problems(&chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    let table = chrome.evaluate("document.querySelector('#results tbody')?.innerText").unwrap_or_default();
    assert!(outcome.as_str().is_some_and(|o| o.starts_with("saved ")), "{outcome}\n{table}");

    let files: Vec<PathBuf> = fs::read_dir(&saved).expect("the directory").map(|e| e.unwrap().path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let report = perf::parse(&fs::read(&files[0]).expect("the file")).expect("a report");
    println!("{}: {:?}, {:?}", files[0].display(), report.host, report.adapter);
    println!("the page: {:?}; timestamps rounded to: {:?} ms", report.build, report.timestamp_quantum_ms);
    if build == "opt" {
        assert_eq!(report.build.compilation_mode, "opt");
    }
    println!(
        "{:<26} {:>10}  {:>22}  {:>22}  {:>6}  rounds",
        "scene", "pixels", "GPU ms: median p95 max", "throughput ms", "page"
    );
    for run in &report.runs {
        let r = &run.result;
        let gpu = r.gpu_ms.map_or("-".into(), |d| format!("{:.2} {:.2} {:.2}", d.median, d.p95, d.max));
        let t = r.throughput_ms;
        let rounds: Vec<String> = r.rounds.iter().map(|ms| format!("{ms:.2}")).collect();
        println!(
            "{:<26} {:>10}  {:>22}  {:>22}  {:>6.2}  {}",
            run.scene,
            format!("{}x{}", r.counts.width, r.counts.height),
            gpu,
            format!("{:.2} {:.2} {:.2}", t.median, t.p95, t.max),
            r.cpu_ms.median,
            rounds.join(" ")
        );
        if let Some(w) = r.slowest {
            println!(
                "    slowest frame {} at {:.0} ms: {:.1} ms, {} looks, the longest away {:.1} ms, in long tasks {:.1} ms, GPU {:?} ms",
                w.frame, w.at_ms, w.ms, w.looks, w.longest_look_ms, w.long_task_ms, w.gpu_ms
            );
        }
    }
    // The worker's Chrome has WebGPU's developer features: its times
    // are as fine as the GPU's clock, and every frame of a run is timed.
    assert_eq!(report.timestamp_quantum_ms, None);
    for run in &report.runs {
        let gpu = run.result.gpu_ms.expect("timestamp queries on the worker's GPU");
        assert!(gpu.count * 10 >= frames * 9, "{}: {} of {frames} frames timed", run.scene, gpu.count);
        assert_eq!(run.result.rounds.len(), rounds as usize, "{}", run.scene);
    }
}
