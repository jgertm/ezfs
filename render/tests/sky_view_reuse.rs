//! How far the camera may climb and the sun move before the sky-view
//! table, made for where they were, is more than `TOLERANCE` off the
//! sky it stands for: the thresholds of `render::sky_view::holds`.
//! The table's azimuths are measured from the sun's, so the camera's
//! place and the sun's azimuth do not enter.
//!
//! Here the sky is integrated on the CPU (`sky::scattering`, the
//! renderer's model) in each direction a texel of the table stands for,
//! the ground at sea level below the horizon included, lit by the sun
//! and the sky, for the table as made and for the camera and sun moved
//! to the edge of the rule, every way at once; the luminance of no
//! texel may change by more than `TOLERANCE`, the texels the horizon
//! passes over aside (`change`). Over heights from the ground to 40 km,
//! the sun from `DAY_ELEVATION` to the zenith, and clear air and hazes
//! of several kinds.
//!
//! The haze volume is made and kept with the table, for the same radii
//! and exposure (atmosphere.wgsl, `haze_uv`). The second test holds it
//! to the same rule: the light the haze adds between the eye and each
//! slice's distance may change by no more than `TOLERANCE`, and the
//! share it lets through by no more than `TOLERANCE` of the whole.
//!
//! The third test is of the night: the sun or the moon turned by
//! `NIGHT_TURN` at the same edges, over the night sky's own light, may
//! change no texel by a step of the picture (`steps_between`). The
//! city's glow is not in it: `GLOW_TRAVEL` bounds that.
//!
//! The fourth is of when no city glows (`render::sky_view::UNLIT`): the sky
//! keeps the photocells off.

use std::f64::consts::PI;

use sim::atmosphere::{Aerosol, AerosolKind, Weather};
use sky::atmosphere::Atmosphere;
use sky::scattering::{GROUND_ALBEDO, Path, RADIUS, Sky};

use render::sky_view::{DAY_ELEVATION, GLOW_TRAVEL, HORIZON_SHIFT, NIGHT_TURN, TOLERANCE, UNLIT, UNLIT_HEIGHT, UNLIT_LIGHT, kept_heights, sun_turn};

fn horizon(h: f64) -> f64 {
    render::sky_view::horizon(h, RADIUS)
}

/// The table's size, render::gpu's SKY_VIEW_SIZE.
const COLUMNS: usize = 192;
const ROWS: usize = 108;

/// Steps along each line of sight: as many as the renderer's table takes.
const STEPS: usize = 32;

/// The haze volume's directions and slices a side, render::gpu's
/// AERIAL_SIZE; its reach at height h, `aerial_reach` there.
const AERIAL: usize = 32;
/// Steps along each line of the volume, as the renderer's (`along`).
const AERIAL_STEPS: usize = 16;

fn aerial_reach(h: f64) -> f64 {
    let horizon = |h: f64| (h.max(0.0) * (2.0 * RADIUS + h.max(0.0))).sqrt();
    horizon(h) + horizon(9000.0)
}

