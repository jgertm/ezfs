//! Waves the picture resolves: the sea's surface as actual waves where a
//! pixel is small enough to show them, and as the statistics of
//! `water` where it is not.
//!
//! **The spectrum** is Elfouhaily, Chapron, Katsaros and Vandemark, "A
//! unified directional spectrum for long and short wind-driven waves",
//! J. Geophys. Res. 102(C7), 15781-15796, 1997 (`Spectrum`): the wind
//! sea of a wind U10 blowing over a fetch, from the peak of the long
//! waves, JONSWAP's, to the capillary ripples. Fetch matters in a bay:
//! across San Francisco Bay the wind has blown over 5 to 20 km of water
//! and the waves are short and young, where over the open Pacific it
//! has blown over thousands. The spectrum's inverse wave age Ω follows
//! the fetch by their eq. 37.
//!
//! **Swell**, waves raised by distant storms, is not a function of the
//! local wind and is not drawn: there is no data for it. When weather
//! comes from data it would come as a height, period and direction, and
//! be added as a narrow spectrum of its own (Ochi and Hubble, 1976).
//!
//! **Bands.** The resolved waves are `BANDS` octaves of wavelength, from
//! 512 m down to 0.25 m. Band b is drawn on the noise lattice's octave
//! a tile baked in the build (`tiles`): every plane wave of the octave
//! that is periodic over the tile, at amplitudes from the spectrum and
//! phases from the stream `WAVE_PHASE`, read in regions of the noise
//! lattice, each from a place of its own, and mixed near their faces so
//! that mixing keeps the variance (Heitz and Neyret, "High-Performance
//! By-Example Noise using a Histogram-Preserving Blending Operator",
//! HPG 2018). Waves move by the dispersion relation at the time, to
//! first order about each band's middle: nothing is integrated from
//! frame to frame.
//!
//! **The split.** A band is drawn where a pixel's footprint is small
//! enough to show its shortest waves, and fades out over two octaves of
//! footprint. What a pixel draws as waves is taken out of the slope
//! variance it shades with statistically (`water::slopes`, Bréon and
//! Henriot): σ²_residual = σ²_total − Σ w_b² σ²_b, so that where nothing
//! is resolved the surface is exactly the statistical one, and where
//! everything is the statistics carry only what is shorter than 25 cm
//! (Bruneton, Neyret and Holzschuch, "Real-time Realistic Ocean Lighting
//! using Seamless Transitions from Geometry to BRDF", Computer Graphics
//! Forum 29(2), 2010, section 4). `tests` holds the mean radiance of a
//! patch of resolved waves to the statistical model's.
//!
//! **Whitecaps** cover the fraction Monahan and O'Muircheartaigh (1980)
//! measured, placed on the crests of the resolved waves: `foam`.

use std::f64::consts::PI;

use noise::Point;

use crate::water::{self, Slopes};

pub mod tiles;

/// The standard acceleration of gravity, m/s² (CGPM 1901): what the
/// waves' dispersion relation is worked out with everywhere. The true
/// gravity at sea level differs by up to 0.27% (9.780 at the equator,
/// 9.832 at the poles), which changes the waves' speeds by up to 0.14%;
/// with one value, a wave's phase at a time is the same wherever it is
/// worked out, from any camera.
pub const G: f64 = 9.80665;

/// The wavenumber of the capillary-gravity waves' minimum phase speed,
/// rad/m, and that speed, m/s: Elfouhaily et al. (1997), after eq. 2.
pub const K_M: f64 = 370.0;
pub const C_M: f64 = 0.23;

/// The circular frequency of a wave of wavenumber `k`, rad/s: gravity
/// and surface tension in deep water, ω² = g k (1 + (k / k_m)²)
/// (Elfouhaily et al., eq. 2).
pub fn omega(k: f64) -> f64 {
    (G * k * (1.0 + (k / K_M).powi(2))).sqrt()
}

/// The phase speed of a wave of wavenumber `k`, m/s.
pub fn phase_speed(k: f64) -> f64 {
    omega(k) / k
}

/// The inverse wave age U10 / c_p of a wind sea `fetch` metres
/// downwind of the shore in a wind of `wind` m/s: Elfouhaily et al.,
/// eq. 37, Ω = 0.84 tanh[(X / X0)^0.4]^-0.75 with X = g x / U10² and
/// X0 = 2.2e4, from 0.84, fully developed, up; and no younger than 5,
/// where their fit ends.
pub fn inverse_wave_age(wind: f64, fetch: f64) -> f64 {
    let x = G * fetch.max(0.0) / (wind * wind).max(1e-6);
    let t = (x / 2.2e4).powf(0.4).tanh();
    (0.84 * t.max(1e-9).powf(-0.75)).clamp(0.84, 5.0)
}

/// The Elfouhaily et al. (1997) spectrum of a wind sea.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spectrum {
    /// The wind at 10 m, m/s, and the inverse wave age.
    pub wind: f64,
    pub omega: f64,
}

impl Spectrum {
    pub fn new(wind: f64, omega: f64) -> Spectrum {
        Spectrum { wind: wind.max(0.0), omega }
    }

    /// The wavenumber of the spectrum's peak, k_p = (g / U10²) Ω², rad/m
    /// (eq. 3 and after eq. 37).
    pub fn peak(&self) -> f64 {
        G / (self.wind * self.wind).max(1e-9) * self.omega * self.omega
    }

    /// The friction velocity, m/s: u* = √C10 U10 (their eq. 61) with the
    /// neutral drag coefficient they take from Wu, "Wind-stress
    /// coefficients over sea surface from breeze to hurricane", J.
    /// Geophys. Res. 87(C12), 9704-9706, 1982: C10 = (0.8 + 0.065 U10)
    /// 1e-3. Their example, 10 m/s, gives their 0.38 m/s.
    pub fn friction(&self) -> f64 {
        ((0.8 + 0.065 * self.wind) * 1e-3).sqrt() * self.wind
    }

