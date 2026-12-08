//! The distant scene's light in a world direction does not depend on
//! where the camera looks: the same place, the same time, drawn pitched
//! and banked, every pixel read (`probe`) and gathered by the direction
//! it looks in, in bins of `AZIMUTH` by `ELEVATION` degrees. Each bin's
//! mean luminance under an attitude, over the level view's, is a ratio.
//! A row of bins at one elevation is held to the level view: the median
//! of its ratios within `TOLERANCE` of 1.
//!
//! The fault it guards against is a quantity of the drawn picture held
//! in screen space at a coarse resolution: bands of light and dark over
//! distant hills that moved with the view. The haze volume had rows
//! across the picture (render/shaders/aerial_perspective.wgsl), each
//! ray stopped by the sea-level sphere. The bands lay along the
//! horizon, so a row's median finds them; a silhouette's edge or fine
//! detail changes single bins, which the median passes over. A headless
//! test cannot check it: it is in the pixels the GPU draws.
//!
//! Over the Bay east of San Francisco airport, 300 m up, looking south
//! west at the Santa Cruz Mountains and north east at Mount Diablo.

use crate::page;

use std::collections::BTreeMap;
use std::path::Path;
use std::{env, io};

use browser::Chrome;
use serde_json::Value;

/// The size of a bin of directions, degrees: at least one and a half
/// pixels high and four across at `SIZE`, small against the pattern.
pub const AZIMUTH: f64 = 1.0;
pub const ELEVATION: f64 = 0.4;

/// The canvas, pixels.
pub const SIZE: (u32, u32) = (480, 270);

/// The fewest pixels a bin needs under both attitudes to be compared.
const FEWEST: usize = 4;

/// The fewest bins a row needs to be held to the tolerance.
const ROW: usize = 8;

/// How far the median ratio of a row may stray from 1: 2 %. A bin's
/// pixels are not the same pixels under two attitudes, and the terrain's
/// detail falls differently among them: rows drawn with the fix stray
/// by up to 1.2 %, and with the fault by up to 7.3 % (2026-12-07).
const TOLERANCE: f64 = 0.02;

/// Bins `(azimuth, elevation)` of the drawn picture, and their pixels'
/// luminances.
pub type Bins = BTreeMap<(i64, i64), Vec<f64>>;

pub fn probe(chrome: &mut Chrome, port: u16, query: &str) -> io::Result<Bins> {
    let points = (0..SIZE.1).flat_map(|y| (0..SIZE.0).map(move |x| format!("{x},{y}"))).collect::<Vec<_>>().join(";");
    let search = format!("?paused&bare&still&hide-aircraft&{}&pixels={}x{}&probe={points}&{query}", page::SCALE, SIZE.0, SIZE.1);
    page::fixed(&search);
    let loaded = chrome.evaluate(&format!("location.port === '{port}' && typeof window.ezfsScene === 'function'"))?;
    if loaded.as_bool() != Some(true) {
        // Opened without the pixels: an address that lists them all is
        // longer than the browser opens.
        chrome.open(&format!("http://localhost:{port}/?paused&bare&still&hide-aircraft&{}&pixels={}x{}&{query}", page::SCALE, SIZE.0, SIZE.1))?;
        chrome.wait_for("typeof window.ezfsScene === 'function'", chrome.patience())?;
    }
    // The last scene's reading goes first: a new scene does not clear it
    // at once, and the wait below would take it.
    chrome.evaluate(&format!("delete document.body.dataset.probe; window.ezfsScene({search:?}); true"))?;
    chrome.wait_for("document.body?.dataset.probe ? true : false", chrome.patience())?;
    // East, north, up and luminance, taken a part at a time: the
    // reading whole is larger than the browser hands over at once.
    chrome.evaluate("window.probed = JSON.parse(document.body.dataset.probe).points.map(p => [...p.direction, p.luminance]); true")?;
    let mut reading = Vec::new();
    loop {
        let part = chrome.evaluate("probed.splice(0, 20000)")?;
        let part = part.as_array().expect("points");
        if part.is_empty() {
            break;
        }
        reading.extend(part.iter().cloned());
    }
    let mut bins = Bins::new();
    for p in &reading {
        let v: Vec<f64> = p.as_array().expect("a point").iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect();
        let azimuth = v[0].atan2(v[1]).to_degrees().rem_euclid(360.0);
        let elevation = v[2].clamp(-1.0, 1.0).asin().to_degrees();
        let key = ((azimuth / AZIMUTH).floor() as i64, (elevation / ELEVATION).floor() as i64);
        bins.entry(key).or_default().push(v[3]);
    }
    if let Ok(out) = env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        let name = query.replace(['&', '='], "_").replace([',', ':', '.'], "-");
        std::fs::write(Path::new(&out).join(format!("{name}.png")), chrome.screenshot()?)?;
    }
    Ok(bins)
}