fn read(name: &str) -> Vec<u8> {
    let path = std::env::var(name).expect("the path in the environment");
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The direction of texel (column, row) of the table at height h: its
/// cosine from the zenith and its azimuth from the sun's (atmosphere.wgsl,
/// `sky_view_dir`).
fn texel(column: usize, row: usize, h: f64) -> (f64, f64) {
    let s = RADIUS / (RADIUS + h);
    let beta = (1.0 - s * s).max(0.0).sqrt().acos();
    let horizon = PI - beta;
    let v = row as f64 / (ROWS - 1) as f64;
    let zenith = if v < 0.5 {
        let c = 1.0 - 2.0 * v;
        (1.0 - c * c) * horizon
    } else {
        let c = 2.0 * v - 1.0;
        horizon + c * c * beta
    };
    let a = 2.0 * (column as f64 + 0.5) / COLUMNS as f64 - 1.0;
    (zenith.cos(), a.signum() * a * a * PI)
}

/// The texels looked at: every row, and of the half of the columns on
/// one side of the sun (the sky is symmetric about it) the sixteen
/// nearest the sun and every fourth beyond.
fn texels() -> Vec<(usize, usize)> {
    let columns: Vec<usize> = (COLUMNS / 2..COLUMNS).filter(|c| c - COLUMNS / 2 < 16 || c % 4 == 0 || *c == COLUMNS - 1).collect();
    columns.iter().flat_map(|&c| (0..ROWS).map(move |r| (c, r))).collect()
}

struct Air {
    sky: Sky,
    /// Luminance per unit of each wavelength's transfer.
    luminance: Vec<f64>,
    /// The light level ground at sea level gets, per unit of the sun's,
    /// at `GROUND_MUS` cosines of the sun.
    ground: Vec<f64>,
}

const GROUND_MUS: usize = 257;

impl Air {
    fn new(atmosphere: &Atmosphere, weather: &Weather) -> Air {
        let sky = Sky::new(atmosphere.medium(weather));
        let rgb = [0.2126, 0.7152, 0.0722];
        let luminance = (0..atmosphere.wavelengths.len()).map(|l| (0..3).map(|c| rgb[c] * atmosphere.weights[c][l]).sum()).collect::<Vec<f64>>();
        let ground = laps::parallel::map_range(GROUND_MUS, |i| {
            let mu_s = -0.2 + 1.2 * i as f64 / (GROUND_MUS - 1) as f64;
            let e = sky.irradiance(0.0, mu_s, 12);
            let direct = sky.sun_transmittance(0.0, mu_s);
            e.iter().zip(&direct).zip(&luminance).map(|((e, d), w)| (e + d * mu_s.max(0.0)) * w).sum::<f64>()
        });
        Air { sky, luminance, ground }
    }

    /// The ground's light at a sun's cosine, interpolated.
    fn ground_at(&self, mu_s: f64) -> f64 {
        let x = ((mu_s + 0.2) / 1.2 * (GROUND_MUS - 1) as f64).clamp(0.0, (GROUND_MUS - 1) as f64);
        let i = (x as usize).min(GROUND_MUS - 2);
        let f = x - i as f64;
        self.ground[i] * (1.0 - f) + self.ground[i + 1] * f
    }

    /// The luminance seen from height h in a direction at cosine mu from
    /// the zenith and azimuth from the sun's, the sun `elevation`
    /// degrees up: per unit of the sun's light. The horizon cuts a disc of
    /// angular radius `disc_radius`, rad; 0 is a point.
    ///
    /// `sight` is the line of sight from h at mu (`Air::sights`).
    fn seen(&self, sight: &Path, h: f64, mu: f64, azimuth: f64, elevation: f64, disc_radius: f64) -> f64 {
        let (sin_s, mu_s) = (elevation.to_radians().cos(), elevation.to_radians().sin());
        let sin = (1.0 - mu * mu).max(0.0).sqrt();
        let nu = sin * sin_s * azimuth.cos() + mu * mu_s;
        let (light, through) = (self.sky.along_of_disc(sight, RADIUS + h, mu_s, nu, disc_radius), sight.transmittance());
        let air: f64 = light.iter().zip(&self.luminance).map(|(l, w)| l * w).sum();
        // The ground at sea level where the line of sight meets it.
        let r = RADIUS + h;
        let disc = r * r * (mu * mu - 1.0) + RADIUS * RADIUS;
        if mu >= 0.0 || disc < 0.0 {
            return air;
        }
        let t = (-r * mu - disc.sqrt()).max(0.0);
        let mu_at = (r * mu_s + t * nu) / RADIUS;
        let mean: f64 = through.iter().zip(&self.luminance).map(|(t, w)| t * w).sum::<f64>() / self.luminance.iter().sum::<f64>();
        air + GROUND_ALBEDO / PI * self.ground_at(mu_at) * mean
    }
}

/// The lines of sight from height `eye` along each row of the table at
/// height h. A row's cosine is the same in every column, and a line of
/// sight is the same for every sun.
fn sights(air: &Air, h: f64, eye: f64) -> Vec<Path> {
    (0..ROWS).map(|r| air.sky.sight(eye, texel(0, r, h).0, STEPS)).collect()
}

/// The table made at (h, elevation): the luminance of each texel.
fn made(air: &Air, texels: &[(usize, usize)], sights: &[Path], (h, elevation): (f64, f64)) -> Vec<f64> {
    texels
        .iter()
        .map(|&(c, r)| {
            let (mu, azimuth) = texel(c, r, h);
            air.seen(&sights[r], h, mu, azimuth, elevation, 0.0)
        })
        .collect()
}

/// The largest change of any texel's luminance, relative, between the
/// table `made` at height h and the sky at (h2, elevation2). Not of
/// the texels between the two horizons, and as far again as the most
/// the horizon may move, `HORIZON_SHIFT`: as the horizon moves, a texel
/// right beside it in the table (Hillaire's rows are gathered at it)
/// goes from sky to ground. That is the horizon's move, which the rule
/// holds to `HORIZON_SHIFT`, not a texel's change of light.
fn change(air: &Air, texels: &[(usize, usize)], sights: &[Path], made: &[f64], h: f64, (h2, elevation2): (f64, f64)) -> f64 {
    let (a, b) = (horizon(h).min(horizon(h2)), horizon(h).max(horizon(h2)));
    texels
        .iter()
        .zip(made)
        .filter(|&(&(c, r), _)| {
            let zenith = texel(c, r, h).0.clamp(-1.0, 1.0).acos();
            zenith < a - HORIZON_SHIFT || zenith > b + HORIZON_SHIFT
        })
        .map(|(&(c, r), made)| {
            let (mu, azimuth) = texel(c, r, h);
            let now = air.seen(&sights[r], h2, mu, azimuth, elevation2, 0.0);
            (made / now - 1.0).abs()
        })
        .fold(0.0, f64::max)
}

#[test]
fn a_kept_sky_view_is_within_its_tolerance_in_clean_air() {
    sky_view_by_day([Aerosol::CLEAR, Aerosol { visibility: 100_000.0, scale_height: 1200.0, kind: AerosolKind::ContinentalClean }]);
}

#[test]
fn a_kept_sky_view_is_within_its_tolerance_in_haze() {
    sky_view_by_day([
        Aerosol { visibility: 8_000.0, scale_height: 2000.0, kind: AerosolKind::Urban },
        Aerosol { visibility: 15_000.0, scale_height: 1000.0, kind: AerosolKind::MaritimePolluted },
    ]);
}

fn sky_view_by_day(hazes: [Aerosol; 2]) {
    let atmosphere: Atmosphere = serde_json::from_slice(&read("ATMOSPHERE")).unwrap();
    let heights = [0.1, 10.0, 100.0, 500.0, 1500.0, 3000.0, 8000.0, 15000.0, 25000.0, 40000.0];
    let elevations = [3.0, 3.5, 4.0, 5.0, 6.0, 8.0, 10.0, 13.0, 17.0, 22.0, 30.0, 40.0, 55.0, 70.0, 85.0, 89.0];
    let texels = texels();
    let mut worst = (0.0, String::new());
    for aerosol in hazes {
        let weather = Weather { aerosol, ..Weather::STANDARD };
        let air = Air::new(&atmosphere, &weather);
        let cases: Vec<(f64, f64)> = heights.iter().flat_map(|&h| elevations.iter().map(move |&e| (h, e))).collect();
        // Each height's lines of sight, from it and from the heights the
        // rule keeps its table to: the same for every sun.
        let lines: Vec<(Vec<Path>, [Vec<Path>; 2])> = laps::parallel::map(&heights, |_, &h| (sights(&air, h, h), kept_heights(h, RADIUS, true).map(|h2| sights(&air, h, h2))));
        let changes = laps::parallel::map(&cases, |n, &(h, e)| {
            let (own, kept) = &lines[n / elevations.len()];
            // The table is made once and compared with each sky.
            let made = made(&air, &texels, own, (h, e));
            let mut most = 0.0f64;
            for (h2, sights) in kept_heights(h, RADIUS, true).into_iter().zip(kept) {
                // As far as the rule lets the sun go either way: it takes
                // the lower of the two elevations.
                for turn in [sun_turn(e), -sun_turn(e - sun_turn(e))] {
                    let e2 = (e + turn).min(90.0);
                    if e2 < DAY_ELEVATION {
                        continue;
                    }
                    most = most.max(change(&air, &texels, sights, &made, h, (h2, e2)));
                }
            }
            most
        });
        for (&(h, e), c) in cases.iter().zip(&changes) {
            eprintln!("{:?} {:>6} m {:>4}°: {:.4}%", aerosol.kind, h, e, 100.0 * c);
            if *c > worst.0 {
                worst = (*c, format!("{:?} at {h} m, the sun {e}° up", aerosol.kind));
            }
        }
    }
    eprintln!("the most: {:.4}%, {}", 100.0 * worst.0, worst.1);
    assert!(worst.0 <= TOLERANCE, "{:.4}% {}", 100.0 * worst.0, worst.1);
}

/// The direction of the haze volume's texel (column, row) at height h,
/// as `texel` for the table: Hillaire's mapping on AERIAL rows.
fn aerial_texel(column: usize, row: usize, h: f64) -> (f64, f64) {
    let s = RADIUS / (RADIUS + h);
    let beta = (1.0 - s * s).max(0.0).sqrt().acos();
    let horizon = PI - beta;
    let v = row as f64 / (AERIAL - 1) as f64;
    let zenith = if v < 0.5 {
        let c = 1.0 - 2.0 * v;
        (1.0 - c * c) * horizon
    } else {
        let c = 2.0 * v - 1.0;
        horizon + c * c * beta
    };
    let a = 2.0 * (column as f64 + 0.5) / AERIAL as f64 - 1.0;
    (zenith.cos(), a.signum() * a * a * PI)
}

/// What the haze adds, as luminance per unit of the sun's light, and
/// the share it lets through, along `segment` from h at (mu, azimuth).
fn haze(air: &Air, segment: &Path, h: f64, mu: f64, azimuth: f64, elevation: f64) -> (f64, f64) {
    let (sin_s, mu_s) = (elevation.to_radians().cos(), elevation.to_radians().sin());
    let sin = (1.0 - mu * mu).max(0.0).sqrt();
    let nu = sin * sin_s * azimuth.cos() + mu * mu_s;
    let added: f64 = air.sky.along(segment, RADIUS + h, mu_s, nu).iter().zip(&air.luminance).map(|(l, w)| l * w).sum();
    let through = segment.transmittance().iter().zip(&air.luminance).map(|(t, w)| t * w).sum::<f64>() / air.luminance.iter().sum::<f64>();
    (added, through)
}

#[test]
fn a_kept_haze_volume_is_within_its_tolerance() {
    let atmosphere: Atmosphere = serde_json::from_slice(&read("ATMOSPHERE")).unwrap();
    let hazes = [
        Aerosol::CLEAR,
        Aerosol { visibility: 8_000.0, scale_height: 2000.0, kind: AerosolKind::Urban },
        Aerosol { visibility: 15_000.0, scale_height: 1000.0, kind: AerosolKind::MaritimePolluted },
    ];
    let heights = [0.1, 10.0, 100.0, 500.0, 1500.0, 3000.0, 8000.0, 15000.0];
    let elevations = [3.0, 4.0, 6.0, 10.0, 17.0, 30.0, 55.0, 89.0];
    // Every row; of the columns on one side of the sun, the four nearest
    // and every fourth beyond; every fourth slice and the last.
    let columns: Vec<usize> = (AERIAL / 2..AERIAL).filter(|c| c - AERIAL / 2 < 4 || c % 4 == 0 || *c == AERIAL - 1).collect();
    let slices: Vec<usize> = (0..AERIAL).filter(|s| s % 4 == 0 || *s == AERIAL - 1).collect();
    let mut worst = (0.0, String::new());
    for aerosol in hazes {
        let weather = Weather { aerosol, ..Weather::STANDARD };
        let air = Air::new(&atmosphere, &weather);
        let cases: Vec<(f64, f64)> = heights.iter().flat_map(|&h| elevations.iter().map(move |&e| (h, e))).collect();
        // The segments of each row and slice, from the height the volume
        // was made at and from those the rule keeps it to.
        let segments = |h: f64, eye: f64| -> Vec<Path> {
            let reach = aerial_reach(h);
            (0..AERIAL)
                .flat_map(|r| slices.iter().map(move |&k| (r, k)))
                .map(|(r, k)| air.sky.segment(eye, aerial_texel(0, r, h).0, reach * ((k as f64 + 0.5) / AERIAL as f64).powi(2), AERIAL_STEPS))
                .collect()
        };
        let lines: Vec<(Vec<Path>, Vec<(f64, Vec<Path>)>)> = laps::parallel::map(&heights, |_, &h| (segments(h, h), kept_heights(h, RADIUS, true).into_iter().map(|h2| (h2, segments(h, h2))).collect()));
        let changes = laps::parallel::map(&cases, |n, &(h, e)| {
            let (own, kept) = &lines[n / elevations.len()];
            // The volume is made once and compared with each sky.
            let made: Vec<Vec<(f64, f64)>> = own
                .iter()
                .enumerate()
                .map(|(i, segment)| {
                    columns
                        .iter()
                        .map(|&c| {
                            let (mu, azimuth) = aerial_texel(c, i / slices.len(), h);
                            haze(&air, segment, h, mu, azimuth, e)
                        })
                        .collect()
                })
                .collect();
            let mut most = 0.0f64;
            for (h2, theirs) in kept {
                for turn in [sun_turn(e), -sun_turn(e - sun_turn(e))] {
                    let e2 = (e + turn).min(90.0);
                    if e2 < DAY_ELEVATION {
                        continue;
                    }
                    for (i, (made, now)) in made.iter().zip(theirs).enumerate() {
                        let row = i / slices.len();
                        for (&c, &(a0, t0)) in columns.iter().zip(made) {
                            let (mu, azimuth) = aerial_texel(c, row, h);
                            let (a1, t1) = haze(&air, now, *h2, mu, azimuth, e2);
                            let added = if a1 > 0.0 { (a0 / a1 - 1.0).abs() } else { 0.0 };
                            most = most.max(added).max((t0 - t1).abs());
                        }
                    }
                }
            }
            most
        });
        for (&(h, e), c) in cases.iter().zip(&changes) {
            if *c > worst.0 {
                worst = (*c, format!("{:?} at {h} m, the sun {e}° up", aerosol.kind));
            }
        }
    }
    eprintln!("haze volume, the most: {:.4}%, {}", 100.0 * worst.0, worst.1);
    assert!(worst.0 <= TOLERANCE, "{:.4}% {}", 100.0 * worst.0, worst.1);
}

/// The night sky's own light from beyond the air, cd/m² (app/src/scene.rs,
/// `NIGHT_SKY`): what is seen where nothing else lights the air.
const AIRGLOW: f64 = 1.72e-4;

/// The most the sun and the moon light the air, lx outside it.
const SUNLIGHT: f64 = 1.36e5;
const MOONLIGHT: f64 = 0.35;

/// Their angular radius, rad.
const DISC: f64 = 0.00465;

/// Of the light seen along a line of sight that lets `through` it at
/// cosine mu, the night sky's own (atmosphere.wgsl, `along`,
/// `night_sky`).
fn airglow(sight: &Path, air: &Air, h: f64, mu: f64) -> f64 {
    let t = sight.transmittance().iter().zip(&air.luminance).map(|(t, w)| t * w).sum::<f64>() / air.luminance.iter().sum::<f64>();
    let ground = mu < 0.0 && (RADIUS + h).powi(2) * (mu * mu - 1.0) + RADIUS * RADIUS >= 0.0;
    let beyond = if ground { 0.0 } else { t / (1.0 - 0.96 * (1.0 - mu * mu)).max(0.04).sqrt() };
    AIRGLOW * (1.0 - t + beyond)
}

/// The table for a light of 1 lx at elevation `e` seen along `sights`
/// from height `eye`, its texels those of the table made at height h:
/// the light's own in each, and the night sky's.
fn by_night(air: &Air, texels: &[(usize, usize)], sights: &[Path], h: f64, eye: f64, e: f64) -> Vec<(f64, f64)> {
    // The transfers' luminance of a light of 1 lx: over that of all of it.
    let whole: f64 = air.luminance.iter().sum();
    let glows: Vec<f64> = sights.iter().enumerate().map(|(r, sight)| airglow(sight, air, eye, texel(0, r, h).0)).collect();
    texels
        .iter()
        .map(|&(c, r)| {
            let (mu, azimuth) = texel(c, r, h);
            (air.seen(&sights[r], eye, mu, azimuth, e, DISC) / whole, glows[r])
        })
        .collect()
}

/// The most any texel changes, in steps of the picture, between the
/// table `made` at height h for one light of `lux`, sun or moon, and the
/// sky `now` at height h2 (`by_night`). The texels the
/// horizon passes over aside, as in `change`, and a change within the
/// day's tolerance, which holds at night too.
fn change_by_night(texels: &[(usize, usize)], [made, now]: [&[(f64, f64)]; 2], lux: f64, h: f64, h2: f64) -> f64 {
    let (a, b) = (horizon(h).min(horizon(h2)), horizon(h).max(horizon(h2)));
    let seen = |&(light, glow): &(f64, f64)| lux * light + glow;
    let pairs: Vec<(usize, usize, f64, f64)> = texels
        .iter()
        .zip(made.iter().zip(now))
        .filter(|&(&(c, r), _)| {
            let zenith = texel(c, r, h).0.clamp(-1.0, 1.0).acos();
            zenith < a - HORIZON_SHIFT || zenith > b + HORIZON_SHIFT
        })
        .map(|(&(c, r), (made, now))| (c, r, seen(made), seen(now)))
        .collect();
    let mean = mean(&pairs.iter().map(|&(c, r, _, now)| (weight(c, r, h), now)).collect::<Vec<_>>());
    pairs.iter().filter(|(_, _, made, now)| (made / now - 1.0).abs() > TOLERANCE).map(|&(_, _, made, now)| steps_between(made, now, mean)).fold(0.0, f64::max)
}

/// How many of the picture's 255 steps lie between two luminances, in a
/// picture that shows the mean of the sky, `mean`, as a middle grey.
fn steps_between(a: f64, b: f64, mean: f64) -> f64 {
    let code = |l: f64| {
        let x = (0.18 * l / mean).min(1.0);
        255.0 * if x <= 0.0031308 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
    };
    (code(a) - code(b)).abs()
}

/// The share of the sky above the horizon a texel stands for: 0 below.
fn weight(c: usize, r: usize, h: f64) -> f64 {
    let v = |r: f64| {
        let c = 1.0 - 2.0 * (r / (ROWS - 1) as f64).clamp(0.0, 0.5);
        ((1.0 - c * c) * horizon(h)).cos()
    };
    let a = |c: f64| (2.0 * c / COLUMNS as f64 - 1.0).powi(2);
    (v(r as f64 - 0.5) - v(r as f64 + 0.5)) * (a(c as f64 + 1.0) - a(c as f64)).abs()
}

fn mean(of: &[(f64, f64)]) -> f64 {
    of.iter().map(|(w, l)| w * l).sum::<f64>() / of.iter().map(|(w, _)| w).sum::<f64>()
}

/// `kept_heights` at night, when the camera may not move farther than
/// `GLOW_TRAVEL` in any direction.
fn kept_at_night(h: f64) -> [f64; 2] {
    kept_heights(h, RADIUS, false).map(|h2| h2.clamp(h - GLOW_TRAVEL, h + GLOW_TRAVEL))
}

#[test]
fn a_table_kept_at_night_is_within_a_step_of_the_picture() {
    let atmosphere: Atmosphere = serde_json::from_slice(&read("ATMOSPHERE")).unwrap();
    let hazes = [
        Aerosol::CLEAR,
        Aerosol { visibility: 8_000.0, scale_height: 2000.0, kind: AerosolKind::Urban },
        Aerosol { visibility: 15_000.0, scale_height: 1000.0, kind: AerosolKind::MaritimePolluted },
    ];
    let heights = [0.1, 100.0, 1000.0, 3000.0, 12000.0];
    // The sun from the edge of the day down to where it lights no air,
    // and the moon at the same elevations and above: where both are, the
    // air is integrated once, and lit by each.
    let low = [-18.0, -15.0, -12.0, -9.0, -6.0, -4.0, -2.0, -1.0, -0.5, 0.0, 0.5, 1.0, 2.0];
    let lights: Vec<(f64, &[f64])> = low.iter().map(|&e| (e, &[SUNLIGHT, MOONLIGHT][..])).chain([3.0, 10.0, 40.0, 80.0].map(|e| (e, &[MOONLIGHT][..]))).collect();
    let texels = texels();
    let mut worst = (0.0, String::new());
    for aerosol in hazes {
        let air = Air::new(&atmosphere, &Weather { aerosol, ..Weather::STANDARD });
        let lines: Vec<(Vec<Path>, [Vec<Path>; 2])> = laps::parallel::map(&heights, |_, &h| (sights(&air, h, h), kept_at_night(h).map(|h2| sights(&air, h, h2))));
        let cases: Vec<(usize, (f64, &[f64]))> = (0..heights.len()).flat_map(|k| lights.iter().map(move |&l| (k, l))).collect();
        let changes = laps::parallel::map(&cases, |_, &(k, (e, luxes))| {
            let (h, (own, kept)) = (heights[k], &lines[k]);
            let made = by_night(&air, &texels, own, h, h, e);
            // Up and on, and down and back.
            let kept: Vec<(f64, Vec<(f64, f64)>)> =
                kept_at_night(h).into_iter().zip(kept).zip([-NIGHT_TURN, NIGHT_TURN]).map(|((h2, theirs), turn)| (h2, by_night(&air, &texels, theirs, h, h2, e + turn))).collect();
            luxes.iter().map(|&lux| kept.iter().map(|(h2, now)| change_by_night(&texels, [&made, now], lux, h, *h2)).fold(0.0, f64::max)).collect::<Vec<f64>>()
        });
        for (&(k, (e, luxes)), changes) in cases.iter().zip(&changes) {
            for (lux, c) in luxes.iter().zip(changes) {
                if *c > worst.0 {
                    worst = (*c, format!("{:?} at {} m, a light of {lux} lx at {e}°", aerosol.kind, heights[k]));
                }
            }
        }
    }
    eprintln!("by night, the most: {:.3} steps, {}", worst.0, worst.1);
    assert!(worst.0 < 1.0, "{:.3} steps, {}", worst.0, worst.1);
}

/// Below this illuminance on a surface facing the northern sky the first of
/// the city's lights comes on, lx: `city_night`, common.wgsl, which gives it
/// half of the sky's light on level ground.
const FIRST_SWITCH: f64 = 2.0 * 16.1459;

#[test]
fn no_city_glows_while_the_camera_may_go_on() {
    let atmosphere: Atmosphere = serde_json::from_slice(&read("ATMOSPHERE")).unwrap();
    for aerosol in [
        Aerosol::CLEAR,
        Aerosol { visibility: 8_000.0, scale_height: 2000.0, kind: AerosolKind::Urban },
        Aerosol { visibility: 15_000.0, scale_height: 1000.0, kind: AerosolKind::MaritimePolluted },
    ] {
        let air = Air::new(&atmosphere, &Weather { aerosol, ..Weather::STANDARD });
        for (height, elevation) in [0.0, 1000.0, UNLIT_HEIGHT].into_iter().flat_map(|h| [UNLIT, 1.0, DAY_ELEVATION].map(|e| (h, e))) {
            let sky: f64 = air.sky.irradiance(height, elevation.to_radians().sin(), 12).iter().zip(&air.luminance).map(|(e, w)| e * w).sum();
            let north = 0.5 * UNLIT_LIGHT * sky;
            eprintln!("{:?} {height} m, the sun at {elevation}°: {north:.0} lx", aerosol.kind);
            assert!(north > FIRST_SWITCH, "{north} lx");
        }
    }
}
