//! How random the hash is where it is used: on neighbouring cells of a
//! lattice, in neighbouring streams, epochs and octaves. And that the
//! fields made of it have the ranges they are said to have.

use noise::{CLOUD_COVER, Key, Point, STREAMS, Stream, TURBULENCE, fractal, gradient, value, xxh32};

/// The cells of a block of lattice with `side` cells along each of
/// `axes` axes, from a corner far from the origin, as an ECEF lattice's
/// cells are, and across the planes where coordinates change sign.
fn block(axes: usize, side: i32, corner: i32) -> Vec<Vec<u32>> {
    (0..side.pow(axes as u32))
        .map(|i| (0..axes).map(|axis| (corner + i / side.pow(axis as u32) % side) as u32).collect())
        .collect()
}

/// Blocks of about 65,000 cells on two, three and four axes.
fn blocks() -> Vec<(usize, i32, i32)> {
    [(2usize, 256), (3, 40), (4, 16)]
        .into_iter()
        .flat_map(|(axes, side)| [-side / 2, 21_000_000, -1_500_000_000].map(|corner| (axes, side, corner)))
        .collect()
}

/// Pearson's chi-square of `counts` against all bins being equally
/// likely, as standard deviations from its mean: with k bins it has
/// k - 1 degrees of freedom, mean k - 1 and variance 2(k - 1).
fn chi_square(counts: &[u32]) -> f64 {
    let expected = counts.iter().sum::<u32>() as f64 / counts.len() as f64;
    let chi: f64 = counts.iter().map(|&n| (n as f64 - expected).powi(2) / expected).sum();
    let freedom = (counts.len() - 1) as f64;
    (chi - freedom) / (2.0 * freedom).sqrt()
}

/// The correlation of two series.
fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let (mean_a, mean_b) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let cov: f64 = a.iter().zip(b).map(|(a, b)| (a - mean_a) * (b - mean_b)).sum();
    let var = |x: &[f64], mean: f64| x.iter().map(|x| (x - mean).powi(2)).sum::<f64>();
    cov / (var(a, mean_a) * var(b, mean_b)).sqrt()
}

fn unit(hash: u32) -> f64 {
    hash as f64 / 4_294_967_296.0
}

/// Every byte of the hash is evenly spread over the cells of a block:
/// chi-square over its 256 values, within five standard deviations of
/// what chance gives (too even is as wrong as too uneven).
#[test]
fn lattice_values_are_uniform() {
    for stream in STREAMS {
        for (axes, side, corner) in blocks() {
            let hashes: Vec<u32> = block(axes, side, corner).iter().map(|cell| xxh32(stream.key().0, cell)).collect();
            for byte in 0..4 {
                let mut counts = [0u32; 256];
                hashes.iter().for_each(|hash| counts[(hash >> (8 * byte) & 0xff) as usize] += 1);
                let off = chi_square(&counts);
                assert!(off.abs() < 5.0, "{} on {axes} axes from {corner}, byte {byte}: {off:.1} sd", stream.name);
            }
        }
    }
}

/// A cell's value says nothing about its neighbours': along each axis,
/// along every diagonal, and two cells along. Over n pairs chance gives
/// a correlation of about 1/sqrt(n), 0.004 here; five times that passes.
#[test]
fn neighbouring_cells_are_uncorrelated() {
    let key = TURBULENCE.key().0;
    for (axes, side, corner) in blocks() {
        let cells = block(axes, side, corner);
        let here: Vec<f64> = cells.iter().map(|cell| unit(xxh32(key, cell))).collect();
        // Every step of -1, 0 or 1 along each axis but none, and 2 along one.
        let near = (1..3usize.pow(axes as u32)).map(|i| (0..axes).map(|a| (i / 3usize.pow(a as u32) % 3) as i32 - 1).collect::<Vec<_>>());
        let far = (0..axes).map(|axis| (0..axes).map(|a| if a == axis { 2 } else { 0 }).collect::<Vec<_>>());
        for step in near.filter(|step| step.iter().any(|&s| s != 0)).chain(far) {
            let there: Vec<f64> = cells
                .iter()
                .map(|cell| unit(xxh32(key, &cell.iter().zip(&step).map(|(c, s)| c.wrapping_add(*s as u32)).collect::<Vec<_>>())))
                .collect();
            let r = correlation(&here, &there);
            assert!(r.abs() < 0.02, "{axes} axes from {corner}, step {step:?}: correlation {r:.4}");
        }
    }
}

