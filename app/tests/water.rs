//! The sea as the page draws it, against the sea's optics in
//! render/src/water.rs.
//!
//! Over the open Pacific on a spring morning, 3 m up, looking west away
//! from the sun, from the pilot's eye with the aircraft not drawn
//! (`hide-aircraft`): since the C172's eye moved to the left seat
//! (687ae284) its panel and cowling stand over the right half of the
//! water probed. The page is loaded with `?probe` (app/src/measure.rs) and
//! reads, down one column of the picture, the sky above the horizon and
//! the water below it. The water at each angle must be the sky that its
//! waves mirror, worked out here by brute force over the slopes of the
//! sea from the drawn sky with `render::water::mirror` (the Fresnel
//! equations, the slopes Bréon and Henriot measured, Smith's masking),
//! plus light from below the surface that is the same at every angle but
//! for what the surface lets through. That light is taken from the
//! steepest water probed. Held within 7%: the shader's few facets
//! mirror the sky to within a few percent of the integral.
//!
//! Twice: in a calm, where nothing is drawn as waves and each pixel is
//! the statistics, held within 7% pixel by pixel; and in 20 kt, where
//! every pixel shows actual waves (render/src/waves.rs) and their mean
//! over 32 columns at six places a few kilometres apart is held to the
//! statistics within `BELOW` under them and `ABOVE` over them. Drawn
//! waves shade darker than the statistics low over the horizon and
//! brighter looking down: by -24% at 3° below it, -13% at 6° and +5% at
//! 20° over a patch in the crate (`waves`'s
//! `a_patch_of_drawn_waves_shades_as_the_statistics_do` at those angles,
//! 2026-11-29; the plane waves summed before the tiles, -22%, -10% and
//! +8%), which README's World lists. The rows here come to 0.83 to 1.03
//! of the statistics (2026-12-07); six places leave the long waves'
//! slopes a sample of six, and the mean of a row moves by up to 8%
//! between six places and 24. The sky the camera sees, 3 m up, stands
//! for the sky the water sees; and so low, the water probed is within a
//! few hundred metres, where the haze in front of it, looked up at each
//! fragment, changes it by under 3%.

use std::path::Path;
use std::{env, io};

use browser::Chrome;
use render::water;
use serde_json::Value;

/// How far the mean of the drawn waves may be under the statistics' and
/// over them: under by the -24% the crate finds at 3° below the horizon,
/// over by 15%. See the module's comment, and `waves::tests` for why it
/// is not exact.
const BELOW: f64 = 0.25;
const ABOVE: f64 = 0.15;

struct Point {
    direction: [f64; 3],
    luminance: f64,
}

fn vector(value: &Value) -> [f64; 3] {
    let v: Vec<f64> = value.as_array().expect("an array").iter().map(|x| x.as_f64().expect("a number")).collect();
    [v[0], v[1], v[2]]
}

fn probe(chrome: &mut Chrome, port: u16, size: (u32, u32), query: &str) -> io::Result<Vec<Point>> {
    // The first scene loads the page; each one after it is set in the
    // page that is loaded (`window.ezfsScene`, app/src/lib.rs),
    // which keeps the wasm, the renderer and the sea's tiles: two
    // seconds, not six.
    let search = format!("?paused&bare&still&pixels={}x{}&{query}", size.0, size.1);
    let loaded = chrome.evaluate(&format!("location.port === '{port}' && typeof window.ezfsScene === 'function'"))?;
    if loaded.as_bool() == Some(true) {
        chrome.evaluate(&format!("window.ezfsScene({search:?})"))?;
    } else {
        chrome.open(&format!("http://localhost:{port}/{search}"))?;
    }
    let reading = chrome.wait_for("document.body?.dataset.probe ?? false", chrome.patience())?;
    let reading: Value = serde_json::from_str(reading.as_str().expect("JSON")).expect("the probe's JSON");
    Ok(reading["points"]
        .as_array()
        .expect("points")
        .iter()
        .map(|p| Point {
            direction: vector(&p["direction"]),
            luminance: p["luminance"].as_f64().expect("a luminance"),
        })
        .collect())
}

fn elevation(d: [f64; 3]) -> f64 {
    d[2].clamp(-1.0, 1.0).asin()
}

