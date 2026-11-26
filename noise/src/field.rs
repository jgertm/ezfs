//! Smooth fields over a lattice: value noise, gradient noise, and
//! fractal sums of either, on two, three or four axes.
//!
//! Everything up to a lattice point's hash is whole-number arithmetic,
//! the same bits here and in `render/shaders/noise.wgsl`. Only the
//! interpolation between lattice points is floating point: f64 here,
//! f32 in a shader, and rounded as each GPU rounds. So a field is the
//! same content everywhere, to a few parts in a million of its range,
//! and not the same bits.

use crate::hash::xxh32;
use crate::lattice::Point;
use crate::stream::Key;

/// Ken Perlin's fade, 6t^5 - 15t^4 + 10t^3 ("Improving Noise", SIGGRAPH
/// 2002): how far towards the next lattice point a field has gone at `t`
/// of the way there. Its first and second derivatives are zero at both
/// ends, so a field has no creases along cell faces.
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// The sum over the corners of the cell `p` is in of `at(hash of the
/// corner, offset of p from the corner)`, each weighted by how near `p`
/// is to it. Corner `i` is a cell further along axis `a` where bit `a`
/// of `i` is set.
fn interpolated<const N: usize>(key: Key, p: Point<N>, at: impl Fn(u32, [f64; N]) -> f64) -> f64 {
    const { assert!(N >= 2 && N <= 4, "noise is on two, three or four axes") };
    let mut sum = 0.0;
    for corner in 0..1usize << N {
        let mut cell = [0u32; N];
        let mut offset = [0.0; N];
        let mut weight = 1.0;
        for axis in 0..N {
            let further = corner >> axis & 1;
            cell[axis] = (p.cell[axis] as u32).wrapping_add(further as u32);
            offset[axis] = p.frac[axis] - further as f64;
            let towards = fade(p.frac[axis]);
            weight *= if further == 1 { towards } else { 1.0 - towards };
        }
        sum += weight * at(xxh32(key.0, &cell), offset);
    }
    sum
}

/// Value noise at `p`: each lattice point has a value from 0 up to but
/// not 1, the top 24 bits of its hash, which an f32 holds exactly; in
/// between, the values of the cell's corners are interpolated. From 0 to
/// 1, mean a half.
pub fn value<const N: usize>(key: Key, p: Point<N>) -> f64 {
    interpolated(key, p, |hash, _| (hash >> 8) as f64 / 16_777_216.0)
}

/// The slope a lattice point's gradient gives along `d`, the offset from
/// it, the gradient chosen by the top bits of the point's hash.
///
/// On three axes these are Perlin's twelve gradients, the directions
/// from a cube's centre to the middles of its edges, chosen from sixteen
/// as his reference implementation does ("Improving Noise", 2002). On
/// two axes they are the same with the third dropped, as in Gustavson,
/// "Simplex noise demystified" (2005). On four they are the thirty-two
/// directions to the middles of a hypercube's edges, one axis zero and
/// the others ±1, as in Perlin's and Gustavson's four-dimensional noise,
/// divided by 1.5 so that the noise has the range it has on three axes.
fn slope<const N: usize>(hash: u32, d: [f64; N]) -> f64 {
    let signed = |x: f64, negative: u32| if negative != 0 { -x } else { x };
    if N == 4 {
        let h = hash >> 27;
        // The axis left out, and the three that remain, in order.
        let out = h >> 3;
        let a = if out == 0 { d[1] } else { d[0] };
        let b = if out <= 1 { d[2] } else { d[1] };
        let c = if out == 3 { d[2] } else { d[3] };
        (signed(a, h & 1) + signed(b, h & 2) + signed(c, h & 4)) / 1.5
    } else {
        let h = hash >> 28;
        let (x, y, z) = (d[0], d[1], if N == 3 { d[2] } else { 0.0 });
        let u = if h < 8 { x } else { y };
        let v = if h < 4 {
            y
        } else if h == 12 || h == 14 {
            x
        } else {
            z
        };
        signed(u, h & 1) + signed(v, h & 2)
    }
}

/// Gradient noise at `p`, Perlin's: each lattice point has a gradient
/// and the value zero; in between, the slopes of the cell's corners are
/// interpolated. Zero mean, about -1 to 1 (`//noise:quality_test` holds
/// it within 1.1), and with less energy at low frequencies than value
/// noise, which shows as fewer blobs the size of several cells.
pub fn gradient<const N: usize>(key: Key, p: Point<N>) -> f64 {
    interpolated(key, p, slope)
}

/// A fractal sum of `noise` (`value` or `gradient`): `octaves` terms,
/// each on a lattice twice as fine as the one before, with a key of its
/// own, and `gain` times its amplitude; divided by the sum of the
/// amplitudes, so the range is the noise's own.
///
/// The lattices are exactly twice as fine, not about twice: each term's
/// cells are then whole-number arithmetic on the first's.
pub fn fractal<const N: usize>(
    noise: impl Fn(Key, Point<N>) -> f64,
    key: Key,
    p: Point<N>,
    octaves: u32,
    gain: f64,
) -> f64 {
    let (mut sum, mut total, mut amplitude) = (0.0, 0.0, 1.0);
    for octave in 0..octaves {
        sum += amplitude * noise(key.octave(octave), p.octave(octave));
        total += amplitude;
        amplitude *= gain;
    }
    sum / total
}
