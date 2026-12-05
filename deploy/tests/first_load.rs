//! What a new player waits for: the optimised page opened with nothing
//! cached, at the start airport as a first visit starts (Palo Alto,
//! runway 31), on a connection throttled as a phone's or a home's is,
//! until its first complete picture. A measurement, not a check:
//! `manual`, and its numbers are deploy/README.md's ("The first load").
//!
//! For each connection, written to `first-load.json` among the test's
//! outputs and printed: when each of the page's marks came (s after it
//! was opened), and the fetches before the complete picture, their
//! count and bytes on the wire (`transferSize`). The bytes are as
//! `//server` sends them, text and wasm gzipped at its fastest; Chrome
//! throttles what it receives.

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use serde_json::{Value, json};

const KEEP: &str = "performance.setResourceTimingBufferSize(1000000);";

/// The page's marks, s after it was opened.
const MARKS: &str = "Object.fromEntries(performance.getEntriesByType('mark').filter(m => m.name.startsWith('ezfs:')).map(m => [m.name.slice(5), m.startTime / 1000]))";

/// Each fetch: path, when it ended (s), bytes on the wire, bytes as stored.
const READ: &str = "performance.getEntriesByType('resource').map(e => [e.name.replace(location.origin, ''), e.responseEnd / 1000, e.transferSize, e.decodedBodySize])";

/// A connection: its name, Mbit/s down, round trip, ms.
struct Link(&'static str, f64, f64);

fn start(phone: bool, link: &Link) -> io::Result<Value> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let mut chrome = Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    if phone {
        chrome.devtools(
            "Emulation.setDeviceMetricsOverride",
            json!({"width": 844, "height": 390, "deviceScaleFactor": 3, "mobile": true,
                   "screenWidth": 844, "screenHeight": 390,
                   "screenOrientation": {"type": "landscapePrimary", "angle": 90}}),
        )?;
        chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    }
    chrome.devtools("Network.enable", json!({}))?;
    chrome.devtools("Network.setCacheDisabled", json!({"cacheDisabled": true}))?;
    let bytes = link.1 * 1e6 / 8.0;
    chrome.devtools(
        "Network.emulateNetworkConditions",
        json!({"offline": false, "latency": link.2, "downloadThroughput": bytes, "uploadThroughput": bytes / 4.0}),
    )?;
    chrome.before_every_page(KEEP)?;
    // A date and time: no test depends on when it is run. The page
    // chooses its own fidelity, as a player's does.
    chrome.open(&format!("http://localhost:{}/?opt&date=2026-04-20&time=17:30", server.port))?;
    chrome.wait_for("performance.getEntriesByName('ezfs:complete').length > 0", Duration::from_secs(1200))?;
    let marks = chrome.evaluate(MARKS)?;
    let complete = marks["complete"].as_f64().unwrap_or(f64::INFINITY);
    let entries: Vec<Value> = chrome.evaluate(READ)?.as_array().cloned().unwrap_or_default();
    let before: Vec<&Value> = entries.iter().filter(|e| e[1].as_f64().unwrap_or(0.0) <= complete).collect();
    let sum = |i: usize| before.iter().filter_map(|e| e[i].as_f64()).sum::<f64>();
    let row = json!({
        "screen": if phone { "phone 844x390 x3" } else { "desktop 1280x720" },
        "link": link.0,
        "marks": marks,
        "fetches": before.len(),
        "wire": sum(2),
        "stored": sum(3),
        "entries": before,
    });
    println!(
        "{:>18} {:>14}: complete at {:6.1} s (assets {:5.1}, renderer {:5.1}, ground {:5.1}), {} fetches, {:.1} MB on the wire",
        row["screen"].as_str().unwrap_or(""),
        link.0,
        complete,
        marks["assets"].as_f64().unwrap_or(f64::NAN),
        marks["renderer"].as_f64().unwrap_or(f64::NAN),
        marks["ground"].as_f64().unwrap_or(f64::NAN),
        before.len(),
        sum(2) / 1e6
    );
    Ok(row)
}

#[test]
fn first_load() -> io::Result<()> {
    let fast = Link("10 Mbit/s, 40 ms", 10.0, 40.0);
    let slow = Link("2 Mbit/s, 150 ms", 2.0, 150.0);
    let rows = vec![start(false, &fast)?, start(true, &fast)?, start(true, &slow)?];
    let out = Path::new(&std::env::var("TEST_UNDECLARED_OUTPUTS_DIR").expect("run by bazel")).join("first-load.json");
    std::fs::write(out, serde_json::to_vec(&rows)?)?;
    Ok(())
}
