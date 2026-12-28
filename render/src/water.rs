//! Water: how the sea's surface reflects light and lets it in, as
//! render/shaders/water.wgsl draws it. Everything here is a pure function
//! of published constants and the wind; the renderer hands the shader
//! what it needs of it in `Uniform`, and the tests hold it to references.
//!
//! The surface is a microfacet surface whose facets are the slopes of
//! the waves, with the slope distribution Cox and Munk measured from the
//! sun's glitter, a Gaussian whose widths grow with the wind. From
//! flying heights a pixel spans many waves, and this statistical surface
//! is what it shows (Bruneton, Neyret and Holzschuch, "Real-time
//! Realistic Ocean Lighting using Seamless Transitions from Geometry to
//! BRDF", Computer Graphics Forum 29(2), 2010, section 4).
//!
//! In a frame whose z is up and x upwind, a facet with slopes
//! (ζx, ζy) = (∂z/∂x, ∂z/∂y) has the normal (-ζx, -ζy, 1) / √(1 + ζ²).
//! Its slope density p(ζ) is the Gaussian of `Slopes`, and by Smith's
//! construction (Smith, "Geometrical shadowing of a random rough
//! surface", IEEE Trans. Antennas Propag. 15(5), 1967) the part of the
//! surface seen from a direction v with v_z > 0 is the facets weighted
//! by (v_z - ζ·v_xy)+, which integrate over the slopes to v_z (1 + Λ(v)):
//! `lambda`. The light a surface sends towards v from light arriving
//! from l is then (Walter, Marschner, Li and Torrance, "Microfacet
//! Models for Refraction through Rough Surfaces", EGSR 2007, eq. 20)
//!
//!   f(v, l) = F(v·h) D(h) G2(v, l) / (4 v_z l_z),   D(h) = p(ζ_h) / h_z⁴,
//!
//! with h the half-way vector and G2 Smith's height-correlated
//! masking-shadowing, 1 / (1 + Λ(v) + Λ(l)) (Heitz, "Understanding the
//! Masking-Shadowing Function in Microfacet-Based BRDFs", JCGT 3(2),
//! 2014, eq. 99). For the sun and the moon, small next to the spread of
//! the slopes, that is `glitter`. For the sky, spread over every
//! direction, the shader sums the mirrored sky over the visible facets
//! at the nodes of a Gaussian quadrature (`VisibleSlopes`), each facet
//! a mirror with its own Fresnel reflectance.
//!
//! What the sea sends back from below its surface is `body`.

use std::f64::consts::PI;

/// Where the water's optical constants are taken: sea water of the
/// world ocean's mean salinity, 35 ‰ (practical salinity 35), at 15 °C.
/// Lakes are fresh, but the tiles do not say which water is which; the
/// difference in reflectance is under one part in twenty.
pub const SALINITY: f64 = 35.0;
pub const TEMPERATURE: f64 = 15.0;

/// The wavelengths of the renderer's three channels, nm: those the
/// atmosphere's coefficients are given at (render/src/lib.rs,
/// `Atmosphere`).
pub const WAVELENGTHS: [f64; 3] = [680.0, 550.0, 440.0];

/// The index of refraction of sea water relative to air, at salinity `s`
/// (‰), temperature `t` (°C) and wavelength `wavelength` (nm): Quan and
/// Fry, "Empirical equation for the index of refraction of seawater",
/// Applied Optics 34(18), 3477-3480, 1995, eq. 1, fitted to the data of
/// Austin and Halikas (1976) from 400 to 700 nm, 0 to 30 °C and 0 to
/// 35 ‰, to within 3e-5 of them.
pub fn refractive_index(s: f64, t: f64, wavelength: f64) -> f64 {
    let (n0, n1, n2, n3, n4) = (1.31405, 1.779e-4, -1.05e-6, 1.6e-8, -2.02e-6);
    let (n5, n6, n7, n8, n9) = (15.868, 0.01155, -0.00423, -4382.0, 1.1455e6);
    let l = wavelength;
    n0 + (n1 + n2 * t + n3 * t * t) * s + n4 * t * t + (n5 + n6 * s + n7 * t) / l + n8 / (l * l) + n9 / (l * l * l)
}

/// The index the surface's reflectance is worked out with: the middle
/// channel's. Across the three channels it changes by 0.4%, and the
/// reflectance head on by 1.2%.
pub fn index() -> f64 {
    refractive_index(SALINITY, TEMPERATURE, WAVELENGTHS[1])
}

/// The fraction of unpolarised light a smooth surface between air and a
/// medium of relative index `n` reflects, arriving at `cos_i` from its
/// normal, from either side: the Fresnel equations, the mean of the
/// reflectances of the two polarisations (Born and Wolf, "Principles of
/// Optics", 7th ed., 1999, section 1.5.3, eqs. 35). From inside, past
/// the critical angle, it is all reflected.
pub fn fresnel(cos_i: f64, n: f64) -> f64 {
    let c = cos_i.abs().min(1.0);
    let g2 = n * n - 1.0 + c * c;
    if g2 <= 0.0 {
        return 1.0;
    }
    // Written as Walter et al. (2007) eq. 22 do, with g = √(n² - 1 + c²),
    // which keeps its precision at grazing incidence.
    let g = g2.sqrt();
    let a = (g - c) / (g + c);
    let b = (c * (g + c) - 1.0) / (c * (g - c) + 1.0);
    0.5 * a * a * (1.0 + b * b)
}

/// The mean square slopes of the sea, upwind and crosswind, in a wind of
/// `wind` m/s at 10 m: the fit Bréon and Henriot made to the sun's
/// glitter over the world's oceans seen by POLDER, "Spaceborne
/// observations of ocean glint reflectance and modeling of wave slope
/// distributions", J. Geophys. Res. 111, C06005, 2006, eq. 1 and its
/// table 1:
///
///   σu² = 0.001 + 0.00316 U,  σc² = 0.003 + 0.00185 U.
///
/// They chose it over Cox and Munk's clean surface ("Measurement of the
/// roughness of the sea surface from photographs of the sun's glitter",
/// J. Opt. Soc. Am. 44(11), 838-850, 1954, eqs. 7a and 7b:
/// σu² = 0.00316 U ± 0.004, σc² = 0.003 + 0.00192 U ± 0.002, in the
/// wind at 12.5 m) as the same slopes measured over every sea instead of
/// one, off Maui; the two agree within Cox and Munk's errors
/// (`tests::slopes_agree_with_cox_and_munk`). Cox and Munk's upwind fit
/// also goes to nothing in a calm, which leaves the sea a mirror in one
/// direction; theirs did not, and nor does this.
///
/// The wind over water is taken as the same as everywhere else, as
/// `sim::atmosphere::Weather` has it. The distribution is the Gaussian
/// part of theirs: their skewness and peakedness, a few percent of the
/// glitter, are left out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slopes {
    pub upwind: f64,
    pub crosswind: f64,
}

