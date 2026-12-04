//! The clouds' noise textures: made once, in the build, from `noise`.
//!
//! Two periodic 3D textures, as Schneider's Nubis has them (Schneider and
//! Vos, "The Real-time Volumetric Cloudscapes of Horizon Zero Dawn",
//! SIGGRAPH 2015 course "Advances in Real-Time Rendering in Games";
//! Schneider, "Real-Time Volumetric Cloudscapes", GPU Pro 7, chapter
//! 4.4, 2016):
//!
//! - **The shapes** (`LOW`), 128 texels to a side, four channels: red
//!   is Perlin-Worley, gradient noise whose low values are lifted by
//!   inverted Worley noise, so that it is billowy where plain gradient
//!   noise is smooth and its blobs are round; green, blue and alpha are
//!   inverted Worley noise in sums of three octaves, each sum twice as
//!   fine as the one before (`worley_sum`). The renderer reads the red
//!   at a layer's base for the columns that are clouds, and the other
//!   three where it is, for the billows on them.
//! - **The detail** (`HIGH`), 32 texels to a side: three such sums of
//!   Worley noise again, finer still, which eat into the clouds' edges.
//!
//! Every value is a pure function of the texel: a hash of the stream
//! `CLOUD_SHAPE` and of the texel's lattice cell, wrapped around the
//! period so that the texture tiles. A texture repeats every period, 5
//! km for cumulus; each layer sees it from a place of its own, and the
//! map of cover, which does not repeat, decides where cloud is, which
//! hides the repeat.
//!
//! Each texture is stored with its mipmaps, each level the mean of
//! eight texels of the one before, in bytes (`encode`): the build writes
//! them to `assets/clouds/noise.bin` (`//assets/clouds:noise`), the page
//! loads them, the renderer reads them, and `field` reads the same bytes
//! through `install`. A test holds the file to a SHA-256: a change of
//! the noise is a change of that number.
//!
//! **The file**: the four bytes `FSCN`, the version (a little-endian
//! u32, `VERSION`), then the shapes' levels from 128 down to 1 texel and
//! the detail's from 32 down to 1, each level its texels in x-fastest,
//! then y, then z order, four bytes a texel (RGBA). The detail's alpha
//! is 0.

use std::sync::OnceLock;

use noise::{CLOUD_SHAPE, Key, xxh32};

/// Texels along a side of the shapes' texture, and of the detail's.
pub const LOW: u32 = 128;
pub const HIGH: u32 = 32;

/// The file's version: what `encode` writes.
pub const VERSION: u32 = 1;

/// The cells along a period of the Perlin-Worley's gradient noise, its
/// octaves each twice as fine and half as strong.
const PERLIN_CELLS: [u32; 3] = [4, 8, 16];

/// The cells along a period of the first octave of each Worley sum of
/// the shapes: green, blue and alpha; the red's Worley is green's.
const LOW_WORLEY: [u32; 3] = [4, 8, 16];

/// The same for the detail: red, green and blue.
const HIGH_WORLEY: [u32; 3] = [2, 4, 8];

/// The weights of a Worley sum's three octaves.
pub const WORLEY_WEIGHTS: [f64; 3] = [0.625, 0.25, 0.125];

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// A whole number of the hash as a fraction from 0 up to 1.
fn unit(h: u32) -> f64 {
    (h >> 8) as f64 / 16_777_216.0
}

/// The twelve gradients of Perlin's improved noise (Perlin, "Improving
/// Noise", SIGGRAPH 2002): the middles of a cube's edges.
const GRADIENTS: [[f64; 3]; 12] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
];

/// Periodic gradient noise of `cells` cells along a period of `size`
/// texels, at the middle of texel `at`: about -1 to 1. The corners are
/// hashed by their place within the period.
fn periodic_gradient(key: Key, cells: u32, size: u32, at: [u32; 3]) -> f64 {
    let cell_size = size as f64 / cells as f64;
    let mut cell = [0u32; 3];
    let mut frac = [0.0; 3];
    for axis in 0..3 {
        let x = (at[axis] as f64 + 0.5) / cell_size;
        cell[axis] = x.floor() as u32;
        frac[axis] = x - x.floor();
    }
    let mut sum = 0.0;
    for corner in 0..8usize {
        let mut words = [0u32; 3];
        let mut weight = 1.0;
        let mut d = [0.0; 3];
        for axis in 0..3 {
            let further = (corner >> axis & 1) as u32;
            words[axis] = (cell[axis] + further) % cells;
            let t = fade(frac[axis]);
            weight *= if further == 1 { t } else { 1.0 - t };
            d[axis] = frac[axis] - further as f64;
        }
        let g = GRADIENTS[(xxh32(key.0, &words) % 12) as usize];
        sum += weight * (g[0] * d[0] + g[1] * d[1] + g[2] * d[2]);
    }
    sum
}

