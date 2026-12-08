//! A far edge's shadow has the sun's penumbra.
//!
//! The sun is a disc, not a point. A straight edge a distance d towards
//! the sun hides part of the disc from the points of a band about the
//! edge's shadow: the share hidden goes from 10% to 90% over 1.374 d
//! tan(r) across the sunlight, r the sun's angular radius. On level
//! ground, the shadow of a level edge H above it has d = H / sin(e) and
//! lies H cot(e) from it, e the sun's elevation; the disc's height of
//! 2r spreads that line over H / sin²(e) per radian, so the edge's
//! shadow goes from 10% to 90% over 1.374 H tan(r) / sin²(e) along the
//! sunlight. The shadow maps hold only where the sun's centre is hidden.
//! Filtered by their texels alone, the edge was as sharp as a texel: the
//! glitter of a sun half hidden by the Salesforce Tower was cut by a hard
//! line down the sea (golden-gate-chase).
//!
//! Hangar One at Moffett Field at sunrise, the sun 10 degrees up and
//! near square to the hangar's length: the far edge of its shadow, from
//! its ridge, crosses the airfield 330 m west of it. The camera is 100 m
//! over that edge, looking straight down. Every other pixel is read
//! (`probe`), with the landmarks' shadows and without them
//! (`shadow=no-landmarks`): their ratio is the share of the sun's light
//! that reaches the ground, with the ground's own pattern divided out.
//! Each is put on the ground by its direction, and gathered by its
//! distance along the sunlight in a band across it. The edge must go
//! from 10% to 90% of the way from the shadow to the light over the
//! width the disc gives, within `TOLERANCE`. A headless test cannot check
//! it: it is in the pixels the GPU draws.

use crate::page;

use std::path::Path;
use std::{env, io};

use browser::Chrome;
use serde_json::Value;

/// The canvas, pixels.
const SIZE: (u32, u32) = (640, 360);

/// Where the camera is, over the shadow's far edge, and how high above
/// the ground, m.
const LAT: f64 = 37.411834;
const LON: f64 = -122.057475;
const HEIGHT: f64 = 100.0;

/// Hangar One's height, 198 ft (NASA Ames Research Center, "Hangar One",
/// 2023).
const RIDGE: f64 = 198.0 * 0.3048;

/// The sun's angular radius: the nominal solar radius, 695,700 km (IAU
/// 2015 Resolution B3), at one astronomical unit, 149,597,870.7 km (IAU
/// 2012 Resolution B2). On the test's date the sun is 1.6% farther.
const SOLAR_RADIUS: f64 = 695_700.0;
const AU: f64 = 149_597_870.7;

/// The length of a bin along the sunlight, m.
const BIN: f64 = 0.5;

/// Half the width of the band across the sunlight, m: the hangar is 345 m
/// long.
const BAND: f64 = 40.0;

/// Where the shadow and the light are measured, m along the sunlight
/// either side of the camera: beyond the penumbra, which reaches 8 m.
const CLEAR: (f64, f64) = (25.0, 45.0);

/// How far the measured width may be from the disc's, as a share: the
/// map's texels where the disc is averaged are 0.88 m across the
/// sunlight, 5 m on the ground, and the ground's own pattern moves the
/// crossings.
const TOLERANCE: f64 = 0.4;

/// The share of a disc of unit radius on the far side of a line `t`
/// from its centre.
fn segment(t: f64) -> f64 {
    let t = t.clamp(-1.0, 1.0);
    (t.acos() - t * (1.0 - t * t).sqrt()) / std::f64::consts::PI
}

/// How far, in disc radii, a straight edge's shadow goes from 10% to 90%
/// covered.
fn ten_to_ninety() -> f64 {
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if segment(mid) > 0.1 { lo = mid } else { hi = mid }
    }
    2.0 * lo
}

/// Each probed pixel's direction, east, north and up, and luminance, and
/// the direction to the sun.
fn probe(chrome: &mut Chrome, port: u16, query: &str, name: &str) -> io::Result<(Vec<[f64; 4]>, [f64; 3])> {
    let points = (0..SIZE.1)
        .step_by(2)
        .flat_map(|y| (0..SIZE.0).step_by(2).map(move |x| format!("{x},{y}")))
        .collect::<Vec<_>>()
        .join(";");
    let search = format!("?paused&bare&still&hide-aircraft&{}&pixels={}x{}&probe={points}&{query}", page::SCALE, SIZE.0, SIZE.1);
    page::fixed(&search);
    let loaded = chrome.evaluate(&format!("location.port === '{port}' && typeof window.ezfsScene === 'function'"))?;
    if loaded.as_bool() != Some(true) {
        // Opened without the pixels: an address that lists them all is
        // longer than the browser opens.
        chrome.open(&format!("http://localhost:{port}/?paused&bare&still&hide-aircraft&{}&pixels={}x{}&{query}", page::SCALE, SIZE.0, SIZE.1))?;
        chrome.wait_for("typeof window.ezfsScene === 'function'", chrome.patience())?;
    }
    chrome.evaluate(&format!("delete document.body.dataset.probe; window.ezfsScene({search:?}); true"))?;
    chrome.wait_for("document.body?.dataset.probe ? true : false", chrome.patience())?;
    let sun = chrome.evaluate("JSON.parse(document.body.dataset.probe).sun")?;
    let sun: Vec<f64> = sun.as_array().expect("the sun").iter().map(|x| x.as_f64().expect("a number")).collect();
    chrome.evaluate("window.probed = JSON.parse(document.body.dataset.probe).points.map(p => [...p.direction, p.luminance]); true")?;
    let mut reading = Vec::new();
    loop {
        let part = chrome.evaluate("probed.splice(0, 20000)")?;
        let part = part.as_array().expect("points");
        if part.is_empty() {
            break;
        }
        reading.extend(part.iter().map(|p: &Value| {
            let v: Vec<f64> = p.as_array().expect("a point").iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect();
            [v[0], v[1], v[2], v[3]]
        }));
    }
    if let Ok(out) = env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&out).join(format!("{name}.png")), chrome.screenshot()?)?;
    }
    Ok((reading, [sun[0], sun[1], sun[2]]))
}

