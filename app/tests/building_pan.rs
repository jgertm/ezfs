//! Live right-stick panning through streamed and warm neighborhoods.
use crate::page;

use std::{env, io, path::Path};
use browser::Chrome;
use serde_json::Value;

const PAD_AND_TRACE: &str = r#"
    window.fake = {
        id: 'Fake Pad', index: 0, connected: true, mapping: 'standard',
        timestamp: 0, axes: [0, 0, 0, 0],
        buttons: Array.from({length: 17}, () => ({pressed: false, touched: false, value: 0})),
    };
    navigator.getGamepads = () => [fake];
    window.traces = [];
    window.collecting = false;
    function collect() {
        if (!window.collecting) return;
        const text = document.body.dataset.buildingsTrace;
        if (text) {
            const frame = JSON.parse(text);
            frame.wall_ms = performance.now();
            if (traces.at(-1)?.frame !== frame.frame) traces.push(frame);
        }
        requestAnimationFrame(collect);
    }
    true
"#;

/// A second of the pan, and twelve frames of it at least: a slow page
/// (a worker with other pages on its GPU) pans for longer.
const SWEEP: &str = r#"
    new Promise(done => {
        const until = performance.now() + 1000;
        let frames = 0;
        function step() {
            if (performance.now() >= until && frames >= 12) done(true);
            else { frames += 1; requestAnimationFrame(step); }
        }
        step();
    })
"#;

/// Read in bounded batches: one sweep's diagnostics can exceed CDP's
/// 16 MiB response limit. Stop collecting while transferring them.
fn take_frames(chrome: &mut Chrome) -> io::Result<Vec<Value>> {
    chrome.evaluate("window.collecting = false; true")?;
    let mut frames = Vec::new();
    loop {
        let chunk = chrome.evaluate("traces.splice(0, 16)")?;
        let chunk = chunk.as_array().unwrap();
        if chunk.is_empty() { break; }
        frames.extend(chunk.iter().cloned());
    }
    Ok(frames)
}

/// A parent still too coarse to draw must not replace a ready, visible
/// child. Legitimate coarsening from moving or automatic render scaling
/// has an error at most the buildings' 1.5-pixel threshold.
fn readiness_fallbacks(frames: &[Value]) -> Vec<(Value, Value)> {
    let mut fallback = Vec::new();
    for pair in frames.windows(2) {
        let before = pair[0]["draws"].as_array().unwrap();
        let nodes = pair[1]["nodes"].as_array().unwrap();
        for id in pair[1]["draws"].as_array().unwrap() {
            let (level, x, y) = (id[0].as_u64().unwrap(), id[1].as_u64().unwrap(), id[2].as_u64().unwrap());
            let node = nodes.iter().find(|n| n["id"] == *id).unwrap();
            let regressed = before.iter().any(|old| {
                let l = old[0].as_u64().unwrap();
                l > level && (old[1].as_u64().unwrap() >> (l - level)) == x
                    && (old[2].as_u64().unwrap() >> (l - level)) == y
                    && nodes.iter().any(|n| n["id"] == *old && n["ready"] == true && n["visible"] == true)
            });
            if regressed && node["error_pixels"].as_f64().unwrap() > 1.5 {
                fallback.push((pair[1]["frame"].clone(), id.clone()));
            }
        }
    }
    fallback
}

/// While the buildings stream in, and once all are there.
#[test]
fn house_tiles_survive_live_pan_reversal_and_return() -> io::Result<()> {
    panned(&["streaming", "warm"])
}

/// And from an aircraft that moves, all the buildings there at its
/// start. A page of its own, so that neither case is the longest of
/// its action.
#[test]
fn house_tiles_survive_the_pan_from_a_moving_aircraft() -> io::Result<()> {
    panned(&["moving"])
}

fn panned(states: &[&str]) -> io::Result<()> {
    let server = gallery::serve(Path::new(&env::var("SERVER").unwrap()), &[])?;
    let chrome = &mut Chrome::launch(1280, 800, browser::Renderer::of_test()?)?;
    let stationary = format!("?lat=37.46&lon=-122.16&agl=609.6&heading=0&pitch=-15&camera=cockpit&carried&speed=0&trace-buildings&{}", page::DAY);
    chrome.open(&format!("http://localhost:{}/{stationary}", server.port))?;
    // Start while buildings are streaming, after the terrain-first gate
    // has allowed some detailed tiles to arrive. No still or driven mode.
    chrome.wait_for(
        "document.body?.dataset.buildingsTrace && JSON.parse(document.body.dataset.buildingsTrace).nodes.some(n => n.id[0] >= 13 && n.ready)",
        chrome.patience(),
    )?;
    chrome.evaluate(PAD_AND_TRACE)?;
    for &state in states {
        if state != "streaming" {
            chrome.wait_for("JSON.parse(document.body.dataset.buildingsTrace).complete", chrome.patience())?;
        }
        if state == "moving" {
            let moving = stationary.replace("speed=0", "speed=60");
            chrome.evaluate(&format!("window.ezfsScene('{moving}'); true"))?;
        }
        chrome.evaluate("traces = []; window.collecting = true; collect(); true")?;
        for pan in [1.0, -1.0, 1.0, -1.0, 0.0] {
            chrome.evaluate(&format!("fake.axes[2] = {pan}; fake.timestamp = performance.now(); true"))?;
            chrome.evaluate(SWEEP)?;
        }
        let frames = take_frames(chrome)?;
        assert!(frames.len() > 20, "{state}: too few live frames");
        if state == "streaming" {
            assert!(frames.iter().any(|f| f["complete"] == false), "streaming state was already warm");
        }
        let first = frames.first().unwrap()["eye"].as_array().unwrap();
        let last = frames.last().unwrap()["eye"].as_array().unwrap();
        let distance = first.iter().zip(last).map(|(a,b)| (a.as_f64().unwrap()-b.as_f64().unwrap()).powi(2)).sum::<f64>().sqrt();
        if state == "moving" { assert!(distance > 100.0, "moving pass moved only {distance} m"); }
        else { assert!(distance < 0.001, "stationary aircraft moved {distance} m"); }
        let rotations: std::collections::HashSet<_> = frames.iter().map(|f| f["rotation"].to_string()).collect();
        assert!(rotations.len() > 10, "{state}: the right stick did not pan");
        let missing: Vec<_> = frames.iter().filter(|f| {
            f["draws"].as_array().unwrap().iter().any(|id| {
                !f["nodes"].as_array().unwrap().iter().any(|n| n["id"] == *id && n["gpu"] == true)
            })
        }).collect();
        let fallback = readiness_fallbacks(&frames);
        println!("{state}: {} frames, {} missing GPU draws, {} readiness fallbacks",
            frames.len(), missing.len(), fallback.len());
        if let Ok(out) = env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            std::fs::write(Path::new(&out).join(format!("{state}.png")), chrome.screenshot()?)?;
            // The frames are evidence of a failure, and 20 to 40 MB a
            // state as JSON: Bazel carries every output from the worker,
            // so they are kept only for a state that fails, gzipped.
            if !fallback.is_empty() || !missing.is_empty() {
                let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
                io::Write::write_all(&mut packed, &serde_json::to_vec(&frames)?)?;
                std::fs::write(Path::new(&out).join(format!("{state}.json.gz")), packed.finish()?)?;
            }
        }
        assert!(fallback.is_empty(), "{state}: ready visible children replaced by coarse parents: {fallback:?}");
        assert!(missing.is_empty(), "{state}: selected tiles missing on GPU: {:?}", missing.first());
    }
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "{problems:?}");
    Ok(())
}