pub fn slopes(wind: f64) -> Slopes {
    let u = wind.max(0.0);
    Slopes {
        upwind: 0.001 + 0.00316 * u,
        crosswind: 0.003 + 0.00185 * u,
    }
}

impl Slopes {
    /// The density of the slopes (x upwind, y crosswind).
    pub fn density(&self, x: f64, y: f64) -> f64 {
        (-0.5 * (x * x / self.upwind + y * y / self.crosswind)).exp() / (2.0 * PI * (self.upwind * self.crosswind).sqrt())
    }

    /// The variance of the slope along the horizontal unit vector
    /// (x, y).
    pub fn along(&self, x: f64, y: f64) -> f64 {
        self.upwind * x * x + self.crosswind * y * y
    }
}

/// The complementary error function, as the shader works it out:
/// Abramowitz and Stegun, "Handbook of Mathematical Functions", 1964,
/// eq. 7.1.26, to within 1.5e-7 of erfc for x >= 0.
pub fn erfc(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let poly = t * (0.254829592 + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    let e = poly * (-x * x).exp();
    if x >= 0.0 { e } else { 2.0 - e }
}

/// Smith's Λ for Gaussian slopes, for a direction whose elevation has
/// the cotangent `cot` and along whose azimuth the slopes have the
/// variance `variance`: with a = cot / √(2 variance),
///
///   Λ = (exp(-a²) / (a √π) - erfc(a)) / 2
///
/// (Walter et al. 2007, eq. 25 and the text after it; Heitz 2014,
/// eq. 72). Nothing of a surface is hidden from straight above, and all
/// of it from a direction in its plane.
pub fn lambda(cot: f64, variance: f64) -> f64 {
    let a = cot / (2.0 * variance).sqrt();
    if a <= 0.0 {
        return f64::INFINITY;
    }
    0.5 * ((-a * a).exp() / (a * PI.sqrt()) - erfc(a)).max(0.0)
}

/// Λ for a direction `d` (unit, z up) over `slopes`.
pub fn lambda_of(d: [f64; 3], slopes: &Slopes) -> f64 {
    let horizontal = (d[0] * d[0] + d[1] * d[1]).sqrt();
    if horizontal < 1e-12 {
        return 0.0;
    }
    let variance = slopes.along(d[0] / horizontal, d[1] / horizontal);
    lambda(d[2] / horizontal, variance)
}

/// What the sea reflects of a light far smaller than the spread of its
/// slopes, the sun or the moon, towards `view`: the luminance there per
/// unit of the light's illuminance square to it, sr⁻¹, f(v, l) l_z. Both
/// directions are unit vectors in the slopes' frame (z up, x upwind)
/// pointing away from the surface; `n` is the water's index.
pub fn glitter(view: [f64; 3], light: [f64; 3], slopes: &Slopes, n: f64) -> f64 {
    if view[2] <= 0.0 || light[2] <= 0.0 {
        return 0.0;
    }
    let h = [view[0] + light[0], view[1] + light[1], view[2] + light[2]];
    let length = (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt();
    let h = [h[0] / length, h[1] / length, h[2] / length];
    let v_h = view[0] * h[0] + view[1] * h[1] + view[2] * h[2];
    let density = slopes.density(-h[0] / h[2], -h[1] / h[2]);
    let g2 = 1.0 / (1.0 + lambda_of(view, slopes) + lambda_of(light, slopes));
    fresnel(v_h, n) * density * g2 / (4.0 * view[2] * h[2].powi(4))
}

/// The share of light a rough sea reflects towards `view` of what
/// arrives evenly from the whole sky, which is the share of light from
/// `view` that it reflects into the sky above (Helmholtz reciprocity):
/// the mean Fresnel reflectance of the facets seen from there, less
/// what other waves hide, integrated over the slopes by brute force.
/// The shader's quadrature is held to this.
pub fn reflectance(view: [f64; 3], slopes: &Slopes, n: f64) -> f64 {
    mirror(view, slopes, n, |_| 1.0)
}

/// The luminance a rough sea sends towards `view` of a sky whose
/// luminance in each direction is `sky`: every facet seen mirroring
/// the sky with its own Fresnel reflectance, less what other waves hide,
/// integrated over the slopes by brute force. Directions are unit
/// vectors in the slopes' frame (z up, x upwind).
pub fn mirror(view: [f64; 3], slopes: &Slopes, n: f64, sky: impl Fn([f64; 3]) -> f64) -> f64 {
    mirror_with(view, slopes, n, sky, 400)
}

/// `mirror` on a grid of `steps` by `steps` slopes.
pub fn mirror_with(view: [f64; 3], slopes: &Slopes, n: f64, sky: impl Fn([f64; 3]) -> f64, steps: usize) -> f64 {
    if view[2] <= 0.0 {
        return 0.0;
    }
    let lambda_v = lambda_of(view, slopes);
    let (su, sc) = (slopes.upwind.sqrt(), slopes.crosswind.sqrt());
    let reach = 6.0;
    let dx = 2.0 * reach / steps as f64;
    let mut sum = 0.0;
    for i in 0..steps {
        let x = (-reach + (i as f64 + 0.5) * dx) * su;
        for j in 0..steps {
            let y = (-reach + (j as f64 + 0.5) * dx) * sc;
            let seen = view[2] - x * view[0] - y * view[1];
            if seen <= 0.0 {
                continue;
            }
            let m = normalized([-x, -y, 1.0]);
            let v_m = dot(view, m);
            let r = [2.0 * v_m * m[0] - view[0], 2.0 * v_m * m[1] - view[1], 2.0 * v_m * m[2] - view[2]];
            if r[2] <= 0.0 {
                continue;
            }
            let g2 = 1.0 / (1.0 + lambda_v + lambda_of(r, slopes));
            sum += slopes.density(x, y) * su * sc * dx * dx * seen * fresnel(v_m, n) * g2 * sky(r);
        }
    }
    sum / view[2]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalized(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

/// How many nodes the quadrature over the slopes has along the line of
/// sight. Across it, `ACROSS`.
pub const NODES: usize = 4;

/// How many values of the visible slopes' parameter a, and of the
/// cutoff c, the table of nodes has.
pub const VISIBLE_SLOPES: usize = 48;
pub const CUTOFFS: usize = 20;

/// The nodes and weights of the Gaussian quadrature of the facets seen
/// along a line of sight that mirror the sky. With t the slope along the
/// view's horizontal direction towards the eye, in units of its standard
/// deviation σ_t, the facets are seen in proportion to φ(t) (a - t)+,
/// φ the standard normal density and a = tan e / σ_t for a view e above
/// the horizontal (Smith's weight, as in `lambda`); and a facet tilted
/// by atan(σ_t t) sends the view's ray up at e - 2 atan(σ_t t), into the
/// water below t = tan(e / 2) / σ_t, where it is not seen. Leaving those
/// facets out of the weight, rather than of the sum, keeps the nodes
/// where the sky is mirrored: the sum over a few nodes of a reflectance
/// that falls to nothing within the lobe converges slowly
/// (`tests::the_quadrature_mirrors_the_sky_the_slopes_do`). The weights
/// sum to 1. Worked out by the discretised Stieltjes procedure and the
/// Golub-Welsch eigenvalues of its Jacobi matrix (Gautschi, "Orthogonal
/// Polynomials: Computation and Approximation", 2004, sections 2.2.3
/// and 3.1.1.1).
pub fn visible_nodes(a: f64, c: f64) -> ([f64; NODES], [f64; NODES]) {
    let (x, w) = gauss_nodes_below(a, c.min(a), NODES);
    (x.try_into().expect("NODES"), w.try_into().expect("NODES"))
}

/// The nodes and weights of the Gaussian quadrature with `count` nodes
/// for the weight φ(x) (a - x) on x < c <= a, normalised to sum to 1.
pub fn gauss_nodes_below(a: f64, c: f64, count: usize) -> (Vec<f64>, Vec<f64>) {
    // The weight on a fine grid where it is not negligible.
    let top = c.min(a).min(12.0);
    let bottom = -12.0;
    let points = 6000;
    let dx = (top - bottom) / points as f64;
    let xs: Vec<f64> = (0..points).map(|i| bottom + (i as f64 + 0.5) * dx).collect();
    let mut ws: Vec<f64> = xs
        .iter()
        .map(|&x| (-0.5 * x * x).exp() * if a.is_finite() { (a - x).max(0.0) } else { 1.0 })
        .collect();
    let total: f64 = ws.iter().sum();
    ws.iter_mut().for_each(|w| *w /= total);
    // Stieltjes: the three-term recurrence of the monic orthogonal
    // polynomials under the discrete weight.
    let mut alpha = vec![0.0; count];
    let mut beta = vec![0.0; count];
    let mut previous = vec![0.0; points];
    let mut current = vec![1.0; points];
    let mut norm_previous = 1.0;
    for k in 0..count {
        let norm: f64 = ws.iter().zip(&current).map(|(w, p)| w * p * p).sum();
        alpha[k] = ws.iter().zip(&current).zip(&xs).map(|((w, p), x)| w * x * p * p).sum::<f64>() / norm;
        beta[k] = if k == 0 { 1.0 } else { norm / norm_previous };
        let next: Vec<f64> = (0..points)
            .map(|i| (xs[i] - alpha[k]) * current[i] - if k == 0 { 0.0 } else { beta[k] * previous[i] })
            .collect();
        previous = std::mem::replace(&mut current, next);
        norm_previous = norm;
    }
    // Golub-Welsch: the nodes are the eigenvalues of the Jacobi matrix,
    // the weights the squares of the first components of its unit
    // eigenvectors.
    let mut m = vec![vec![0.0; count]; count];
    for k in 0..count {
        m[k][k] = alpha[k];
        if k + 1 < count {
            m[k][k + 1] = beta[k + 1].sqrt();
            m[k + 1][k] = beta[k + 1].sqrt();
        }
    }
    let (values, vectors) = symmetric_eigen(m);
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by(|&i, &j| values[i].total_cmp(&values[j]));
    let nodes = order.iter().map(|&i| values[i]).collect();
    let weights = order.iter().map(|&i| vectors[0][i] * vectors[0][i]).collect();
    (nodes, weights)
}

/// The eigenvalues and eigenvectors (columns) of a small symmetric
/// matrix, by cyclic Jacobi rotations.
fn symmetric_eigen(mut a: Vec<Vec<f64>>) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = a.len();
    let mut v = vec![vec![0.0; n]; n];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..100 {
        let off: f64 = (0..n).flat_map(|i| (0..n).filter(move |&j| j != i).map(move |j| (i, j))).map(|(i, j)| a[i][j] * a[i][j]).sum();
        if off < 1e-30 {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if a[p][q].abs() < 1e-300 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = if theta == 0.0 { 1.0 } else { theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt()) };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (akp, akq) = (a[k][p], a[k][q]);
                    a[k][p] = c * akp - s * akq;
                    a[k][q] = s * akp + c * akq;
                }
                for k in 0..n {
                    let (apk, aqk) = (a[p][k], a[q][k]);
                    a[p][k] = c * apk - s * aqk;
                    a[q][k] = s * apk + c * aqk;
                }
                for row in v.iter_mut() {
                    let (vp, vq) = (row[p], row[q]);
                    row[p] = c * vp - s * vq;
                    row[q] = s * vp + c * vq;
                }
            }
        }
    }
    ((0..n).map(|i| a[i][i]).collect(), v)
}

