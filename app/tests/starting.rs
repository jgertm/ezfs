//! The page's start, observed (`app/src/loading.rs`, `app/src/beacon.rs`,
//! `render::Renderer::new_observed`): with `telemetry` it is sent stage
//! by stage from the moment the page's code runs, the pipelines with
//! the slowest named, to `settled`; and a start made to fail, by a shader that
//! does not compile (`break-shader`), is sent with why and shown as the
//! page's fatal status, never left behind the loading screen.

mod page;

use std::io;
use std::path::{Path, PathBuf};

use browser::Chrome;
use telemetry::{Body, Phase, Record};

/// The records of the one session in `dir`.
fn session(dir: &Path) -> Vec<Record> {
    let files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    // The session's file, kept with the test's outputs to read
    // (bazel-testlogs/app/starting_test/test.outputs).
    if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        let _ = std::fs::copy(&files[0], Path::new(&out).join(files[0].file_name().expect("a name")));
    }
    // In the order the page sent them, which the server may have taken
    // otherwise.
    let mut records: Vec<Record> = std::fs::read_to_string(&files[0])
        .expect("the session's file")
        .lines()
        .map(|line| Record::from_json(line).unwrap_or_else(|e| panic!("{e}: {line}")))
        .collect();
    records.sort_by_key(|r| r.n);
    records
}

/// The stages that ended, with how long each took, ms, in order.
fn ended(records: &[Record]) -> Vec<(String, f64)> {
    records
        .iter()
        .filter_map(|r| match &r.body {
            Body::Stage(s) if s.phase == Phase::Ended => Some((s.name.clone(), s.ms.unwrap_or(f64::NAN))),
            _ => None,
        })
        .collect()
}

/// What the stage `name` said as it ended.
fn detail(records: &[Record], name: &str) -> Option<String> {
    records.iter().find_map(|r| match &r.body {
        Body::Stage(s) if s.phase == Phase::Ended && s.name == name => Some(s.detail.clone()),
        _ => None,
    })
}

/// Opens the page with `query` on a server keeping its telemetry in a
/// directory of the test's own.
fn open(query: &str, dir: &Path) -> io::Result<(gallery::Server, Chrome)> {
    page::fixed(query);
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &["--telemetry-dir", dir.to_str().expect("a path")])?;
    let mut chrome = Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    Ok((server, chrome))
}

/// Lets the page run, and its beacons reach the server.
fn wait(chrome: &mut Chrome, seconds: f64) -> io::Result<()> {
    chrome.evaluate(&format!("new Promise(done => setTimeout(() => done(true), {}))", seconds * 1000.0))?;
    Ok(())
}

