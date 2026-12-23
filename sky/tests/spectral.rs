//! The renderer's sixteen wavelengths against the whole spectrum.
//!
//! The same atmosphere, `sky::scattering`, is integrated twice: at every
//! nanometre the CIE colour-matching functions are given at, 360 to
//! 830 nm, and turned into colour by them; and at the renderer's
//! sixteen `SAMPLE_WAVELENGTHS`, turned into colour by its `weights`.
//! The difference is what carrying light at sixteen wavelengths costs.
//! It is held, from the sun 10 degrees up to 6 below, for the sun's
//! disc, the sky in every direction that matters at sunset, and the
//! light on the ground, in clear air and in haze, to:
//!
//! - luminance within `LUMINANCE` (relative),
//! - chromaticity within `CHROMATICITY` in the CIE 1976 u'v' diagram,
//!   about the smallest difference of colour that can be seen side by
//!   side (MacAdam's ellipses are 0.001 to 0.004 across in u'v').
//!
//! The old method, three wavelengths with Bruneton's conversion, is
//! printed beside it for the README.

use sky::atmosphere::{self, ColourMatching, Spectrum};
use sky::scattering::Sky;
use sim::atmosphere::{Aerosol, AerosolKind, Weather};

const LUMINANCE: f64 = 0.005;
const CHROMATICITY: f64 = 0.0015;

fn read(name: &str) -> String {
    let path = std::env::var(name).expect("the path in the environment");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

struct Data {
    sun: Spectrum,
    cmf: ColourMatching,
    ozone: Spectrum,
}

/// sRGB to CIE XYZ: IEC 61966-2-1:1999.
fn xyz(rgb: [f64; 3]) -> [f64; 3] {
    let m = [[0.4124, 0.3576, 0.1805], [0.2126, 0.7152, 0.0722], [0.0193, 0.1192, 0.9505]];
    m.map(|row| row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2])
}

fn uv(rgb: [f64; 3]) -> (f64, f64) {
    let [x, y, z] = xyz(rgb);
    let d = x + 15.0 * y + 3.0 * z;
    (4.0 * x / d, 9.0 * y / d)
}

/// Relative luminance error and u'v' distance of `got` from `want`.
fn error(got: [f64; 3], want: [f64; 3]) -> (f64, f64) {
    let (a, b) = (uv(got), uv(want));
    (xyz(got)[1] / xyz(want)[1] - 1.0, ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt())
}

/// A way of turning the atmosphere into colour.
struct Method {
    sky: Sky,
    colour: Box<dyn Fn(&[f64]) -> [f64; 3] + Send + Sync>,
}

fn full(d: &Data, weather: &Weather) -> Method {
    let lambdas: Vec<f64> = d.cmf.wavelengths.iter().map(|&w| atmosphere::in_vacuum(w)).collect();
    let ozone: Vec<f64> = lambdas.iter().map(|&w| atmosphere::ozone_absorption(&d.ozone, w)).collect();
    let sky = Sky::new(atmosphere::medium(&lambdas, &ozone, weather));
    // At every row of the colour-matching functions, exactly.
    let rows: Vec<[f64; 3]> = d
        .cmf
        .xyz
        .iter()
        .zip(&lambdas)
        .map(|(xyz, &v)| atmosphere::xyz_to_srgb(*xyz).map(|b| b * d.sun.at(v) * atmosphere::LUMINOUS_EFFICACY))
        .collect();
    Method {
        sky,
        colour: Box::new(move |t| {
            let mut rgb = [0.0; 3];
            for (row, t) in rows.iter().zip(t) {
                for c in 0..3 {
                    rgb[c] += row[c] * t;
                }
            }
            rgb
        }),
    }
}

fn sampled(d: &Data, weather: &Weather) -> Method {
    let a = atmosphere::atmosphere(&d.sun, &d.cmf, &d.ozone);
    let sky = Sky::new(a.medium(weather));
    Method {
        sky,
        colour: Box::new(move |t| std::array::from_fn(|c| a.weights[c].iter().zip(t).map(|(w, t)| w * t).sum())),
    }
}

