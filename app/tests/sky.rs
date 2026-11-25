//! The sky as the page draws it, against measurements of the real one.
//!
//! The page is loaded with `?probe`, which reads the luminance it drew at
//! some pixels, before the tone curve, with the direction each looks in,
//! where the sun and the moon are and the exposure it settled at
//! (app/src/measure.rs). Then:
//!
//! - **The clear day sky**, over open ocean on a spring morning, looking
//!   out to the horizon and up towards the zenith, against the CIE
//!   standard clear sky: its luminance relative to the zenith's is the
//!   CIE standard general sky of type 12, the clear sky of low turbidity
//!   (ISO 15469:2004, CIE S 011/E:2003: a = -1, b = -0.32, c = 10,
//!   d = -3, e = 0.45), and the zenith's luminance is what makes that sky
//!   shed the illuminance of a clear sky on level ground that the IES
//!   gives, 0.8 + 15.5 sqrt(sin h) klx for the sun h above the horizon
//!   (IES Lighting Handbook, 9th ed., 2000, chapter 8, "Daylight
//!   availability", from the measurements of Karayel, Navvab, Neeman and
//!   Selkowitz in San Francisco, 1979 to 1982). Real clear skies spread
//!   widely about it with the air's turbidity, so the drawn sky is held
//!   to it within half again either way, and to its shape: brighter at
//!   the horizon than overhead.
//! - **The moonlit sky**, over the bay a day after full moon, against the
//!   model of Krisciunas and Schaefer, "A model of the brightness of
//!   moonlight" (PASP 103, 1033, 1991), equations 1 to 3 and 15 to 21,
//!   fitted to measurements on Mauna Kea and elsewhere: moonlight
//!   scattered by air and aerosol, brightest around the moon, and the
//!   dark sky's own light. Their extinction coefficient is this
//!   atmosphere's at 550 nm. Held within a factor of two: their model is
//!   good to a quarter at their sites, and the air is not theirs.
//! - **Night**: a moonless night, in the Sierra, has no black band at the
//!   horizon, and is darker as shown than the moonlit one, which is
//!   darker than day, with the sky of the moonless one still above the
//!   darkest a display shows.

use std::f64::consts::PI;
use std::path::Path;
use std::time::Duration;
use std::{env, io};

use browser::Chrome;
use serde_json::Value;

/// The CIE standard clear sky, type 12: luminance relative to the
/// zenith's at zenith angle `z` and angle `chi` from the sun, for the
/// sun at zenith angle `zs`.
fn cie_relative(z: f64, chi: f64, zs: f64) -> f64 {
    let (a, b, c, d, e) = (-1.0, -0.32, 10.0, -3.0, 0.45);
    let gradation = |z: f64| 1.0 + a * (b / z.cos().max(1e-6)).exp();
    let indicatrix = |x: f64| 1.0 + c * ((d * x).exp() - (d * PI / 2.0).exp()) + e * x.cos().powi(2);
    indicatrix(chi) * gradation(z) / (indicatrix(zs) * gradation(0.0))
}

/// The clear sky's zenith luminance, cd/m², for the sun at zenith angle
/// `zs`: what makes the CIE sky shed the IES's illuminance.
fn zenith_luminance(zs: f64) -> f64 {
    let n = 120;
    let mut relative = 0.0;
    for i in 0..n {
        let z = (i as f64 + 0.5) * PI / 2.0 / n as f64;
        for j in 0..2 * n {
            let az = (j as f64 + 0.5) * PI / n as f64;
            let chi = (zs.cos() * z.cos() + zs.sin() * z.sin() * az.cos()).clamp(-1.0, 1.0).acos();
            relative += cie_relative(z, chi, zs) * z.cos() * z.sin() * (PI / 2.0 / n as f64) * (PI / n as f64);
        }
    }
    let illuminance = (0.8 + 15.5 * (PI / 2.0 - zs).sin().sqrt()) * 1000.0;
    illuminance / relative
}

/// A nanolambert in cd/m²: a lambert is 1/π candela per square
/// centimetre.
const NANOLAMBERT: f64 = 1e-9 * 1e4 / PI;