#[test]
fn the_start_is_sent_stage_by_stage_and_settles() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("settles");
    let (_server, mut chrome) = open(&format!("telemetry&{}&{}", page::COARSE, page::DAY), &dir)?;
    let chrome = &mut chrome;
    chrome.wait_for("performance.getEntriesByName('ezfs:settled').length > 0", chrome.patience())?;
    // The loading screen's word said what the start was at, not
    // "Starting" for ever: by now, that it is done, the bar full.
    assert_eq!(chrome.evaluate("document.getElementById('loading-stage').textContent")?, "Ready");
    assert_eq!(chrome.evaluate("document.getElementById('loading').dataset.progress")?, "1.0000");
    wait(chrome, 1.5)?;
    let records = session(&dir);
    let Body::Boot(boot) = &records[0].body else { panic!("the first record is not the boot: {:?}", records[0]) };
    assert!(boot.webgpu && boot.secure_context, "{boot:?}");
    assert!(boot.user_agent.contains("Chrome") && boot.canvas[0] > 0, "{boot:?}");
    assert_eq!(telemetry::stopped(&records), Ok(None), "the start did not settle");
    let ended = ended(&records);
    let names: Vec<&str> = ended.iter().map(|(name, _)| name.as_str()).collect();
    // The page's marks, in order, and inside the renderer's start the
    // adapter, the device and every pipeline, then the first frame. The
    // renderer starts while the files come: only its end is after them.
    let at = |name: &str| names.iter().position(|n| *n == name).unwrap_or_else(|| panic!("no {name} in {names:?}"));
    for pair in [["webgpu", "renderer"], ["assets", "renderer"], ["adapter", "device"], ["device", "renderer"], ["renderer", "first frame"], ["renderer", "ground"], ["ground", "complete"], ["complete", "settled"]] {
        assert!(at(pair[0]) < at(pair[1]), "{} after {} in {names:?}", pair[0], pair[1]);
    }
    // The pipelines, asked for at once and made aside: one record of how
    // many and the slowest, and one of each that took two seconds or
    // more, inside the renderer's start.
    let made = detail(&records, "pipelines").expect("the pipelines said");
    let count: u32 = made.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    assert!(count >= 20 && made.contains(" made in ") && made.contains("slowest "), "{made}");
    assert!(at("device") < at("pipelines") && at("pipelines") < at("renderer"));
    let pipelines: Vec<&(String, f64)> = ended.iter().filter(|(name, _)| name.starts_with("pipeline ")).collect();
    assert!(pipelines.iter().all(|(name, ms)| ms.is_finite() && *ms >= 0.0 && at("device") < at(name) && at(name) < at("renderer")), "{pipelines:?}");
    // Every stage begun ended, once.
    for record in &records {
        if let Body::Stage(s) = &record.body {
            assert_ne!(s.phase, Phase::Failed, "{s:?}");
            if s.phase == Phase::Began {
                assert_eq!(names.iter().filter(|n| **n == s.name).count(), 1, "{} began and did not end once", s.name);
            }
        }
    }
    // The adapter asked for on the side, with its details.
    let adapter = records.iter().find_map(|r| match &r.body {
        Body::Stage(s) if s.name == "adapter info" && s.phase == Phase::Ended => s.adapter.clone(),
        _ => None,
    });
    assert!(adapter.is_some_and(|a| !a.description.is_empty() || !a.vendor.is_empty()), "no adapter's details");
    println!("pipelines: {made}");
    Ok(())
}

#[test]
fn a_shader_that_does_not_compile_stops_the_start_and_says_so() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("broken");
    let (_server, mut chrome) = open(&format!("telemetry&break-shader=terrain&{}&{}", page::COARSE, page::DAY), &dir)?;
    let chrome = &mut chrome;
    // Shown as the page's fatal status, the loading screen gone.
    let shown = chrome.wait_for("document.querySelector('#status.fatal')?.textContent", chrome.patience())?;
    let shown = shown.as_str().unwrap_or_default().to_string();
    // Every pipeline the browser refused is named, each with why.
    assert!(shown.contains("pipelines the browser cannot make:") && shown.contains("\nterrain: "), "{shown}");
    // With the line of the shader it is in: its text finds it in the
    // file as written, where the line's number does not.
    assert!(shown.contains("`fn broken( {`"), "{shown}");
    assert_eq!(chrome.evaluate("document.body.classList.contains('loading')")?, false);
    assert_eq!(chrome.evaluate("getComputedStyle(document.getElementById('loading')).display")?, "none");
    // The many pipelines' lines, wrapped, fit a phone's screen either way.
    page::fatal_in_view(chrome)?;
    wait(chrome, 1.0)?;
    let records = session(&dir);
    let failed = telemetry::stopped(&records).expect_err("the start failed");
    assert!(failed.contains("pipelines the browser cannot make:") && failed.contains("\nterrain: "), "{failed}");
    // The terrain's pipeline is among those refused; the others were
    // made.
    let made = detail(&records, "pipelines").expect("the pipelines said");
    assert!(made.contains(" made, 1 refused") && !made.starts_with("0 "), "{made}");
    Ok(())
}