    /// The omnidirectional curvature spectrum B(k) = k³ S(k), the sum of
    /// the long waves' B_l and the short waves' B_h (eqs. 31 and 40).
    pub fn curvature(&self, k: f64) -> f64 {
        if self.wind <= 0.0 {
            return 0.0;
        }
        let kp = self.peak();
        let c = phase_speed(k);
        let cp = phase_speed(kp);
        let om = self.omega;
        // JONSWAP's peak enhancement (eqs. 3 and 33 to 35).
        let gamma = if om <= 1.0 { 1.7 } else { 1.7 + 6.0 * om.log10() };
        let sigma = 0.08 * (1.0 + 4.0 * om.powi(-3));
        let r = (k / kp).sqrt() - 1.0;
        let jp = gamma.powf((-r * r / (2.0 * sigma * sigma)).exp());
        let lpm = (-1.25 * (kp / k).powi(2)).exp();
        // The long waves (eqs. 32, 34 and 35).
        let alpha_p = 6e-3 * om.sqrt();
        let fp = lpm * jp * (-om / 10f64.sqrt() * r).exp();
        let long = 0.5 * alpha_p * cp / c * fp;
        // The short waves (eqs. 40 to 44). Their F_m, eq. 41, has no
        // cut-off at long waves, which leaves B_h growing the elevation
        // variance without bound towards wavenumber 0; it is multiplied
        // by the Pierson-Moskowitz cut-off L_PM, as published
        // implementations of the spectrum do (oceansar's, after
        // McDaniel, 2001), which changes nothing shorter than the peak.
        let u = self.friction();
        let alpha_m = if u <= C_M { 1e-2 * (1.0 + (u / C_M).ln()) } else { 1e-2 * (1.0 + 3.0 * (u / C_M).ln()) };
        let fm = lpm * (-0.25 * (k / K_M - 1.0).powi(2)).exp();
        let short = 0.5 * alpha_m.max(0.0) * C_M / c * fm;
        long + short
    }

    /// The angular spreading's Δ(k): the directional spectrum is
    /// ψ(k, φ) = k⁻⁴ B(k) (1 + Δ cos 2φ) / 2π, φ from the wind (eqs. 49,
    /// 57 and 59).
    pub fn spreading(&self, k: f64) -> f64 {
        if self.wind <= 0.0 {
            return 0.0;
        }
        let c = phase_speed(k);
        let cp = phase_speed(self.peak());
        let a0 = 2f64.ln() / 4.0;
        let am = 0.13 * self.friction() / C_M;
        (a0 + 4.0 * (c / cp).powf(2.5) + am * (C_M / c).powf(2.5)).tanh()
    }

    /// The slope variance along and across the wind, and the elevation
    /// variance, of the waves from k0 to k1: ∫ k⁻¹ B (1 ± Δ/2) / 2 dk
    /// and ∫ k⁻³ B dk, by Simpson's rule in log k.
    pub fn moments(&self, k0: f64, k1: f64) -> Moments {
        let n = 200;
        let (l0, l1) = (k0.ln(), k1.ln());
        let h = (l1 - l0) / n as f64;
        let mut m = Moments::default();
        for i in 0..=n {
            let weight = if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 } * h / 3.0;
            let k = (l0 + i as f64 * h).exp();
            let b = self.curvature(k);
            let d = self.spreading(k);
            // dk = k d(ln k).
            m.upwind += weight * b * 0.5 * (1.0 + d / 2.0);
            m.crosswind += weight * b * 0.5 * (1.0 - d / 2.0);
            m.elevation += weight * b / (k * k);
        }
        m
    }
}

/// Variances of a range of the spectrum: slopes along and across the
/// wind, and elevation, m².
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moments {
    pub upwind: f64,
    pub crosswind: f64,
    pub elevation: f64,
}

/// How many octaves of wavelength are drawn as waves, and their longest
/// wavelength, m.
pub const BANDS: usize = 11;
pub const LONGEST: f64 = 512.0;

/// The size of the noise lattice's cells that the renderer sends the
/// camera's place on (`Frame::noise_cell` in common.wgsl), m. Band b's
/// regions are cells of its octave b (`tiles::region_cell`), a tile
/// across: 4.1 km down to 2 m.
pub const ORIGIN_CELL: f64 = 4096.0;

/// The longest wavelength of band b, m, and its lowest wavenumber: its
/// waves are from k_b = 2π / λ_b up to twice that.
pub fn band_wavelength(band: usize) -> f64 {
    LONGEST / (1u64 << band) as f64
}

pub fn band_lowest(band: usize) -> f64 {
    2.0 * PI / band_wavelength(band)
}

/// What one band is drawn with, for a wind sea: the spectrum's
/// variances of its slopes and elevation, the root of its slope
/// variance, the spreading, and the variances as its tile draws them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Band {
    pub moments: Moments,
    /// σ, σ² the band's slope variance: what the tile's fields, of unit
    /// slope variance, are multiplied by.
    pub slope: f64,
    /// Δ at the band's middle wavenumber, from 0 to 1.
    pub spreading: f64,
    /// The slope variances along and across the wind and the elevation
    /// variance of the band as it is drawn: its tile's for that Δ
    /// (`tiles::drawn`), the waves spread over the octave evenly in
    /// log k.
    pub upwind: f64,
    pub crosswind: f64,
    pub elevation: f64,
}

/// What the spectrum is multiplied by so that its whole slope variance,
/// from a twentieth of the peak's wavenumber to ten times the capillary
/// one, is Bréon and Henriot's for the wind. The spectrum gives the
/// waves' shape, how the slope variance is spread over wavelength,
/// direction and fetch; the measurement gives how much there is. From
/// 5 to 20 m/s the two agree within 10%, as Elfouhaily et al. found
/// against Cox and Munk (their section 5); in lighter winds, below those
/// the spectrum was fitted to, it has up to twice too much, and this
/// takes it back to what was measured.
pub fn scale(spectrum: &Spectrum) -> f64 {
    if spectrum.wind <= 0.0 {
        return 0.0;
    }
    let all = spectrum.moments(spectrum.peak() / 20.0, 10.0 * K_M);
    let measured = water::slopes(spectrum.wind);
    (measured.upwind + measured.crosswind) / (all.upwind + all.crosswind)
}