/// The water at a few depressions against the sky above it, in a wind
/// blowing from `from` degrees at `knots`: down each of `columns` of the
/// picture, at each of `places` (longitudes on the open Pacific). Each
/// water pixel's expected luminance is the sky above it in its own
/// column mirrored by the slopes, by brute force; the drawn and the
/// expected are averaged over the columns and places and held within
/// `tolerance`, under and over. In a calm nothing is drawn as waves and one column is
/// enough; in wind the pixels show actual waves, each brighter or darker
/// than the statistics, which hold for their mean.
fn holds(chrome: &mut Chrome, port: u16, wind: (f64, f64), places: &[f64], columns: &[u32], tolerance: (f64, f64)) -> io::Result<()> {
    let size = (640, 360);
    // Sky every 3 pixels from the top down to the horizon, then the
    // water at a few rows below it.
    let sky_rows: Vec<u32> = (0..size.1 / 2).step_by(3).collect();
    let water_rows = [184u32, 188, 196, 212, 240, 300, 355];
    let n = water::index();
    let (speed, towards) = (wind.1 * 1852.0 / 3600.0, (wind.0 + 180.0f64).to_radians());
    let slopes = water::slopes(speed);
    // The slopes' frame: x the way the wind blows; a calm's is north
    // (water::wind).
    let along = if speed > 0.0 { [towards.sin(), towards.cos()] } else { [0.0, 1.0] };
    let frame = |d: [f64; 3]| [d[0] * along[0] + d[1] * along[1], -d[0] * along[1] + d[1] * along[0], d[2]];
    let t = |d: [f64; 3]| 1.0 - water::fresnel(-d[2], n);
    // Per row: drawn, mirrored, transmitted, and the depression; summed.
    let mut sums = vec![(0.0, 0.0, 0.0, 0.0); water_rows.len()];
    for &lon in places {
        let pixels: Vec<String> = columns
            .iter()
            .flat_map(|&x| sky_rows.iter().chain(&water_rows).map(move |y| format!("{x},{y}")))
            .collect();
        let query = format!(
            "camera=cockpit&hide-aircraft&lat=37.4&lon={lon}&agl=3&heading=270&date=2026-04-20&time=17:30&wind={},{}&probe={}",
            wind.0,
            wind.1,
            pixels.join(";")
        );
        let points = probe(chrome, port, size, &query)?;
        // The picture probed, to look at: the test's undeclared outputs.
        if let Ok(out) = env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            std::fs::write(Path::new(&out).join(format!("sea-{}kt-{lon}.png", wind.1)), chrome.screenshot()?)?;
        }
        for column in points.chunks(sky_rows.len() + water_rows.len()) {
            let (sky, sea) = column.split_at(sky_rows.len());
            let mut sky: Vec<(f64, f64)> = sky.iter().filter(|p| p.direction[2] > 0.0).map(|p| (elevation(p.direction), p.luminance)).collect();
            sky.sort_by(|a, b| a.0.total_cmp(&b.0));
            let luminance_at = |e: f64| {
                let i = sky.partition_point(|p| p.0 < e);
                if i == 0 {
                    sky[0].1
                } else if i == sky.len() {
                    sky[sky.len() - 1].1
                } else {
                    let (a, b) = (sky[i - 1], sky[i]);
                    a.1 + (b.1 - a.1) * (e - a.0) / (b.0 - a.0)
                }
            };
            for (row, p) in sea.iter().enumerate() {
                let to_eye = frame([-p.direction[0], -p.direction[1], -p.direction[2]]);
                let mirrored = water::mirror_with(to_eye, &slopes, n, |r| luminance_at(r[2].asin()), 160);
                let s = &mut sums[row];
                *s = (s.0 + p.luminance, s.1 + mirrored, s.2 + t(p.direction), s.3 - elevation(p.direction).to_degrees());
            }
        }
    }
    let count = (places.len() * columns.len()) as f64;
    // The light from below, from the steepest water probed.
    let last = sums.len() - 1;
    let below = (sums[last].0 - sums[last].1) / sums[last].2;
    println!("{wind:?}: from below {:.1} cd/m² at the surface", below);
    assert!(below > 0.0, "less light from the water than its reflection of the sky");
    let mut failed = Vec::new();
    for &(drawn, mirrored, through, down) in &sums[..last] {
        let expected = (mirrored + below * through) / count;
        let (drawn, down) = (drawn / count, down / count);
        println!("  {down:.1}° down: drawn {drawn:.1}, mirrored {:.1} plus {:.1} from below, {:.3} of it", mirrored / count, below * through / count, drawn / expected);
        if !(1.0 - tolerance.0..1.0 + tolerance.1).contains(&(drawn / expected)) {
            failed.push(format!("{down:.1}° down: {drawn:.1} against {expected:.1} cd/m²"));
        }
    }
    assert!(failed.is_empty(), "{wind:?}: {failed:?}");
    Ok(())
}

#[test]
fn the_sea_mirrors_the_sky() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(640, 360, browser::Renderer::of_test()?)?;
    // A calm: the statistics alone, pixel by pixel.
    holds(chrome, server.port, (0.0, 0.0), &[-123.3], &[40], (0.07, 0.07))?;
    // 20 kt: the waves drawn, their mean, either side of the middle.
    let columns: Vec<u32> = (8..200).step_by(12).chain((448..632).step_by(12)).collect();
    holds(chrome, server.port, (270.0, 20.0), &[-123.3, -123.36, -123.42, -123.48, -123.54, -123.6], &columns, (BELOW, ABOVE))?;
    Ok(())
}