/// The renderer's method before: 680, 550 and 440 nm, the sun's colour
/// per channel, and Bruneton's factors for light scattered by air.
fn three(d: &Data, weather: &Weather) -> Method {
    let lambdas = [680.0, 550.0, 440.0];
    let factors = |power: f64| -> [f64; 3] {
        let mut k = [0.0; 3];
        for (w, xyz) in d.cmf.wavelengths.iter().zip(&d.cmf.xyz) {
            let bar = atmosphere::xyz_to_srgb(*xyz);
            let s = d.sun.at(atmosphere::in_vacuum(*w));
            for c in 0..3 {
                k[c] += bar[c] * s / d.sun.at(lambdas[c]) * (w / lambdas[c]).powf(power);
            }
        }
        k.map(|k| k * atmosphere::LUMINOUS_EFFICACY)
    };
    let (sunlight, skylight) = (factors(0.0), factors(-3.0));
    let sun: [f64; 3] = std::array::from_fn(|c| sunlight[c] * d.sun.at(lambdas[c]));
    let ozone: Vec<f64> = lambdas.iter().map(|&w| atmosphere::ozone_absorption(&d.ozone, w)).collect();
    let mut sky = Sky::new(atmosphere::medium(&lambdas, &ozone, weather));
    sky.rayleigh_to_eye = (0..3).map(|c| skylight[c] / sunlight[c]).collect();
    Method { sky, colour: Box::new(move |t| std::array::from_fn(|c| sun[c] * t[c])) }
}

/// What is compared: a name, and what each method makes of it.
fn cases(m: &Method, height: f64, elevation: f64) -> Vec<(String, [f64; 3])> {
    let s = elevation.to_radians();
    let (mu_s, sin_s) = (s.sin(), s.cos());
    let mut out = Vec::new();
    if elevation >= 0.0 {
        // The sun's disc where it still shows: a millionth of its light
        // outside, its disc then still a few thousand cd/m².
        out.push(("sun's disc".to_string(), (m.colour)(&m.sky.sun_transmittance(height, mu_s))));
    }
    // Directions: elevation and azimuth from the sun, degrees.
    for (up, azimuth) in [(90.0, 0.0), (1.0, 0.0), (5.0, 0.0), (15.0, 0.0), (5.0, 90.0), (5.0, 180.0), (30.0, 180.0), (45.0, 90.0)] {
        let (e, a): (f64, f64) = (f64::to_radians(up), f64::to_radians(azimuth));
        let mu = e.sin();
        let nu = e.cos() * a.cos() * sin_s + mu * mu_s;
        let (l, _) = m.sky.radiance(height, mu, mu_s, nu);
        out.push((format!("sky {up:.0} up, {azimuth:.0} from the sun"), (m.colour)(&l)));
    }
    let mut e = m.sky.irradiance(height, mu_s, 12);
    let direct = m.sky.sun_transmittance(height, mu_s);
    for (e, d) in e.iter_mut().zip(direct) {
        *e += d * mu_s.max(0.0);
    }
    out.push(("light on level ground".to_string(), (m.colour)(&e)));
    out
}