pub fn bands(spectrum: &Spectrum) -> [Band; BANDS] {
    let scale = scale(spectrum);
    std::array::from_fn(|b| {
        let k0 = band_lowest(b);
        let unscaled = spectrum.moments(k0, 2.0 * k0);
        let moments = Moments {
            upwind: unscaled.upwind * scale,
            crosswind: unscaled.crosswind * scale,
            elevation: unscaled.elevation * scale,
        };
        let total = moments.upwind + moments.crosswind;
        let spreading = spectrum.spreading(k0 * 2f64.sqrt()).clamp(0.0, 1.0);
        let [even, aligned] = tiles::drawn_by(b);
        let mixed = |e: f64, a: f64| total * ((1.0 - spreading) * e + spreading * a);
        Band {
            moments,
            slope: total.sqrt(),
            spreading,
            upwind: mixed(even.upwind, aligned.upwind),
            crosswind: mixed(even.crosswind, aligned.crosswind),
            elevation: mixed(even.elevation, aligned.elevation) / (k0 * k0),
        }
    })
}

/// The resolved waves at a point: the slope of the surface, east and
/// north (∂η/∂e, ∂η/∂n), and its elevation, m.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surface {
    pub slope: [f64; 2],
    pub elevation: f64,
}

/// A local frame on the water: where the point is on the lattice of
/// `ORIGIN_CELL` (the origin's place plus an offset), east, north and up
/// at it in ECEF, and the way the wind blows, a unit vector of east and
/// north.
pub struct At {
    pub place: Point<3>,
    pub east: glam::DVec3,
    pub north: glam::DVec3,
    pub wind: [f64; 2],
}

/// How each band's tile has moved at `utc`: `tiles::motion`.
pub fn motions(utc: f64) -> [[f64; 4]; BANDS] {
    std::array::from_fn(|b| tiles::motion(b, utc))
}

/// The resolved waves at a point, as the shader works them out: each
/// band with its weight in `weights` (0 where it is not drawn), for the
/// wind sea `bands` and the tiles' motions at the time, read from
/// `tiles`.
pub fn surface(at: &At, bands: &[Band; BANDS], weights: &[f64; BANDS], motions: &[[f64; 4]; BANDS], tiles: &tiles::Tiles) -> Surface {
    let downwind = at.east * at.wind[0] + at.north * at.wind[1];
    let across = at.north * at.wind[0] - at.east * at.wind[1];
    let mut out = Surface::default();
    for b in 0..BANDS {
        if weights[b] <= 0.0 {
            continue;
        }
        let region = tiles::region_of(at.place, b);
        let size = tiles::region_cell(b);
        let key = tiles::region_key(b);
        let upper = region.frac.map(tiles::zone);
        let (sin, cos) = tiles::rotation(b).sin_cos();
        let l = tiles::tile(b);
        let m = motions[b];
        let (even, aligned) = ((1.0 - bands[b].spreading).sqrt(), bands[b].spreading.sqrt());
        let turned = |re: f64, im: f64| re * m[2] + im * m[3];
        let (mut slope, mut elevation, mut squares) = ([0.0; 2], 0.0, 0.0);
        for corner in 0..8 {
            let bit = |axis: usize| ((corner >> axis) & 1) as i32;
            let w: f64 = (0..3).map(|axis| if bit(axis) == 1 { upper[axis] } else { 1.0 - upper[axis] }).product();
            if w <= 0.0 {
                continue;
            }
            let c = [0, 1, 2].map(|axis| region.cell[axis].wrapping_add(bit(axis)) as u32);
            let hash = noise::xxh32(key.0, &c);
            let offset = tiles::corner_offset(hash);
            // The point from the corner, m, in the wind's axes, turned by
            // the corner's own angle.
            let from = glam::DVec3::from_array([0, 1, 2].map(|axis| (region.frac[axis] - bit(axis) as f64) * size));
            let (st, ct) = tiles::corner_turn(hash);
            let (u, v) = (from.dot(downwind), from.dot(across));
            let (u, v) = (ct * u - st * v, st * u + ct * v);
            let q = [(cos * u - sin * v) / l + offset[0] + m[0], (sin * u + cos * v) / l + offset[1] + m[1]];
            let e = tiles.sample(b, 0, q);
            let a = tiles.sample(b, 1, q);
            let h = tiles.sample(b, 2, q);
            // The slope of the field turned is the tile's turned back.
            let (sx, sy) = (even * turned(e[0], e[1]) + aligned * turned(a[0], a[1]), even * turned(e[2], e[3]) + aligned * turned(a[2], a[3]));
            slope[0] += w * (ct * sx + st * sy);
            slope[1] += w * (ct * sy - st * sx);
            elevation += w * (even * turned(h[0], h[1]) + aligned * turned(h[2], h[3]));
            squares += w * w;
        }
        let norm = weights[b] * bands[b].slope / squares.sqrt();
        let d = downwind * slope[0] + across * slope[1];
        out.slope[0] += d.dot(at.east) * norm;
        out.slope[1] += d.dot(at.north) * norm;
        out.elevation += elevation * norm / band_lowest(b);
    }
    out
}