/// Periodic inverted Worley noise of `cells` cells along a period of
/// `size` texels at the middle of texel `at`: one less the distance to
/// the nearest of one point in each cell, in cells, at most 1 (Worley,
/// "A Cellular Texture Basis Function", SIGGRAPH 1996). 1 at a point, and
/// round blobs about each.
fn periodic_worley(key: Key, cells: u32, size: u32, at: [u32; 3]) -> f64 {
    let cell_size = size as f64 / cells as f64;
    let x: [f64; 3] = std::array::from_fn(|axis| (at[axis] as f64 + 0.5) / cell_size);
    let base: [i64; 3] = std::array::from_fn(|axis| x[axis].floor() as i64);
    let mut nearest = f64::INFINITY;
    for k in 0..27 {
        let o = [k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1];
        let c: [i64; 3] = std::array::from_fn(|axis| base[axis] + o[axis]);
        let words: [u32; 3] = std::array::from_fn(|axis| c[axis].rem_euclid(cells as i64) as u32);
        let h = xxh32(key.0, &words);
        // Three fractions from one hash and two more of it.
        let p = [unit(h), unit(xxh32(h, &[1])), unit(xxh32(h, &[2]))];
        let d2: f64 = (0..3).map(|axis| (c[axis] as f64 + p[axis] - x[axis]).powi(2)).sum();
        nearest = nearest.min(d2);
    }
    (1.0 - nearest.sqrt()).clamp(0.0, 1.0)
}

/// Three octaves of inverted Worley noise from `cells` cells, each twice
/// as fine, weighted by `WORLEY_WEIGHTS`: Nubis's Worley FBM.
fn worley_sum(key: Key, cells: u32, size: u32, at: [u32; 3]) -> f64 {
    (0..3).map(|o| WORLEY_WEIGHTS[o] * periodic_worley(key.octave(cells << o), cells << o, size, at)).sum()
}

/// What a texel of the shapes holds, 0 to 1: Perlin-Worley, and three
/// Worley sums.
pub fn low_texel(at: [u32; 3]) -> [f64; 4] {
    let key = CLOUD_SHAPE.key();
    let perlin_key = key.octave(1000);
    let (mut sum, mut total, mut amplitude) = (0.0, 0.0, 1.0);
    for &cells in &PERLIN_CELLS {
        sum += amplitude * periodic_gradient(perlin_key.octave(cells), cells, LOW, at);
        total += amplitude;
        amplitude *= 0.5;
    }
    // Gradient noise of three octaves stays within about ±0.6 of 0.
    let perlin = (0.5 + 0.8 * sum / total).clamp(0.0, 1.0);
    let worley = LOW_WORLEY.map(|cells| worley_sum(key, cells, LOW, at));
    // Perlin-Worley: the gradient noise from the Worley sum up to 1
    // (Schneider 2015, "remap(perlin, 0, 1, worley, 1)").
    let perlin_worley = worley[0] + perlin * (1.0 - worley[0]);
    [perlin_worley, worley[0], worley[1], worley[2]]
}

/// What a texel of the detail holds, 0 to 1: three Worley sums, and 0.
pub fn high_texel(at: [u32; 3]) -> [f64; 4] {
    let key = CLOUD_SHAPE.key().octave(2000);
    let w = HIGH_WORLEY.map(|cells| worley_sum(key, cells, HIGH, at));
    [w[0], w[1], w[2], 0.0]
}

