//! The pressure on a rigid body's surface, against the pressure of the
//! same sound in free space: how much a fuselage or a cowling raises the
//! sound arriving at it. A rigid circular cylinder of radius a struck by
//! a plane wave of wavenumber k at right angles to its axis has on its
//! surface, its angle phi from the side facing the source,
//!
//! p(a, phi) / p_free = 2 i / (pi k a) sum_n eps_n i^n cos(n (pi - phi)) / H_n'(k a),
//!
//! eps_0 = 1, eps_n = 2, H_n = J_n + i Y_n the Hankel function of the
//! first kind (Morse and Ingard, Theoretical Acoustics, 1968, sec. 8.1,
//! with the Wronskian J_n Y_n' - J_n' Y_n = 2 / (pi x), A&S 9.1.16). It is
//! 1 for a wavelength long against the body and 2 on the lit side for a
//! short one ("pressure doubling": RP-1258 ch. 1, "Fuselage
//! Scattering").

use crate::bessel;

/// |p_surface / p_free| on the lit side (phi = 0) of a rigid cylinder of
/// k a = `ka`.
pub fn cylinder(ka: f64) -> f64 {
    if ka < 1e-3 {
        return 1.0;
    }
    const MOST: usize = 160;
    let terms = ((ka + 20.0) as usize).min(MOST - 2);
    // J_n and Y_n for n = 0 .. terms + 1.
    let mut j = [0.0; MOST];
    bessel::j_all(ka, &mut j[..terms + 2]);
    let mut y = [0.0; MOST];
    (y[0], y[1]) = bessel::y01(ka);
    for n in 1..=terms {
        y[n + 1] = 2.0 * n as f64 / ka * y[n] - y[n - 1];
    }
    let (mut re, mut im) = (0.0, 0.0);
    for n in 0..=terms {
        let (dj, dy) = if n == 0 { (-j[1], -y[1]) } else { ((j[n - 1] - j[n + 1]) / 2.0, (y[n - 1] - y[n + 1]) / 2.0) };
        // eps i^n cos(n pi) / (dj + i dy)
        let eps = if n == 0 { 1.0 } else { 2.0 };
        let sign = if n % 2 == 0 { 1.0 } else { -1.0 };
        let d2 = dj * dj + dy * dy;
        let (qr, qi) = (dj / d2, -dy / d2);
        // times i^n
        let (pr, pi_) = match n % 4 {
            0 => (qr, qi),
            1 => (-qi, qr),
            2 => (-qr, -qi),
            _ => (qi, -qr),
        };
        re += eps * sign * pr;
        im += eps * sign * pi_;
    }
    // times 2 i / (pi ka)
    let f = 2.0 / (std::f64::consts::PI * ka);
    (f * re).hypot(f * im)
}

#[cfg(test)]
mod tests {
    use super::cylinder;
    use crate::bessel::y01;

    /// A&S Table 9.1.
    #[test]
    fn y_matches_the_tables() {
        for (x, y0, y1) in [(1.0, 0.088_256_964_2, -0.781_212_821_3), (10.0, 0.055_671_167_3, 0.249_015_424_2), (0.1, -1.534_238_651, -6.458_951_095)] {
            let (a, b) = y01(x);
            assert!((a - y0).abs() < 1e-7 && (b - y1).abs() < 1e-6, "Y({x}) = ({a}, {b}), the table ({y0}, {y1})");
        }
    }

    /// Nothing for a long wave, doubling for a short one.
    #[test]
    fn from_nothing_to_doubling() {
        assert!((cylinder(0.01) - 1.0).abs() < 0.02, "{}", cylinder(0.01));
        assert!((cylinder(30.0) - 2.0).abs() < 0.1, "{}", cylinder(30.0));
    }
}
