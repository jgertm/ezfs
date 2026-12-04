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

/// The reports in `saved`, as lines of the test's log, which the runner
/// reads.
fn print_reports(saved: &Path) {
    for file in fs::read_dir(saved).into_iter().flatten().flatten() {
        let Ok(report) = perf::parse(&fs::read(file.path()).unwrap_or_default()) else { continue };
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
    let server = gallery::serve(Path::new(&env::var("SERVER").expect("SERVER")), &[]).expect("the server");
    let (mut chrome, gpu) = gallery::launch(WIDTH, HEIGHT, browser::Renderer::of_test().expect("a renderer")).expect("Chrome on the Mac's GPU");
    chrome
        .devtools(
            "Emulation.setDeviceMetricsOverride",
            json!({"width": WIDTH, "height": HEIGHT, "deviceScaleFactor": SCALE, "mobile": false}),
        )
        .expect("the window's scale");
    // A page stuck in a frame answers nothing: two minutes for any one
    // answer, then the view has failed.
    chrome.answer_within(Duration::from_secs(120)).expect("a timeout");
    println!("gpu: {gpu:?}");
    // A diagnostic run's own switches for Chrome (`-- time --chrome-arg`),
    // and what Dawn says it runs with: its timings are marked, and never
    // a reference.
    let extra = browser::extra_args(env::var(browser::EXTRA_ARGS).ok().as_deref(), "mac").expect("the switches");
    if !extra.is_empty() {
        println!("chrome args: {}", extra.join(" "));
    }
    if !extra.is_empty() {
        // What Dawn runs with cannot be read back here: the pinned Chrome
        // is chrome-headless-shell, which has no chrome://gpu (its Dawn
        // Info lists each adapter's toggles), and DevTools' SystemInfo
        // says nothing of Dawn (checked 2026-11-30, Chrome 158).
        println!("dawn: its toggles cannot be read in chrome-headless-shell (no chrome://gpu); the switches were given as above");
    }
    println!("lap: chrome {:.1} s", started.elapsed().as_secs_f64());
    // Chrome's processes at the start, for the stall probe's to be read
    // against: a renderer listed here and missing there has died.
    if let Ok(info) = chrome.browser_devtools("SystemInfo.getProcessInfo", json!({})) {
        let kinds: Vec<String> = info["processInfo"].as_array().into_iter().flatten().map(|p| format!("{} {}", p["type"].as_str().unwrap_or("?"), p["id"])).collect();
        println!("processes: {}", kinds.join(", "));
    }
    let host = perf::Host {
        name: format!("the user's MacBook Pro (Apple M1 Pro), {WIDTH}x{HEIGHT} at {SCALE}x"),
        gpu: gpu.device.clone(),
        driver: gpu.driver.clone(),
        browser: chrome.version().expect("Chrome's version"),
        extra: if extra.is_empty() { String::new() } else { format!("non-default Chrome switches: {}", extra.join(" ")) },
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
    // How long one view may go without finishing (its picture complete
    // and timed) before it has failed, and how long the whole action may
    // take: no action holds the Mac long (on 2026-11-30 a page that hung
    // held it for 34 minutes, and another's for 19).
    // A view marked alone (broken cumulus: 222 s to complete at the full
    // canvas) is given 300 s; any other 90.
    let alone = board["scenes"].as_array().expect("scenes").iter().any(|v| v["alone"] == true && mine.iter().any(|m| v["name"] == m.as_str()));
    let view_limit = Duration::from_secs(setting("VIEW_LIMIT", if alone { "300" } else { "90" }).parse().expect("VIEW_LIMIT is seconds"));
    let action_limit = Duration::from_secs(setting("ACTION_LIMIT", "540").parse().expect("ACTION_LIMIT is seconds"));
    let _ = variants;
    chrome.answer_within(Duration::from_secs(20)).expect("a timeout");
    let opened = chrome.open(&format!(
        "http://localhost:{}/bench?set={}&samepage&frames={frames}&seconds={seconds}&timeout={}&rounds={repeat}&scenes={}&steps={}&extra={}&sizes=screen&host={}",
        server.port,
        // The board's views, or the gallery's scenes by name (`SET=scenes`).
        setting("SET", "scoreboard"),
        view_limit.as_secs(),
        mine.join(","),
        escaped(&steps),
        // Settings for every view (`-- scoreboard --step`).
        escaped(&env::var("EXTRA").unwrap_or_default()),
        escaped(&host)
    ));
    // Watched every 2 s: how many views are done, the report so far, and
    // what the page last said; a view that takes too long, an action that
    // does, or a page that stops answering ends it, Chrome killed at once,
    // with what was timed kept.
    let (mut done, mut since, mut partial, mut said) = (0usize, std::time::Instant::now(), None::<String>, String::new());
    // Every 10 s, what Chrome's processes and the page hold: their CPU
    // seconds and the page's memory, to see a stop coming. A gap in
    // these is the page's thread kept from answering (the bench's settle
    // starved DevTools so, 2026-12-01).
    let mut watched = std::time::Instant::now();
    let outcome: Result<String, String> = match opened {
        Err(e) => Err(format!("the page did not open: {e}")),
        Ok(()) => loop {
            std::thread::sleep(Duration::from_secs(2));
            let looked = chrome.evaluate(
                "JSON.stringify([document.body?.dataset.report ?? null, document.body?.dataset.failed ?? null, \
                 JSON.parse(document.body?.dataset.laps ?? '[]').length, document.body?.dataset.partial ?? null, \
                 document.getElementById('progress')?.textContent ?? ''])",
            );
            let Ok(looked) = looked else {
                break Err(format!("the page stopped answering ({}) while {said}", looked.unwrap_err()));
            };
            let looked: Value = serde_json::from_str(looked.as_str().unwrap_or("[]")).unwrap_or_default();
            if let Some(text) = looked[4].as_str() {
                said = text.to_string();
            }
            if watched.elapsed() > Duration::from_secs(10) {
                watched = std::time::Instant::now();
                let processes: Vec<String> = chrome
                    .browser_devtools("SystemInfo.getProcessInfo", json!({}))
                    .ok()
                    .and_then(|info| info["processInfo"].as_array().cloned())
                    .unwrap_or_default()
                    .iter()
                    .map(|p| format!("{} {} {:.1} s", p["type"].as_str().unwrap_or("?"), p["id"], p["cpuTime"].as_f64().unwrap_or(f64::NAN)))
                    .collect();
                let memory = chrome
                    .evaluate("JSON.stringify({js: performance.memory?.usedJSHeapSize})")
                    .map(|v| v.as_str().unwrap_or("").to_string())
                    .unwrap_or_else(|e| e.to_string());
                println!("watch {:.0} s: {said}; processes: {}; page: {memory}", started.elapsed().as_secs_f64(), processes.join(", "));
            }
            if let Some(report) = looked[3].as_str() {
                partial = Some(report.to_string());
            }
            if let Some(report) = looked[0].as_str() {
                break Ok(report.to_string());
            }
            if let Some(failed) = looked[1].as_str() {
                break Err(format!("the page failed: {failed}"));
            }
            let laps = looked[2].as_u64().unwrap_or(0) as usize;
            if laps > done {
                (done, since) = (laps, std::time::Instant::now());
            }
            if since.elapsed() > view_limit {
                break Err(format!("a view did not finish within {} s: the page last said \"{said}\"", view_limit.as_secs()));
            }
            if started.elapsed() > action_limit {
                break Err(format!("the action ran past its {} s: the page last said \"{said}\"", action_limit.as_secs()));
            }
        },
    };
    println!("lap: views {:.1} s", started.elapsed().as_secs_f64());
    let failed: Vec<String> = match &outcome {
        Ok(_) => vec![],
        Err(why) => {
            println!("the board's page did not finish: {why}");
            // What Chrome's processes are doing while the page does not
            // answer: their CPU seconds, twice, 3 s apart, from the browser
            // process, which still answers. A renderer whose seconds run
            // is computing; a GPU process whose seconds run is drawing;
            // neither, both are waiting.
            let cpu = |chrome: &mut browser::Chrome| -> Vec<(String, f64)> {
                chrome
                    .browser_devtools("SystemInfo.getProcessInfo", json!({}))
                    .ok()
                    .and_then(|info| info["processInfo"].as_array().cloned())
                    .unwrap_or_default()
                    .iter()
                    .map(|p| (format!("{} {}", p["type"].as_str().unwrap_or("?"), p["id"]), p["cpuTime"].as_f64().unwrap_or(f64::NAN)))
                    .collect()
            };
            // Whether the page's target is there still, and what it is.
            match chrome.browser_devtools("Target.getTargets", json!({})) {
                Ok(targets) => println!("stall: targets {}", targets["targetInfos"]),
                Err(e) => println!("stall: no targets: {e}"),
            }
            let before = cpu(&mut chrome);
            std::thread::sleep(Duration::from_secs(3));
            let after = cpu(&mut chrome);
            for (name, then) in &before {
                let now = after.iter().find(|(n, _)| n == name).map_or(f64::NAN, |(_, t)| *t);
                println!("stall: {name} used {:.2} s of CPU in 3 s ({then:.1} s in all before)", now - then);
            }
            // Given up with its Chrome at once, asked nothing more; what
            // was timed before is kept.
            drop(chrome);
            if let Some(report) = &partial {
                fs::create_dir_all(&saved).expect("the directory");
                fs::write(saved.join("partial.json"), report).expect("the report so far");
            }
            browser::mac::say_measured();
            let after = browser::mac::Conditions::read().expect("the Mac's conditions");
            println!("mac conditions at end: {}", after.json());
            print_reports(&saved);
            panic!("not every view was timed: {why}");
        }
    };
    // The report the page left, read as one and saved where the runner
    // takes it from.
    if let Ok(json) = &outcome {
        let report = perf::parse(json.as_bytes()).unwrap_or_else(|e| panic!("the page's report: {e}"));
        gallery::save_report(&saved, &report).expect("the report saved");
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
    browser::mac::say_measured();
    // The Mac as fit at the end as at the start: on 2026-12-01 a call
    // checked fit at its start ran on into Low Power Mode, on battery and
    // with the user at the Mac, and passed with times twice the Mac's.
    let after = browser::mac::check("at end");
    print_reports(&saved);
    if let Err(e) = after {
        panic!("the Mac went unfit during the call, so its timings are not the Mac's: {e}");
    }
    let problems = gallery::problems(&chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    assert!(failed.is_empty(), "the board: {failed:?}");
    // Every view and step timed, each with the GPU's time: a timing that
    // came back without them (on 2026-12-01 three of a call's six, the
    // Mac going unfit under it) is not a timing.
    let mut runs: Vec<(String, bool)> = Vec::new();
    for file in fs::read_dir(&saved).into_iter().flatten().flatten() {
        if let Ok(report) = perf::parse(&fs::read(file.path()).unwrap_or_default()) {
            runs.extend(report.runs.iter().map(|run| (run.scene.clone(), run.result.gpu_ms.is_some())));
        }
    }
    let wanted: Vec<String> = mine
        .iter()
        .flat_map(|view| std::iter::once(view.clone()).chain(steps.split(';').filter(|s| !s.is_empty()).map(move |step| format!("{view} {step}"))))
        .collect();
    let missing: Vec<&String> = wanted.iter().filter(|name| !runs.iter().any(|(scene, _)| scene == *name)).collect();
    let untimed: Vec<&String> = runs.iter().filter(|(_, gpu)| !gpu).map(|(scene, _)| scene).collect();
    assert!(missing.is_empty() && untimed.is_empty(), "not timed: {missing:?}; without the GPU's time: {untimed:?}");
}