fn byte(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// A texture's levels: the first of `size` texels to a side worked out
/// by `texel`, each one after it half as large, the mean of eight of the
/// one before, rounded.
fn levels(size: u32, texel: impl Fn([u32; 3]) -> [f64; 4] + Sync) -> Vec<Vec<[u8; 4]>> {
    let n = size as usize;
    let first: Vec<[u8; 4]> = (0..n * n * n).map(|k| texel([(k % n) as u32, (k / n % n) as u32, (k / (n * n)) as u32]).map(byte)).collect();
    let mut all = vec![first];
    let mut side = n;
    while side > 1 {
        let before = all.last().expect("a level");
        let half = side / 2;
        let mut next = vec![[0u8; 4]; half * half * half];
        for z in 0..half {
            for y in 0..half {
                for x in 0..half {
                    let mut sum = [0u32; 4];
                    for k in 0..8 {
                        let (i, j, l) = (2 * x + (k & 1), 2 * y + (k >> 1 & 1), 2 * z + (k >> 2));
                        let t = before[(l * side + j) * side + i];
                        for c in 0..4 {
                            sum[c] += t[c] as u32;
                        }
                    }
                    next[(z * half + y) * half + x] = sum.map(|s| ((s + 4) / 8) as u8);
                }
            }
        }
        all.push(next);
        side = half;
    }
    all
}

/// The file: see the module's documentation.
pub fn encode() -> Vec<u8> {
    let mut out = b"FSCN".to_vec();
    out.extend_from_slice(&VERSION.to_le_bytes());
    for level in levels(LOW, low_texel).into_iter().chain(levels(HIGH, high_texel)) {
        out.extend(level.into_iter().flatten());
    }
    out
}

/// The bytes a texture of `size` texels to a side takes with its levels.
pub fn texture_bytes(size: u32) -> usize {
    let mut total = 0;
    let mut side = size as usize;
    loop {
        total += side * side * side * 4;
        if side == 1 {
            return total;
        }
        side /= 2;
    }
}

/// The textures as the file has them: their first levels, and the whole
/// file's levels for the renderer.
pub struct Tables {
    /// The shapes' first level, then the detail's.
    pub low: Vec<[u8; 4]>,
    pub high: Vec<[u8; 4]>,
    /// The file, for the renderer, which uploads every level.
    pub bytes: Vec<u8>,
}

impl Tables {
    /// Reads the file, checking its header and length.
    pub fn decode(bytes: &[u8]) -> Result<Tables, String> {
        let want = 8 + texture_bytes(LOW) + texture_bytes(HIGH);
        if bytes.len() != want || &bytes[..4] != b"FSCN" {
            return Err(format!("not the clouds' noise: {} bytes, wanted {want} beginning FSCN", bytes.len()));
        }
        let version = u32::from_le_bytes(bytes[4..8].try_into().expect("four bytes"));
        if version != VERSION {
            return Err(format!("the clouds' noise is version {version}, wanted {VERSION}"));
        }
        let texels = |from: usize, size: u32| -> Vec<[u8; 4]> {
            let n = (size * size * size) as usize;
            bytes[from..from + 4 * n].chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()
        };
        let low = texels(8, LOW);
        let high = texels(8 + texture_bytes(LOW), HIGH);
        Ok(Tables { low, high, bytes: bytes.to_vec() })
    }

    /// Where the detail's levels begin in the file.
    pub fn high_offset() -> usize {
        8 + texture_bytes(LOW)
    }
}

static INSTALLED: OnceLock<Tables> = OnceLock::new();

/// Gives the field the textures, from the file. The first call wins:
/// the file is the same for every caller, being a function of nothing.
pub fn install(bytes: &[u8]) -> Result<(), String> {
    let tables = Tables::decode(bytes)?;
    let _ = INSTALLED.set(tables);
    Ok(())
}

/// The textures the field reads: those installed, or else made here
/// once, which takes some seconds.
pub fn installed() -> &'static Tables {
    INSTALLED.get_or_init(|| Tables::decode(&encode()).expect("the encoding decodes"))
}

/// A texture of `size` texels to a side between its texels, as a GPU
/// filters it: the texel values at whole numbers plus a half of `c`,
/// texels, mixed linearly, wrapping around; 0 to 1 in each channel.
pub fn sample(texels: &[[u8; 4]], size: u32, c: [f64; 3]) -> [f64; 4] {
    mixed(texels, size, c, |t| t)
}

/// The red channel by itself, for the cirrus field's directional reads.
pub(crate) fn sample_red(texels: &[[u8; 4]], size: u32, c: [f64; 3]) -> f64 {
    mixed::<1>(texels, size, c, |t| t)[0]
}

/// The same mixed smoothly: each way by the cubic 3t² - 2t³ of the way
/// from one texel to the next, which has no crease at a texel as a
/// straight line has (Quilez, "Texture repetition"/"Improved texture
/// interpolation", iquilezles.org, 2010). A crease in the field is a
/// plane through every cloud, and the light shows it as a line on every
/// flank it crosses. The GPU has it from one linear read, its place
/// moved within the texel (`cloud_smooth_at` in clouds.wgsl).
pub fn sample_smooth(texels: &[[u8; 4]], size: u32, c: [f64; 3]) -> [f64; 4] {
    mixed(texels, size, c, |t| t * t * (3.0 - 2.0 * t))
}

