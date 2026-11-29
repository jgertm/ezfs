//! The order the page fetches in (`app/src/gate.rs`), end to end: over
//! a city, where terrain, roads, landmarks, buildings, bridges and
//! lights all load at once, from a server that answers each file
//! `LATENCY_MS` late, as one across a LAN does, the ground reaches its
//! full detail within `TERRAIN_WITHIN` of the renderer's start, and no
//! terrain tile takes from being asked for to coming more than `FIRST`
//! of what the other kinds' longest do; and telemetry counts each kind's
//! fetches.
//!
//! Measured on the GPU worker, 2026-11-29: the ground complete 5.0 s
//! after the renderer started, no terrain tile more than 0.7 s from
//! being asked for to coming, the other kinds' longest 2.7 to 6.4 s;
//! with every kind fetching as it pleased, as before the gate, 6.3 s,
//! and a terrain tile up to 1.5 s, the others' 0.6 to 1.3. With the rest
//! of the tests running beside it, the renderer starts later and the
//! ground takes up to twice as long. How much else is still to come
//! when the ground is complete says less: since the ground is drawn
//! finer only where it shows, its last tiles are asked for after most
//! of the rest has come.

mod page;

use std::io;
use std::path::{Path, PathBuf};

use browser::Chrome;
use page::number;
use telemetry::{Body, Record};

/// How late the server answers each file, ms: a fetch over Wi-Fi to a
/// machine on the same network.
const LATENCY_MS: u64 = 40;

/// How long the ground may take to reach its full detail from the
/// renderer's start, s: what a stall of the kind the gate is for, a
/// minute and more, cannot meet.
const TERRAIN_WITHIN: f64 = 20.0;
/// The most a terrain tile may take from being asked for to coming, as
/// a share of the median of the other kinds' longest.
const FIRST: f64 = 0.5;

#[test]
fn the_ground_comes_first_and_every_kind_is_counted() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("telemetry");
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let latency = LATENCY_MS.to_string();
    let server = gallery::serve(Path::new(&server), &["--latency-ms", &latency, "--telemetry-dir", dir.to_str().expect("a path")])?;
    let chrome = &mut Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    // Over the bay at San Francisco's waterfront, looking at the city:
    // the Bay Bridge, the Ferry Building, downtown's buildings, roads.
    let query = format!("telemetry&lat=37.8162&lon=-122.372&agl=300&heading=219&camera=cockpit&{}", page::DAY);
    page::dated(&query);
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    chrome.wait_for("performance.getEntriesByName('flightsim:terrain').length > 0", chrome.patience())?;
    let mark = |name: &str| format!("performance.getEntriesByName('flightsim:{name}')[0].startTime / 1000");
    let terrain = number(chrome, &mark("terrain"))?;
    let renderer = number(chrome, &mark("renderer"))?;
    chrome.wait_for("performance.getEntriesByName('flightsim:complete').length > 0", chrome.patience())?;
    let complete = number(chrome, &mark("complete"))?;
    let before = number(chrome, "Number(document.body.dataset.othersBeforeTerrain)")?;
    // A record of a second or two more.
    chrome.evaluate("new Promise(done => setTimeout(() => done(true), 2500))")?;
    println!("the renderer started at {renderer:.1} s, the ground complete at {terrain:.1} s, everything at {complete:.1} s");

    // Each kind's fetches, all told, from the server's file.
    let mut totals: std::collections::BTreeMap<String, (u32, u32, u64)> = Default::default();
    // And the longest a file of each took from being asked for to coming.
    let mut longest: std::collections::BTreeMap<String, f64> = Default::default();
    for file in std::fs::read_dir(&dir)?.flatten() {
        if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            std::fs::copy(file.path(), Path::new(&out).join(file.file_name()))?;
        }
        for line in std::fs::read_to_string(file.path())?.lines() {
            let record = Record::from_json(line).map_err(io::Error::other)?;
            if let Body::Second(second) = record.body {
                for (kind, f) in second.fetches {
                    let t = totals.entry(kind.clone()).or_default();
                    t.0 += f.started;
                    t.1 += f.done;
                    t.2 += f.bytes;
                    let l = longest.entry(kind).or_default();
                    *l = l.max(f.longest_ms);
                }
            }
        }
    }
    println!("fetches by kind (started, come, bytes): {totals:?}");
    for kind in ["terrain", "roads", "buildings", "landmarks"] {
        assert!(totals.get(kind).is_some_and(|t| t.1 > 0), "telemetry counts no {kind} fetched: {totals:?}");
    }
    assert!(terrain - renderer < TERRAIN_WITHIN, "the ground took {:.1} s from the renderer's start to reach its full detail, more than {TERRAIN_WITHIN} s", terrain - renderer);
    let others: u32 = totals.iter().filter(|(k, _)| *k != "terrain" && *k != "start").map(|(_, t)| t.1).sum();
    println!("of the other kinds' {others} files, {before} had come when the ground was complete");
    println!("the longest from asking to coming, ms: {longest:?}");
    let mut other: Vec<f64> = longest.iter().filter(|(k, _)| *k != "terrain" && *k != "start").map(|(_, ms)| *ms).collect();
    other.sort_by(f64::total_cmp);
    let (ground, median) = (longest["terrain"], other[other.len() / 2]);
    assert!(ground < FIRST * median, "a terrain tile waited up to {ground} ms, the other kinds' longest {median} ms (their median): the ground did not come first");
    Ok(())
}
