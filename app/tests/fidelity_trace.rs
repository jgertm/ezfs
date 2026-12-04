//! Traces of the page's fidelity (`render::scale`, README "Render
//! scale") on the bench worker's RTX 3060, alone (`--config=bench`), at
//! the user's canvas, 3024 by 1724: a clear, an urban and a cloudy view,
//! each held still in a live flight, with the GPU as it is and as one
//! 3.5 times slower (`fidelity=slow:3.5`, the user's M1 Pro by the
//! scoreboard): the level and the medians the controller judged it by,
//! every quarter second for 30 s. And for each view the GPU's time by
//! pass at each rung of the ladder at full size, and at a scale of a
//! half scaled up by the spline and bilinearly. Kept as `trace-*.json`
//! and `rungs-*.json` with the test's outputs; manual: a timing, which
//! nothing is built from.

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const WIDTH: u32 = 3024;
const HEIGHT: u32 = 1724;

/// The views, as the gallery has them (gallery/BUILD.bazel): bay-noon,
/// downtown-low, south-bay-cumulus.
const VIEWS: [(&str, &str); 3] = [
    ("clear", "lat=37.6&lon=-122.3&agl=1500&heading=180&camera=cockpit&date=2026-06-21&time=20:08"),
    ("urban", "camera=chase&aircraft=pc21&lat=37.7974&lon=-122.3609&agl=225&heading=285&date=2026-04-20&time=19:00"),
    ("cloudy", "lat=37.47&lon=-122.16&agl=3050&heading=70&pitch=-14&camera=cockpit&wind=300,10&clouds=BKN040CU/090&date=2026-04-20&time=17:30"),
];

/// The rungs of `render::scale::LADDER` as settings of the address, and
/// the two upscales.
const SETTINGS: [(&str, &str); 6] = [
    ("full", "scale=off"),
    ("onesample8", "scale=off&buildings=onesample:8"),
    ("detail0.7", "scale=off&detail=0.7"),
    ("detail0.5", "scale=off&detail=0.5"),
    ("half-bilinear", "scale=0.5"),
    ("half-spline", "scale=0.5&upscale=spline"),
];

fn out(name: &str, value: &Value) -> io::Result<()> {
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&dir).join(name), serde_json::to_string_pretty(value)?)?;
    }
    Ok(())
}

fn open(query: &str) -> io::Result<(gallery::Server, browser::Chrome)> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let (mut chrome, gpu) = gallery::launch(WIDTH, HEIGHT, browser::Renderer::of_test()?)?;
    println!("{} ({})", gpu.device, gpu.driver);
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    Ok((server, chrome))
}

fn trace(name: &str, slow: f64) -> io::Result<()> {
    let (view, place) = VIEWS.iter().find(|v| v.0 == name).expect("a view");
    let (_server, mut chrome) = open(&format!("paused&{place}&fidelity=slow:{slow}"))?;
    let began = Instant::now();
    let mut samples = Vec::new();
    while began.elapsed() < Duration::from_secs(30) {
        let f = chrome.evaluate("document.body.dataset.fidelity ?? 'null'")?;
        let f: Value = serde_json::from_str(f.as_str().unwrap_or("null")).map_err(io::Error::other)?;
        let fps = chrome.evaluate("document.getElementById('fps').textContent")?;
        samples.push(json!({"at": began.elapsed().as_secs_f64(), "fps": fps, "fidelity": f}));
        std::thread::sleep(Duration::from_millis(250));
    }
    let last = samples.last().cloned().unwrap_or(Value::Null);
    println!("{view} at {slow}x: {last}");
    out(&format!("trace-{view}-{slow}.json"), &json!({"view": view, "slow": slow, "width": WIDTH, "height": HEIGHT, "samples": samples}))
}

fn rungs(name: &str) -> io::Result<()> {
    let (view, place) = VIEWS.iter().find(|v| v.0 == name).expect("a view");
    let (_server, mut chrome) = open(&format!("paused&telemetry&{place}&scale=off"))?;
    let mut measured = Vec::new();
    for (setting, query) in SETTINGS {
        chrome.evaluate(&format!("window.flightsimScene('?paused&telemetry&{place}&{query}')"))?;
        chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
        std::thread::sleep(Duration::from_millis(1500));
        chrome.evaluate("window.flightsimTelemetry()")?;
        std::thread::sleep(Duration::from_secs(4));
        let record = chrome.evaluate("window.flightsimTelemetry()")?;
        let record: Value = serde_json::from_str(record.as_str().unwrap_or("null")).map_err(io::Error::other)?;
        println!("{view} {setting}: {}", record["record"]);
        measured.push(json!({"setting": setting, "query": query, "record": record["record"]}));
    }
    out(&format!("rungs-{view}.json"), &json!({"view": view, "width": WIDTH, "height": HEIGHT, "settings": measured}))
}

#[test]
fn clear() -> io::Result<()> {
    trace("clear", 1.0)
}
#[test]
fn clear_slow() -> io::Result<()> {
    trace("clear", 3.5)
}
#[test]
fn urban() -> io::Result<()> {
    trace("urban", 1.0)
}
#[test]
fn urban_slow() -> io::Result<()> {
    trace("urban", 3.5)
}
#[test]
fn cloudy() -> io::Result<()> {
    trace("cloudy", 1.0)
}
#[test]
fn cloudy_slow() -> io::Result<()> {
    trace("cloudy", 3.5)
}
#[test]
fn rungs_clear() -> io::Result<()> {
    rungs("clear")
}
#[test]
fn rungs_urban() -> io::Result<()> {
    rungs("urban")
}
#[test]
fn rungs_cloudy() -> io::Result<()> {
    rungs("cloudy")
}