/// Changing one bit of a cell's coordinates or of the key changes each
/// bit of the hash half the time.
#[test]
fn one_bit_in_changes_half_the_bits_out() {
    let cells = block(3, 16, 21_000_000);
    for word in 0..4 {
        for bit in 0..32 {
            let mut flips = [0u32; 32];
            for cell in &cells {
                let mut input = [TURBULENCE.key().0, cell[0], cell[1], cell[2]];
                let before = xxh32(input[0], &input[1..]);
                input[word] ^= 1 << bit;
                let changed = before ^ xxh32(input[0], &input[1..]);
                (0..32).for_each(|out| flips[out] += changed >> out & 1);
            }
            for (out, &n) in flips.iter().enumerate() {
                let share = n as f64 / cells.len() as f64;
                // 4096 trials: a standard deviation is 0.008.
                assert!((share - 0.5).abs() < 0.05, "word {word} bit {bit} changes bit {out} {share:.3} of the time");
            }
        }
    }
}

/// Streams, versions of a stream, epochs and octaves are unrelated: the
/// same cells under two keys are uncorrelated, value for value.
#[test]
fn streams_are_independent() {
    let cells = block(3, 40, 21_000_000);
    let under = |key: Key| cells.iter().map(|cell| unit(xxh32(key.0, cell))).collect::<Vec<f64>>();
    let mut keys: Vec<(String, Key)> = STREAMS.iter().map(|s| (s.name.to_string(), s.key())).collect();
    let next_version = Stream { version: CLOUD_COVER.version + 1, ..CLOUD_COVER };
    keys.push(("the next version of CLOUD_COVER".into(), next_version.key()));
    for i in 0..4 {
        keys.push((format!("epoch {i}"), CLOUD_COVER.key().epoch(3_000_000 + i)));
        keys.push((format!("octave {i}"), CLOUD_COVER.key().octave(i as u32)));
    }
    let values: Vec<Vec<f64>> = keys.iter().map(|(_, key)| under(*key)).collect();
    for a in 0..keys.len() {
        for b in a + 1..keys.len() {
            let r = correlation(&values[a], &values[b]);
            assert!(r.abs() < 0.02, "{} and {}: correlation {r:.4}", keys[a].0, keys[b].0);
            // Nor is one the other moved by a cell.
            let r = correlation(&values[a][1..], &values[b][..cells.len() - 1]);
            assert!(r.abs() < 0.02, "{} and {} a cell along: correlation {r:.4}", keys[a].0, keys[b].0);
        }
    }
}

/// Places spread through many cells, on `N` axes.
fn places<const N: usize>(count: u32) -> impl Iterator<Item = Point<N>> {
    (0..count).map(|i| Point::new(std::array::from_fn(|axis| unit(xxh32(N as u32, &[i, axis as u32])) * 600.0 - 300.0)))
}

/// The fields have the ranges and means they are documented with.
#[test]
fn fields_keep_to_their_ranges() {
    fn check<const N: usize>() {
        let key = TURBULENCE.key();
        let stats = |f: &dyn Fn(Point<N>) -> f64| {
            let values: Vec<f64> = places::<N>(200_000).map(f).collect();
            let mean = values.iter().sum::<f64>() / values.len() as f64;
            (values.iter().cloned().fold(f64::MAX, f64::min), mean, values.iter().cloned().fold(f64::MIN, f64::max))
        };
        let (least, mean, most) = stats(&|p| value(key, p));
        assert!(least >= 0.0 && most < 1.0 && (mean - 0.5).abs() < 0.01, "value on {N} axes: {least} {mean} {most}");
        assert!(least < 0.1 && most > 0.9, "value on {N} axes uses its range: {least} to {most}");
        let (least, mean, most) = stats(&|p| gradient(key, p));
        assert!(least > -1.1 && most < 1.1 && mean.abs() < 0.01, "gradient on {N} axes: {least} {mean} {most}");
        assert!(least < -0.6 && most > 0.6, "gradient on {N} axes uses its range: {least} to {most}");
        let (least, mean, most) = stats(&|p| fractal(gradient, key, p, 5, 0.5));
        assert!(least > -1.1 && most < 1.1 && mean.abs() < 0.01, "fractal on {N} axes: {least} {mean} {most}");
        let (least, mean, most) = stats(&|p| fractal(value, key, p, 5, 0.5));
        assert!(least >= 0.0 && most < 1.0 && (mean - 0.5).abs() < 0.01, "fractal value on {N} axes: {least} {mean} {most}");
    }
    check::<2>();
    check::<3>();
    check::<4>();
}

/// At a lattice point value noise is the point's value and gradient
/// noise is zero, and one octave is the noise itself.
#[test]
fn lattice_points_have_their_values() {
    let key = TURBULENCE.key();
    for cell in [[4, -9, 33], [-21_000_000, 0, 7]] {
        let p = Point { cell, frac: [0.0; 3] };
        assert_eq!(value(key, p), (xxh32(key.0, &cell.map(|c| c as u32)) >> 8) as f64 / 16_777_216.0);
        assert_eq!(gradient(key, p), 0.0);
    }
    let p = Point::new([0.3, 7.9, -2.2]);
    assert_eq!(fractal(value, key, p, 1, 0.5), value(key.octave(0), p));
}
