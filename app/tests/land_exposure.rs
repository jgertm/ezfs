//! How the land's colour sits under the meter: for a few scenes of the
//! gallery, the exposure each settled at, the meter's picture and what
//! the eye adapts to (more than the picture where ISO 2720's floor
//! holds it: render/src/metering.rs), and the ground's luminance at a
//! grid of points of the picture's lower part, as it was exposed.
//! Printed, not held: run by hand to compare two builds. README, "The
//! land's colour".

use std::path::Path;
use std::{env, io};

use browser::Chrome;
use serde_json::Value;

const SIZE: (u32, u32) = (1280, 720);

/// The gallery's scenes, as gallery/defs.bzl writes their queries.
const SCENES: &[(&str, &str)] = &[
    ("user-4", "camera=chase&lat=37.4831&lon=-122.1581&agl=431&heading=300&date=2026-11-29&time=15:59&aircraft=pc21"),
    ("mount-diablo", "camera=cockpit&lat=37.8&lon=-122.02&agl=900&heading=62&date=2026-04-20&time=17:30"),
    ("santa-cruz-mountains", "camera=chase&lat=37.33&lon=-122.2&agl=300&heading=300&date=2026-04-20&time=17:30"),
];

/// The tone curve's middle grey, exposed: `KEY` in render/src/metering.rs.
const KEY: f64 = 0.26;

#[test]
fn print_the_exposure_over_the_land() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(SIZE.0, SIZE.1, browser::Renderer::of_test()?)?;
    let points: Vec<String> = (0..12).flat_map(|i| (0..5).map(move |j| format!("{},{}", 40 + i * 100, 470 + j * 50))).collect();
    for (name, scene) in SCENES {
        let search = format!("?paused&bare&still&hide-aircraft&pixels={}x{}&{scene}&probe={}", SIZE.0, SIZE.1, points.join(";"));
        chrome.open(&format!("http://localhost:{}/{search}", server.port))?;
        let reading = chrome.wait_for("document.body?.dataset.probe ?? false", chrome.patience())?;
        let exposure = chrome.evaluate("document.body.dataset.exposure")?;
        let reading: Value = serde_json::from_str(reading.as_str().expect("JSON")).expect("the probe's JSON");
        let ev = reading["ev100"].as_f64().expect("an exposure");
        let scale = 1.0 / (1.2 * ev.exp2());
        let mut lum: Vec<f64> = reading["points"].as_array().expect("points").iter().map(|p| p["luminance"].as_f64().expect("a luminance")).collect();
        lum.sort_by(f64::total_cmp);
        let median = lum[lum.len() / 2];
        println!("{name}: EV {ev:.3}; meter {exposure}");
        println!("  ground's luminance, median of {} points: {median:.1} cd/m², exposed {:.3} ({:+.2} EV from middle grey)", lum.len(), median * scale, (median * scale / KEY).log2());
    }
    Ok(())
}
