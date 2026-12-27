//! The glare about the lights drawn as points, drawn once for the picture
//! at a cost that does not grow with how many lights there are.
//!
//! The veil a light casts is its illuminance at the eye times the CIE
//! 146:2002 disability glare kernel (`veil`, lights.wgsl), cut at
//! `REACH` pixels. The kernel is split in two:
//!
//! - *Near*, within `NEAR` pixels: each light's own quad draws the
//!   kernel less what the far part draws there (`near`, from the table
//!   the frame's uniform holds), faded out from `NEAR_FADE` to `NEAR`.
//! - *Far*: every light that is not hidden adds its illuminance to a
//!   target half the picture's size, as a bilinear splat (lights.wgsl,
//!   `GLARE_SPLAT`). Six passes halve it in turn, each with the
//!   binomial filter of 8 a side (`HALVING`, glare.wgsl): a pyramid. One
//!   pass sums the levels, each read by a cubic B-spline and times its
//!   weight, at the first level's size, and the tone curve and the meter
//!   read the sum by a cubic B-spline (composite.wgsl). The weights are
//!   fitted, for each pixel's angle, so that what the levels draw, worked
//!   out here texel for texel (`tables`), is the kernel beyond
//!   `NEAR_FADE` (`weights`).
//!
//! Where few lights have glare to see (`few`), the far part is not run:
//! each of them draws the whole kernel with its own quad.
//!
//! Its cost is the half-size target's, whatever the number of lights,
//! and a quad of 20 by 20 pixels a light. The tests draw both parts on
//! the CPU the way the shaders do and hold their sum to the kernel.

/// The kernel of CIE 146:2002's general disability glare equation, for
/// an observer of 25 with eyes of pigmentation 0.5, cd/m² of veil for a
/// lux at the eye, `theta` degrees from the light: as lights.wgsl's
/// `veil`, held at 0.1 degrees within it.
pub fn veil(theta: f64) -> f64 {
    const AGE: f64 = 1.0256; // 1 + (25 / 62.5)^4
    const PIGMENT: f64 = 0.5;
    let t = theta.max(0.1);
    10.0 / (t * t * t) + (5.0 / (t * t) + 0.1 * PIGMENT / t) * AGE + 0.0025 * PIGMENT
}

/// How far the glare is drawn, pixels; it fades out over its last
/// quarter: lights.wgsl's `GLARE_REACH`.
pub const REACH: f64 = 160.0;

/// Within this many pixels of a light its own quad draws the kernel, less
/// the far part; from `NEAR_FADE` it fades to nothing at `NEAR`.
/// The levels' sum is held to the kernel from `NEAR_FADE` on. Within it
/// the kernel climbs as 1/θ³, faster than the levels, and the near part
/// is what they leave; held from 11 pixels instead, the levels would be
/// over the kernel from 5 pixels in, where the near part cannot take
/// light away (`both_parts_drawn_are_the_kernel`).
pub const NEAR: f64 = 10.0;
pub const NEAR_FADE: f64 = 8.0;

/// The levels of the pyramid, and the size of a texel of the first in
/// pixels.
pub const LEVELS: usize = 7;
pub const FIRST: f64 = 2.0;

/// The kernel as drawn: the CIE's, faded out over the last quarter of
/// `REACH` as lights.wgsl's smoothstep has it.
pub fn kernel(r: f64, pixel_degrees: f64) -> f64 {
    let t = ((r - 0.75 * REACH) / (0.25 * REACH)).clamp(0.0, 1.0);
    veil(r * pixel_degrees) * (1.0 - t * t * (3.0 - 2.0 * t))
}

/// The size of a texel of each level, pixels.
pub fn texels() -> [f64; LEVELS] {
    std::array::from_fn(|k| FIRST * (1u32 << k) as f64)
}

/// The step of the tables of what each level draws, pixels, and how far
/// they reach.
pub const TABLE_STEP: f64 = 0.5;
const TABLE_REACH: f64 = REACH + 32.0;