/// How much of band b a pixel `footprint` metres across draws: all of
/// it while its shortest waves are eight pixels long or more, none once
/// they are two, and in between smoothly.
pub fn weight(band: usize, footprint: f64) -> f64 {
    let shortest = band_wavelength(band) / 2.0;
    let x = ((shortest / footprint).log2() - 1.0) / 2.0;
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The slopes left to shade statistically where the bands are drawn
/// with `weights`: Bréon and Henriot's for the wind, less what is drawn.
pub fn residual(wind: f64, bands: &[Band; BANDS], weights: &[f64; BANDS]) -> Slopes {
    let total = water::slopes(wind);
    let (mut up, mut cross) = (0.0, 0.0);
    for b in 0..BANDS {
        let w2 = weights[b] * weights[b];
        up += w2 * bands[b].upwind;
        cross += w2 * bands[b].crosswind;
    }
    Slopes { upwind: total.upwind - up, crosswind: total.crosswind - cross }
}

/// The fraction of the sea whitecaps cover in a wind of U10 `wind` m/s:
/// Monahan and O'Muircheartaigh, "Optimal power-law description of
/// oceanic whitecap coverage dependence on wind speed", J. Phys.
/// Oceanogr. 10, 2094-2099, 1980, W = 3.84e-6 U10^3.41.
pub fn whitecaps(wind: f64) -> f64 {
    (3.84e-6 * wind.max(0.0).powf(3.41)).min(1.0)
}

/// The reflectance of whitecaps, averaged over the foam of every age
/// they hold, at the renderer's three channels, 680, 550 and 440 nm:
/// Koepke, "Effective reflectance of oceanic whitecaps", Applied Optics
/// 23(11), 1816-1824, 1984, 22% in the visible, falling beyond 600 nm
/// as Frouin, Iacobellis and Deschamps, "Influence of oceanic whitecaps
/// on the global radiation budget", Geophys. Res. Lett. 28(8),
/// 1523-1526, 2001, eq. 5, fit it, exp(-1.75 (λ - 0.6)^0.99), λ in µm:
/// 0.866 of it at 680 nm. Taken as reflecting evenly in every direction.
pub const FOAM_REFLECTANCE: [f64; 3] = [0.22 * 0.8663, 0.22, 0.22];

/// The share of a point covered by foam: whitecaps on the highest
/// crests. Foam covers where the sea's elevation, resolved and not, is
/// above the height τ that the whole sea's elevation exceeds over the
/// fraction W (`whitecaps`), taken as Gaussian; given the resolved
/// elevation η_r, that is 1 - Φ((τ - η_r) / σ_u) for the elevation the
/// waves not drawn add, of variance σ_u². Its mean over the sea is W
/// however much is drawn, and where nothing is it is W everywhere.
pub fn foam(resolved: f64, threshold: f64, unresolved: f64) -> f64 {
    if unresolved <= 1e-12 {
        return if resolved > threshold { 1.0 } else { 0.0 };
    }
    let z = (threshold - resolved) / unresolved.sqrt();
    0.5 * water::erfc(z / 2f64.sqrt())
}

/// The standard normal quantile, by bisection of `water::erfc`: the
/// z above which the fraction `p` of a Gaussian lies.
pub fn quantile_above(p: f64) -> f64 {
    let (mut lo, mut hi) = (-10.0, 10.0);
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if 0.5 * water::erfc(mid / 2f64.sqrt()) > p { lo = mid } else { hi = mid }
    }
    0.5 * (lo + hi)
}

/// The elevation variance of the wind sea outside the drawn bands, m²:
/// longer than `LONGEST` and shorter than the last band.
pub fn elevation_outside(spectrum: &Spectrum) -> f64 {
    let long = spectrum.moments(band_lowest(0) / 1024.0, band_lowest(0)).elevation;
    let short = spectrum.moments(2.0 * band_lowest(BANDS - 1), 10.0 * K_M).elevation;
    (long + short) * scale(spectrum)
}

/// The drawn waves as the eye sees them. A pixel on a drawn wave shows
/// the point of the water it is over, but the eye sees more of the
/// faces turned towards it and none of the backs turned away, which the
/// crests in front hide: of the slopes t along the line of sight
/// (towards the eye, in units of their standard deviation σ_t), it sees
/// them in proportion to φ(t) (a - t)+, a = v_z / (|v_xy| σ_t), as the
/// statistics do (`water::visible_nodes`). So a point's slope t is
/// moved to the slope that has the same share of what is seen below it
/// as t has of the sea: x = F⁻¹(Φ(t)), F the seen slopes' distribution,
/// a monotonic map, which keeps the field continuous, makes every pixel
/// a face the eye can see, and gives the drawn slopes the seen
/// distribution exactly, so the patch's mean is the statistics' without
/// weighting each point (`tests::a_patch_of_drawn_waves_shades_as_the_statistics_do`).
/// F(x) = (a Φ(x) + φ(x)) / (a Φ(a) + φ(a)) for x < a.
pub fn seen(a: f64, t: f64) -> f64 {
    if !a.is_finite() {
        return t;
    }
    let phi = |x: f64| (-0.5 * x * x).exp() / (2.0 * PI).sqrt();
    let cdf = |x: f64| 0.5 * water::erfc(-x / 2f64.sqrt());
    let total = a * cdf(a) + phi(a);
    let target = cdf(t);
    let (mut lo, mut hi) = (-12.0f64, a);
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        if (a * cdf(mid) + phi(mid)) / total < target { lo = mid } else { hi = mid }
    }
    0.5 * (lo + hi)
}

/// The table of `seen` the shader reads: for a at the entries of
/// `water::visible_parameter`, the slope from `-REMAP_REACH` to
/// `REMAP_REACH` in `REMAP` steps, what is added to it.
pub const REMAP: usize = 32;
pub const REMAP_REACH: f64 = 4.0;

pub fn remap_slope(j: usize) -> f64 {
    -REMAP_REACH + 2.0 * REMAP_REACH * j as f64 / (REMAP - 1) as f64
}

