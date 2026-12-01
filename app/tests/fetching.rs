//! The order the page fetches in (`app/src/gate.rs`), end to end: over
//! a city, where terrain, roads, landmarks, buildings, bridges and
//! lights all load at once, from a server that answers each file
//! `LATENCY_MS` late, as one across a LAN does, the ground reaches its
//! full detail within `TERRAIN_FRAMES` of the page's frames from the
//! renderer's start, and a
//! terrain tile takes from being asked for to coming no more than
//! `FIRST` of what the other kinds' files do, on the mean; and telemetry
//! counts each kind's fetches.
//!
//! Measured on the GPU worker, 2026-11-30: the ground complete 4.9 s
//! after the renderer started, a terrain tile 342 ms on the mean from
//! being asked for to coming, the other kinds' files 2,395; with every
//! kind fetching as it pleased, as before the gate, 5.9 s, and 422 ms
//! against 438. The longest of each, which the test held to before,
//! was one tile's luck on a worker loaded with other tests. With the rest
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

/// How many of the page's frames the ground may take to reach its full
/// detail from the renderer's start. Alone on the GPU worker it took 157
/// (5.4 s, the page drawing 29 a second, 2026-12-01): 600 is 20 s at
/// that rate, and a stall of the kind the gate is for, a minute and
/// more, cannot meet it at 10 frames a second or more. Counted in
/// frames, not seconds, so that the worker's load cannot move it: a
/// loaded GPU draws fewer frames in the same time, never more. As
/// seconds it failed at 22.0 s against 20 with nine processes on the
/// worker's GPU (2026-12-01).
const TERRAIN_FRAMES: f64 = 600.0;

/// Counts the frames the browser calls for, and notes the count when
/// the page marks its renderer's start and its ground complete.
const FRAMES: &str = "window.flightsimFrames = { n: 0, at: {} };
    (function count() { flightsimFrames.n++; requestAnimationFrame(count); })();
    new PerformanceObserver(list => { for (const e of list.getEntries()) flightsimFrames.at[e.name] = flightsimFrames.n; })
        .observe({ entryTypes: ['mark'] });";
/// The most a terrain tile may take from being asked for to coming on
/// the mean, as a share of the other kinds' files' mean.
const FIRST: f64 = 0.5;

#[test]
fn the_ground_comes_first_and_every_kind_is_counted() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("telemetry");
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let latency = LATENCY_MS.to_string();
    let server = gallery::serve(Path::new(&server), &["--latency-ms", &latency, "--telemetry-dir", dir.to_str().expect("a path")])?;
    let chrome = &mut Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    chrome.before_every_page(FRAMES)?;
    // Over the bay at San Francisco's waterfront, looking at the city:
    // the Bay Bridge, the Ferry Building, downtown's buildings, roads.
    let query = format!("telemetry&lat=37.8162&lon=-122.372&agl=300&heading=219&camera=cockpit&{}&{}", page::SCALE, page::DAY);
    page::fixed(&query);
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    chrome.wait_for("performance.getEntriesByName('flightsim:terrain').length > 0", chrome.patience())?;
    let mark = |name: &str| format!("performance.getEntriesByName('flightsim:{name}')[0].startTime / 1000");
    let terrain = number(chrome, &mark("terrain"))?;
    let renderer = number(chrome, &mark("renderer"))?;
    chrome.wait_for("performance.getEntriesByName('flightsim:complete').length > 0", chrome.patience())?;
    let complete = number(chrome, &mark("complete"))?;
    let before = number(chrome, "Number(document.body.dataset.othersBeforeTerrain)")?;
    let frames = number(chrome, "flightsimFrames.at['flightsim:terrain'] - flightsimFrames.at['flightsim:renderer']")?;
    // A record of a second or two more.
    chrome.evaluate("new Promise(done => setTimeout(() => done(true), 2500))")?;
    println!("the renderer started at {renderer:.1} s, the ground complete at {terrain:.1} s ({frames:.0} frames on), everything at {complete:.1} s");

    // Each kind's fetches, all told, from the server's file.
    let mut totals: std::collections::BTreeMap<String, (u32, u32, u64)> = Default::default();
    // And the longest a file of each took from being asked for to
    // coming, and the sum of their times.
    let mut longest: std::collections::BTreeMap<String, f64> = Default::default();
    let mut waited: std::collections::BTreeMap<String, f64> = Default::default();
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
                    *waited.entry(kind.clone()).or_default() += f.total_ms;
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
    assert!(
        frames.is_finite() && frames < TERRAIN_FRAMES,
        "the ground took {frames:.0} frames ({:.1} s) from the renderer's start to reach its full detail, more than {TERRAIN_FRAMES}",
        terrain - renderer
    );
    let others: u32 = totals.iter().filter(|(k, _)| *k != "terrain" && *k != "start").map(|(_, t)| t.1).sum();
    println!("of the other kinds' {others} files, {before} had come when the ground was complete");
    println!("the longest from asking to coming, ms: {longest:?}");
    // The mean, which a stall of the whole page lengthens for every kind
    // alike, where the longest is one tile's luck.
    let mean = |kind: &str| waited[kind] / totals[kind].1.max(1) as f64;
    let others_mean: f64 = waited.iter().filter(|(k, _)| *k != "terrain" && *k != "start").map(|(_, ms)| ms).sum::<f64>() / others.max(1) as f64;
    println!("the mean from asking to coming, ms: terrain {:.0}, the other kinds {:.0}", mean("terrain"), others_mean);
    assert!(mean("terrain") < FIRST * others_mean, "a terrain tile took {:.0} ms on the mean from being asked for to coming, the other kinds' files {:.0}: the ground did not come first", mean("terrain"), others_mean);
    Ok(())
}
