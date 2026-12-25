//! Spectra of samples, for the tests and the spectrograms of `listen`:
//! a radix-2 FFT and a Hann window, and A-weighted levels. Not used by the synthesiser.

/// The discrete Fourier transform of `re` + i `im` in place (length a
/// power of two): X_k = sum_n x_n exp(-2 pi i k n / N).
pub fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    assert!(n.is_power_of_two() && im.len() == n);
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
        let angle = -std::f64::consts::TAU / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (angle * k as f64).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (xr, xi) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - xr;
                im[b] = im[a] - xi;
                re[a] += xr;
                im[a] += xi;
            }
        }
        len <<= 1;
    }
}

/// The one-sided power spectrum of `x` under a Hann window, scaled so
/// that a sine of amplitude A at a bin's centre has A^2 / 2 summed over
/// the bins about it, and white noise of variance s^2 has s^2 summed
/// over all bins: mean square per bin, `x.len() / 2 + 1` of them.
pub fn power(x: &[f32]) -> Vec<f64> {
    let n = x.len();
    let window: Vec<f64> = (0..n).map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()).collect();
    let energy: f64 = window.iter().map(|w| w * w).sum();
    let mut re: Vec<f64> = x.iter().zip(&window).map(|(x, w)| *x as f64 * w).collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    (0..=n / 2)
        .map(|k| {
            let p = (re[k] * re[k] + im[k] * im[k]) / (n as f64 * energy);
            if k == 0 || k == n / 2 { p } else { 2.0 * p }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sine_has_its_mean_square() {
        let n = 4096;
        let x: Vec<f32> = (0..n).map(|i| (2.0 * (std::f64::consts::TAU * 100.0 * i as f64 / n as f64).sin()) as f32).collect();
        let p = super::power(&x);
        let total: f64 = p[95..106].iter().sum();
        assert!((total - 2.0).abs() < 1e-3, "{total}");
    }

    /// ISO 9613-2:1996 Table 2, 20 degrees and 70 %, dB a kilometre.
    #[test]
    fn the_air_takes_what_iso_9613_says() {
        for (f, db) in [(125.0, 0.3), (250.0, 1.1), (500.0, 2.8), (1000.0, 5.0), (2000.0, 9.0), (4000.0, 22.9), (8000.0, 76.6)] {
            let got = 1000.0 * super::absorption_at(f, 293.15, 70.0);
            assert!((got - db).abs() < 0.05 + 0.02 * db, "{f} Hz: {got} dB/km, the table {db}");
        }
    }

    #[test]
    fn a_tone_comes_through_the_air_as_much_weaker() {
        let x: Vec<f32> = (0..4096).map(|i| (std::f64::consts::TAU * 341.0 * i as f64 / 4096.0).sin() as f32).collect();
        let y = super::through_air(&x, 48_000.0, 300.0);
        let left = 10f64.powf(-super::absorption(341.0 * 48_000.0 / 4096.0) * 300.0 / 20.0) as f32;
        assert!(x.iter().zip(&y).all(|(a, b)| (a * left - b).abs() < 1e-5));
    }

    #[test]
    fn a_resonance_raises_its_own_frequency() {
        let tone = |k: f64| -> Vec<f32> { (0..4096).map(|i| (std::f64::consts::TAU * k * i as f64 / 4096.0).sin() as f32).collect() };
        let resonance = [[341.0 * 48_000.0 / 4096.0, 6.0, 5.0]];
        for (k, db, within) in [(341.0, 6.0, 0.01), (34.0, 0.0, 0.1), (1700.0, 0.0, 0.1)] {
            let (x, y) = (tone(k), super::coloured(&tone(k), 48_000.0, &resonance));
            let power = |x: &[f32]| x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
            assert!((10.0 * (power(&y) / power(&x)).log10() - db).abs() < within);
        }
    }
}

/// What the air takes of a tone at `f` Hz, dB a metre, at 15 degrees Celsius,
/// 70 % relative humidity and one atmosphere: ISO 9613-1:1993 eqs. (3) to
/// (5), with the saturation pressure of its eq. (B.3).
pub fn absorption(f: f64) -> f64 {
    absorption_at(f, 288.15, 70.0)
}

pub fn absorption_at(f: f64, kelvin: f64, humidity: f64) -> f64 {
    let t = kelvin / 293.15;
    let h = humidity * 10f64.powf(-6.8346 * (273.16 / kelvin).powf(1.261) + 4.6151);
    let oxygen = 24.0 + 4.04e4 * h * (0.02 + h) / (0.391 + h);
    let nitrogen = t.powf(-0.5) * (9.0 + 280.0 * h * (-4.170 * (t.powf(-1.0 / 3.0) - 1.0)).exp());
    let relaxing = 0.01275 * (-2239.1 / kelvin).exp() / (oxygen + f * f / oxygen) + 0.1068 * (-3352.0 / kelvin).exp() / (nitrogen + f * f / nitrogen);
    8.686 * f * f * (1.84e-11 * t.sqrt() + t.powf(-2.5) * relaxing)
}

/// `x`, sampled `rate` times a second, after `metres` of that air.
pub fn through_air(x: &[f32], rate: f64, metres: f64) -> Vec<f32> {
    filtered(x, rate, |f| -absorption(f) * metres)
}

/// `x` through resonances, each its frequency, Hz, its gain there, dB, and
/// its Q: the bells of `model::Cabin::resonances`, without their phase.
pub fn coloured(x: &[f32], rate: f64, resonances: &[[f64; 3]]) -> Vec<f32> {
    let bell = |f: f64, [at, db, q]: [f64; 3]| {
        let (a, x) = (10f64.powf(db / 40.0), f / at);
        20.0 * ((1.0 - x * x).hypot(x * a / q) / (1.0 - x * x).hypot(x / (a * q))).log10()
    };
    filtered(x, rate, |f| resonances.iter().map(|r| bell(f, *r)).sum())
}

/// `x` as a camera hears it that leaves out what is below `low`, Hz: 24 dB an octave.
pub fn above(x: &[f32], rate: f64, low: f64) -> Vec<f32> {
    filtered(x, rate, |f| -10.0 * (1.0 + (low / f.max(1.0)).powi(8)).log10())
}

/// How far a band stands out, dB: its mean density over that of the two bands
/// beside it, each as wide as it.
pub fn prominence(x: &[f32], rate: f64, at: f64, width: f64) -> f64 {
    const N: usize = 8192;
    let (mut inside, mut beside) = ((0.0, 0), (0.0, 0));
    for a in (0..).map(|k| k * N / 4).take_while(|a| a + N <= x.len()) {
        for (k, p) in power(&x[a..a + N]).iter().enumerate() {
            let off = (k as f64 * rate / N as f64 - at).abs();
            let sum = if off <= width / 2.0 {
                &mut inside
            } else if off <= 1.5 * width {
                &mut beside
            } else {
                continue;
            };
            *sum = (sum.0 + p, sum.1 + 1);
        }
    }
    let mean = |(sum, n): (f64, i32)| (sum / n.max(1) as f64).max(1e-30);
    10.0 * (mean(inside) / mean(beside)).log10()
}

/// `x` with only what is from `low` to `high`, Hz.
pub fn between(x: &[f32], rate: f64, low: f64, high: f64) -> Vec<f32> {
    filtered(x, rate, |f| if (low..=high).contains(&f) { 0.0 } else { -200.0 })
}

/// `x` with each frequency, Hz, changed by `gain`, dB.
fn filtered(x: &[f32], rate: f64, gain: impl Fn(f64) -> f64) -> Vec<f32> {
    let n = x.len().next_power_of_two();
    let mut re: Vec<f64> = x.iter().map(|v| *v as f64).chain(std::iter::repeat(0.0)).take(n).collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    for k in 0..n {
        let f = k.min(n - k) as f64 * rate / n as f64;
        let left = 10f64.powf(gain(f) / 20.0);
        // Conjugated, so that the transform again is the inverse one.
        (re[k], im[k]) = (re[k] * left, -im[k] * left);
    }
    fft(&mut re, &mut im);
    re[..x.len()].iter().map(|v| (v / n as f64) as f32).collect()
}

/// A-weighting, IEC 61672-1:2013 eq. (E.6), dB.
pub fn a_weight(f: f64) -> f64 {
    let f2 = f * f;
    let ra = 12194f64.powi(2) * f2 * f2
        / ((f2 + 20.6f64.powi(2)) * ((f2 + 107.7f64.powi(2)) * (f2 + 737.9f64.powi(2))).sqrt() * (f2 + 12194f64.powi(2)));
    20.0 * ra.log10() + 2.00
}

/// The A-weighted level of what the model says is heard, dB(A): tones
/// at their frequencies, the bands by their filters' shapes.
pub fn level_a(v: &crate::Voices) -> f64 {
    // Through the canopy's low-pass, for a listener inside.
    let canopy = |f: f64| if v.cabin > 0.0 { 1.0 / (1.0 + (f / v.cabin).powi(2)) } else { 1.0 };
    let weight = |f: f64| 10f64.powf(a_weight(f) / 10.0) * canopy(f);
    let mut energy = 0.0;
    for (m, t) in v.harmonics.iter().enumerate() {
        let f = (m + 1) as f64 * v.blade_passing;
        energy += t.amplitude().powi(2) / 2.0 * weight(f);
    }
    // The engine's reaches a listener inside by the structure as well.
    let engine = |f: f64| weight(f) + v.engine * v.engine * 10f64.powf(a_weight(f) / 10.0);
    energy += v.whines.iter().map(|t| t.level.powi(2) / 2.0 * engine(t.frequency.max(1.0))).sum::<f64>();
    energy += v.rings.iter().map(|t| t.level.powi(2) * engine(t.frequency.max(1.0))).sum::<f64>();
    for (turns, levels) in v.buzz.turns.iter().zip(v.buzz.levels).filter(|(_, l)| l.iter().any(|l| *l > 0.0)) {
        for n in 1..=crate::fan::BUZZ_ORDERS {
            let square: f64 = levels.iter().enumerate().map(|(h, l)| l * l * crate::fan::order(h, n, v.buzz.blades)).sum();
            energy += square * engine(n as f64 * turns);
        }
    }
    for (i, t) in v.exhaust.0.iter().enumerate() {
        energy += t.amplitude().powi(2) / 2.0 * engine(((i + 1) as f64 * v.cycle).max(1.0));
    }
    // The shaft's tone is given where the listener is.
    for (i, k) in crate::synth::SHAFT_HARMONICS.iter().enumerate() {
        energy += (v.shaft * k).powi(2) / 2.0 * 10f64.powf(a_weight(((i + 1) as f64 * v.shaft_frequency).max(1.0)) / 10.0);
    }
    // What the structure carries in is heard as it is.
    for (m, t) in v.structure.iter().enumerate() {
        let f = (m + 1) as f64 * v.blade_passing;
        energy += t.amplitude().powi(2) / 2.0 * 10f64.powf(a_weight(f) / 10.0);
    }
    for (i, b) in v.bands.iter().enumerate() {
        if b.rms == 0.0 {
            continue;
        }
        // The wall's pressure reaches the cockpit by its own paths, not
        // through the canopy.
        let weight = |f: f64| match i {
            crate::model::WALL | crate::model::RAIN => 10f64.powf(a_weight(f) / 10.0),
            crate::model::CORE | crate::model::JET | crate::model::HISS | crate::model::SHOCK => engine(f),
            _ => weight(f),
        };
        // The band's shape on a log grid, normalised to its rms.
        let (mut total, mut weighted) = (0.0, 0.0);
        for k in 0..400 {
            let f = 10f64.powf(1.0 + 3.3 * k as f64 / 400.0);
            let shape = f * f / (f * f + b.low * b.low) * b.high * b.high / (f * f + b.high * b.high) * f; // per log-frequency
            let shape = if b.end > 0.0 { shape / (1.0 + (f / b.end).powi(2)) } else { shape };
            total += shape;
            weighted += shape * weight(f);
        }
        energy += b.rms * b.rms * weighted / total;
    }
    10.0 * (energy / 4e-10).log10()
}