/// The moonlit sky by Krisciunas and Schaefer, cd/m²: at zenith angle
/// `z`, `rho` from the moon (both rad), for the moon at zenith angle `zm`
/// and phase angle `alpha` (rad), with extinction `k` (mag per air mass)
/// and a dark zenith sky of `v_zen` V mag per square arcsecond.
fn moonlit_sky(z: f64, rho: f64, zm: f64, alpha: f64, k: f64, v_zen: f64) -> f64 {
    let x = |z: f64| (1.0 - 0.96 * z.sin().powi(2)).powf(-0.5);
    let a = alpha.to_degrees().abs();
    let r = rho.to_degrees();
    let moon = 10f64.powf(-0.4 * (3.84 + 0.026 * a + 4e-9 * a.powi(4)));
    let rayleigh = 10f64.powf(5.36) * (1.06 + rho.cos().powi(2));
    let mie = if r >= 10.0 { 10f64.powf(6.15 - r / 40.0) } else { 6.2e7 * r.powi(-2) };
    let scattered = (rayleigh + mie) * moon * 10f64.powf(-0.4 * k * x(zm)) * (1.0 - 10f64.powf(-0.4 * k * x(z)));
    // Their equations 1 and 2: the dark sky.
    let zenith = 34.08 * (20.7233 - 0.92104 * v_zen).exp();
    let dark = zenith * 10f64.powf(-0.4 * k * (x(z) - 1.0)) * x(z);
    (scattered + dark) * NANOLAMBERT
}

/// The extinction of the drawn atmosphere straight up from sea level at
/// 550 nm, magnitudes per air mass: from its coefficients and profiles.
fn extinction() -> f64 {
    let path = env::var("ATMOSPHERE").expect("ATMOSPHERE is set by the build");
    let a: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("the atmosphere")).expect("JSON");
    let green = |key: &str| a[key][1].as_f64().expect("a coefficient");
    let top = a["top"].as_f64().expect("a top");
    let density = a["density"].as_array().expect("densities");
    let step = top / (density.len() - 1) as f64;
    let depth: f64 = density
        .windows(2)
        .map(|pair| {
            let mean = |i: usize| (pair[0][i].as_f64().unwrap() + pair[1][i].as_f64().unwrap()) / 2.0;
            (green("rayleigh_scattering") * mean(0) + green("mie_extinction") * mean(1) + green("ozone_absorption") * mean(2))
                * step
        })
        .sum();
    2.5 * std::f64::consts::LOG10_E * depth
}

fn vector(value: &Value) -> [f64; 3] {
    let v: Vec<f64> = value.as_array().expect("an array").iter().map(|x| x.as_f64().expect("a number")).collect();
    [v[0], v[1], v[2]]
}

fn angle(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0).acos()
}

/// A probed pixel: the direction it looks in, its luminance, cd/m², and
/// that luminance as exposed, before the tone curve.
struct Point {
    direction: [f64; 3],
    luminance: f64,
    exposed: f64,
}

/// What the page drew at some pixels, with the sun's and the moon's
/// directions.
struct Probe {
    sun: [f64; 3],
    moon: [f64; 3],
    points: Vec<Point>,
}

fn probe(chrome: &mut Chrome, port: u16, size: (u32, u32), query: &str) -> io::Result<Probe> {
    chrome.open(&format!("http://localhost:{port}/?paused&bare&still&pixels={}x{}&{query}", size.0, size.1))?;
    let reading = chrome.wait_for("document.body?.dataset.probe ?? false", Duration::from_secs(900))?;
    let reading: Value = serde_json::from_str(reading.as_str().expect("JSON")).expect("the probe's JSON");
    // render::exposure.
    let exposure = 1.0 / (1.2 * reading["ev100"].as_f64().expect("an exposure").exp2());
    println!("{query}: EV100 {}", reading["ev100"]);
    Ok(Probe {
        sun: vector(&reading["sun"]),
        moon: vector(&reading["moon"]),
        points: reading["points"]
            .as_array()
            .expect("points")
            .iter()
            .map(|p| {
                let luminance = p["luminance"].as_f64().expect("a luminance");
                Point {
                    direction: vector(&p["direction"]),
                    luminance,
                    exposed: luminance * exposure,
                }
            })
            .collect(),
    })
}

fn elevation(direction: [f64; 3]) -> f64 {
    direction[2].clamp(-1.0, 1.0).asin().to_degrees()
}

/// Holds a drawn luminance to an expected one within `factor` either
/// way.
fn within(what: &str, drawn: f64, expected: f64, factor: f64) {
    println!("  {what}: drawn {drawn:.4e}, expected {expected:.4e} cd/m², {:.2} of it", drawn / expected);
    assert!(
        (drawn / expected).ln().abs() < factor.ln(),
        "{what}: the sky is {drawn:.3e} cd/m², the measured one {expected:.3e}"
    );
}