/// The table's entries: a, and c, each evenly in x / (1 + x), from
/// grazing incidence, 0, to straight down, infinite. Where c would be
/// above a, it is a.
pub fn visible_parameter(i: usize, count: usize) -> f64 {
    let u = i as f64 / (count - 1) as f64;
    if u >= 1.0 { f64::INFINITY } else { u / (1.0 - u) }
}

/// The Gauss-Hermite rule for the standard normal density with two
/// nodes, ±1, each of weight 1/2 (Abramowitz and Stegun, 1964, table
/// 25.10, rescaled from the weight exp(-x²) to the normal density):
/// across the line of sight, where the facets are seen evenly.
pub const ACROSS: ([f64; 2], [f64; 2]) = ([-1.0, 1.0], [0.5, 0.5]);

/// The cosines of the view from the normal between which the nodes across
/// the line of sight part: 12° and 20° above the surface.
pub const ACROSS_NONE: f64 = 0.2079;
pub const ACROSS_ALL: f64 = 0.3420;

/// How far apart the nodes across the line of sight are, a share of
/// `ACROSS`, for a view at cosine `v_z` from the normal. Seen low, a
/// facet tilted across the line of sight turns the mirrored direction
/// little, by its tilt times about twice `v_z`: the two nodes mirror
/// nearly the same sky, and one between them is as near the integral.
/// The shader then reads the sky four times instead of eight. The spread
/// grows smoothly, so that no line shows on the water.
pub fn spread_across(v_z: f64) -> f64 {
    let t = ((v_z - ACROSS_NONE) / (ACROSS_ALL - ACROSS_NONE)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The share of light arriving evenly from every direction on one side
/// of a level surface that it reflects, from above (`n`) or, with
/// 1 / n, from below, where past the critical angle all is reflected:
/// ∫ F(μ) 2μ dμ over the hemisphere.
pub fn diffuse_reflectance(n: f64) -> f64 {
    let steps = 100000;
    (0..steps)
        .map(|i| {
            let mu = (i as f64 + 0.5) / steps as f64;
            fresnel(mu, n) * 2.0 * mu / steps as f64
        })
        .sum()
}

/// The chlorophyll concentration the sea is drawn with, mg/m³: about
/// the median of the world ocean's surface, 0.2 (Morel and Maritorena,
/// "Bio-optical properties of oceanic waters: A reappraisal", J.
/// Geophys. Res. 106(C4), 7163-7180, 2001, from SeaWiFS). Coastal
/// waters, bays and lakes, with more of it and silt and dissolved
/// matter besides, are not told apart: the tiles do not say which water
/// is which.
pub const CHLOROPHYLL: f64 = 0.2;

/// The light the water sends up from below its surface, per channel:
/// the remote-sensing reflectance just beneath the surface, r_rs =
/// L_u / E_d, sr⁻¹, of deep water of chlorophyll concentration `chl`,
/// mg/m³, by Gordon, Brown, Clark, Brown, Evans and Broenkow, "A
/// semianalytic radiance model of ocean color", J. Geophys. Res. 93(D9),
/// 10909-10924, 1988, as Lee et al. give it (Applied Optics 37(27),
/// 6329-6338, 1998, eq. 17): r_rs = 0.0949 u + 0.0794 u², u = b_b / (a + b_b),
/// from the water's absorption a and backscattering b_b:
///
/// - pure water's absorption, Pope and Fry, "Absorption spectrum
///   (380-700 nm) of pure water. II", Applied Optics 36(33), 8710-8723,
///   1997, table 3: 0.465, 0.0565 and 0.00635 m⁻¹ at 680, 550, 440 nm;
/// - phytoplankton's, a_ph = A chl^(1 - B), Bricaud, Babin, Morel and
///   Claustre, "Variability in the chlorophyll-specific absorption
///   coefficients of natural phytoplankton", J. Geophys. Res. 100(C7),
///   13321-13332, 1995, table 2;
/// - sea water's backscattering, half its scattering, Morel, "Optical
///   properties of pure water and pure sea water", in Jerlov and
///   Steemann Nielsen (eds.), "Optical Aspects of Oceanography", 1974,
///   as Smith and Baker tabulate it (Applied Optics 20(2), 177-184, 1981,
///   table 1): 0.0007, 0.0019 and 0.0049 m⁻¹;
/// - particles' backscattering, Morel and Maritorena (2001), eqs. 12 to
///   14: b_bp = (0.002 + 0.01 (0.5 - 0.25 log10 chl) (λ / 550)^ν)
///   0.416 chl^0.766, ν = (log10 chl - 0.3) / 2 below 2 mg/m³ and 0
///   above.
pub fn body(chl: f64) -> [f64; 3] {
    let water_absorption = [0.465, 0.0565, 0.00635];
    let (a_ph, b_ph) = ([0.0182, 0.0080, 0.0403], [0.155, 0.052, 0.332]);
    let water_scattering = [0.0007, 0.0019, 0.0049];
    let nu = if chl < 2.0 { 0.5 * (chl.log10() - 0.3) } else { 0.0 };
    std::array::from_fn(|i| {
        let l = WAVELENGTHS[i];
        let a = water_absorption[i] + a_ph[i] * chl.powf(1.0 - b_ph[i]);
        let b_bp = (0.002 + 0.01 * (0.5 - 0.25 * chl.log10()) * (l / 550.0).powf(nu)) * 0.416 * chl.powf(0.766);
        let b_b = 0.5 * water_scattering[i] + b_bp;
        let u = b_b / (a + b_b);
        0.0949 * u + 0.0794 * u * u
    })
}

/// What render/shaders/water.wgsl takes: mirrors `Water` there. The
/// first row changes with the weather and is written every frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniform {
    /// x, y: the mean square slopes upwind and crosswind. z, w: which
    /// way the wind blows towards, north and east components of a unit
    /// vector; (1, 0) in a calm, where the slopes are nearly even.
    pub wind: [f32; 4],
    /// rgb: the water's r_rs beneath its surface, `body`, sr⁻¹. w: its
    /// index of refraction, `index`.
    pub body: [f32; 4],
    /// x: the share of an even sky a level surface reflects; y: the
    /// share of light rising evenly from below it that it sends back
    /// down (`diffuse_reflectance`). z, w: the nodes across the line of
    /// sight, whose weights are each 1/2.
    pub surface: [f32; 4],
    /// Along it: for each value of c and, within it, each value of a,
    /// the nodes; then, in the second half, their weights.
    pub along: [[f32; 4]; 2 * VISIBLE_SLOPES * CUTOFFS],
    /// The drawn waves' slopes along the line of sight as the eye sees
    /// them: `waves::seen`, for each of `VISIBLE_SLOPES` values of a and
    /// `waves::REMAP` of the slope, four to a vector.
    pub seen: [[f32; 4]; VISIBLE_SLOPES * crate::waves::REMAP / 4],
}

/// The nodes and weights along the line of sight for a and c, as the
/// shader reads them from the uniform's table: bilinearly between its
/// entries.
pub fn table_nodes(uniform: &Uniform, a: f64, c: f64) -> ([f64; NODES], [f64; NODES]) {
    let at = |x: f64, count: usize| {
        let f = (x / (1.0 + x)).clamp(0.0, 1.0) * (count - 1) as f64;
        let i = (f as usize).min(count - 2);
        (i, f - i as f64)
    };
    let (i, fi) = at(a, VISIBLE_SLOPES);
    let (j, fj) = at(c.min(a), CUTOFFS);
    let entry = |half: usize, i: usize, j: usize| uniform.along[half * VISIBLE_SLOPES * CUTOFFS + j * VISIBLE_SLOPES + i];
    let mix = |half: usize| -> [f64; NODES] {
        std::array::from_fn(|k| {
            let e = |i, j| entry(half, i, j)[k] as f64;
            let low = e(i, j) * (1.0 - fi) + e(i + 1, j) * fi;
            let high = e(i, j + 1) * (1.0 - fi) + e(i + 1, j + 1) * fi;
            low * (1.0 - fj) + high * fj
        })
    };
    (mix(0), mix(1))
}

/// The wind's part of the uniform for a wind of `north`, `east` m/s,
/// the direction it blows towards.
pub fn wind(north: f64, east: f64) -> [f32; 4] {
    let speed = (north * north + east * east).sqrt();
    let s = slopes(speed);
    let (n, e) = if speed > 1e-9 { (north / speed, east / speed) } else { (1.0, 0.0) };
    [s.upwind as f32, s.crosswind as f32, n as f32, e as f32]
}

/// The uniform in a calm.
pub fn uniform() -> Uniform {
    let body = body(CHLOROPHYLL);
    let n = index();
    let mut along = [[0.0f32; 4]; 2 * VISIBLE_SLOPES * CUTOFFS];
    for j in 0..CUTOFFS {
        for i in 0..VISIBLE_SLOPES {
            let (nodes, weights) = visible_nodes(visible_parameter(i, VISIBLE_SLOPES), visible_parameter(j, CUTOFFS));
            let k = j * VISIBLE_SLOPES + i;
            along[k] = nodes.map(|x| x as f32);
            along[VISIBLE_SLOPES * CUTOFFS + k] = weights.map(|w| w as f32);
        }
    }
    Uniform {
        wind: wind(0.0, 0.0),
        body: [body[0] as f32, body[1] as f32, body[2] as f32, n as f32],
        surface: [diffuse_reflectance(n) as f32, diffuse_reflectance(1.0 / n) as f32, ACROSS.0[0] as f32, ACROSS.0[1] as f32],
        along,
        seen: crate::waves::seen_table(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tolerance: f64) -> bool {
        (a - b).abs() <= tolerance
    }

    /// erfc by its Taylor series about 0, for the approximation to be
    /// held to.
    fn erfc_series(x: f64) -> f64 {
        let mut term = x;
        let mut sum = x;
        for k in 1..200 {
            term *= -x * x / k as f64;
            sum += term / (2 * k + 1) as f64;
        }
        1.0 - 2.0 / PI.sqrt() * sum
    }

    #[test]
    fn erfc_is_within_its_published_error() {
        for i in 0..60 {
            let x = i as f64 * 0.05;
            assert!(close(erfc(x), erfc_series(x), 1.5e-7), "erfc({x}) = {} against {}", erfc(x), erfc_series(x));
        }
    }

    /// Quan and Fry's own check value: their table 2 gives
    /// n = 1.34065 ... the published index of fresh water at 20 °C and
    /// 589.3 nm is 1.33299 (CRC Handbook of Chemistry and Physics, 97th
    /// ed., "Index of refraction of water").
    #[test]
    fn the_index_is_that_of_water() {
        let fresh = refractive_index(0.0, 20.0, 589.3);
        assert!(close(fresh, 1.33299, 3e-4), "fresh water at 20 °C: {fresh}");
        // Salt raises it by about 0.0002 per ‰ (Austin and Halikas, 1976).
        let salt = refractive_index(35.0, 20.0, 589.3);
        assert!(close(salt - fresh, 35.0 * 1.9e-4, 1e-3), "35 ‰ adds {}", salt - fresh);
        // Shorter wavelengths are bent more.
        assert!(refractive_index(35.0, 15.0, 440.0) > refractive_index(35.0, 15.0, 680.0));
    }

    /// Head on: ((n - 1) / (n + 1))², 2.0% for water (Born and Wolf,
    /// 1.5.3, eq. 42). Grazing: all of it.
    #[test]
    fn fresnel_reflectance_at_normal_and_grazing_incidence() {
        let n: f64 = 1.333;
        let head_on = ((n - 1.0) / (n + 1.0)).powi(2);
        assert!(close(fresnel(1.0, n), head_on, 1e-12), "{} against {head_on}", fresnel(1.0, n));
        assert!(close(fresnel(1.0, n), 0.0204, 1e-4));
        assert!(close(fresnel(0.0, n), 1.0, 1e-9));
        assert!(fresnel(0.01, n) > 0.9);
    }

    /// The Fresnel equations as Born and Wolf write them, for each
    /// polarisation, by the angles of incidence and refraction:
    /// R⊥ = sin²(θi - θt) / sin²(θi + θt), R∥ = tan²(θi - θt) / tan²(θi + θt).
    /// R∥ vanishes at Brewster's angle, atan n.
    #[test]
    fn fresnel_reflectance_is_born_and_wolfs() {
        let n = index();
        for i in 1..90 {
            let ti = (i as f64).to_radians();
            let tt = (ti.sin() / n).asin();
            let s = ((ti - tt).sin() / (ti + tt).sin()).powi(2);
            let p = ((ti - tt).tan() / (ti + tt).tan()).powi(2);
            let r = fresnel(ti.cos(), n);
            assert!(close(r, 0.5 * (s + p), 1e-12), "{i}°: {r} against {}", 0.5 * (s + p));
        }
        let brewster = n.atan();
        let tt = (brewster.sin() / n).asin();
        assert!(((brewster - tt).tan() / (brewster + tt).tan()).abs() < 1e-12);
        // From inside, light past the critical angle does not get out.
        let critical = (1.0 / n).asin();
        assert_eq!(fresnel((critical + 0.01).cos(), 1.0 / n), 1.0);
    }

    /// The slopes against Cox and Munk's, eqs. 7a and 7b, within the
    /// errors they give, over the winds they measured, 1 to 14 m/s; and
    /// the total, their eq. 7, σ² = 0.003 + 5.12e-3 U ± 0.004.
    #[test]
    fn slopes_agree_with_cox_and_munk() {
        for u in 1..=14 {
            let u = u as f64;
            let s = slopes(u);
            assert!(close(s.upwind, 3.16e-3 * u, 0.004), "upwind at {u} m/s");
            assert!(close(s.crosswind, 0.003 + 1.92e-3 * u, 0.002), "crosswind at {u} m/s");
            assert!(close(s.upwind + s.crosswind, 0.003 + 5.12e-3 * u, 0.004), "total at {u} m/s");
        }
        // Rougher in more wind, and more so along it.
        assert!(slopes(10.0).upwind > slopes(10.0).crosswind);
        assert!(slopes(10.0).upwind > slopes(2.0).upwind);
    }

    #[test]
    fn slope_density_is_a_density() {
        let s = slopes(7.0);
        let (su, sc) = (s.upwind.sqrt(), s.crosswind.sqrt());
        let steps = 600;
        let d = 16.0 / steps as f64;
        let mut sum = 0.0;
        for i in 0..steps {
            for j in 0..steps {
                let x = (-8.0 + (i as f64 + 0.5) * d) * su;
                let y = (-8.0 + (j as f64 + 0.5) * d) * sc;
                sum += s.density(x, y) * d * d * su * sc;
            }
        }
        assert!(close(sum, 1.0, 1e-6), "{sum}");
    }

    /// Smith's Λ makes the visible facets project to the surface seen:
    /// ∫ p(ζ) (v_z - ζ·v_xy)+ dζ = v_z (1 + Λ(v)) (Heitz 2014, eq. 9).
    #[test]
    fn lambda_makes_the_seen_area_the_surfaces() {
        let s = slopes(9.0);
        for degrees in [1.0, 3.0, 10.0, 30.0, 60.0, 89.0f64] {
            for azimuth in [0.0, 0.7, 1.6f64] {
                let e = degrees.to_radians();
                let v = [e.cos() * azimuth.cos(), e.cos() * azimuth.sin(), e.sin()];
                let (su, sc) = (s.upwind.sqrt(), s.crosswind.sqrt());
                let steps = 800;
                let d = 16.0 / steps as f64;
                let mut sum = 0.0;
                for i in 0..steps {
                    for j in 0..steps {
                        let x = (-8.0 + (i as f64 + 0.5) * d) * su;
                        let y = (-8.0 + (j as f64 + 0.5) * d) * sc;
                        sum += s.density(x, y) * (v[2] - x * v[0] - y * v[1]).max(0.0) * d * d * su * sc;
                    }
                }
                let expected = v[2] * (1.0 + lambda_of(v, &s));
                assert!(close(sum / expected, 1.0, 2e-3), "{degrees}° up, azimuth {azimuth}: {sum} against {expected}");
            }
        }
    }

    /// The reflected flux: the light the glitter sends into the whole
    /// sky, ∫ f(v, l) v_z dω_v, against its analytic value. With F = 1
    /// and only the light's own shadowing, G1(l) = 1 / (1 + Λ(l)), the
    /// integral is exactly 1, which is Smith's construction again: every
    /// facet the light reaches sends its light somewhere. With F = 1
    /// and the height-correlated G2 it is less by what the waves send
    /// into each other, and never more. With Fresnel, it is the mean
    /// reflectance of the facets lit, worked out over the slopes instead
    /// of over the directions: `reflectance`, by reciprocity.
    #[test]
    fn the_glitter_conserves_energy() {
        for wind in [0.0, 3.0, 8.0, 15.0] {
            let s = slopes(wind);
            for degrees in [2.0, 8.0, 30.0, 70.0f64] {
                let e = degrees.to_radians();
                let l = [e.cos() * 0.3f64.cos(), e.cos() * 0.3f64.sin(), e.sin()];
                // Over the half-way vector, where the lobe is narrow:
                // dω_v = 4 (v·h) dω_h, and dω_h = h_z³ dζ_h.
                let (su, sc) = (s.upwind.sqrt(), s.crosswind.sqrt());
                let steps = 500;
                let reach = 7.0;
                let d = 2.0 * reach / steps as f64;
                let (mut one, mut shadowed, mut reflected) = (0.0, 0.0, 0.0);
                for i in 0..steps {
                    for j in 0..steps {
                        let x = (-reach + (i as f64 + 0.5) * d) * su;
                        let y = (-reach + (j as f64 + 0.5) * d) * sc;
                        let h = normalized([-x, -y, 1.0]);
                        let l_h = dot(l, h);
                        if l_h <= 0.0 {
                            continue;
                        }
                        let area = d * d * su * sc * h[2].powi(3) * 4.0 * l_h;
                        // f v_z with F = 1 and the light's shadowing
                        // alone, wherever the facet sends the light.
                        one += s.density(x, y) / (4.0 * l[2] * h[2].powi(4)) / (1.0 + lambda_of(l, &s)) * area;
                        let v = [2.0 * l_h * h[0] - l[0], 2.0 * l_h * h[1] - l[1], 2.0 * l_h * h[2] - l[2]];
                        if v[2] <= 0.0 {
                            continue;
                        }
                        let g2 = 1.0 / (1.0 + lambda_of(v, &s) + lambda_of(l, &s));
                        shadowed += s.density(x, y) / (4.0 * l[2] * h[2].powi(4)) * g2 * area;
                        // As the renderer has it, and by reciprocity.
                        reflected += glitter(v, l, &s, index()) / l[2] * v[2] * area;
                    }
                }
                assert!(close(one, 1.0, 3e-3), "{wind} m/s, sun {degrees}° up: {one}");
                assert!(shadowed <= 1.0 + 1e-3 && shadowed > 0.5, "{wind} m/s, sun {degrees}° up: {shadowed}");
                let expected = reflectance(l, &s, index());
                assert!(close(reflected / expected, 1.0, 5e-3), "{wind} m/s, sun {degrees}° up: {reflected} against {expected}");
            }
        }
    }

    /// The glitter is the sun mirrored: brightest where the facet that
    /// mirrors it is level, and there p(0) F / (4 h_z⁴ v_z) G2 with
    /// h straight up.
    #[test]
    fn the_glitter_peaks_where_level_water_mirrors_the_sun() {
        let s = slopes(5.0);
        let e = 0.5f64;
        let l = [e.cos(), 0.0, e.sin()];
        let mirror = [-e.cos(), 0.0, e.sin()];
        let peak = glitter(mirror, l, &s, index());
        let expected = fresnel(e.sin(), index()) * s.density(0.0, 0.0) / (4.0 * e.sin()) / (1.0 + 2.0 * lambda_of(l, &s));
        assert!(close(peak / expected, 1.0, 1e-9));
        for off in [0.05, 0.1, 0.2f64] {
            let v = normalized([-e.cos(), off, e.sin()]);
            assert!(glitter(v, l, &s, index()) < peak);
        }
        // A rougher sea spreads it: lower at the peak, higher away.
        let rough = slopes(15.0);
        let away = normalized([-e.cos(), 0.0, e.sin() + 1.0]);
        assert!(glitter(mirror, l, &rough, index()) < peak);
        assert!(glitter(away, l, &rough, index()) > glitter(away, l, &s, index()));
    }

    /// The glitter path lengthens as the sun gets low. A facet tilted
    /// by δ towards the eye moves the sun's image by 2δ up or down, at
    /// any height of the sun; one tilted across the line of sight moves
    /// it sideways by only about 2δ sin e for the sun e above the
    /// horizon. So the path is longer than it is wide, and more so the
    /// lower the sun, until the horizon cuts it short: its height in the
    /// picture, where it is above half its peak, over its width.
    #[test]
    fn the_glitter_path_lengthens_as_the_sun_gets_low() {
        // Even slopes, so that only the geometry differs.
        let s = Slopes { upwind: 0.02, crosswind: 0.02 };
        let shape = |sun: f64| {
            let l = [sun.cos(), 0.0, sun.sin()];
            let at = |e: f64, azimuth: f64| glitter([-e.cos() * azimuth.cos(), e.cos() * azimuth.sin(), e.sin()], l, &s, index());
            let peak = at(sun, 0.0);
            let steps = 20000;
            let tall = (0..steps)
                .map(|i| (i as f64 + 0.5) * 1.5 / steps as f64)
                .filter(|&e| at(e, 0.0) > 0.5 * peak)
                .count() as f64
                * 1.5
                / steps as f64;
            let wide = 2.0
                * (0..steps)
                    .map(|i| (i as f64 + 0.5) * 1.5 / steps as f64)
                    .filter(|&a| at(sun, a) > 0.5 * peak)
                    .count() as f64
                * 1.5
                / steps as f64
                * sun.cos();
            tall / wide
        };
        let suns = [0.4, 0.2, 0.1, 0.05, 0.02f64];
        let shapes: Vec<f64> = suns.iter().map(|&sun| shape(sun)).collect();
        assert!(shapes.windows(2).all(|w| w[1] > w[0]), "{shapes:?}");
        assert!(shapes[4] > 1.5 * shapes[0], "{shapes:?}");
    }

    /// The quadrature's nodes and weights integrate polynomials of up to
    /// the seventh degree exactly under the weight of the facets seen
    /// that mirror the sky, and are Gauss-Hermite's looking straight
    /// down.
    #[test]
    fn the_visible_slopes_quadrature_is_exact_for_polynomials() {
        for a in [0.0, 0.05, 0.3, 1.0, 3.0, 20.0, f64::INFINITY] {
            for ratio in [1.0, 0.5, 0.2] {
                let c = a * ratio;
                let (x, w) = visible_nodes(a, c);
                assert!(close(w.iter().sum(), 1.0, 1e-9));
                // Moments by fine integration.
                let n = 200000;
                let top = c.min(12.0);
                let dx = (top + 12.0) / n as f64;
                let weight = |t: f64| (-0.5 * t * t).exp() * if a.is_finite() { (a - t).max(0.0) } else { 1.0 };
                let total: f64 = (0..n).map(|i| weight(-12.0 + (i as f64 + 0.5) * dx)).sum();
                for k in 0..2 * NODES as i32 {
                    let moment: f64 = (0..n)
                        .map(|i| {
                            let t = -12.0 + (i as f64 + 0.5) * dx;
                            weight(t) * t.powi(k)
                        })
                        .sum::<f64>()
                        / total;
                    let quadrature: f64 = (0..NODES).map(|i| w[i] * x[i].powi(k)).sum();
                    assert!(close(quadrature, moment, 2e-3 * (1.0 + moment.abs())), "a = {a}, c = {c}, moment {k}: {quadrature} against {moment}");
                }
                // Only facets facing the eye are seen, and of those only
                // the ones below the cutoff mirror the sky.
                assert!(x.iter().all(|&t| t < c.max(-12.0) || a == 0.0));
            }
        }
        // Gauss-Hermite's four nodes, ±√(3 ± √6), with weights
        // (3 ∓ √6) / 12 (Abramowitz and Stegun, table 25.10, rescaled).
        let (x, w) = visible_nodes(f64::INFINITY, f64::INFINITY);
        let (outer, inner) = ((3.0 + 6f64.sqrt()).sqrt(), (3.0 - 6f64.sqrt()).sqrt());
        let (light, heavy) = ((3.0 - 6f64.sqrt()) / 12.0, (3.0 + 6f64.sqrt()) / 12.0);
        let hermite = ([-outer, -inner, inner, outer], [light, heavy, heavy, light]);
        for i in 0..NODES {
            assert!(close(x[i], hermite.0[i], 1e-3) && close(w[i], hermite.1[i], 1e-3), "{x:?} {w:?}");
        }
    }

    /// The shares of light a level surface of water reflects from an
    /// even sky and from even light below, which the light from the
    /// water's body is worked out with: 0.066 for the sky (Mobley,
    /// "Light and Water", 1994, section 4.3, for n = 1.34: 0.0675 at the
    /// sea's 1.341 here) and 0.485 from below at n = 1.341 (J. I. Gordon,
    /// "Directional radiance (luminance) of the sea surface", Scripps
    /// Institution of Oceanography Ref. 69-20, 1969, eq. 2.4.14).
    #[test]
    fn the_surface_reflects_diffuse_light_as_published() {
        let n = index();
        assert!(close(n, 1.3413, 2e-4), "{n}");
        assert!(close(diffuse_reflectance(n), 0.0675, 0.002), "{}", diffuse_reflectance(n));
        assert!(close(diffuse_reflectance(1.0 / n), 0.485, 0.006), "{}", diffuse_reflectance(1.0 / n));
    }

    /// The light from the water's body is that of clear blue ocean:
    /// within the range of the remote-sensing reflectances measured
    /// over oligotrophic and mesotrophic water, about 0.005 to 0.012
    /// sr⁻¹ at 440 nm and 0.001 to 0.003 at 550 nm above the surface
    /// (Lee et al. 1998, figure 1; Morel and Maritorena 2001, figure
    /// 11), as r_rs beneath it is 0.518 / (1 - 1.562 r_rs) of that
    /// (Lee et al. 1998, eq. 25); blue over green over red, and bluer
    /// for less chlorophyll.
    #[test]
    fn the_body_is_blue_ocean() {
        let above = |r: f64| 0.518 * r / (1.0 - 1.562 * r);
        let [red, green, blue] = body(CHLOROPHYLL);
        assert!(blue > green && green > red);
        assert!((0.005..0.012).contains(&above(blue)), "{}", above(blue));
        assert!((0.001..0.003).contains(&above(green)), "{}", above(green));
        assert!(body(0.05)[2] > blue && body(2.0)[2] < blue);
    }

    /// The sky a rough sea mirrors towards `v`, as water.wgsl sums it:
    /// the quadrature's nodes, each a facet mirroring `sky` with its own
    /// Fresnel reflectance and what the waves leave of it, their sum
    /// scaled to the exact share of an even sky that the sea reflects
    /// with the slopes' variance along the line of sight, as its table
    /// has it.
    fn mirrored(v: [f64; 3], s: &Slopes, n: f64, sky: impl Fn([f64; 3]) -> f64) -> f64 {
        static UNIFORM: std::sync::OnceLock<Uniform> = std::sync::OnceLock::new();
        let uniform = UNIFORM.get_or_init(uniform);
        let (cx, cw) = ACROSS;
        let horizontal = (v[0] * v[0] + v[1] * v[1]).sqrt();
        let d = [v[0] / horizontal, v[1] / horizontal];
        let across = [-d[1], d[0]];
        let var_t = s.along(d[0], d[1]);
        let var_q = s.along(across[0], across[1]);
        let cov = d[0] * across[0] * s.upwind + d[1] * across[1] * s.crosswind;
        let sigma_t = var_t.sqrt();
        let a = v[2] / (horizontal * sigma_t);
        let c = (v[2].asin() / 2.0).tan() / sigma_t;
        let (x, w) = table_nodes(uniform, a, c);
        let lambda_v = lambda_of(v, s);
        let spread = spread_across(v[2]);
        let (mut sum, mut total) = (0.0, 0.0);
        for i in 0..NODES {
            let t = x[i] * sigma_t;
            let mean_q = cov / var_t * t;
            let sigma_q = (var_q - cov * cov / var_t).max(0.0).sqrt();
            for j in 0..cx.len() {
                let q = mean_q + spread * cx[j] * sigma_q;
                let zx = t * d[0] + q * across[0];
                let zy = t * d[1] + q * across[1];
                let m = normalized([-zx, -zy, 1.0]);
                let v_m = dot(v, m);
                let r = [2.0 * v_m * m[0] - v[0], 2.0 * v_m * m[1] - v[1], 2.0 * v_m * m[2] - v[2]];
                if r[2] <= 0.0 {
                    continue;
                }
                let g = (1.0 + lambda_v) / (1.0 + lambda_v + lambda_of(r, s));
                let weight = w[i] * cw[j] * fresnel(v_m, n) * g;
                sum += weight * sky(r);
                total += weight;
            }
        }
        let even = reflectance([horizontal, 0.0, v[2]], &Slopes { upwind: var_t, crosswind: var_t }, n);
        sum / total.max(1e-12) * even
    }

    /// The same by brute force over the slopes.
    fn mirrored_exactly(v: [f64; 3], s: &Slopes, n: f64, sky: impl Fn([f64; 3]) -> f64) -> f64 {
        mirror(v, s, n, sky)
    }

    /// What the shader mirrors of three skies against the brute-force
    /// integral over the slopes, from grazing to straight down, in calm
    /// and in wind, across the wind and along it: an even sky, which the
    /// table makes exact but for its even slopes; one bright at the
    /// horizon and dark overhead as a clear sky is, from 1 / (0.05 +
    /// sin e); and one with a glow about a low sun, which is where the
    /// few nodes are tried hardest.
    #[test]
    fn the_quadrature_mirrors_the_sky_the_slopes_do() {
        let n = index();
        let sun = normalized([-1.0, 0.2, 0.15]);
        let skies: [(&str, Box<dyn Fn([f64; 3]) -> f64>); 3] = [
            ("even", Box::new(|_| 1.0)),
            ("clear", Box::new(|r: [f64; 3]| 1.0 / (0.05 + r[2]))),
            ("glow", Box::new(move |r: [f64; 3]| 1.0 + 20.0 * (8.0 * (dot(r, sun) - 1.0)).exp())),
        ];
        let mut worst: f64 = 0.0;
        for (name, sky) in &skies {
            for wind in [0.0, 5.0, 12.0] {
                let s = slopes(wind);
                for degrees in [1.0, 3.0, 8.0, 12.0, 16.0, 20.0, 45.0, 89.0f64] {
                    for azimuth in [0.0, 0.8, 1.57, 3.14f64] {
                        let e = degrees.to_radians();
                        let v = [e.cos() * azimuth.cos(), e.cos() * azimuth.sin(), e.sin()];
                        let quadrature = mirrored(v, &s, n, sky);
                        let exact = mirrored_exactly(v, &s, n, sky);
                        let error = quadrature / exact - 1.0;
                        worst = worst.max(error.abs());
                        assert!(error.abs() < 0.1, "{name} sky, {wind} m/s, {degrees}° up, azimuth {azimuth}: {quadrature} against {exact}");
                    }
                }
            }
        }
        println!("worst: {worst}");
    }

    /// The shader has the angles written out.
    #[test]
    fn the_shader_spreads_the_nodes_at_the_same_angles() {
        let shader = include_str!("../shaders/water.wgsl");
        for (name, value) in [("WATER_ACROSS_NONE", ACROSS_NONE), ("WATER_ACROSS_ALL", ACROSS_ALL)] {
            assert!(shader.contains(&format!("const {name} = {value:.4};")), "{name} is not {value:.4}");
        }
        assert!((ACROSS_NONE - 12f64.to_radians().sin()).abs() < 1e-4 && (ACROSS_ALL - 20f64.to_radians().sin()).abs() < 1e-4);
    }
}
