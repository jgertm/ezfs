//! The sea drawn shows no repeat: no wallpaper.
//!
//! Each band of the waves is a tile that repeats (render/src/waves/
//! tiles.rs), and a tile holds its waves on a lattice of wavevectors. A
//! sea drawn so that one tile shows again and again, or every region
//! shares one lattice, has a power spectrum of sharp points on a lattice;
//! a real sea's, and a random field's, is continuous. Straight down on
//! open water, where nothing but the waves varies (`sea-down-*`), the
//! water's luminance in a patch is windowed and its 2-D power spectrum
//! taken; and low over the bay as the user saw it (`bay-dusk-chase`),
//! where the picture's perspective smears a lattice past this measure,
//! from squares of the water's plane resampled from the picture through
//! the camera (`ground`); no wavevector's power may stand more than `SHARPEST` times
//! above the median of the 9 by 9 about it. For a continuous spectrum
//! the most of the patch's 65,536 such ratios comes to about 16; the
//! tiles read with regions 16 tiles across came to hundreds (2026-12-01,
//! on the user's canvas over 1,000).

use std::{env, fs};

/// A patch's side, pixels, and a resampled square's.
const SIDE: usize = 256;
const GROUND_SIDE: usize = 128;

/// The most a wavevector's power may stand above its neighbourhood's: in
/// a patch, and in a resampled square, whose 16,384 ratios come to about
/// 14 for a continuous spectrum (main's, 2026-12-01: 41 and 54 where the
/// user saw the repeat; these waves' 14).
const SHARPEST: f64 = 40.0;
const GROUND_SHARPEST: f64 = 30.0;

/// The FFT, in place, of `re` and `im`, of a power of two's length.
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * std::f64::consts::PI / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (angle * k as f64).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// A box blur of radius r, three times, of a square of side n.
fn blur(z: &[f64], n: usize, r: usize) -> Vec<f64> {
    let mut z = z.to_vec();
    for _ in 0..3 {
        for transpose in [false, true] {
            let at = |i: usize, j: usize| if transpose { j * n + i } else { i * n + j };
            let mut out = z.clone();
            for i in 0..n {
                for j in 0..n {
                    let (a, b) = (j.saturating_sub(r), (j + r).min(n - 1));
                    out[at(i, j)] = (a..=b).map(|k| z[at(i, k)]).sum::<f64>() / (b - a + 1) as f64;
                }
            }
            z = out;
        }
    }
    z
}

