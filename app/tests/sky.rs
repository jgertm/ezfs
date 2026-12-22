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
//! - **The moonlit sky**, over the Pacific a day after full moon, against the
//!   model of Krisciunas and Schaefer, "A model of the brightness of
//!   moonlight" (PASP 103, 1033, 1991), equations 1 to 3 and 15 to 21,
//!   fitted to measurements on Mauna Kea and elsewhere: moonlight
//!   scattered by air and aerosol, brightest around the moon, and the
//!   dark sky's own light. Their extinction coefficient is this
//!   atmosphere's at 550 nm. Held within a factor of two: their model is
//!   good to a quarter at their sites, and the air is not theirs.
//! - **Sunset and twilight**, over the bay north of Palo Alto with the sun 1.3
//!   degrees up in clear air and in haze, and 3.8 down, against the same atmosphere integrated on
//!   the CPU (`sky::scattering`) in finer steps and finer tables, at the
//!   renderer's sixteen wavelengths: what the GPU's tables, their
//!   16-bit floats and its coarser steps cost. The sixteen wavelengths
//!   are held to the whole spectrum by `//sky:spectral_test`. Within
//!   `SUNSET_LUMINANCE` and `SUNSET_CHROMATICITY` in u'v'. No published
//!   measurement of the colour of the sunset sky under a known
//!   atmosphere was found to hold it to instead.
//! - **An urban overcast at night**, lit by the city below: under low
//!   stratus over Palo Alto on a moonless night the sky is within the 9
//!   to 170 mcd/m² measured under urban overcasts (Hänel et al.,
//!   "Measuring night sky brightness: methods and challenges", J. Quant.
//!   Spectrosc. Radiat. Transfer 2018, table 2), and brighter than the
//!   clear sky there by the 10.1 times measured inside Berlin (Kyba et
//!   al., "Cloud coverage acts as an amplifier for ecological light
//!   pollution in urban ecosystems", PLoS ONE 6(3), e17307, 2011), within
//!   a factor of two: the ratio does not depend on how much light the
//!   town sends up.
//! - **Night**: a moonless night, in the Sierra, has no black band at the
//!   horizon, and is darker as shown than the moonlit one, which is
//!   darker than day, with the sky of the moonless one still above the
//!   darkest a display shows.

