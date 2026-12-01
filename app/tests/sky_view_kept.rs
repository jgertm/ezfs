//! The sky-view table kept as far as its rule lets it (render/src/
//! sky_view.rs), on the GPU: the sky drawn from a table made for one
//! height and time, against the one made for the farthest height and
//! time the rule keeps that table for, at the same pixels, so looking
//! in the same directions. Where the rule keeps the first table, that is
//! what is drawn instead of the second, so the two may differ by no more
//! than the rule's tolerance. The rule's thresholds are worked out on
//! the CPU (//render:sky_view_reuse_test); this holds the renderer's own
//! table, its 32 steps and its 16-bit floats, to them.
//!
//! Over the Pacific west of San Francisco on 2026 April 20, the sun in
//! the east at 4, 11 and 31 degrees, from 300 m and 12 km,
//! looking towards the sun and away from it, every pixel of the sky
//! above the horizon but those within two degrees of the sun.

use std::path::Path;
use std::{env, io};

use browser::Chrome;
use serde_json::Value;

/// The undulation of the geoid there, m, rounded down: the sphere the
/// sky is drawn on fits the ellipsoid, sea level is below it, and the
/// rule takes the height above the sphere.
const UNDULATION: f64 = -40.0;

/// The fastest the sun's elevation changes anywhere, degrees a second:
/// 360 degrees a day.
const SUN_RATE: f64 = 360.0 / 86_400.0;

struct Probe {
    sun_elevation: f64,
    sun: [f64; 3],
    points: Vec<([f64; 3], f64)>,
}

fn vector(value: &Value) -> [f64; 3] {
    let v: Vec<f64> = value.as_array().expect("an array").iter().map(|x| x.as_f64().expect("a number")).collect();
    [v[0], v[1], v[2]]
}

fn probe(chrome: &mut Chrome, port: u16, query: &str) -> io::Result<Probe> {
    let search = format!("?paused&bare&still&hide-aircraft&pixels=320x180&{query}");
    let loaded = chrome.evaluate(&format!("location.port === '{port}' && typeof window.flightsimScene === 'function'"))?;
    if loaded.as_bool() == Some(true) {
        chrome.evaluate(&format!("window.flightsimScene({search:?})"))?;
    } else {
        chrome.open(&format!("http://localhost:{port}/{search}"))?;
    }
    let reading = chrome.wait_for("document.body?.dataset.probe ?? false", chrome.patience())?;
    let reading: Value = serde_json::from_str(reading.as_str().expect("JSON")).expect("the probe's JSON");
    let sun = vector(&reading["sun"]);
    Ok(Probe {
        sun_elevation: sun[2].clamp(-1.0, 1.0).asin().to_degrees(),
        sun,
        points: reading["points"]
            .as_array()
            .expect("points")
            .iter()
            .map(|p| (vector(&p["direction"]), p["luminance"].as_f64().expect("a luminance")))
            .collect(),
    })
}

#[test]
fn a_kept_sky_view_is_within_its_tolerance() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(320, 180, browser::Renderer::of_test()?)?;
    // Every eighth pixel of the picture, every eighth row.
    let points = (0..22).flat_map(|y| (0..40).map(move |x| format!("{},{}", 4 + 8 * x, 4 + 8 * y))).collect::<Vec<_>>().join(";");
    let mut worst = (0.0f64, String::new());
    // 13:55, 14:30 and 16:15 UTC: the sun some 4, 11 and 31 degrees up
    // in the east.
    for (time, seconds) in [("13:55", 13 * 3600 + 55 * 60), ("14:30", 14 * 3600 + 30 * 60), ("16:15", 16 * 3600 + 15 * 60)] {
        for agl in [300.0, 12000.0] {
            for heading in [100, 280] {
                let place = format!("camera=cockpit&lat=37.4&lon=-123.3&date=2026-04-20&heading={heading}&pitch=15&probe={points}");
                let made = probe(chrome, server.port, &format!("{place}&agl={agl}&time={time}"))?;
                assert!(made.sun_elevation >= render::sky_view::DAY_ELEVATION, "the sun {:.2} degrees up", made.sun_elevation);
                // As far as the rule keeps the table: the camera higher,
                // and the sun later.
                let h = agl + UNDULATION;
                let higher = render::sky_view::kept_heights(h, 6_371_000.0)[1] - h;
                let later = (render::sky_view::sun_turn(made.sun_elevation) / SUN_RATE).floor() as u32;
                let t = seconds + later;
                let now = probe(chrome, server.port, &format!("{place}&agl={}&time={:02}:{:02}:{:02}", agl + higher, t / 3600, t / 60 % 60, t % 60))?;
                assert!((now.sun_elevation - made.sun_elevation).abs() <= render::sky_view::sun_turn(made.sun_elevation));
                for ((d, a), (d2, b)) in made.points.iter().zip(&now.points) {
                    let up = d[2].asin().to_degrees();
                    let from_sun = (d[0] * made.sun[0] + d[1] * made.sun[1] + d[2] * made.sun[2]).clamp(-1.0, 1.0).acos().to_degrees();
                    // The sky alone: not the sea, not the sun's disc.
                    if up < 0.5 || from_sun < 2.0 {
                        continue;
                    }
                    assert!((d[0] - d2[0]).abs() + (d[1] - d2[1]).abs() + (d[2] - d2[2]).abs() < 1e-4, "the same direction");
                    let change = (a / b - 1.0).abs();
                    if change > worst.0 {
                        worst = (change, format!("{time}, {agl} m, heading {heading}: {up:.1} degrees up, {from_sun:.1} from the sun, {a:.4e} against {b:.4e} cd/m², {higher:.2} m higher, {later} s later"));
                    }
                }
                println!("{time}, {agl} m, heading {heading}: the sun {:.2} degrees up; the most so far {:.3}%", made.sun_elevation, 100.0 * worst.0);
            }
        }
    }
    println!("the most: {:.3}%, {}", 100.0 * worst.0, worst.1);
    assert!(worst.0 <= render::sky_view::TOLERANCE, "{:.3}%: {}", 100.0 * worst.0, worst.1);
    Ok(())
}
