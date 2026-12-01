//! What the waves cost open water, counted where the page draws it
//! (`water=counts`, water.wgsl's `WATER_COUNTS`): for every 32nd pixel
//! each way of the user's canvas in the board's views, the bands read,
//! the tiles' reads they make, and the bands read that hold under 1% of
//! the sea's slope variance. `manual`: a count to read, nothing built
//! from it.

use std::collections::BTreeMap;
use std::path::Path;
use std::{env, io};

use browser::Chrome;
use serde_json::Value;

const VIEWS: [(&str, &str); 2] = [
    ("ksfo-final", "camera=chase&aircraft=pc21&lat=37.611&lon=-122.351&agl=36&heading=298&date=2026-04-20&time=19:00"),
    ("downtown-low", "camera=chase&aircraft=pc21&lat=37.7974&lon=-122.3609&agl=225&heading=285&date=2026-04-20&time=19:00"),
];

#[test]
fn count() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let (w, h) = (3024u32, 1724u32);
    let chrome = &mut Chrome::launch(w, h, browser::Renderer::of_test()?)?;
    let points: Vec<String> = (0..h / 32).flat_map(|y| (0..w / 32).map(move |x| format!("{},{}", 16 + 32 * x, 16 + 32 * y))).collect();
    for (name, query, which) in VIEWS.iter().flat_map(|&(n, q)| [(n, q, "counts"), (n, q, "counts2")]) {
        let search = format!("?paused&bare&still&hide-aircraft&water={which}&pixels={w}x{h}&{query}&probe={}", points.join(";"));
        let loaded = chrome.evaluate(&format!("location.port === '{}' && typeof window.flightsimScene === 'function'", server.port))?;
        if loaded.as_bool() == Some(true) {
            chrome.evaluate(&format!("window.flightsimScene({search:?})"))?;
        } else {
            chrome.open(&format!("http://localhost:{}/{search}", server.port))?;
        }
        let reading = chrome.wait_for("document.body?.dataset.probe ?? false", chrome.patience())?;
        let reading: Value = serde_json::from_str(reading.as_str().expect("JSON")).expect("the probe's JSON");
        let (mut bands, mut reads): (BTreeMap<i64, usize>, BTreeMap<i64, usize>) = (BTreeMap::new(), BTreeMap::new());
        let (mut water, mut all, mut sum_reads) = (0, 0, 0.0);
        for p in reading["points"].as_array().expect("points") {
            all += 1;
            let rgb: Vec<f64> = p["rgb"].as_array().expect("rgb").iter().map(|v| v.as_f64().unwrap()).collect();
            if !(7700.0..7800.0).contains(&rgb[2]) {
                continue;
            }
            water += 1;
            // Pixels the edges' pass mixed with land are not whole counts.
            if (rgb[0] - rgb[0].round()).abs() > 0.1 || (rgb[1] - rgb[1].round()).abs() > 0.1 || rgb[0] > 64.0 || rgb[1] > 512.0 {
                continue;
            }
            *bands.entry(rgb[0].round() as i64).or_insert(0) += 1;
            *reads.entry(rgb[1].round() as i64).or_insert(0) += 1;
            sum_reads += rgb[1];
        }
        if which == "counts" {
            println!("{name}: {water} of {all} probed pixels open water; tiles' reads {:.1} a pixel on the mean", sum_reads / water.max(1) as f64);
            println!("  bands read: {bands:?}");
            println!("  tiles' reads: {reads:?}");
        } else {
            println!("{name}: bands read holding under 1% of the slope variance: {bands:?}");
            println!("  bands read at under half their weight, fading by the footprint: {reads:?}");
        }
    }
    Ok(())
}