#[test]
fn sixteen_wavelengths_are_the_whole_spectrum() {
    let d = Data {
        sun: atmosphere::read_tsis(&read("SUN")).unwrap(),
        cmf: atmosphere::read_cie(&read("CIE")).unwrap(),
        ozone: atmosphere::read_ozone(&read("OZONE")).unwrap(),
    };
    let weathers = [
        ("clear", Weather::STANDARD),
        ("haze", Weather { aerosol: Aerosol { visibility: 8000.0, scale_height: 1200.0, kind: AerosolKind::Urban }, ..Weather::STANDARD }),
        ("sea haze", Weather { aerosol: Aerosol { visibility: 15000.0, scale_height: 800.0, kind: AerosolKind::MaritimeClean }, ..Weather::STANDARD }),
    ];
    // One weather after another, each sky and each of a weather's
    // eighteen suns and heights over the tool's threads
    // (`laps::parallel`): a case is the sky's radiance at 471
    // wavelengths in eight directions and over the hemisphere. What
    // each found is printed and judged afterwards, in order.
    type Found = (Vec<String>, (f64, f64), (f64, f64));
    let found: Vec<Found> = weathers
        .iter()
        .map(|(name, weather)| {
            let (f, s, t) = (full(&d, weather), sampled(&d, weather), three(&d, weather));
            let suns: Vec<(f64, f64)> =
                [0.0, 1000.0].into_iter().flat_map(|height| [10.0, 5.0, 2.0, 1.0, 0.0, -1.0, -2.0, -4.0, -6.0].map(|elevation| (height, elevation))).collect();
            let seen = laps::parallel::map(&suns, |_, &(height, elevation)| (cases(&f, height, elevation), cases(&s, height, elevation), cases(&t, height, elevation)));
                    let mut lines = Vec::new();
                    let mut worst = (0.0f64, 0.0f64);
                    let mut worst_three = (0.0f64, 0.0f64);
                    for (&(height, elevation), (cf, cs, ct)) in suns.iter().zip(&seen) {
                        for ((what, want), ((_, got), (_, old))) in cf.iter().zip(cs.iter().zip(ct)) {
                            if what.starts_with("sun") && xyz(*want)[1] < 1e-6 * 133_800.0 {
                                continue;
                            }
                            let (dl, duv) = error(*got, *want);
                            let (ol, ouv) = error(*old, *want);
                            lines.push(format!(
                                "{name:8} {height:5.0} m, sun {elevation:+5.1}: {what:30} Y {:.4e}  sixteen {:+.4} {duv:.4}  three {:+.4} {ouv:.4}",
                                xyz(*want)[1],
                                dl,
                                ol,
                            ));
                            worst = (worst.0.max(dl.abs()), worst.1.max(duv));
                            worst_three = (worst_three.0.max(ol.abs()), worst_three.1.max(ouv));
                        }
                    }
                    (lines, worst, worst_three)
        })
        .collect();
    let mut worst = (0.0f64, 0.0f64);
    let mut worst_three = (0.0f64, 0.0f64);
    for (lines, sixteen, three) in found {
        for line in lines {
            println!("{line}");
        }
        worst = (worst.0.max(sixteen.0), worst.1.max(sixteen.1));
        worst_three = (worst_three.0.max(three.0), worst_three.1.max(three.1));
    }
    println!("worst: sixteen wavelengths {:.4} in luminance, {:.4} in u'v'; three {:.4}, {:.4}", worst.0, worst.1, worst_three.0, worst_three.1);
    assert!(worst.0 < LUMINANCE && worst.1 < CHROMATICITY, "{worst:?}");
}

/// The renderer chooses the day's shaders by `sky::day::least_sky_light`:
/// no clear or hazy sky may be darker.
#[test]
fn the_least_sky_light_is_under_every_sky() {
    let d = Data {
        sun: atmosphere::read_tsis(&read("SUN")).unwrap(),
        cmf: atmosphere::read_cie(&read("CIE")).unwrap(),
        ozone: atmosphere::read_ozone(&read("OZONE")).unwrap(),
    };
    let haze = |visibility, scale_height, kind| Weather { aerosol: Aerosol { visibility, scale_height, kind }, ..Weather::STANDARD };
    let skies = [
        ("standard", Weather::STANDARD),
        ("clearest", haze(200_000.0, 1200.0, AerosolKind::MaritimeClean)),
        ("urban haze", haze(5000.0, 1500.0, AerosolKind::Urban)),
    ]
    .map(|(name, weather)| (name, sampled(&d, &weather)));
    let cases: Vec<(usize, f64)> = (0..skies.len()).flat_map(|n| [-5.2, -3.5, -1.0, 0.0, 3.0, 5.0, 10.0, 30.0, 60.0, 90.0].map(|e| (n, e))).collect();
    let light = laps::parallel::map(&cases, |_, &(n, e)| {
        let m = &skies[n].1;
        xyz((m.colour)(&m.sky.irradiance(0.0, f64::to_radians(e).sin(), 12)))[1]
    });
    for (&(n, e), light) in cases.iter().zip(light) {
        let least = sky::day::least_sky_light(e.to_radians());
        println!("{:10} sun {e:+5.1}: {light:7.0} lx, at least {least:5.0}", skies[n].0);
        assert!(light >= least, "{} sun {e}: {light} lx under {least}", skies[n].0);
    }
}