/// A pipeline the browser fails on with an internal error, as Firefox
/// on a Mac did (2026-12-05), stops the start as a refused one does,
/// named with why: wgpu 30 panicked on it ("Unexpected error").
#[test]
fn an_internal_error_making_a_pipeline_is_said_not_a_panic() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("internal");
    let (_server, mut chrome) = open(&format!("telemetry&break-shader=sky:internal&{}&{}", page::COARSE, page::DAY), &dir)?;
    let chrome = &mut chrome;
    let shown = chrome.wait_for("document.querySelector('#status.fatal')?.textContent", chrome.patience())?;
    let shown = shown.as_str().unwrap_or_default().to_string();
    assert!(shown.contains("pipelines the browser cannot make:") && shown.contains("\nsky: internal error: a test's internal error"), "{shown}");
    assert!(!shown.contains("panicked"), "{shown}");
    wait(chrome, 1.0)?;
    let records = session(&dir);
    let failed = telemetry::stopped(&records).expect_err("the start failed");
    assert!(failed.contains("\nsky: internal error"), "{failed}");
    Ok(())
}

/// The bytes' share of the loading bar: `progress::WEIGHTS.bytes`, which
/// the page carries as `data-bytes`.
fn bytes_share(chrome: &mut Chrome) -> io::Result<f64> {
    Ok(chrome.evaluate("Number(document.getElementById('loading').dataset.bytes)")?.as_f64().unwrap_or(f64::NAN))
}

/// What the page's loading bar showed, taken every 20 ms from before
/// the page's own scripts ran: the bar, its bytes' part
/// (`data-bytes-come`, from the app's start), the word, the page's
/// marks, and the files of the start come, by resource timing. The
/// default resource timing buffer keeps only 250 files.
const SAMPLER: &str = r#"
window.__bar = [];
performance.setResourceTimingBufferSize(100000);
setInterval(() => {
    const loading = document.getElementById('loading');
    if (!loading) return;
    const marks = performance.getEntriesByType('mark').map(m => m.name);
    const come = performance.getEntriesByType('resource').map(r => new URL(r.name).pathname.slice(1));
    window.__bar.push({
        t: performance.now(),
        p: Number(loading.dataset.progress ?? 0),
        bytes: loading.dataset.bytesCome === undefined ? null : Number(loading.dataset.bytesCome),
        width: parseFloat(document.getElementById('loading-bar').style.width || '0'),
        word: document.getElementById('loading-stage').textContent,
        assets: marks.includes('ezfs:assets'),
        complete: marks.includes('ezfs:complete'),
        ready: marks.includes('ezfs:ready'),
        come,
    });
}, 20);
"#;