#[test]
fn the_sky_is_as_bright_as_the_real_one() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let small = (640, 360);
    let chrome = &mut Chrome::launch(small.0, small.1, browser::Graphics::WebGpu, browser::Renderer::of_test()?)?;

    // The clear day sky. 2026 April 20, 17:30 UTC: the sun about 46
    // degrees up in the south-east, over the Pacific west of San
    // Francisco. Looking west, away from it, from 50 m: once just above
    // level, once 60 degrees up.
    let place = "camera=cockpit&lat=37.4&lon=-123.3&agl=50&heading=270&date=2026-04-20&time=17:30";
    let low = probe(chrome, server.port, small, &format!("{place}&pitch=10&probe=40,140;600,140;40,100;600,100;40,40;600,40"))?;
    let high = probe(chrome, server.port, small, &format!("{place}&pitch=60&probe=320,32;40,32;600,32"))?;
    let zs = low.sun[2].acos();
    let lz = zenith_luminance(zs);
    for p in low.points.iter().chain(&high.points) {
        let expected = lz * cie_relative(p.direction[2].acos(), angle(p.direction, low.sun), zs);
        within(&format!("day, {:.0} degrees up", elevation(p.direction)), p.luminance, expected, 1.5);
    }
    let horizon = low.points.iter().map(|p| p.luminance).fold(0.0, f64::max);
    let overhead = high.points.iter().map(|p| p.luminance).fold(f64::MAX, f64::min);
    assert!(horizon > 1.3 * overhead, "horizon {horizon:.0}, overhead {overhead:.0} cd/m²");
    let day = low.points[0].exposed;

    // The moonlit sky: the gallery's bay-moonlight, a day after the full
    // moon, which is low in the south-east.
    let size = (1280, 720);
    let chrome = &mut Chrome::launch(size.0, size.1, browser::Graphics::WebGpu, browser::Renderer::of_test()?)?;
    let moonlit = probe(
        chrome,
        server.port,
        size,
        "camera=cockpit&lat=37.5&lon=-122.12&agl=900&heading=140&date=2026-06-30&time=07:00\
         &probe=1200,40;1200,250;100,40;100,250;400,80;1000,120;100,620",
    )?;
    let k = extinction();
    let zm = moonlit.moon[2].acos();
    // The phase angle: the moon's elongation from the sun, taken from a
    // half turn.
    let alpha = PI - angle(moonlit.sun, moonlit.moon);
    println!("  moon {:.1} degrees up, phase angle {:.1} degrees, k {k:.3}", 90.0 - zm.to_degrees(), alpha.to_degrees());
    let (sky, ground) = moonlit.points.split_at(6);
    for p in sky {
        let rho = angle(p.direction, moonlit.moon);
        let expected = moonlit_sky(p.direction[2].acos(), rho, zm, alpha, k, 22.0);
        within(&format!("moonlit, {:.0} degrees from the moon", rho.to_degrees()), p.luminance, expected, 2.0);
    }
    // Brighter towards the moon: not an even fog.
    let near = sky.iter().map(|p| (angle(p.direction, moonlit.moon), p.luminance)).fold((PI, 0.0), |a, b| if b.0 < a.0 { b } else { a });
    let far = sky.iter().map(|p| (angle(p.direction, moonlit.moon), p.luminance)).fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a });
    assert!(near.1 > 2.0 * far.1, "{:.0} degrees from the moon {:.2e}, {:.0} degrees {:.2e}", near.0.to_degrees(), near.1, far.0.to_degrees(), far.1);

    // A moonless night: the gallery's tahoe-starlight, looking down a
    // column from 12 degrees up to the horizon, and at the ground.
    let starlit = probe(
        chrome,
        server.port,
        size,
        "camera=cockpit&lat=39.0&lon=-120.03&agl=2000&heading=0&date=2026-06-15&time=07:30\
         &probe=100,200;100,330;100,350;100,358;100,620",
    )?;
    let column: Vec<(f64, f64)> = starlit.points[..4].iter().map(|p| (elevation(p.direction), p.luminance)).collect();
    println!("  starlit sky by elevation: {column:?}");
    for &(e, l) in &column[1..] {
        assert!(l > 0.5 * column[0].1, "{e:.1} degrees up the sky is {l:.2e}, at 12 degrees {:.2e}", column[0].1);
    }
    // As shown: day, then moonlight, then starlight, each darker; the
    // starlit sky still above the tone curve's black.
    let (moon_ground, star_ground) = (ground[0].exposed, starlit.points[4].exposed);
    let (moon_sky, star_sky) = (sky[2].exposed, starlit.points[0].exposed);
    println!("  exposed: day sky {day:.3}; moonlit sky {moon_sky:.4}, ground {moon_ground:.4}; starlit sky {star_sky:.4}, ground {star_ground:.4}");
    assert!(day > 2.0 * moon_sky && moon_ground > 2.0 * star_ground && moon_sky > star_sky);
    assert!(star_sky > 0.01, "the starlit sky is {star_sky:.4} exposed, below what shows");
    Ok(())
}
