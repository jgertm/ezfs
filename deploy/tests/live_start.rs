//! The live site's start, as a Mac's Safari window would have it but in
//! the pinned Chrome: https://ezfs.fly opened with nothing cached, a
//! window of 1512x397 at two device pixels to one, no throttling, to the
//! first complete picture. A measurement of the public site, not a check:
//! `manual`, read-only (the page's own GETs), and its numbers are
//! deploy/README.md's ("The first load", "On the live site").
//!
//! Written to `live-start.json` among the test's outputs: the page's
//! marks; each fetch's origin, path, protocol, start and end (s); and how
//! many were on the wire at once, each 100 ms. The data's objects carry
//! no `Timing-Allow-Origin`, so their sizes are not known to the page;
//! their times are.

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use serde_json::{Value, json};

const KEEP: &str = "performance.setResourceTimingBufferSize(1000000);";
const MARKS: &str = "Object.fromEntries(performance.getEntriesByType('mark').filter(m => m.name.startsWith('ezfs:')).map(m => [m.name.slice(5), m.startTime / 1000]))";
const READ: &str = "performance.getEntriesByType('resource').map(e => [new URL(e.name).host, new URL(e.name).pathname, e.nextHopProtocol, e.startTime / 1000, e.responseEnd / 1000])";

fn run(n: u32) -> io::Result<Value> {
    let mut chrome = Chrome::launch(1512, 397, browser::Renderer::of_test()?)?;
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({"width": 1512, "height": 397, "deviceScaleFactor": 2, "mobile": false}),
    )?;
    chrome.devtools("Network.enable", json!({}))?;
    chrome.devtools("Network.setCacheDisabled", json!({"cacheDisabled": true}))?;
    chrome.before_every_page(KEEP)?;
    let opened = std::time::Instant::now();
    chrome.open("https://ezfs.fly/?date=2026-04-20&time=17:30")?;
    chrome.wait_for("performance.getEntriesByName('ezfs:complete').length > 0", Duration::from_secs(600))?;
    let marks = chrome.evaluate(MARKS)?;
    let entries: Vec<Value> = chrome.evaluate(READ)?.as_array().cloned().unwrap_or_default();
    let complete = marks["complete"].as_f64().unwrap_or(f64::NAN);
    let before: Vec<&Value> = entries.iter().filter(|e| e[4].as_f64().unwrap_or(0.0) <= complete).collect();
    let data: Vec<&&Value> = before.iter().filter(|e| e[0] == "data.ezfs.fly").collect();
    let span = |e: &Value| e[4].as_f64().unwrap_or(0.0) - e[3].as_f64().unwrap_or(0.0);
    let mut durations: Vec<f64> = data.iter().map(|e| span(e)).collect();
    durations.sort_by(f64::total_cmp);
    let q = |p: f64| durations.get(((durations.len() as f64 - 1.0) * p) as usize).copied().unwrap_or(f64::NAN);
    let on_wire: Vec<usize> = (0..(complete * 10.0) as usize)
        .map(|k| {
            let t = k as f64 / 10.0;
            before.iter().filter(|e| e[3].as_f64().unwrap_or(0.0) <= t && t < e[4].as_f64().unwrap_or(0.0)).count()
        })
        .collect();
    let mean_wire = on_wire.iter().sum::<usize>() as f64 / on_wire.len().max(1) as f64;
    let protocols: std::collections::BTreeMap<String, usize> = before.iter().fold(Default::default(), |mut m, e| {
        *m.entry(format!("{} {}", e[0].as_str().unwrap_or(""), e[2].as_str().unwrap_or(""))).or_insert(0) += 1;
        m
    });
    println!(
        "run {n}: complete at {complete:.1} s ({:.0} s from opening), marks {marks}; {} fetches before it, {} of the data's: each took {:.0}/{:.0}/{:.0} ms (median, 90th, most), {mean_wire:.1} on the wire on the mean; {protocols:?}",
        opened.elapsed().as_secs_f64(),
        before.len(),
        data.len(),
        1000.0 * q(0.5),
        1000.0 * q(0.9),
        1000.0 * q(1.0)
    );
    Ok(json!({"run": n, "marks": marks, "entries": before, "on_wire": on_wire, "protocols": protocols}))
}

#[test]
fn live_start() -> io::Result<()> {
    // Twice: the first may find the edge's cache cold, the second not.
    let rows = vec![run(1)?, run(2)?];
    let out = Path::new(&std::env::var("TEST_UNDECLARED_OUTPUTS_DIR").expect("run by bazel")).join("live-start.json");
    std::fs::write(out, serde_json::to_vec(&rows)?)?;
    Ok(())
}
