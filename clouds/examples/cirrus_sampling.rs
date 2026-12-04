// CPU sampling experiment. A sky-only image after a cut has no valid history.
// All scene distances agree, so the shader's fresh spread is bilinear.
use clouds::{
    Clouds, Kind, Layer,
    field::{Setup, extinction},
};
use glam::DVec3;

const W: usize = 48;
const H: usize = 32;

fn run(name: &str, altitude: f64, elevation: f64, heading: f64, multi: bool) {
    let ci = Some(Layer {
        kind: Kind::Cirrus,
        oktas: 4,
        base: 7620.,
        top: 9144.,
    });
    let cu = multi.then_some(Layer {
        kind: Kind::Cumulus,
        oktas: 4,
        base: 1100.,
        top: 2400.,
    });
    let layers = if multi {
        [cu, ci, None, None]
    } else {
        [ci, None, None, None]
    };
    let loc = geodesy::Geodetic::from_degrees(37.801, -122.4715, altitude);
    let setup = Setup::new(
        &Clouds {
            layers,
            marine: None,
        },
        DVec3::new(-3., 7., 0.),
        1784000123.5,
        geodesy::to_ecef(loc),
        0.6,
    );
    let frame = geodesy::ned_frame(loc.lat, loc.lon);
    let sun = frame * DVec3::new(0.8, 0., -0.6);
    let side = sun
        .cross(if sun.z.abs() > 0.9 {
            DVec3::X
        } else {
            DVec3::Z
        })
        .normalize();
    let other = sun.cross(side);
    let cone = [(0.38, -0.52), (-0.61, 0.17), (0.12, 0.74), (0.69, 0.31)];
    let density = |p: DVec3| {
        extinction(
            &setup,
            None,
            p,
            altitude + (setup.camera + p).length() - setup.camera.length(),
        )
    };
    let mut reads = [0_u64; 2];
    let mut pixels = vec![[0.; 3]; W * H];
    for y in 0..H {
        for x in 0..W {
            let az = heading + (x as f64 - 23.5) * 0.012;
            let el = elevation + (y as f64 - 15.5) * 0.008;
            let ray = frame * DVec3::new(el.cos() * az.cos(), el.cos() * az.sin(), -el.sin());
            let mut through = 1.;
            for k in 0..400 {
                let p = ray * ((k as f64 + 0.5) * 160.);
                let sigma = density(p);
                if sigma == 0. {
                    continue;
                }
                let alpha = 1. - (-160. * sigma).exp();
                let far = 1000. * density(p + 1500. * sun);
                for mode in 0..2 {
                    let few = through < 0.7 || (mode == 1 && !multi);
                    let steps: &[f64] = if few {
                        &[48., 192.]
                    } else {
                        &[16., 32., 64., 128.]
                    };
                    reads[mode] += steps.len() as u64 + 1;
                    let mut tau = far;
                    let mut t = 0.;
                    for (j, &dt) in steps.iter().enumerate() {
                        let d = t + dt * 0.5;
                        tau += dt
                            * density(p + d * (sun + 0.5 * (side * cone[j].0 + other * cone[j].1)));
                        t += dt;
                    }
                    pixels[y * W + x][mode] += through * alpha * (-tau).exp();
                }
                through *= 1. - alpha;
            }
            pixels[y * W + x][2] = 1. - through;
        }
    }
    let mut sums = [0.; 5];
    for y in 0..H {
        for x in 0..W {
            let p = pixels[y * W + x];
            let mut fresh = [0.; 3];
            for (j, v) in fresh.iter_mut().enumerate() {
                for dy in 0..2 {
                    for dx in 0..2 {
                        let sx = ((x / 8 + dx) * 8).min(W - 8);
                        let sy = ((y / 8 + dy) * 8).min(H - 8);
                        let weight = |s: usize, d| {
                            if d == 1 {
                                (s % 8) as f64 / 8.
                            } else {
                                1. - (s % 8) as f64 / 8.
                            }
                        };
                        *v += pixels[sy * W + sx][j] * weight(x, dx) * weight(y, dy);
                    }
                }
            }
            for (sum, v) in sums.iter_mut().zip([
                p[2],
                fresh[2] - p[2],
                (p[0] - fresh[0]).abs(),
                (p[1] - p[0]).abs(),
                (fresh[1] - p[0]).abs(),
            ]) {
                *sum += v;
            }
        }
    }
    println!("{name}: {:?}, light reads {reads:?}", sums.map(|v| v / (W * H) as f64));
}
fn main() {
    run("below", 610., 0.35, 0., false);
    run("grazing", 7500., 0.04, 0., false);
    run("inside after heading cut", 8300., 0., 2., false);
    run("above looking down", 9700., -0.2, 1., false);
    run("two layers", 610., 0.35, 0., true);
}