use std::f64::consts::PI;
use std::path::Path;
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
/// 550 nm, magnitudes per air mass, in the page's default weather.
fn extinction() -> f64 {
    let path = env::var("ATMOSPHERE").expect("ATMOSPHERE is set by the build");
    let a: sky::atmosphere::Atmosphere = serde_json::from_str(&std::fs::read_to_string(path).expect("the atmosphere")).expect("JSON");
    let weather = sim::atmosphere::Weather::STANDARD;
    let m = sky::atmosphere::medium(&[550.0], &[sky::atmosphere::ozone_absorption_at(&a, 550.0)], &weather);
    let n = 10_000;
    let step = m.top / n as f64;
    let depth: f64 = (0..n)
        .map(|i| {
            let d = m.density((i as f64 + 0.5) * step);
            (m.rayleigh_scattering[0] * d[0] + m.mie_extinction[0] * d[1] + m.ozone_absorption[0] * d[2]) * step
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
    /// Linear sRGB, cd/m².
    rgb: [f64; 3],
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
                    rgb: vector(&p["rgb"]),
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

/// How far the drawn sunset sky may be from the CPU's: its luminance,
/// relative, and its chromaticity, in u'v'.
const SUNSET_LUMINANCE: f64 = 0.05;
const SUNSET_CHROMATICITY: f64 = 0.002;

/// CIE 1976 u'v' of linear sRGB: IEC 61966-2-1:1999's matrix to XYZ.
fn uv(rgb: [f64; 3]) -> (f64, f64) {
    let m = [[0.4124, 0.3576, 0.1805], [0.2126, 0.7152, 0.0722], [0.0193, 0.1192, 0.9505]];
    let [x, y, z] = m.map(|row| row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2]);
    let d = x + 15.0 * y + 3.0 * z;
    (4.0 * x / d, 9.0 * y / d)
}

/// The drawn sky at the probed points against the CPU's, from
/// `height` m above sea level.
fn against_cpu(what: &str, probe: &Probe, sky: &sky::scattering::Sky, weights: &[Vec<f64>; 3], height: f64) {
    let sun = probe.sun;
    for p in &probe.points {
        let d = p.direction;
        let (l, _) = sky.radiance(height, d[2], sun[2], d[0] * sun[0] + d[1] * sun[1] + d[2] * sun[2]);
        let want: [f64; 3] = std::array::from_fn(|c| weights[c].iter().zip(&l).map(|(w, l)| w * l).sum());
        let y = |rgb: [f64; 3]| 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
        let (a, b) = (uv(p.rgb), uv(want));
        let duv = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
        let dl = y(p.rgb) / y(want) - 1.0;
        println!(
            "  {what}, {:.1} degrees up, {:.0} from the sun: drawn {:.4e}, CPU {:.4e} cd/m², {dl:+.3}; u'v' {:.4} {:.4} against {:.4} {:.4}, {duv:.4} apart",
            elevation(d),
            angle(d, sun).to_degrees(),
            y(p.rgb),
            y(want),
            a.0,
            a.1,
            b.0,
            b.1,
        );
        assert!(dl.abs() < SUNSET_LUMINANCE && duv < SUNSET_CHROMATICITY, "{what}: {dl:+.3} in luminance, {duv:.4} in u'v'");
    }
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
    let mut first = Chrome::launch(small.0, small.1)?;
    let chrome = &mut first;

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

    // Sunset and twilight: the gallery's kpao-sunset and kpao-twilight,
    // 900 m over the bay at the Dumbarton Bridge, looking north-west. The
    // points miss the propeller in the middle of the picture.
    let atmosphere: sky::atmosphere::Atmosphere =
        serde_json::from_str(&std::fs::read_to_string(env::var("ATMOSPHERE").unwrap()).expect("the atmosphere")).expect("JSON");
    let clear = sim::atmosphere::Weather::STANDARD;
    // The gallery's kpao-sunset-haze.
    let hazy = sim::atmosphere::Weather {
        aerosol: sim::atmosphere::Aerosol {
            visibility: 10_000.0,
            scale_height: 1500.0,
            kind: sim::atmosphere::AerosolKind::ContinentalPolluted,
        },
        ..clear
    };
    let points = "probe=40,150;200,150;440,150;600,150;40,110;600,110;200,60;440,60;40,10;600,10";
    for (what, time, weather, query) in [
        ("sunset", "03:22", clear, ""),
        ("twilight", "03:54", clear, ""),
        ("sunset in haze", "03:22", hazy, "&visibility=10&aerosol=continental-polluted&haze-height=1500"),
    ] {
        let cpu = sky::scattering::Sky::new(atmosphere.medium(&weather));
        let place = format!("camera=cockpit&lat=37.5&lon=-122.12&agl=900&heading=305&date=2026-06-21&time={time}{query}");
        let drawn = probe(chrome, server.port, small, &format!("{place}&{points}"))?;
        println!("  {what}: the sun {:.2} degrees up", elevation(drawn.sun));
        against_cpu(what, &drawn, &cpu, &atmosphere.weights, 900.0);
    }

    // The moonlit sky: the gallery's bay-moonlight's night, a day after
    // the full moon, which is low in the south-east, but over the
    // Pacific 150 km off the coast: over the bay the towns' lights add
    // their glow to the moon's (README, Night), which Krisciunas and
    // Schaefer's model, of dark sites, does not have.
    // One Chrome at a time.
    drop(first);
    let size = (1280, 720);
    let chrome = &mut Chrome::launch(size.0, size.1)?;
    let moonlit = probe(
        chrome,
        server.port,
        size,
        "camera=cockpit&lat=37.5&lon=-124.2&agl=900&heading=140&date=2026-06-30&time=07:00\
         &probe=1200,40;1200,250;100,40;100,250;400,80;1000,120;100,620",
    )?;
    let k = extinction();
    let zm = moonlit.moon[2].acos();
    // The phase angle: the moon's elongation from the sun, taken from a
    // half turn.
    let alpha = PI - angle(moonlit.sun, moonlit.moon);
    println!("  moon {:.1} degrees up, phase angle {:.1} degrees, k {k:.3}", 90.0 - zm.to_degrees(), alpha.to_degrees());
    let (sky, _) = moonlit.points.split_at(6);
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
    // No black band: within 0.4 of the sky 12 degrees up all the way
    // down. The grazing line of sight crosses the ozone layer for
    // hundreds of kilometres, whose absorption at its 600 nm peak the
    // sixteen wavelengths see and three at 550 and 680 nm did not; the
    // horizon came out 0.50 of 12 degrees up with three, 0.46 with
    // sixteen.
    for &(e, l) in &column[1..] {
        assert!(l > 0.4 * column[0].1, "{e:.1} degrees up the sky is {l:.2e}, at 12 degrees {:.2e}", column[0].1);
    }
    // The same view by the moon: 30 June 2026, a day after the full
    // moon, which at 07:30 UTC is up in the south-east, behind the
    // camera's right shoulder; the same place, the same hour of the
    // night, the sun as far down. Moonlight and starlight are put in
    // order here, at one place, and not between this and the Pacific
    // above: what is shown of a sky depends on the exposure, which the
    // eye adapts to the whole picture, the ground's too; over Tahoe's
    // dark forest and lake (the land's colour, README) it is raised
    // further than over the sea's, and a moonless sky there came out
    // brighter, exposed, than the moonlit one over the Pacific.
    let moonlit_here = probe(
        chrome,
        server.port,
        size,
        "camera=cockpit&lat=39.0&lon=-120.03&agl=2000&heading=0&date=2026-06-30&time=07:30\
         &probe=100,200;100,330;100,350;100,358;100,620",
    )?;
    println!(
        "  over Tahoe: the moon {:.1} degrees up on 30 June, {:.1} on 15 June; the sun {:.1} and {:.1}",
        elevation(moonlit_here.moon),
        elevation(starlit.moon),
        elevation(moonlit_here.sun),
        elevation(starlit.sun)
    );
    assert!(elevation(moonlit_here.moon) > 10.0 && elevation(starlit.moon) < 0.0, "the moon is not up on the one night and down on the other");
    // As shown: day brighter than moonlight; at one place moonlight
    // brighter than starlight, sky and ground; the starlit sky still
    // above the tone curve's black.
    let moon_sky = sky[2].exposed;
    let (here_sky, here_ground) = (moonlit_here.points[0].exposed, moonlit_here.points[4].exposed);
    let (star_sky, star_ground) = (starlit.points[0].exposed, starlit.points[4].exposed);
    println!(
        "  exposed: day sky {day:.3}; moonlit sky over the Pacific {moon_sky:.4}; over Tahoe moonlit sky {here_sky:.4}, ground {here_ground:.4}, starlit sky {star_sky:.4}, ground {star_ground:.4}"
    );
    assert!(day > 2.0 * moon_sky, "the day's sky {day:.3} is not twice the moonlit one's {moon_sky:.4}");
    assert!(here_ground > 2.0 * star_ground && here_sky > star_sky, "over Tahoe moonlight is not brighter than starlight");
    assert!(star_sky > 0.01, "the starlit sky is {star_sky:.4} exposed, below what shows");
    Ok(())
}

#[test]
fn the_city_lights_an_overcast() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let size = (640, 360);
    let mut chrome = Chrome::launch(size.0, size.1)?;
    // Midnight without a moon, looking straight up.
    let place = "camera=cockpit&lat=37.43&lon=-122.13&agl=150&heading=270&pitch=90&date=2026-06-15&time=07:00&probe=320,60;40,180;600,180";
    let mut sky = |clouds: &str| -> io::Result<f64> {
        let drawn = probe(&mut chrome, server.port, size, &format!("{place}&clouds={clouds}"))?;
        Ok(drawn.points.iter().map(|p| p.luminance).sum::<f64>() / drawn.points.len() as f64)
    };
    let (overcast, clear) = (sky("OVC015ST/025")?, sky("")?);
    println!("  overcast {:.1} mcd/m², clear {:.1}", 1e3 * overcast, 1e3 * clear);
    assert!((9e-3..170e-3).contains(&overcast), "the overcast is {overcast:.2e} cd/m²");
    let ratio = overcast / clear;
    assert!((10.1 / 2.0..10.1 * 2.0).contains(&ratio), "the overcast is {ratio:.1} times the clear sky, 10.1 measured");
    Ok(())
}
