//! The sea as the page draws it, against the sea's optics in
//! render/src/water.rs.
//!
//! Over the open Pacific on a spring morning, 3 m up, looking west away
//! from the sun, the page is loaded with `?probe` (app/src/measure.rs) and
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
//! Twice: in a calm, where the sea is nearly a mirror, and in 20 kt, where
//! it blurs the sky and reflects less of it near the horizon. The sky the
//! camera sees, 3 m up, stands for the sky the water sees; and so low,
//! the water probed is within a few hundred metres, where the haze in
//! front of it changes it by under 3%.

use std::path::Path;
use std::time::Duration;
use std::{env, io};

use browser::Chrome;
use render::water;
use serde_json::Value;

struct Point {
    direction: [f64; 3],
    luminance: f64,
    rgb: [f64; 3],
}

fn vector(value: &Value) -> [f64; 3] {
    let v: Vec<f64> = value.as_array().expect("an array").iter().map(|x| x.as_f64().expect("a number")).collect();
    [v[0], v[1], v[2]]
}

fn probe(chrome: &mut Chrome, port: u16, size: (u32, u32), query: &str) -> io::Result<Vec<Point>> {
    chrome.open(&format!("http://localhost:{port}/?paused&bare&still&pixels={}x{}&{query}", size.0, size.1))?;
    let reading = chrome.wait_for("document.body?.dataset.probe ?? false", Duration::from_secs(900))?;
    let reading: Value = serde_json::from_str(reading.as_str().expect("JSON")).expect("the probe's JSON");
    Ok(reading["points"]
        .as_array()
        .expect("points")
        .iter()
        .map(|p| Point {
            direction: vector(&p["direction"]),
            luminance: p["luminance"].as_f64().expect("a luminance"),
            rgb: vector(&p["rgb"]),
        })
        .collect())
}

fn elevation(d: [f64; 3]) -> f64 {
    d[2].clamp(-1.0, 1.0).asin()
}

/// The water down a column against the sky above it, in a wind blowing
/// from `from` degrees at `knots`.
fn holds(chrome: &mut Chrome, port: u16, wind: Option<(f64, f64)>) -> io::Result<()> {
    let size = (640, 360);
    let column = 40;
    // Sky every 3 pixels from the top down to the horizon, then the
    // water at a few rows below it.
    let sky_rows: Vec<u32> = (0..size.1 / 2).step_by(3).collect();
    let water_rows = [184, 188, 196, 212, 240, 300, 355];
    let pixels: Vec<String> = sky_rows.iter().chain(&water_rows).map(|y| format!("{column},{y}")).collect();
    let wind_query = wind.map_or(String::new(), |(from, kt)| format!("&wind={from},{kt}"));
    let query = format!(
        "camera=cockpit&lat=37.4&lon=-123.3&agl=3&heading=270&date=2026-04-20&time=17:30{wind_query}&probe={}",
        pixels.join(";")
    );
    let points = probe(chrome, port, size, &query)?;
    let (sky, sea) = points.split_at(sky_rows.len());
    // The sky by elevation, rising.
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

    // The slopes, in their frame: x along the wind. A calm's axes are
    // north and east (water::wind).
    let (speed, towards) = wind.map_or((0.0, 0.0f64), |(from, kt)| (kt * 1852.0 / 3600.0, (from + 180.0f64).to_radians()));
    let slopes = water::slopes(speed);
    let along = [towards.sin(), towards.cos()];
    let n = water::index();
    let frame = |d: [f64; 3]| [d[0] * along[0] + d[1] * along[1], -d[0] * along[1] + d[1] * along[0], d[2]];
    let mirrored = |p: &Point| {
        let to_eye = frame([-p.direction[0], -p.direction[1], -p.direction[2]]);
        water::mirror(to_eye, &slopes, n, |r| luminance_at(r[2].asin()))
    };

    // The light from below, from the steepest water probed.
    let steepest = sea.last().expect("water");
    let t = |p: &Point| 1.0 - water::fresnel(-p.direction[2], n);
    let below = (steepest.luminance - mirrored(steepest)) / t(steepest);
    let colour = steepest.rgb;
    println!("{wind:?}: from below {below:.1} cd/m² at the surface; the steepest water's colour {colour:?}");
    assert!(below > 0.0, "less light from the water than its reflection of the sky");
    println!("sky: {:?}", sky.iter().map(|(e, l)| (format!("{:.2}", e.to_degrees()), *l as i64)).collect::<Vec<_>>());
    let mut failed = Vec::new();
    for p in &sea[..sea.len() - 1] {
        let expected = mirrored(p) + below * t(p);
        let drawn = p.luminance;
        println!(
            "  {:.1}° down: drawn {drawn:.1}, mirrored {:.1} plus {:.1} from below, {:.3} of it",
            -elevation(p.direction).to_degrees(),
            mirrored(p),
            below * t(p),
            drawn / expected
        );
        if (drawn / expected - 1.0).abs() >= 0.07 {
            failed.push(format!("{:.1}° down: {drawn:.1} against {expected:.1} cd/m²", -elevation(p.direction).to_degrees()));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
    Ok(())
}

#[test]
fn the_sea_mirrors_the_sky() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(640, 360, browser::Renderer::of_test()?)?;
    holds(chrome, server.port, Some((270.0, 20.0)))?;
    holds(chrome, server.port, None)?;
    Ok(())
}
