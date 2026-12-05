//! What one player pulls: every file the optimised page fetches on its
//! first load, and in ten minutes of flying, with its size on the wire
//! and uncompressed. A measurement, not a check: `manual`, and its
//! numbers are deploy/README.md's (What goes where).
//!
//! The flight is carried (`carried` in the address: straight on at its
//! height and speed, not flown), from above Palo Alto to the north-west
//! at 3,000 ft and 107 kt, a light aircraft's cruise, for `FLIGHT`: it
//! goes over the peninsula's towns towards San Francisco's airport,
//! terrain, roads, buildings and landmarks all loading as it goes.
//! Written to `fetches.json` among the test's outputs: each fetch's
//! path, when it came (s after the page opened), bytes on the wire
//! (`transferSize`, compressed where the server compressed) and the
//! file's own size (`decodedBodySize`).

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use serde_json::{Value, json};

/// How long the flight is.
const FLIGHT: Duration = Duration::from_secs(600);
/// How often the fetches so far are read out of the page.
const EVERY: Duration = Duration::from_secs(30);

/// The page's resource timings: by default a browser keeps 250 and
/// drops the rest; a flight makes thousands.
const KEEP: &str = "performance.setResourceTimingBufferSize(1000000);";

const READ: &str = "performance.getEntriesByType('resource').map(e => [e.name.replace(location.origin, ''), e.responseEnd / 1000, e.transferSize, e.decodedBodySize])";

fn viewport(chrome: &mut Chrome, phone: bool) -> io::Result<()> {
    if phone {
        chrome.devtools(
            "Emulation.setDeviceMetricsOverride",
            json!({"width": 844, "height": 390, "deviceScaleFactor": 3, "mobile": true,
                   "screenWidth": 844, "screenHeight": 390,
                   "screenOrientation": {"type": "landscapePrimary", "angle": 90}}),
        )?;
        chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    }
    Ok(())
}

fn fly(phone: bool) -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let mut chrome = Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    viewport(&mut chrome, phone)?;
    chrome.before_every_page(KEEP)?;
    // A date and time: no test depends on when it is run. The page
    // chooses its own fidelity, as a player's does.
    let query = "opt&lat=37.4611&lon=-122.1150&agl=900&heading=315&speed=55&carried&date=2026-04-20&time=17:30";
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    let settled: Value = chrome.evaluate(READ)?;
    let first = settled.as_array().map_or(0, Vec::len);
    let mut samples = vec![];
    let start = std::time::Instant::now();
    while start.elapsed() < FLIGHT {
        std::thread::sleep(EVERY);
        let n = chrome.evaluate("performance.getEntriesByType('resource').length")?;
        let at = chrome.evaluate("document.body.dataset.flight ?? null").unwrap_or(Value::Null);
        println!("{:>4.0} s: {n} fetches", start.elapsed().as_secs_f64());
        samples.push(json!({"s": start.elapsed().as_secs_f64(), "fetches": n, "flight": at}));
    }
    let all: Value = chrome.evaluate(READ)?;
    let entries = all.as_array().cloned().unwrap_or_default();
    let bytes = |entries: &[Value], i: usize| entries.iter().filter_map(|e| e[i].as_f64()).sum::<f64>();
    println!(
        "{}: first load {first} fetches, {:.1} MB on the wire; after {} s {} fetches, {:.1} MB on the wire, {:.1} MB uncompressed",
        if phone { "phone" } else { "desktop" },
        bytes(&entries[..first.min(entries.len())], 2) / 1e6,
        FLIGHT.as_secs(),
        entries.len(),
        bytes(&entries, 2) / 1e6,
        bytes(&entries, 3) / 1e6
    );
    assert!(entries.len() > first, "nothing fetched in flight: did the flight move?");
    let out = Path::new(&std::env::var("TEST_UNDECLARED_OUTPUTS_DIR").expect("run by bazel"))
        .join(if phone { "fetches-phone.json" } else { "fetches.json" });
    std::fs::write(out, serde_json::to_vec(&json!({"settled": first, "entries": entries, "samples": samples}))?)?;
    Ok(())
}

#[test]
fn desktop() -> io::Result<()> {
    fly(false)
}

#[test]
fn phone() -> io::Result<()> {
    fly(true)
}