/// A level's response along one axis to a light of 1 at `light` pixels,
/// at the pixels from 0 to `side`, as the shaders draw it: the splat
/// into the first level's texels, `level` halvings of [1, 3, 3, 1] / 8,
/// the level read bilinearly at the first level's texel centres, and the
/// first level read bilinearly at the pixels' centres. Every step is a
/// product of the same along each axis, so a level draws a light as the
/// product of this along x and along y.
fn response(level: usize, light: f64, side: usize) -> Vec<f64> {
    let first = side / FIRST as usize;
    let mut texels = vec![0.0; first];
    let u = light / FIRST - 0.5;
    let i = u.floor() as usize;
    texels[i] += 1.0 - (u - i as f64);
    texels[i + 1] += u - i as f64;
    for _ in 0..level {
        texels = halved(&texels);
    }
    let scale = (1u32 << level) as f64;
    let read: Vec<f64> = (0..first).map(|x| bspline(&texels, (x as f64 + 0.5) / scale)).collect();
    (0..side).map(|p| bspline(&read, (p as f64 + 0.5) / FIRST)).collect()
}

/// The weights of a halving, a side: the binomial of 8, [1, 7, 21, 35,
/// 35, 21, 7, 1] / 128, on the 8 texels about the new texel's centre.
/// glare.wgsl's `halve`. Wide enough that a level is not much narrower
/// than its texels, and a light is drawn alike wherever it falls on them.
pub const HALVING: [f64; 8] = [1.0 / 128.0, 7.0 / 128.0, 21.0 / 128.0, 35.0 / 128.0, 35.0 / 128.0, 21.0 / 128.0, 7.0 / 128.0, 1.0 / 128.0];

fn clamped(v: &[f64], i: i64) -> f64 {
    v[i.clamp(0, v.len() as i64 - 1) as usize]
}

/// The next level along a side: texel x of it from texels 2x - 3 to
/// 2x + 4 of this one.
fn halved(v: &[f64]) -> Vec<f64> {
    (0..v.len() / 2).map(|x| HALVING.iter().enumerate().map(|(j, w)| w * clamped(v, 2 * x as i64 - 3 + j as i64)).sum()).collect()
}

/// The cubic B-spline through texels `v` at `c` texels, centres at whole
/// numbers plus a half (glare.wgsl's `bspline`): smooth, so that a
/// level read between its texels is drawn alike wherever a light falls
/// on them. Unser, "Splines: a perfect fit for signal and image
/// processing", IEEE Signal Processing Magazine, 1999: the weights of
/// the four texels about the point.
fn bspline(v: &[f64], c: f64) -> f64 {
    let u = c - 0.5;
    let i = u.floor() as i64;
    let f = u - i as f64;
    let w = bspline_weights(f);
    (0..4).map(|n| w[n] * clamped(v, i - 1 + n as i64)).sum()
}

pub fn bspline_weights(f: f64) -> [f64; 4] {
    [(1.0 - f).powi(3) / 6.0, (3.0 * f.powi(3) - 6.0 * f * f + 4.0) / 6.0, (-3.0 * f.powi(3) + 3.0 * f * f + 3.0 * f + 1.0) / 6.0, f.powi(3) / 6.0]
}