/// Where along `profile` (m along the sunlight, share), going away from
/// the sun from `from` m, the share first comes `share` of the
/// way from `dark` to `light`, between bins, m.
fn crossing(profile: &[(f64, f64)], from: f64, dark: f64, light: f64, share: f64) -> Option<f64> {
    let level = dark + share * (light - dark);
    let start = profile.iter().rposition(|p| p.0 <= from)?;
    (1..=start).rev().find_map(|i| {
        let (a, b) = (profile[i], profile[i - 1]);
        (a.1 < level && b.1 >= level).then(|| a.0 + (b.0 - a.0) * (level - a.1) / (b.1 - a.1))
    })
}

fn mean_within(profile: &[(f64, f64)], from: f64, to: f64) -> f64 {
    let inside: Vec<f64> = profile.iter().filter(|p| p.0 >= from && p.0 <= to).map(|p| p.1).collect();
    inside.iter().sum::<f64>() / inside.len() as f64
}

#[test]
fn a_far_edge_s_shadow_has_the_sun_s_penumbra() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(SIZE.0, SIZE.1, browser::Renderer::of_test()?)?;
    let query = format!("camera=cockpit&lat={LAT}&lon={LON}&agl={HEIGHT}&heading=248&pitch=-90&{}", page::SUNRISE);
    let (shaded, sun) = probe(chrome, server.port, &query, "penumbra")?;
    let (unshaded, _) = probe(chrome, server.port, &format!("{query}&shadow=no-landmarks"), "penumbra-unshaded")?;
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "{problems:?}");

    // Along and across the sunlight, on the ground.
    let level = (sun[0] * sun[0] + sun[1] * sun[1]).sqrt();
    let towards = [sun[0] / level, sun[1] / level];
    let elevation = sun[2].atan2(level);
    println!("the sun {:.2} degrees up, {:.1} degrees from north", elevation.to_degrees(), towards[0].atan2(towards[1]).to_degrees());
    let mut bins: std::collections::BTreeMap<i64, (f64, usize)> = Default::default();
    for (p, q) in shaded.iter().zip(&unshaded) {
        if p[2] > -0.3 || !p[3].is_finite() || !(q[3] > 0.0) {
            continue;
        }
        let s = HEIGHT / -p[2];
        let (east, north) = (p[0] * s, p[1] * s);
        if (-east * towards[1] + north * towards[0]).abs() > BAND {
            continue;
        }
        let along = east * towards[0] + north * towards[1];
        let bin = bins.entry((along / BIN).floor() as i64).or_default();
        bin.0 += p[3] / q[3];
        bin.1 += 1;
    }
    let profile: Vec<(f64, f64)> = bins.iter().map(|(&k, &(sum, n))| ((k as f64 + 0.5) * BIN, sum / n as f64)).collect();
    if let Ok(out) = env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        let table: String = profile.iter().map(|(x, l)| format!("{x},{l}\n")).collect();
        std::fs::write(Path::new(&out).join("penumbra.csv"), format!("along_m,share\n{table}"))?;
    }

    // The shadow towards the sun, the light away from it.
    let dark = mean_within(&profile, CLEAR.0, CLEAR.1);
    let light = mean_within(&profile, -CLEAR.1, -CLEAR.0);
    println!("in the shadow {dark:.3} of the light without it, beyond it {light:.3}");
    assert!(dark < 0.7 * light, "no shadow: {dark:.3} against {light:.3}");

    let radius = (SOLAR_RADIUS / AU).asin().tan();
    let expected = ten_to_ninety() * radius * RIDGE / elevation.sin().powi(2);
    println!("the ridge {:.0} m towards the sun: an edge {expected:.2} m from 10% to 90% along the sunlight", RIDGE / elevation.sin());
    let ten = crossing(&profile, CLEAR.0, dark, light, 0.1).expect("the shadow's edge");
    let ninety = crossing(&profile, CLEAR.0, dark, light, 0.9).expect("the light beyond the edge");
    let width = ten - ninety;
    println!("10% at {ten:.1} m, 90% at {ninety:.1} m: {width:.2} m, {:.2} of the disc's", width / expected);
    assert!((width / expected - 1.0).abs() <= TOLERANCE, "the edge goes from 10% to 90% over {width:.2} m, the disc's over {expected:.2} m");
    Ok(())
}