pub fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

/// The share of a bin's luminance its pixels spread over, max less min
/// over the mean: large where an edge or fine detail crosses it.
fn spread(values: &[f64]) -> f64 {
    let (lo, hi) = values.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    (hi - lo) / mean(values).max(1e-9)
}

#[test]
fn the_distant_scene_is_the_same_whatever_the_attitude() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(SIZE.0, SIZE.1, browser::Renderer::of_test()?)?;
    let mut table = String::from("view,attitude,azimuth,elevation,level,attitude_mean,ratio,pixels\n");
    let mut worst = (0.0f64, String::new());
    for (view, heading) in [("santa-cruz", 225), ("diablo", 60)] {
        let place = format!("camera=cockpit&lat=37.62&lon=-122.30&agl=300&heading={heading}&{}", page::DAY);
        let level = probe(chrome, server.port, &format!("{place}&pitch=0&bank=0"))?;
        for (pitch, bank) in [(4.0, 0.0), (-4.0, 0.0), (0.0, 20.0), (2.0, -25.0)] {
            let attitude = format!("pitch {pitch} bank {bank}");
            let turned = probe(chrome, server.port, &format!("{place}&pitch={pitch}&bank={bank}"))?;
            let mut rows: BTreeMap<i64, Vec<f64>> = BTreeMap::new();
            for (key, a) in &level {
                let Some(b) = turned.get(key) else { continue };
                if a.len() < FEWEST || b.len() < FEWEST || spread(a) > 0.5 {
                    continue;
                }
                let (az, el) = (key.0 as f64 * AZIMUTH, key.1 as f64 * ELEVATION);
                let ratio = mean(b) / mean(a);
                table += &format!("{view},{attitude},{az},{el},{},{},{ratio},{}\n", mean(a), mean(b), a.len().min(b.len()));
                rows.entry(key.1).or_default().push(ratio);
            }
            let mut held = 0;
            for (row, mut ratios) in rows {
                if ratios.len() < ROW {
                    continue;
                }
                ratios.sort_by(f64::total_cmp);
                let median = ratios[ratios.len() / 2];
                held += 1;
                if (median - 1.0).abs() > worst.0 {
                    worst = ((median - 1.0).abs(), format!("{view}, {attitude}: {:.1} degrees up, {} bins, median ratio {median:.4}", row as f64 * ELEVATION, ratios.len()));
                }
            }
            println!("{view}, {attitude}: {held} rows; the most so far {:.2}%", 100.0 * worst.0);
            assert!(held > 40, "{view}, {attitude}: only {held} rows compared");
        }
    }
    println!("the most: {:.2}%, {}", 100.0 * worst.0, worst.1);
    // Every bin compared, for whoever looks into a failure: 9 MB, which
    // a test that passes does not send from the worker.
    if worst.0 > TOLERANCE
        && let Ok(out) = env::var("TEST_UNDECLARED_OUTPUTS_DIR")
    {
        std::fs::write(Path::new(&out).join("bins.csv"), &table)?;
    }
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "{problems:?}");
    assert!(worst.0 <= TOLERANCE, "{:.2}%: {}", 100.0 * worst.0, worst.1);
    Ok(())
}