/// What each level draws of a light of 1 with a weight of 1, at radii of
/// `TABLE_STEP` pixels: the mean over rings of the product of its
/// responses along x and y, and over lights at 16 places, which fall
/// differently on the levels' texels.
pub fn tables() -> &'static [Vec<f64>; LEVELS] {
    static TABLES: std::sync::OnceLock<[Vec<f64>; LEVELS]> = std::sync::OnceLock::new();
    TABLES.get_or_init(|| {
        let side = 2048;
        let bins = (TABLE_REACH / TABLE_STEP) as usize + 1;
        let places: Vec<(f64, f64)> = (0..16).map(|n| (700.0 + 37.31 * n as f64, 700.0 + 53.17 * ((n * 7) % 16) as f64)).collect();
        std::array::from_fn(|k| {
            let (mut sum, mut count) = (vec![0.0; bins], vec![0usize; bins]);
            for &(lx, ly) in &places {
                let (rx, ry) = (response(k, lx, side), response(k, ly, side));
                let window = |c: f64| ((c - TABLE_REACH).floor().max(0.0) as usize)..((c + TABLE_REACH).ceil() as usize).min(side);
                for y in window(ly) {
                    for x in window(lx) {
                        let r = ((x as f64 + 0.5 - lx).powi(2) + (y as f64 + 0.5 - ly).powi(2)).sqrt();
                        let b = (r / TABLE_STEP).round() as usize;
                        if b < bins {
                            sum[b] += rx[x] * ry[y];
                            count[b] += 1;
                        }
                    }
                }
            }
            sum.iter().zip(&count).map(|(s, &n)| if n > 0 { s / n as f64 } else { 0.0 }).collect()
        })
    })
}

/// A table at `r` pixels, linearly between its entries.
fn table_at(table: &[f64], r: f64) -> f64 {
    let u = (r / TABLE_STEP).max(0.0);
    let i = (u.floor() as usize).min(table.len() - 2);
    let f = (u - i as f64).min(1.0);
    (1.0 - f) * table[i] + f * table[i + 1]
}

/// The far part at `r` pixels: what the levels draw with `weights`.
pub fn far(r: f64, weights: &[f64; LEVELS]) -> f64 {
    tables().iter().zip(weights).map(|(t, w)| w * table_at(t, r)).sum()
}

/// The near part at `r` pixels from `far_near`, the far part at radii of
/// `TABLE_STEP` within `NEAR` (`near_table`): the kernel less the far
/// part, faded out from `NEAR_FADE` to `NEAR`, as lights.wgsl's `near`.
pub fn near(r: f64, pixel_degrees: f64, far_near: &[f32; NEAR_ENTRIES]) -> f64 {
    let t = ((r - NEAR_FADE) / (NEAR - NEAR_FADE)).clamp(0.0, 1.0);
    let u = (r / TABLE_STEP).min((NEAR_ENTRIES - 1) as f64);
    let i = (u.floor() as usize).min(NEAR_ENTRIES - 2);
    let f = u - i as f64;
    let far = (1.0 - f) * far_near[i] as f64 + f * far_near[i + 1] as f64;
    (kernel(r, pixel_degrees) - far).max(0.0) * (1.0 - t * t * (3.0 - 2.0 * t))
}

/// The entries of `near_table`: radii 0 to `NEAR` pixels by `TABLE_STEP`,
/// and one to spare.
pub const NEAR_ENTRIES: usize = 24;

/// The radii the fit holds the far part to the kernel at, pixels: from
/// `NEAR_FADE`, where the near part starts to fade, to where the kernel
/// starts to.
fn radii() -> Vec<f64> {
    (0..=400).map(|n| NEAR_FADE + (0.75 * REACH - NEAR_FADE) * n as f64 / 400.0).collect()
}

/// What the sum pass multiplies each level by for a pixel of
/// `pixel_degrees`, the first level's 0: non-negative least squares of
/// the relative error over `radii` (Lawson and Hanson, "Solving Least
/// Squares Problems", 1974, chapter 23, the NNLS algorithm).
pub fn weights(pixel_degrees: f64) -> [f64; LEVELS] {
    let tables = tables();
    let rows: Vec<(Vec<f64>, f64)> = radii()
        .into_iter()
        .map(|r| {
            let k = kernel(r, pixel_degrees);
            (tables[1..].iter().map(|t| table_at(t, r) / k).collect(), 1.0)
        })
        .collect();
    let x = nnls(&rows, LEVELS - 1);
    std::array::from_fn(|k| if k == 0 { 0.0 } else { x[k - 1] })
}

/// The far part within `NEAR`, at radii of `TABLE_STEP`: what each
/// light's own quad leaves to the levels there.
pub fn near_table(weights: &[f64; LEVELS]) -> [f32; NEAR_ENTRIES] {
    std::array::from_fn(|n| far(n as f64 * TABLE_STEP, weights) as f32)
}

