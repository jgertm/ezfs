//! Frame times of a live flight with and without the buildings' reach
//! (`render::scale`, "Reach"), on the bench worker's RTX 3060, alone
//! (`--config=bench`), at a Steam Deck's 1280 by 720: north-west from
//! Byron over Brentwood, east over San Francisco to downtown, and west
//! at 300 knots from the Altamont hills into Livermore, each
//! flown for `FLOWN` on the autopilot, one after another. For each: the display's frame
//! intervals as `requestAnimationFrame` gives them (median, 99th
//! percentile, worst, and how many over 50 ms), the fidelity's level
//! every second, and the buildings' triangles at the end. `reach=1`
//! holds the reach at today's; without it the page chooses. Kept as
//! `reach-*.json` with the test's outputs; manual: a timing, which
//! nothing is built from.

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const FLOWN: Duration = Duration::from_secs(60);

const FLIGHTS: [(&str, &str); 3] = [
    ("byron", "lat=37.8284&lon=-121.6258&agl=300&heading=330&speed=110&autopilot&aircraft=pc21&camera=cockpit&hide-aircraft&date=2026-11-29&time=20:00"),
    ("city", "lat=37.800&lon=-122.470&agl=300&heading=90&speed=110&autopilot&aircraft=pc21&camera=cockpit&hide-aircraft&date=2026-11-29&time=20:00"),
    ("livermore", "lat=37.7000&lon=-121.6300&agl=300&heading=270&speed=300&autopilot&aircraft=pc21&camera=cockpit&hide-aircraft&date=2026-11-29&time=20:00"),
];

/// Collects every frame's time from the display, ms.
const COLLECT: &str = r#"
    window.intervals = [];
    (() => {
        let last = null;
        function tick(t) {
            if (last !== null) window.intervals.push(t - last);
            last = t;
            requestAnimationFrame(tick);
        }
        requestAnimationFrame(tick);
    })();
    true
"#;

fn out(name: &str, value: &Value) -> io::Result<()> {
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&dir).join(name), serde_json::to_string_pretty(value)?)?;
    }
    Ok(())
}

/// The median, the 99th percentile and the worst of `ms`, and how many
/// are over 50.
fn spread(ms: &[f64]) -> Value {
    let mut sorted = ms.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = |q: f64| sorted.get(((sorted.len() as f64 - 1.0) * q).round() as usize).copied().unwrap_or(0.0);
    json!({"frames": sorted.len(), "median": at(0.5), "p99": at(0.99), "worst": at(1.0), "over_50": sorted.iter().filter(|&&m| m > 50.0).count()})
}

fn fly(name: &str, reach: &str) -> io::Result<()> {
    let (flight, place) = FLIGHTS.iter().find(|f| f.0 == name).expect("a flight");
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let (mut chrome, gpu) = gallery::launch(WIDTH, HEIGHT, browser::Renderer::of_test()?)?;
    println!("{} ({})", gpu.device, gpu.driver);
    let reach_setting = if reach == "chosen" { String::new() } else { format!("&reach={reach}") };
    chrome.open(&format!("http://localhost:{}/?{place}{reach_setting}", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    chrome.evaluate(COLLECT)?;
    let began = Instant::now();
    let mut levels = Vec::new();
    while began.elapsed() < FLOWN {
        std::thread::sleep(Duration::from_secs(1));
        let f = chrome.evaluate("document.body.dataset.fidelity ?? 'null'")?;
        let f: Value = serde_json::from_str(f.as_str().unwrap_or("null")).map_err(io::Error::other)?;
        levels.push(json!({"at": began.elapsed().as_secs_f64(), "scale": f["scale"], "rung": f["rung"], "rate": f["rate"], "reach": f["reach"], "most_reach": f["most_reach"], "reach_cost": f["reach_cost"], "load": f["load"], "why": f["why"]}));
    }
    let intervals = chrome.evaluate("JSON.stringify(window.intervals)")?;
    let intervals: Vec<f64> = serde_json::from_str(intervals.as_str().unwrap_or("[]")).map_err(io::Error::other)?;
    let stats = chrome.evaluate("document.body.dataset.stats ?? 'null'")?;
    let stats: Value = serde_json::from_str(stats.as_str().unwrap_or("null")).unwrap_or(Value::Null);
    let spread = spread(&intervals);
    let last = levels.last().cloned().unwrap_or(Value::Null);
    println!("{flight}, reach {reach}: {spread}; last level {last}");
    out(&format!("reach-{flight}-{reach}.json"), &json!({"flight": flight, "reach": reach, "width": WIDTH, "height": HEIGHT, "gpu": gpu.device, "spread": spread, "intervals": intervals, "levels": levels, "buildings": stats["buildings"]}))
}

/// One after another in one action, so that no flight shares the GPU
/// with another.
#[test]
fn flights() -> io::Result<()> {
    for (flight, _) in FLIGHTS {
        for reach in ["1", "chosen"] {
            fly(flight, reach)?;
        }
    }
    Ok(())
}