/// The loading bar is one bar from nothing to the flight: on a slow
/// link it moves as the bytes come, never goes back, and is full only
/// once the flight is ready to begin (`ezfs:ready`).
#[test]
fn the_loading_bar_runs_once_to_the_complete_picture() -> io::Result<()> {
    page::fixed(&format!("{}&{}", page::COARSE, page::DAY));
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &["--latency-ms", "30"])?;
    let chrome = &mut Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    chrome.before_every_page(SAMPLER)?;
    // 100 Mbit/s: the start's 15 MB or so on the wire take a second or
    // two, long enough to watch the bar move.
    chrome.devtools("Network.enable", serde_json::json!({}))?;
    chrome.devtools(
        "Network.emulateNetworkConditions",
        serde_json::json!({"offline": false, "latency": 20, "downloadThroughput": 12_500_000, "uploadThroughput": 12_500_000}),
    )?;
    chrome.open(&format!("http://localhost:{}/?{}&{}", server.port, page::COARSE, page::DAY))?;
    chrome.wait_for("performance.getEntriesByName('ezfs:complete').length > 0", chrome.patience())?;
    wait(chrome, 0.2)?;
    let share = bytes_share(chrome)?;
    let sizes = chrome.evaluate("JSON.parse(document.querySelector('meta[name=\"ezfs-start\"]').content)")?;
    let samples = chrome.evaluate("window.__bar")?;
    let samples = samples.as_array().expect("samples");
    assert!(samples.len() > 20, "{} samples", samples.len());
    let at = |s: &serde_json::Value, key: &str| s[key].as_f64().unwrap_or(f64::NAN);
    // Never back, and the bar drawn as the number says.
    for pair in samples.windows(2) {
        assert!(at(&pair[1], "p") >= at(&pair[0], "p"), "the bar went back: {} then {}", pair[0], pair[1]);
    }
    for s in samples {
        assert!((at(s, "width") - 100.0 * at(s, "p")).abs() < 0.01, "the bar is not drawn as it stands: {s}");
        // Full only when the flight is ready to begin.
        if at(s, "p") >= 1.0 {
            assert_eq!(s["ready"], true, "the bar was full before the flight was ready: {s}");
        }
        if s["ready"] == true {
            break;
        }
    }
    let last = samples.last().expect("a sample");
    assert_eq!(at(last, "p"), 1.0, "{last}");
    assert_eq!(last["word"], "Ready");
    // While the files of the start come, the bar's bytes' part is
    // their share of the bytes on the wire: no less than the files come
    // in all, no more than those and as many of the largest of the rest
    // as the page has on the wire at once (app/src/gate.rs, SLOTS)
    // beside the code's. The page's script shows the bytes alone; from
    // the app's start the bar holds the bytes' part and more, because
    // the shaders and the picture's files count while the files come
    // and are read (app/src/loading.rs). The start's files are those
    // come at the `assets` mark: a clear sky does not ask for the
    // clouds' noise.
    let come_of = |s: &serde_json::Value| -> Vec<String> {
        s["come"].as_array().expect("come").iter().filter_map(|p| p.as_str()).filter(|p| sizes.get(*p).is_some()).map(String::from).collect()
    };
    let asked = come_of(samples.iter().find(|s| s["assets"] == true).expect("a sample after the assets mark"));
    let wire = |path: &str| sizes[path][1].as_f64().unwrap_or(0.0);
    let total: f64 = asked.iter().map(|p| wire(p)).sum();
    let downloading: Vec<&serde_json::Value> = samples.iter().filter(|s| s["assets"] == false).collect();
    let bytes_of = |s: &serde_json::Value| s["bytes"].as_f64().unwrap_or(at(s, "p") / share);
    let mut moves = 0;
    for pair in downloading.windows(2) {
        moves += (bytes_of(pair[1]) > bytes_of(pair[0])) as u32;
    }
    // How far the whole bar went past the bytes' bound: the shaders'
    // and the picture's parts, which the test says for its log.
    let mut beyond: f64 = 0.0;
    for s in &downloading {
        let come = come_of(s);
        let mut rest: Vec<f64> = asked.iter().filter(|p| !come.contains(p)).map(|p| wire(p)).collect();
        rest.sort_by(|a, b| b.total_cmp(a));
        let on_wire: f64 = rest.iter().take(6).sum::<f64>() / total;
        let come: f64 = come.iter().filter(|p| asked.contains(p)).map(|p| wire(p)).sum::<f64>() / total;
        let bytes = bytes_of(s);
        assert!(at(s, "p") >= share * bytes - 1e-4, "the bar is less than its bytes' part, {bytes:.4} of {share}: {s}");
        beyond = beyond.max(at(s, "p") / share - (come + on_wire + 0.02));
        assert!(bytes >= come - 0.02 && bytes <= come + on_wire + 0.02, "the bytes' part of the bar, {bytes:.3}, with {come:.3} of the bytes come and {on_wire:.3} at most on the wire: {s}");
    }
    assert!(moves >= 5, "the bytes' part of the bar moved {moves} times while the start's files came");
    // And it said what it did. The pipelines are made while the files
    // come, so on this link there may be no wait for them to name.
    let words: std::collections::BTreeSet<&str> = samples.iter().filter_map(|s| s["word"].as_str()).collect();
    for word in ["Downloading", "Ready"] {
        assert!(words.contains(word), "never said {word}: {words:?}");
    }
    println!("{} samples, {moves} moves while downloading, words {words:?}, the whole bar at most {beyond:+.3} of the bytes' share past the bytes' bound", samples.len());
    Ok(())
}