/// Within how many metres of the eye a light draws all its glare with its
/// own quad, not the pyramid (lights.wgsl's `GLARE_EYE`), and an aircraft's
/// light, which is always on, from a chase camera (`GLARE_OWN`).
pub const EYE: f64 = 20.0;
pub const OWN: f64 = 80.0;

/// Minimum glare in exposed units, as a fraction of exposure white.
/// Skip the glare passes when all sources fall below this threshold at `NEAR_FADE` pixels.
/// The tone curve slope is 0.3104 below 0.06. The linear sRGB slope is 12.92.
/// Half an 8-bit level above black corresponds to 1/2045.5 in exposed units.
pub const FAINTEST: f64 = 1.0 / 2048.0;

/// How far the glare of `brightest` can be seen, pixels, as lights.wgsl's
/// `seen_to` has it: beyond `NEAR` the kernel is under 20 / θ².
pub fn seen_to(brightest: f64, exposure: f64, pixel_degrees: f64) -> f64 {
    ((20.0 * brightest * exposure / FAINTEST).sqrt() / pixel_degrees).clamp(NEAR, REACH)
}

/// The most lights, and the most of the picture that their quads cover, for
/// which each light draws all its glare with its own quad and the pyramid is
/// not run. A rule: so few cost less than the pyramid, whose cost is the same
/// for one light as for thousands, and what their quads leave out, the glare
/// under `FAINTEST` of each and of all the other lights, stays unseen.
pub const FEW: usize = 64;
pub const FEW_COVER: f64 = 0.25;

/// Whether lights whose glare is seen to `seen_to` pixels are few enough to
/// draw it with their own quads, in a picture of `pixels`.
pub fn few(seen_to: &[f64], pixels: f64) -> bool {
    seen_to.len() <= FEW && seen_to.iter().map(|r| 4.0 * r * r).sum::<f64>() <= FEW_COVER * pixels
}

/// Above how many degrees of the sun every light is in its day mode: the
/// controls switch from day to twilight where the light on a surface
/// facing the sky falls to a few hundred lux, which a sun 6 degrees up
/// is well above.
pub const DAY_SUN: f64 = 6.0;

/// Whether the glare of lights whose brightest is `brightest`, the
/// illuminance at the eye times the share of it that counts for glare,
/// lx, can be seen at `exposure` (cd/m² to exposed) on pixels of
/// `pixel_degrees`.
pub fn drawn(brightest: f64, exposure: f64, pixel_degrees: f64) -> bool {
    drawn_ratio(brightest, exposure, pixel_degrees) >= 1.0
}

/// How many times the faintest drawn the glare of `brightest` is.
pub fn drawn_ratio(brightest: f64, exposure: f64, pixel_degrees: f64) -> f64 {
    brightest * veil(NEAR_FADE * pixel_degrees) * exposure / FAINTEST
}

/// The widest that what shines of a light is, m: a radius of 0.5 m, a
/// floodlight's (`lights::Fixture::radius`).
const WIDEST: f64 = 0.5;

/// The directions that a light shows from in a picture, itself or by its
/// glare: thousands of lights stand around, and most are not among them.
pub struct Field {
    to_camera: glam::DQuat,
    /// How far from the middle of the view, across and up, for each metre in
    /// front of the camera.
    most: (f64, f64),
}

impl Field {
    /// Of a camera turned by `rotation`, `fov_y` rad of view up and down, with
    /// a picture of `size` pixels.
    pub fn new(rotation: glam::Quat, fov_y: f32, size: (u32, u32)) -> Field {
        let up = (fov_y as f64 / 2.0).tan();
        let pixel = 2.0 * up / size.1 as f64;
        // What the pyramid is splatted from, with more than a texel and more
        // than the renderer looks for its lights in (`glare_drawn`); and the
        // longest quad, with the blur of a light of no size (lights.wgsl).
        let splat = crate::gpu::GLARE_FIELD.0 as f64 / crate::gpu::GLARE_FIELD.1 as f64;
        let most = |half: f64| (half * splat + 0.02 + 2.0 * FIRST * pixel).max(half + (REACH + 3.0) * pixel);
        Field { to_camera: rotation.as_dquat().conjugate(), most: (most(up * size.0 as f64 / size.1 as f64), most(up)) }
    }