/// A pixel's luminance, linear.
fn luminance(p: [u8; 3]) -> f64 {
    let linear = |c: u8| {
        let v = c as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * linear(p[0]) + 0.7152 * linear(p[1]) + 0.0722 * linear(p[2])
}

/// The patch of the picture at (x, y), log luminance.
fn patch(width: usize, pixels: &[[u8; 3]], x: usize, y: usize) -> Vec<f64> {
    (0..SIDE * SIDE).map(|k| luminance(pixels[(y + k / SIDE) * width + x + k % SIDE]).max(1e-5).ln()).collect()
}

/// A square of the water's plane, log luminance, resampled bilinearly
/// from a picture taken by a camera of vertical field of view `fov`
/// (rad), level but for its pitch, which puts the horizon at row
/// `horizon`: the square from `x0` to the right and from `d0` ahead,
/// `side` across, in units of the camera's height over the water.
fn ground(width: usize, pixels: &[[u8; 3]], horizon: f64, fov: f64, (x0, d0, side): (f64, f64, f64)) -> Vec<f64> {
    let height = pixels.len() / width;
    let (cx, cy) = (width as f64 / 2.0, height as f64 / 2.0);
    let f = cy / (fov / 2.0).tan();
    let pitch = ((cy - horizon) / f).atan();
    let (forward, up) = ([0.0, pitch.cos(), -pitch.sin()], [0.0, pitch.sin(), pitch.cos()]);
    let n = GROUND_SIDE;
    let at = |x: usize, y: usize| luminance(pixels[y * width + x]);
    (0..n * n)
        .map(|k| {
            let (i, j) = (k / n, k % n);
            let p = [x0 + side * (j as f64 + 0.5) / n as f64, d0 + side * ((n - 1 - i) as f64 + 0.5) / n as f64, -1.0];
            let dot = |a: [f64; 3]| a[0] * p[0] + a[1] * p[1] + a[2] * p[2];
            let (xi, yi) = (cx + f * p[0] / dot(forward), cy - f * dot(up) / dot(forward));
            let (x, y) = (xi.floor() as usize, yi.floor() as usize);
            assert!(x + 1 < width && y + 1 < height, "the square goes out of the picture");
            let (fx, fy) = (xi - x as f64, yi - y as f64);
            let v = at(x, y) * (1.0 - fx) * (1.0 - fy) + at(x + 1, y) * fx * (1.0 - fy) + at(x, y + 1) * (1.0 - fx) * fy + at(x + 1, y + 1) * fx * fy;
            v.max(1e-5).ln()
        })
        .collect()
}

/// The sharpest wavevector of a square of log luminance `n` across: its
/// power over the median of the 9 by 9 about it, and where it is, cycles
/// a square.
fn sharpest(patch: &[f64], n: usize) -> (f64, (i64, i64)) {
    // The slow change of the light across the patch taken out, and the
    // patch windowed so that its edges make no lines.
    let slow = blur(patch, n, 16);
    let hann = |i: usize| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (n - 1) as f64).cos();
    let mut re: Vec<f64> = (0..n * n).map(|k| (patch[k] - slow[k]) * hann(k / n) * hann(k % n)).collect();
    let mut im = vec![0.0; n * n];
    for row in 0..n {
        fft(&mut re[row * n..(row + 1) * n], &mut im[row * n..(row + 1) * n]);
    }
    for col in 0..n {
        let (mut r, mut i): (Vec<f64>, Vec<f64>) = (0..n).map(|row| (re[row * n + col], im[row * n + col])).unzip();
        fft(&mut r, &mut i);
        for row in 0..n {
            (re[row * n + col], im[row * n + col]) = (r[row], i[row]);
        }
    }
    let power = |u: i64, v: i64| {
        let (a, b) = (u.rem_euclid(n as i64) as usize, v.rem_euclid(n as i64) as usize);
        re[a * n + b] * re[a * n + b] + im[a * n + b] * im[a * n + b]
    };
    let half = (n / 2) as i64;
    let mut most = (0.0, (0, 0));
    for u in -half + 4..half - 4 {
        for v in -half + 4..half - 4 {
            // Not the slowest: what is left of the light's change across
            // the patch, which the blur takes out only in part.
            if u * u + v * v <= 12 * 12 {
                continue;
            }
            let mut around: Vec<f64> = (-4..=4).flat_map(|du| (-4..=4).map(move |dv| (du, dv))).map(|(du, dv)| power(u + du, v + dv)).collect();
            around.sort_by(f64::total_cmp);
            let ratio = power(u, v) / around[40].max(1e-30);
            if ratio > most.0 {
                most = (ratio, (v, u));
            }
        }
    }
    most
}

#[test]
fn the_sea_does_not_repeat() {
    let mut failed = Vec::new();
    for entry in env::var("PICTURES").expect("PICTURES is set by the build").split(';') {
        let (path, place) = entry.split_once('@').expect("a picture and a patch");
        let (width, pixels) = gallery::pixels(&fs::read(path).expect("the picture")).expect("a PNG");
        let numbers: Vec<f64> = place.split(',').map(|v| v.parse().expect("a number")).collect();
        // A patch's corner, or the horizon's row, the field of view and a
        // square of the water's plane.
        let ((ratio, at), bound) = match numbers[..] {
            [x, y] => (sharpest(&patch(width, &pixels, x as usize, y as usize), SIDE), SHARPEST),
            [horizon, fov, x0, d0, side] => (sharpest(&ground(width, &pixels, horizon, fov.to_radians(), (x0, d0, side)), GROUND_SIDE), GROUND_SHARPEST),
            _ => panic!("{place}: a patch or a square"),
        };
        println!("{path} at {place}: the sharpest wavevector {ratio:.1} times its neighbourhood, at {at:?} cycles a patch");
        if ratio > bound {
            failed.push(format!("{path}: {ratio:.1}"));
        }
    }
    assert!(failed.is_empty(), "a repeat: {failed:?}");
}
