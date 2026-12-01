//! Spectra of samples, for the tests and the spectrograms of `listen`:
//! a radix-2 FFT and a Hann window. Not used by the synthesiser.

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
}