pub fn seen_table() -> [[f32; 4]; water::VISIBLE_SLOPES * REMAP / 4] {
    let mut out = [[0.0; 4]; water::VISIBLE_SLOPES * REMAP / 4];
    for i in 0..water::VISIBLE_SLOPES {
        let a = water::visible_parameter(i, water::VISIBLE_SLOPES);
        for j in 0..REMAP {
            let t = remap_slope(j);
            let k = i * REMAP + j;
            out[k / 4][k % 4] = (seen(a, t) - t) as f32;
        }
    }
    out
}

/// `seen` as the shader reads it from the table: bilinearly, the slope
/// clamped to the table's reach for the shift.
pub fn seen_from_table(table: &[[f32; 4]], a: f64, t: f64) -> f64 {
    let fa = (a / (1.0 + a)).clamp(0.0, 1.0) * (water::VISIBLE_SLOPES - 1) as f64;
    let i = (fa as usize).min(water::VISIBLE_SLOPES - 2);
    let ga = fa - i as f64;
    let ft = ((t + REMAP_REACH) / (2.0 * REMAP_REACH)).clamp(0.0, 1.0) * (REMAP - 1) as f64;
    let j = (ft as usize).min(REMAP - 2);
    let gt = ft - j as f64;
    let at = |i: usize, j: usize| {
        let k = i * REMAP + j;
        table[k / 4][k % 4] as f64
    };
    let low = at(i, j) * (1.0 - gt) + at(i, j + 1) * gt;
    let high = at(i + 1, j) * (1.0 - gt) + at(i + 1, j + 1) * gt;
    t + low * (1.0 - ga) + high * ga
}

/// How many ages of the sea the shader's tables hold, from fully
/// developed, Ω = 0.84, to `YOUNGEST`, evenly in log Ω; the shader
/// interpolates between them by the fetch where it is.
pub const ROWS: usize = 8;
pub const YOUNGEST: f64 = 5.0;

pub fn row_omega(row: usize) -> f64 {
    0.84 * (YOUNGEST / 0.84).powf(row as f64 / (ROWS - 1) as f64)
}

/// What render/shaders/water.wgsl's `Waves` holds: mirrors it.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniform {
    pub misc: [f32; 4],
    pub rows: [[f32; 4]; 2 * ROWS * BANDS],
    /// The sea's whole elevation variance for each age, m²: the bands'
    /// and that outside them.
    pub whole: [[f32; 4]; 2],
    pub frames: [[f32; 4]; BANDS],
    pub motion: [[f32; 4]; BANDS],
}

/// The parts of the uniform that change with the wind alone: worked out
/// when it changes.
pub fn uniform(wind: f64) -> Uniform {
    let mut u = Uniform {
        misc: [wind as f32, quantile_above(whitecaps(wind).max(1e-12)) as f32, FOAM_REFLECTANCE[1] as f32, FOAM_REFLECTANCE[0] as f32],
        rows: [[0.0; 4]; 2 * ROWS * BANDS],
        whole: [[0.0; 4]; 2],
        frames: tiles::frames(),
        motion: [[0.0; 4]; BANDS],
    };
    if wind <= 0.0 {
        u.misc[0] = 0.0;
    }
    for row in 0..ROWS {
        let spectrum = Spectrum::new(wind, row_omega(row));
        let bands = bands(&spectrum);
        for (b, band) in bands.iter().enumerate() {
            let i = 2 * (row * BANDS + b);
            u.rows[i] = [band.slope as f32, band.spreading as f32, band.upwind as f32, band.crosswind as f32];
            u.rows[i + 1] = [band.elevation as f32, 0.0, 0.0, 0.0];
        }
        u.whole[row / 4][row % 4] = (elevation_outside(&spectrum) + bands.iter().map(|band| band.elevation).sum::<f64>()) as f32;
    }
    u
}