    /// Whether a light `offset` m from the camera may show.
    pub fn holds(&self, offset: glam::DVec3) -> bool {
        let at = self.to_camera * offset;
        // Three deviations of its blur, half its radius each.
        let wide = 1.5 * WIDEST;
        at.z < 0.0 && at.x.abs() <= -at.z * self.most.0 + wide && at.y.abs() <= -at.z * self.most.1 + wide
    }
}

/// What the shaders take for a pixel of `pixel_degrees`, as the frame's
/// uniform holds it: the levels' weights, and the far part within
/// `NEAR`. Fitted once for each pixel's angle there is.
pub fn uniform(pixel_degrees: f64) -> ([[f32; 4]; 2], [[f32; 4]; NEAR_ENTRIES / 4]) {
    thread_local! {
        static LAST: std::cell::Cell<Option<(u64, [[f32; 4]; 2], [[f32; 4]; NEAR_ENTRIES / 4])>> = const { std::cell::Cell::new(None) };
    }
    if let Some((bits, w, n)) = LAST.get()
        && bits == pixel_degrees.to_bits()
    {
        return (w, n);
    }
    let w = weights(pixel_degrees);
    let near = near_table(&w);
    let weights: [[f32; 4]; 2] = std::array::from_fn(|i| std::array::from_fn(|j| w.get(4 * i + j).map_or(0.0, |w| *w as f32)));
    let near: [[f32; 4]; NEAR_ENTRIES / 4] = std::array::from_fn(|i| std::array::from_fn(|j| near[4 * i + j]));
    LAST.set(Some((pixel_degrees.to_bits(), weights, near)));
    (weights, near)
}