/// The uniform cubic B-spline's weights for the four texels around a
/// place `t` of the way from the second's middle to the third's.
fn bspline(t: f64) -> [f64; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [(1.0 - t).powi(3) / 6.0, (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0, (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0, t3 / 6.0]
}

/// The texture at `c` by the tricubic B-spline over the 64 texels
/// around, which has continuous slopes and curvature, where a linear
/// filter creases at every texel and a smoothed one flattens there: the
/// columns' outlines are its contours, and a crease or a flat in them
/// is a terrace on every tower's flank. The GPU has it from eight linear
/// reads (Sigg and Hadwiger, "Fast Third-Order Texture Filtering", GPU
/// Gems 2, chapter 20, 2005; `cloud_spline_at` in clouds.wgsl).
pub fn sample_spline(texels: &[[u8; 4]], size: u32, c: [f64; 3]) -> [f64; 4] {
    let at: [f64; 3] = c.map(|x| x - 0.5);
    let base = at.map(|x| x.floor());
    let w: [[f64; 4]; 3] = std::array::from_fn(|a| bspline(at[a] - base[a]));
    let s = size as usize;
    let mut sum = [0.0; 4];
    for k in 0..4 {
        for j in 0..4 {
            for i in 0..4 {
                let o = [i, j, k];
                let t: [usize; 3] = std::array::from_fn(|a| (base[a] + o[a] as f64 - 1.0).rem_euclid(size as f64) as usize);
                let weight = w[0][i] * w[1][j] * w[2][k];
                let texel = texels[(t[2] * s + t[1]) * s + t[0]];
                for ch in 0..4 {
                    sum[ch] += weight * texel[ch] as f64 / 255.0;
                }
            }
        }
    }
    sum
}

fn mixed<const CHANNELS: usize>(texels: &[[u8; 4]], size: u32, c: [f64; 3], shape: impl Fn(f64) -> f64) -> [f64; CHANNELS] {
    let at: [f64; 3] = c.map(|x| x - 0.5);
    let base = at.map(|x| x.floor());
    let s = size as usize;
    let nodes: [[usize; 2]; 3] = base.map(|b| {
        let lo = b.rem_euclid(size as f64) as usize;
        [lo, (lo + 1) % s]
    });
    let weights: [[f64; 2]; 3] = std::array::from_fn(|a| {
        let f = shape(at[a] - base[a]);
        [1.0 - f, f]
    });
    let mut sum = [0.0; CHANNELS];
    for corner in 0..8usize {
        let (x, y, z) = (corner & 1, corner >> 1 & 1, corner >> 2);
        let weight = weights[0][x] * weights[1][y] * weights[2][z];
        if weight > 0.0 {
            let index = (nodes[2][z] * s + nodes[1][y]) * s + nodes[0][x];
            let t = texels[index];
            for ch in 0..CHANNELS {
                sum[ch] += weight * t[ch] as f64 / 255.0;
            }
        }
    }
    sum
}

/// The share of the shapes' red, the Perlin-Worley, at or below each of
/// its 256 values, over every texel of the first level: for setting the
/// threshold at which a layer covers as much of the sky as it should
/// (`field::threshold`). `cdf[v]` is the share at or below `v / 255`.
pub fn red_distribution(texels: &[[u8; 4]]) -> [f64; 256] {
    let mut counts = [0u64; 256];
    for t in texels {
        counts[t[0] as usize] += 1;
    }
    let mut cdf = [0.0; 256];
    let mut running = 0u64;
    for v in 0..256 {
        running += counts[v];
        cdf[v] = running as f64 / texels.len() as f64;
    }
    cdf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_noise_tiles_and_stays_in_range() {
        // Worley and gradient noise wrap around their period.
        let key = CLOUD_SHAPE.key();
        for at in [[0u32, 5, 17], [127, 0, 64], [3, 127, 127]] {
            let w = periodic_worley(key, 8, LOW, at);
            assert!((0.0..=1.0).contains(&w));
            let g = periodic_gradient(key, 4, LOW, at);
            assert!(g.abs() < 1.5, "{g}");
        }
        // Across the period's end the noise goes on smoothly: the last
        // texel and the first are as close as two neighbours inside.
        let step = |a: [u32; 3], b: [u32; 3]| (low_texel(a)[0] - low_texel(b)[0]).abs();
        assert!(step([127, 40, 40], [0, 40, 40]) < 0.1);
        assert!(step([40, 127, 40], [40, 0, 40]) < 0.1);
        assert!(step([40, 40, 127], [40, 40, 0]) < 0.1);
    }

    #[test]
    fn a_level_is_the_mean_of_the_one_before() {
        let l = levels(4, |at| [at[0] as f64 / 3.0, at[1] as f64 / 3.0, at[2] as f64 / 3.0, 1.0]);
        assert_eq!(l.len(), 3);
        assert_eq!(l[2], vec![[128, 128, 128, 255]]);
    }

    #[test]
    fn the_filter_mixes_neighbouring_texels() {
        let texels: Vec<[u8; 4]> = (0..8).map(|k| [if k & 1 == 1 { 255 } else { 0 }, 0, 0, 0]).collect();
        // Halfway between texel 0's middle and texel 1's, and on texel 1.
        assert!((sample(&texels, 2, [1.0, 0.5, 0.5])[0] - 0.5).abs() < 1e-12);
        assert!((sample(&texels, 2, [1.5, 0.5, 0.5])[0] - 1.0).abs() < 1e-12);
        // Wrapping round.
        assert!((sample(&texels, 2, [2.5, 0.5, 0.5])[0]).abs() < 1e-12);
    }
}