/// The tiles' motions at `utc` written into the uniform.
pub fn at_time(u: &mut Uniform, utc: f64) {
    for (b, m) in motions(utc).iter().enumerate() {
        u.motion[b] = m.map(|v| v as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;

    /// Over every wind from a breath to a gale and every fetch, what the
    /// bands draw never exceeds the slope variance Bréon and Henriot
    /// measured: the split always leaves the statistics something.
    #[test]
    fn the_drawn_waves_never_exceed_the_measured_slopes() {
        for wind in [0.5, 1.0, 2.6, 5.0, 8.0, 12.0, 16.0, 20.0, 25.0] {
            for fetch in [1e3, 1e4, 5e4, 2e5, 2e6] {
                let s = Spectrum::new(wind, inverse_wave_age(wind, fetch));
                let b = bands(&s);
                let rest = residual(wind, &b, &[1.0; BANDS]);
                let total = water::slopes(wind);
                println!(
                    "{wind} m/s, {} km, Ω {:.2}: drawn {:.4} {:.4} of {:.4} {:.4}",
                    fetch / 1e3,
                    s.omega,
                    total.upwind - rest.upwind,
                    total.crosswind - rest.crosswind,
                    total.upwind,
                    total.crosswind
                );
                assert!(rest.upwind > 0.2 * total.upwind && rest.crosswind > 0.2 * total.crosswind, "{wind} m/s over {fetch} m");
            }
        }
    }

    /// The friction velocity of the paper's own example, and the foam's
    /// fall towards the red.
    #[test]
    fn friction_and_foam_as_published() {
        assert!((Spectrum::new(10.0, 0.84).friction() - 0.38).abs() < 0.005);
        let red = (-1.75f64 * (0.68f64 - 0.6).powf(0.99)).exp();
        assert!((FOAM_REFLECTANCE[0] / 0.22 - red).abs() < 1e-3);
    }

    /// The fetch law's ends: fully developed far from shore, younger
    /// near it.
    #[test]
    fn waves_are_young_near_the_shore() {
        assert!((inverse_wave_age(10.0, 1e8) - 0.84).abs() < 1e-3);
        assert!(inverse_wave_age(10.0, 5e3) > 1.5);
        let near = Spectrum::new(10.0, inverse_wave_age(10.0, 5e3));
        let far = Spectrum::new(10.0, inverse_wave_age(10.0, 1e7));
        // The peak is shorter near shore, and the long waves lower.
        assert!(near.peak() > 2.0 * far.peak());
        assert!(near.moments(0.01, 1.0).elevation < far.moments(0.01, 1.0).elevation);
        // A fully developed sea in 10 m/s: significant wave height
        // 4 σ_η about 2 m (Pierson and Moskowitz 1964: H_s = 0.21 U²/g
        // for U at 19.5 m, some 8% above U10).
        let hs = 4.0 * far.moments(far.peak() / 10.0, 4.0 * K_M).elevation.sqrt();
        let pm = 0.21 * (10.0f64 * 1.08).powi(2) / G;
        assert!((hs / pm - 1.0).abs() < 0.3, "H_s {hs:.2} m against {pm:.2}");
    }

    /// Foam's mean over the sea is the whitecap coverage, however much
    /// of the elevation is drawn.
    #[test]
    fn foam_covers_what_whitecaps_do() {
        let w = whitecaps(12.0);
        assert!((w - 3.84e-6 * 12f64.powf(3.41)).abs() < 1e-12 && w > 0.01 && w < 0.03, "{w}");
        let z = quantile_above(w);
        for drawn in [0.0, 0.3, 0.7, 0.95f64] {
            // Resolved elevation Gaussian of variance `drawn`, the rest of 1 - drawn.
            let n = 4000;
            let mut sum = 0.0;
            for i in 0..n {
                let u = (i as f64 + 0.5) / n as f64;
                let eta = drawn.sqrt() * -quantile_above(u);
                sum += foam(eta, z, 1.0 - drawn);
            }
            let mean = sum / n as f64;
            assert!((mean / w - 1.0).abs() < 0.03, "{drawn} drawn: {mean} against {w}");
        }
    }

    /// The tiles the build made (`//assets/waves:tiles`).
    fn tiles() -> &'static tiles::Tiles {
        static TILES: std::sync::OnceLock<tiles::Tiles> = std::sync::OnceLock::new();
        TILES.get_or_init(|| {
            let path = std::env::var("WAVE_TILES").expect("WAVE_TILES is set by the build");
            tiles::Tiles::decode(&std::fs::read(path).expect("the tiles")).expect("the tiles decode")
        })
    }

    fn at(origin: DVec3, p: DVec3) -> At {
        let up = p.normalize();
        let north = (DVec3::Z - up * up.z).normalize();
        let east = north.cross(up);
        let base = Point::new(noise::volume(origin, ORIGIN_CELL));
        At { place: base.offset(((p - origin) / ORIGIN_CELL).to_array()), east, north, wind: [0.5, 0.8660254] }
    }

    /// The same place at the same time has the same waves, worked out
    /// from a camera over it or from one 30 km away, and the phases
    /// differ only by what the time does.
    #[test]
    fn the_same_place_and_time_give_the_same_waves_from_any_origin() {
        let b = bands(&Spectrum::new(8.0, 0.84));
        let motions = motions(1_782_000_000.25);
        let ground = |lat: f64, lon: f64| geodesy::to_ecef(geodesy::Geodetic { lat: lat.to_radians(), lon: lon.to_radians(), height: -32.0 });
        for (lat, lon) in [(37.6, -122.2), (-33.9, 151.2), (0.0, 180.0), (89.9, 10.0)] {
            let p = ground(lat, lon);
            let (o1, o2) = (p + DVec3::new(3.0, -5.0, 2.0), ground(lat + 0.2, lon - 0.2));
            let a = surface(&at(o1, p), &b, &[1.0; BANDS], &motions, tiles());
            let c = surface(&at(o2, p), &b, &[1.0; BANDS], &motions, tiles());
            assert!((a.elevation - c.elevation).abs() < 1e-6 && (a.slope[0] - c.slope[0]).abs() < 1e-6, "{lat} {lon}: {a:?} {c:?}");
            assert!(a.elevation != 0.0);
        }
    }

    /// Where a band's regions are mixed, near their faces, its slopes are
    /// distributed as they are inside a region: the mix keeps not only
    /// their variance but their shape, the tails the glitter is made of.
    /// A band's slopes along the wind at points over twenty tiles, those
    /// in a mix apart from the rest, each over the whole's deviation:
    /// variance, kurtosis, and how many are beyond two and three.
    #[test]
    fn the_regions_mix_keeps_the_slopes_shape() {
        let b = bands(&Spectrum::new(10.0, 0.84));
        let motions = motions(1_782_000_000.0);
        let origin = geodesy::to_ecef(geodesy::Geodetic { lat: 0.65, lon: -2.13, height: 0.0 });
        let a0 = at(origin, origin);
        let downwind = a0.east * a0.wind[0] + a0.north * a0.wind[1];
        let across = a0.north * a0.wind[0] - a0.east * a0.wind[1];
        for band in [4, 7] {
            let mut weights = [0.0; BANDS];
            weights[band] = 1.0;
            let n = 300;
            let spacing = tiles::tile(band) * 20.3 / n as f64;
            let (mut mixed, mut whole) = (Vec::new(), Vec::new());
            for i in 0..n {
                for j in 0..n {
                    let p = origin + downwind * (i as f64 * spacing) + across * (j as f64 * spacing * 1.07);
                    let here = at(origin, p);
                    let w = surface(&here, &b, &weights, &motions, tiles());
                    let along = w.slope[0] * a0.wind[0] + w.slope[1] * a0.wind[1];
                    let region = tiles::region_of(here.place, band);
                    let mixing = region.frac.iter().any(|&f| tiles::zone(f) > 0.0 && tiles::zone(f) < 1.0);
                    if mixing { mixed.push(along) } else { whole.push(along) }
                }
            }
            let sigma = (mixed.iter().chain(&whole).map(|s| s * s).sum::<f64>() / (n * n) as f64).sqrt();
            let shape = |v: &[f64]| {
                let m2 = v.iter().map(|s| (s / sigma).powi(2)).sum::<f64>() / v.len() as f64;
                let m4 = v.iter().map(|s| (s / sigma).powi(4)).sum::<f64>() / v.len() as f64;
                let beyond = |k: f64| v.iter().filter(|s| (*s / sigma).abs() > k).count() as f64 / v.len() as f64;
                (m2, m4 / (m2 * m2), beyond(2.0), beyond(3.0))
            };
            let (a, c) = (shape(&mixed), shape(&whole));
            println!(
                "band {band}: {:.0}% of the points in a mix; variance {:.3} against {:.3}, kurtosis {:.2} against {:.2}, beyond 2σ {:.4} against {:.4}, beyond 3σ {:.5} against {:.5}",
                100.0 * mixed.len() as f64 / (n * n) as f64, a.0, c.0, a.1, c.1, a.2, c.2, a.3, c.3
            );
            assert!((a.0 / c.0 - 1.0).abs() < 0.08, "band {band}: variance");
            assert!((a.1 - c.1).abs() < 0.3, "band {band}: kurtosis");
            assert!((a.2 / c.2 - 1.0).abs() < 0.2, "band {band}: beyond 2σ");
        }
    }

    /// Over a patch of drawn waves, the slopes have the variance the
    /// bands say: the corners' mixing keeps it.
    #[test]
    fn the_drawn_waves_have_the_bands_variance() {
        let s = Spectrum::new(10.0, 0.84);
        let b = bands(&s);
        let motions = motions(1_782_000_000.0);
        let origin = geodesy::to_ecef(geodesy::Geodetic { lat: 0.65, lon: -2.13, height: 0.0 });
        let a0 = at(origin, origin);
        for band in [3, 6, 9] {
            let mut weights = [0.0; BANDS];
            weights[band] = 1.0;
            let (mut up, mut cross, mut el) = (0.0, 0.0, 0.0);
            let n = 120;
            let spacing = tiles::tile(band) * 18.5 / n as f64;
            let downwind = a0.east * a0.wind[0] + a0.north * a0.wind[1];
            let across = a0.north * a0.wind[0] - a0.east * a0.wind[1];
            for i in 0..n {
                for j in 0..n {
                    let p = origin + downwind * (i as f64 * spacing) + across * (j as f64 * spacing * 1.07);
                    let w = surface(&at(origin, p), &b, &weights, &motions, tiles());
                    let along = w.slope[0] * a0.wind[0] + w.slope[1] * a0.wind[1];
                    let side = -w.slope[0] * a0.wind[1] + w.slope[1] * a0.wind[0];
                    up += along * along;
                    cross += side * side;
                    el += w.elevation * w.elevation;
                }
            }
            let count = (n * n) as f64;
            let m = b[band].moments;
            println!("band {band}: up {:.3e} of {:.3e}, across {:.3e} of {:.3e}, elevation {:.3e} of {:.3e}", up / count, m.upwind, cross / count, m.crosswind, el / count, b[band].elevation);
            // As the tile draws them, and as the spectrum has them.
            let d = &b[band];
            println!("  as drawn: up {:.3e}, across {:.3e}, elevation {:.3e}", d.upwind, d.crosswind, d.elevation);
            assert!((up / count / d.upwind - 1.0).abs() < 0.08, "band {band} upwind as drawn");
            assert!((cross / count / d.crosswind - 1.0).abs() < 0.08, "band {band} crosswind as drawn");
            assert!((el / count / d.elevation - 1.0).abs() < 0.08, "band {band} elevation as drawn");
            assert!((up / count / m.upwind - 1.0).abs() < 0.15, "band {band} upwind");
            assert!((cross / count / m.crosswind - 1.0).abs() < 0.15, "band {band} crosswind");
            assert!((el / count / b[band].elevation - 1.0).abs() < 0.15, "band {band} elevation");
        }
    }

    /// The radiance a patch of drawn waves sends towards the eye, the
    /// mean over many points, against the statistical model's for the
    /// same view, sky, sun and wind, at pixel footprints from a few
    /// centimetres, where every band is drawn, to hundreds of metres,
    /// where none is. Each point is a rough surface tilted by the drawn
    /// slope as the eye sees it (`seen`) and rough with the slopes left
    /// over (`residual`), as the shader draws it. Sky
    /// and sun are mirrored by brute force over the slopes (`water::mirror`,
    /// `water::glitter`), the means of twelve patches. Held within 8.5%
    /// for the sky and 7% for the sun, which the drawn waves' slopes being
    /// a sum of finitely many waves, not quite Gaussian, and the shadows
    /// the drawn waves cast on each other, which a tilted rough surface
    /// does not know of, account for: at 20° below the horizon with
    /// everything drawn the sky is 7% over, at 45° 1%, and the sun 2 to 6%
    /// over (2026-12-01; the same, to within half a percent, for the
    /// regions of 16 tiles unturned before, whose one patch had said 4.5%).
    #[test]
    fn a_patch_of_drawn_waves_shades_as_the_statistics_do() {
        let n = water::index();
        // Twelve patches some 8 km apart, their means taken together: one
        // patch is a few tiles of its coarsest band, whose waves it holds
        // a few of, and a patch's mean differs from another's by some 3%.
        let origins = [0.65, 0.6513, 0.6527, 0.6541, 0.6555, 0.6569, 0.6583, 0.6597, 0.6611, 0.6625, 0.6639, 0.6653].map(|lat| geodesy::to_ecef(geodesy::Geodetic { lat, lon: -2.13, height: 0.0 }));
        let motions = motions(1_782_000_000.0);
        let normalized = |a: DVec3| a.normalize();
        let mut worst: f64 = 0.0;
        let table = seen_table();
        for (wind, fetch) in [(8.0, 2e6), (8.0, 15e3), (2.6, 2e6)] {
            let spectrum = Spectrum::new(wind, inverse_wave_age(wind, fetch));
            let b = bands(&spectrum);
            let total = water::slopes(wind);
            for elevation in [20.0f64, 45.0] {
                let e = elevation.to_radians();
                // Local axes: x east, the way the wind blows; y north; z up.
                let view = DVec3::new(-e.cos() * 0.8f64.cos(), e.cos() * 0.8f64.sin(), e.sin());
                // The sun near where the level sea would mirror it to the
                // eye: in the glitter.
                let mirror = DVec3::new(-view.x, -view.y, view.z);
                let sun = normalized(mirror + DVec3::new(-mirror.y, mirror.x, 0.0) * 0.08 + DVec3::Z * 0.05);
                let sky = |r: DVec3| 1.0 / (0.3 + r.z) + 3.0 * (10.0 * (r.dot(sun) - 1.0)).exp();
                let statistical_sky = water::mirror_with(view.to_array(), &total, n, |r| sky(DVec3::from_array(r)), 300);
                let statistical_sun = water::glitter(view.to_array(), sun.to_array(), &total, n);
                for footprint in [0.03, 0.5, 5.0, 50.0, 500.0] {
                    let weights: [f64; BANDS] = std::array::from_fn(|band| weight(band, footprint));
                    let rest = residual(wind, &b, &weights);
                    let first = weights.iter().position(|&w| w > 0.0);
                    let horizontal = (view.x * view.x + view.y * view.y).sqrt();
                    let (cos, sin) = (view.x / horizontal, view.y / horizontal);
                    let drawn_along: f64 = (0..BANDS).map(|i| weights[i] * weights[i] * (b[i].moments.upwind * cos * cos + b[i].moments.crosswind * sin * sin)).sum();
                    // With nothing drawn every point is the level sea: one
                    // a patch says it, on the finer grid of slopes that
                    // the statistics are met to a thousandth on.
                    let (count, steps) = if first.is_some() { (36, 30) } else { (1, 60) };
                    let extent = first.map_or(1.0, |f| 3.0 * tiles::tile(f));
                    // A row of points a thread: each point mirrors the sky
                    // by brute force, and there are 1,296 of them in each
                    // patch. The rows' sums are added in order.
                    let rows: Vec<(f64, f64)> = std::thread::scope(|scope| {
                        let (b, weights, rest, motions, table, sky) = (&b, &weights, &rest, &motions, &table, &sky);
                        let mirroring: Vec<_> = (0..count * origins.len())
                            .map(|row| {
                                let (origin, i) = (origins[row / count], row % count);
                                let a0 = at(origin, origin);
                                scope.spawn(move || {
                                    let (mut sum_sky, mut sum_sun) = (0.0, 0.0);
                        for j in 0..count {
                            let (x, y) = ((i as f64 + 0.37) / count as f64 * extent, (j as f64 + 0.71) / count as f64 * extent * 1.13);
                            let p = origin + a0.east * x + a0.north * y;
                            let mut here = at(origin, p);
                            here.wind = [1.0, 0.0];
                            let w = surface(&here, b, weights, motions, tiles());
                            // The slope along the line of sight, towards the eye,
                            // moved to the one seen (`seen`).
                            let toward = DVec3::new(view.x / horizontal, view.y / horizontal, 0.0);
                            let t = w.slope[0] * toward.x + w.slope[1] * toward.y;
                            let sigma = drawn_along.sqrt();
                            let moved = if sigma > 0.0 {
                                let a = view.z / (horizontal * sigma);
                                seen_from_table(table, a, t / sigma) * sigma
                            } else {
                                t
                            };
                            let slope = [w.slope[0] + (moved - t) * toward.x, w.slope[1] + (moved - t) * toward.y];
                            let normal = normalized(DVec3::new(-slope[0], -slope[1], 1.0));
                            let seen = 1.0;
                            let t1 = normalized(DVec3::X - normal * normal.x);
                            let t2 = normal.cross(t1);
                            let local = |d: DVec3| [d.dot(t1), d.dot(t2), d.dot(normal)];
                            let world = |r: [f64; 3]| t1 * r[0] + t2 * r[1] + normal * r[2];
                            let mirrored = water::mirror_with(local(view), rest, n, |r| {
                                let r = world(r);
                                if r.z <= 0.0 { 0.0 } else { sky(r) }
                            }, steps);
                            sum_sky += seen * mirrored;
                            sum_sun += seen * water::glitter(local(view), local(sun), rest, n);
                        }
                                    (sum_sky, sum_sun)
                                })
                            })
                            .collect();
                        mirroring.into_iter().map(|thread| thread.join().expect("a row of points")).collect()
                    });
                    let (sum_sky, sum_sun) = rows.iter().fold((0.0, 0.0), |sum, row| (sum.0 + row.0, sum.1 + row.1));
                    let points = (count * count * origins.len()) as f64;
                    let (patch_sky, patch_sun) = (sum_sky / points, sum_sun / points);
                    let (err_sky, err_sun) = (patch_sky / statistical_sky - 1.0, patch_sun / statistical_sun.max(1e-12) - 1.0);
                    println!(
                        "{wind} m/s over {} km, view {elevation}° down, footprint {footprint} m: sky {patch_sky:.4} against {statistical_sky:.4} ({err_sky:+.3}); sun {patch_sun:.4e} against {statistical_sun:.4e} ({err_sun:+.3})",
                        fetch / 1e3
                    );
                    worst = worst.max(err_sky.abs());
                    // Exactly the statistics where nothing is drawn.
                    if first.is_none() {
                        assert!(err_sky.abs() < 1e-3 && err_sun.abs() < 1e-3);
                    }
                    assert!(err_sky.abs() < 0.085, "sky {err_sky:+.3}");
                    assert!(err_sun.abs() < 0.07, "sun {err_sun:+.3}");
                }
            }
        }
        println!("worst sky: {worst:.3}");
    }
}