/// Lawson and Hanson's NNLS for min |A x - b| with x >= 0, `rows` of
/// (A's row, b).
fn nnls(rows: &[(Vec<f64>, f64)], n: usize) -> Vec<f64> {
    let gradient = |x: &[f64]| -> Vec<f64> {
        let mut w = vec![0.0; n];
        for (a, b) in rows {
            let residual = b - a.iter().zip(x).map(|(a, x)| a * x).sum::<f64>();
            for j in 0..n {
                w[j] += a[j] * residual;
            }
        }
        w
    };
    // Least squares on the columns in `passive`, the rest held at 0.
    let solve = |passive: &[bool]| -> Vec<f64> {
        let cols: Vec<usize> = (0..n).filter(|&j| passive[j]).collect();
        let m = cols.len();
        let mut ata = vec![vec![0.0; m]; m];
        let mut atb = vec![0.0; m];
        for (a, b) in rows {
            for (i, &ci) in cols.iter().enumerate() {
                atb[i] += a[ci] * b;
                for (j, &cj) in cols.iter().enumerate() {
                    ata[i][j] += a[ci] * a[cj];
                }
            }
        }
        // Gaussian elimination with partial pivoting.
        for c in 0..m {
            let p = (c..m).max_by(|&i, &j| ata[i][c].abs().total_cmp(&ata[j][c].abs())).unwrap();
            ata.swap(c, p);
            atb.swap(c, p);
            for r in c + 1..m {
                let f = ata[r][c] / ata[c][c];
                for k in c..m {
                    ata[r][k] -= f * ata[c][k];
                }
                atb[r] -= f * atb[c];
            }
        }
        let mut z = vec![0.0; m];
        for c in (0..m).rev() {
            z[c] = (atb[c] - (c + 1..m).map(|k| ata[c][k] * z[k]).sum::<f64>()) / ata[c][c];
        }
        let mut out = vec![0.0; n];
        for (i, &ci) in cols.iter().enumerate() {
            out[ci] = z[i];
        }
        out
    };
    let mut x = vec![0.0; n];
    let mut passive = vec![false; n];
    for _ in 0..3 * n {
        let w = gradient(&x);
        let Some(j) = (0..n).filter(|&j| !passive[j] && w[j] > 1e-12).max_by(|&a, &b| w[a].total_cmp(&w[b])) else { break };
        passive[j] = true;
        loop {
            let z = solve(&passive);
            if (0..n).all(|j| !passive[j] || z[j] > 0.0) {
                x = z;
                break;
            }
            let alpha = (0..n)
                .filter(|&j| passive[j] && z[j] <= 0.0)
                .map(|j| x[j] / (x[j] - z[j]))
                .fold(f64::MAX, f64::min);
            for j in 0..n {
                x[j] += alpha * (z[j] - x[j]);
                if passive[j] && x[j] <= 1e-15 {
                    passive[j] = false;
                    x[j] = 0.0;
                }
            }
        }
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The picture of the reference camera: 720 pixels at 55 degrees.
    const DEGREES: f64 = 55.0 / 720.0;

    /// No light that lights.wgsl draws into the picture or the pyramid is left
    /// out, and most of those about the camera are.
    #[test]
    fn the_field_holds_every_light_that_shows() {
        let (mut held, mut shown) = (0, 0);
        const LIGHTS: u32 = 200_000;
        for n in 0..LIGHTS {
            let any = |stream: u32| f64::from(noise::xxh32(stream, &[n])) / 2.0_f64.powi(32);
            let size = [(1280, 720), (640, 360), (960, 600), (400, 900)][n as usize % 4];
            let fov = 0.05 + 1.5 * any(1);
            let rotation = glam::DQuat::from_euler(glam::EulerRot::XYZ, 6.3 * any(2), 6.3 * any(3), 6.3 * any(4));
            let (z, turn) = (2.0 * any(5) - 1.0, 6.3 * any(6));
            let flat = (1.0 - z * z).sqrt();
            let distance = 0.1 * 1e6_f64.powf(any(7));
            let at = distance * glam::DVec3::new(flat * turn.cos(), flat * turn.sin(), z);
            // As `vs` places it, in pixels from the picture's middle.
            let pixel = 2.0 * (fov / 2.0).tan() / size.1 as f64;
            let half = [size.0 as f64 / 2.0, size.1 as f64 / 2.0];
            let place = [at.x / -at.z / pixel, at.y / -at.z / pixel];
            let radius = WIDEST / distance / pixel;
            let quad = (3.0 * (0.49 + 0.25 * radius * radius).sqrt()).max(REACH);
            let shows = at.z < 0.0
                && ((0..2).all(|i| place[i].abs() <= half[i] + quad) || (0..2).all(|i| place[i].abs() <= 1.5 * half[i] + 2.0 * FIRST));
            let holds = Field::new(rotation.as_quat(), fov as f32, size).holds(rotation * at);
            assert!(holds || !shows, "light {n}: {at} of {size:?} at {fov}");
            held += u32::from(holds);
            shown += u32::from(shows);
        }
        println!("{held} held, {shown} shown of {LIGHTS}");
        assert!(shown > LIGHTS / 20 && held < LIGHTS / 2, "{held} held, {shown} shown");
    }

    /// A level of the pyramid, texel for texel: `side` by `side`.
    struct Level {
        side: usize,
        v: Vec<f64>,
    }

    impl Level {
        fn at(&self, x: i64, y: i64) -> f64 {
            let c = |v: i64| v.clamp(0, self.side as i64 - 1) as usize;
            self.v[c(y) * self.side + c(x)]
        }

        /// The cubic B-spline at `u, v` texels, as glare.wgsl reads.
        fn bspline(&self, u: f64, v: f64) -> f64 {
            let (u, v) = (u - 0.5, v - 0.5);
            let (i, j) = (u.floor() as i64, v.floor() as i64);
            let (wu, wv) = (bspline_weights(u - i as f64), bspline_weights(v - j as f64));
            let mut sum = 0.0;
            for b in 0..4 {
                for a in 0..4 {
                    sum += wu[a] * wv[b] * self.at(i - 1 + a as i64, j - 1 + b as i64);
                }
            }
            sum
        }

        /// The next level, glare.wgsl's `halve`: `HALVING` along each side.
        fn down(&self) -> Level {
            let side = self.side / 2;
            let mut v = vec![0.0; side * side];
            for y in 0..side {
                for x in 0..side {
                    let mut sum = 0.0;
                    for (b, wb) in HALVING.iter().enumerate() {
                        for (a, wa) in HALVING.iter().enumerate() {
                            sum += wa * wb * self.at(2 * x as i64 - 3 + a as i64, 2 * y as i64 - 3 + b as i64);
                        }
                    }
                    v[y * side + x] = sum;
                }
            }
            Level { side, v }
        }
    }

    /// The glare, near and far, a light of a lux at the eye casts at
    /// `light` pixels from the corner, drawn as the shaders draw it, at
    /// every pixel of a square of `side` pixels: the splat, the
    /// halvings and the sum in two dimensions, texel for texel, and each
    /// light's near part from the table the frame's uniform holds.
    fn drawn(light: (f64, f64), side: usize) -> Vec<f64> {
        let w = weights(DEGREES);
        let far_near = near_table(&w);
        let first = side / FIRST as usize;
        let mut level = Level { side: first, v: vec![0.0; first * first] };
        let (u, v) = (light.0 / FIRST - 0.5, light.1 / FIRST - 0.5);
        let (i, j) = (u.floor() as usize, v.floor() as usize);
        let (fu, fv) = (u - i as f64, v - j as f64);
        for (di, dj, f) in [(0, 0, (1.0 - fu) * (1.0 - fv)), (1, 0, fu * (1.0 - fv)), (0, 1, (1.0 - fu) * fv), (1, 1, fu * fv)] {
            level.v[(j + dj) * first + i + di] += f;
        }
        let mut levels = vec![level];
        for _ in 1..LEVELS {
            levels.push(levels.last().unwrap().down());
        }
        let mut sum = Level { side: first, v: vec![0.0; first * first] };
        for y in 0..first {
            for x in 0..first {
                sum.v[y * first + x] = levels
                    .iter()
                    .enumerate()
                    .map(|(k, l)| {
                        let s = (1u32 << k) as f64;
                        (w[k] as f32) as f64 * l.bspline((x as f64 + 0.5) / s, (y as f64 + 0.5) / s)
                    })
                    .sum();
            }
        }
        let mut out = vec![0.0; side * side];
        for y in 0..side {
            for x in 0..side {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let r = ((px - light.0).powi(2) + (py - light.1).powi(2)).sqrt();
                out[y * side + x] = sum.bspline(px / FIRST, py / FIRST) + near(r, DEGREES, &far_near);
            }
        }
        out
    }

    /// Over rings a pixel wide from the light: the mean of what is
    /// drawn against the kernel, and the worst pixel of each.
    fn rings(drawn: &[f64], light: (f64, f64), side: usize, from: f64, to: f64) -> (f64, f64) {
        let mut sums = vec![(0.0, 0.0, 0usize); to as usize + 2];
        let mut worst = 0.0f64;
        for y in 0..side {
            for x in 0..side {
                let r = ((x as f64 + 0.5 - light.0).powi(2) + (y as f64 + 0.5 - light.1).powi(2)).sqrt();
                if r < from || r > to {
                    continue;
                }
                let k = kernel(r, DEGREES);
                let d = drawn[y * side + x];
                worst = worst.max((d / k - 1.0).abs());
                let s = &mut sums[r as usize];
                s.0 += d;
                s.1 += k;
                s.2 += 1;
            }
        }
        let ring = sums.iter().filter(|s| s.2 > 0).map(|s| (s.0 / s.1 - 1.0).abs()).fold(0.0, f64::max);
        (ring, worst)
    }

    /// Two far lights draw their own glare, as over a town. A runway's many
    /// lights, or a few that would cover much of the picture, do not.
    #[test]
    fn few_lights_draw_their_own_glare() {
        let deck = 960.0 * 600.0;
        assert!(few(&[], deck) && few(&[25.0, 25.0], deck));
        assert!(!few(&[NEAR; FEW + 1], deck));
        assert!(!few(&[REACH; 2], deck));
        // As far as a light's glare is seen, it is the faintest there.
        let pixel_degrees = 0.1;
        let e = 10.0 * FAINTEST / veil(NEAR_FADE * pixel_degrees);
        let edge = seen_to(e, 1.0, pixel_degrees);
        assert!((NEAR..REACH).contains(&edge) && e * veil(edge * pixel_degrees) <= FAINTEST, "{edge}");
    }

    #[test]
    fn the_fit_is_the_kernel_beyond_the_near_part() {
        let w = weights(DEGREES);
        let worst = radii().into_iter().map(|r| (far(r, &w) / kernel(r, DEGREES) - 1.0).abs()).fold(0.0, f64::max);
        println!("weights {w:?}: the tables' sum against the kernel, {:.2}% at worst", 100.0 * worst);
        assert!(worst < FIT, "{worst}");
    }

    #[test]
    fn a_table_is_what_its_level_draws() {
        // The radial mean the tables hold sums, over the plane, to what
        // a level holds of a light: a texel of the first level's area,
        // FIRST squared pixels, for every one of its texels' worth.
        // The widest levels reach past the tables.
        for (k, t) in tables().iter().enumerate().take(LEVELS - 2) {
            let total: f64 = t.iter().enumerate().map(|(n, v)| v * 2.0 * std::f64::consts::PI * (n as f64 * TABLE_STEP).max(TABLE_STEP / 4.0) * TABLE_STEP).sum();
            assert!((total / (FIRST * FIRST) - 1.0).abs() < 0.02, "level {k}: {total}");
        }
    }

    #[test]
    fn both_parts_drawn_are_the_kernel() {
        // Lights at several places within a pixel and a texel, on a
        // square large enough for the coarsest level.
        let side = 2048;
        let (mut ring, mut worst, mut total) = (0.0f64, 0.0f64, 0.0f64);
        for light in [(1024.5, 1024.5), (1037.3, 1010.8), (1090.9, 1051.2), (1155.7, 1133.6)] {
            let d = drawn(light, side);
            let (r, w) = rings(&d, light, side, 1.0, 0.75 * REACH);
            ring = ring.max(r);
            worst = worst.max(w);
            // All of it within the reach, against the kernel's.
            let (mut sum, mut want) = (0.0, 0.0);
            for y in 0..side {
                for x in 0..side {
                    let r = ((x as f64 + 0.5 - light.0).powi(2) + (y as f64 + 0.5 - light.1).powi(2)).sqrt();
                    if r >= 1.0 && r <= REACH {
                        sum += d[y * side + x];
                        want += kernel(r, DEGREES);
                    }
                }
            }
            total = total.max((sum / want - 1.0).abs());
        }
        println!("rings a pixel wide: {:.2}% at worst; a pixel: {:.2}%; all within the reach: {:.2}%", 100.0 * ring, 100.0 * worst, 100.0 * total);
        assert!(ring < RING, "{ring}");
        assert!(worst < PIXEL, "{worst}");
        assert!(total < TOTAL, "{total}");
    }

    // What the tests hold the glare to, from what they measure, rounded
    // up: the levels' sum against the kernel, 2.6%; a ring a pixel wide
    // about any one light, 4.3%, and any one pixel, 8.1%, as where a
    // light falls on the levels' texels changes how they draw it; all
    // the glare within the reach, 0.6%.
    const FIT: f64 = 0.03;
    const RING: f64 = 0.05;
    const PIXEL: f64 = 0.09;
    const TOTAL: f64 = 0.01;
}
