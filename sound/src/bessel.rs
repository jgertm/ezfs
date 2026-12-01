//! Bessel functions of the first kind and integer order, J_n(x), for the
//! propeller's harmonics (`model`): orders up to a few hundred, arguments
//! from zero to beyond the order (a supersonic tip).
//!
//! Miller's backward recurrence (Abramowitz and Stegun, Handbook of
//! Mathematical Functions, 1964, 9.12, "Use of recurrence relations"):
//! J_{k-1} = (2k/x) J_k - J_{k+1}, run down from an order well above both
//! n and x with arbitrary starting values, which the downward direction
//! makes converge on the minimal solution, normalised by
//! 1 = J_0 + 2 (J_2 + J_4 + ...) (A&S 9.1.46).

/// J_n(x) for x >= 0.
pub fn j(n: u32, x: f64) -> f64 {
    if x <= 0.0 {
        return if n == 0 { 1.0 } else { 0.0 };
    }
    let n = n as usize;
    // Where to start: above the order and the argument by enough that the
    // recurrence has forgotten its starting values (A&S 9.12; Numerical
    // Recipes' bessj takes 2 (n + sqrt(40 n)) for x below n).
    let top = {
        let m = n.max(x.ceil() as usize);
        let m = m + 20 + (40.0 * m as f64).sqrt() as usize;
        m + (m & 1)
    };
    let (mut above, mut here) = (0.0f64, 1e-300f64);
    let (mut sum, mut wanted) = (0.0f64, 0.0f64);
    for k in (1..=top).rev() {
        let below = 2.0 * k as f64 / x * here - above;
        above = here;
        here = below;
        // `here` is now J_{k-1} (unnormalised).
        if k - 1 == n {
            wanted = here;
        }
        if (k - 1) % 2 == 0 && k - 1 > 0 {
            sum += 2.0 * here;
        }
        // Keep the numbers in range: rescale everything carried.
        if here.abs() > 1e250 {
            here *= 1e-250;
            above *= 1e-250;
            sum *= 1e-250;
            wanted *= 1e-250;
        }
    }
    sum += here; // J_0
    wanted / sum
}

#[cfg(test)]
mod tests {
    use super::j;

    /// Against values printed in Abramowitz and Stegun, Tables 9.1 and
    /// 9.4 (to the digits printed there), and Watson's J_n(n) for large
    /// n: J_n(n) ~ 0.4473073 n^(-1/3) (A&S 9.3.31's leading term).
    #[test]
    fn matches_the_tables() {
        let cases = [
            (0, 1.0, 0.765_197_686_6),
            (1, 1.0, 0.440_050_585_7),
            (0, 10.0, -0.245_935_764_5),
            (1, 10.0, 0.043_472_746_2),
            (2, 1.0, 0.114_903_484_9),
            (5, 1.0, 2.497_577_302e-4),
            (10, 10.0, 0.207_486_106_6),
            (20, 10.0, 1.151_336_925e-5),
            (5, 5.0, 0.261_140_546_1),
            (3, 2.0, 0.128_943_249_5),
        ];
        for (n, x, want) in cases {
            let got = j(n, x);
            assert!((got - want).abs() <= 1e-9 * want.abs().max(1e-3), "J_{n}({x}) = {got}, the table {want}");
        }
        for n in [200u32, 400] {
            let got = j(n, n as f64);
            let want = 0.447_307_3 / (n as f64).cbrt();
            assert!((got / want - 1.0).abs() < 2e-3, "J_{n}({n}) = {got}, about {want}");
        }
    }

    /// Far below the order the leading term of the series, (x/2)^n / n!,
    /// is the value.
    #[test]
    fn small_arguments() {
        let (n, x) = (40u32, 2.0f64);
        let lead = (1..=n).fold(1.0f64, |acc, k| acc * (x / 2.0) / k as f64);
        assert!((j(n, x) / lead - 1.0).abs() < 0.03);
    }
}
