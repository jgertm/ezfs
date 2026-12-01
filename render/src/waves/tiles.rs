//! The waves' tiles: each band of `waves` baked, once, in the build, into
//! a small periodic texture of its slopes and elevation, which the shader
//! reads instead of summing plane waves.
//!
//! **A tile** is `SIDE` texels square and `ACROSS` of its band's longest
//! wavelengths across, so that the band's shortest waves are 16 texels
//! long. It holds every plane wave whose wavevector is on the tile's
//! lattice (2π m / L, m two whole numbers) and in the band's octave of
//! wavenumber, travelling downwind: some 300 waves, each at the slope
//! amplitude that spreads the band's slope variance evenly in log k, as
//! the bands' rows assume, with a phase from the stream `WAVE_PHASE`.
//! Each band's tile is turned from the wind by its own angle
//! (`rotation`), so that no two bands' tiles repeat along the same lines.
//!
//! **The spreading.** The spectrum's directional spreading 1 + Δ cos 2φ
//! changes with the wind and the fetch, which the build does not know.
//! It is (1 - Δ) · 1 + Δ · (1 + cos 2φ): each tile holds the band twice,
//! spread evenly over the half circle downwind (`Field::Even`) and as
//! the spreading is when Δ = 1 (`Field::Aligned`), with the same waves at
//! phases a quarter turn apart. The shader adds √(1 - Δ) of the one and
//! √Δ of the other: each wave's amplitude is then exactly
//! √((1 - Δ) a² + Δ a'²), the spreading's for that Δ, and the two never
//! correlate.
//!
//! **Time.** A tile is a field of complex amplitudes, Z(x), of which the
//! surface is Re(Z e^{-iψ}). Every wave of a band moves as one wave of
//! the band's middle wavenumber k_r would, to first order in k - k_r:
//! the tile slides downwind at the group speed c_g = dω/dk and its phase
//! turns by ψ = (ω_r - k_r c_g) t (`motion`). A wave downwind at k then
//! has ω_r + c_g (k - k_r), the dispersion relation to within 1.5% over
//! the octave, and the band's groups travel as they do on the sea,
//! where a single phase turning over a fixed tile would leave them
//! standing. Waves across the wind are slowed: they keep half of their
//! speed and more.
//!
//! **Regions.** A plane texture needs a plane, and the earth's surface is
//! not one: the shader reads a band's tile in the plane of the wind's
//! axes where it is, measured from the nearest corner of a lattice of
//! regions, cubic cells of the noise lattice a tile across
//! (`region_cell`). Each region reads the tile from a place of its own,
//! from the hash of its corner, and near a region's faces, over an
//! eighth of its size, the two regions are mixed as the corners of the
//! bands were (Heitz and Neyret, 2018), the variance kept. Measured from
//! a corner never further than a region's diagonal, the plane's
//! coordinates are exact to a ten-millionth of the region, whichever
//! camera works them out.
//!
//! **Sampling.** The shader reads a tile bilinearly, which loses a little
//! of the shortest waves' variance, up to 2.5% of it: each wave is made
//! stronger by what it loses on the mean (`response`), so that the
//! variance read is the band's.
//!
//! **The file**: the four bytes `FSWT`, the version (a little-endian
//! u32, `VERSION`), then the bands' layers, `LAYERS` to a band, each
//! `SIDE` × `SIDE` texels in x-fastest order, four signed bytes a texel
//! (RGBA, the snorm of the value over `SCALE`):
//!
//! - layer 0: the even field's slope along the wind, real and imaginary,
//!   and across it;
//! - layer 1: the same of the aligned field;
//! - layer 2: the elevation of the even field, real and imaginary, and
//!   of the aligned, in units of 1 / k0, k0 the band's lowest
//!   wavenumber.
//!
//! Every field is of unit slope variance: the shader multiplies it by
//! the band's root slope variance.

use std::f64::consts::PI;

use noise::{Key, xxh32};

use super::{BANDS, ORIGIN_CELL, band_lowest, band_wavelength, omega};

/// Texels along a side of a tile.
pub const SIDE: usize = 256;
/// The band's longest waves across a tile.
pub const ACROSS: i32 = 8;
/// Layers to a band.
pub const LAYERS: usize = 3;
/// The value a texel's ±1 stands for: four standard deviations of the
/// largest of the fields' parts.
pub const SCALE: f64 = 4.0;
/// The file's version: what `encode` writes.
pub const VERSION: u32 = 1;
/// The regions' size in tiles, and the share of it the regions are mixed
/// over at a face: a sixteenth, half a band's longest wave. A point mixes
/// (1 + ZONE)^3 corners of a band on average, 1.20 (an eighth's 1.42
/// cost the M1 Pro about a millisecond more, 2026-12-01), and the mix
/// keeps the slopes' variance and shape (`waves::tests`).
pub const REGION_TILES: u32 = 1;
pub const ZONE: f64 = 0.0625;

/// A band's tile across, m: `ACROSS` longest wavelengths.
pub fn tile(band: usize) -> f64 {
    ACROSS as f64 * band_wavelength(band)
}

/// The angle from the wind to a band's tile's first axis, rad: the
/// golden angle times one more than the band, so that no two tiles of
/// bands that show together are turned alike.
pub fn rotation(band: usize) -> f64 {
    let golden = PI * (3.0 - 5f64.sqrt());
    (golden * (band + 1) as f64).rem_euclid(2.0 * PI)
}

/// A region's size, m: `REGION_TILES` tiles, a cell of the noise
/// lattice's octave `band` of `ORIGIN_CELL` (waves.wgsl's
/// `WAVE_REGION_LAG`, 0).
pub fn region_cell(band: usize) -> f64 {
    REGION_TILES as f64 * tile(band)
}

/// The octave of the noise lattice of `ORIGIN_CELL` that a band's
/// regions are cells of: negative for cells larger than the origin's.
pub fn region_octave(band: usize) -> i32 {
    let octave = (ORIGIN_CELL / region_cell(band)).log2().round() as i32;
    debug_assert_eq!(ORIGIN_CELL / 2f64.powi(octave), region_cell(band));
    octave
}

/// The key of a band's tile's waves, and of its regions.
pub fn tile_key(band: usize) -> Key {
    noise::WAVE_PHASE.key().octave(band as u32 + 1)
}

pub fn region_key(band: usize) -> Key {
    noise::WAVE_PHASE.key().octave((BANDS + band) as u32 + 1)
}

/// The two fields of a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// Spread evenly over the half circle downwind.
    Even,
    /// Spread as 1 + cos 2φ.
    Aligned,
}

/// One wave of a tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    /// Its wavevector on the tile's lattice, cycles across the tile.
    pub m: [i32; 2],
    /// Its direction from the wind, cosine and sine.
    pub along: f64,
    pub across: f64,
    /// Its wavenumber over the band's lowest, from 1 up to 2.
    pub kappa: f64,
    /// Its slope amplitude in each field, as stored: made stronger by
    /// what sampling loses (`response`).
    pub even: f64,
    pub aligned: f64,
    /// Its phase in the even field, rad; the aligned field's is a quarter
    /// turn on.
    pub phase: f64,
}

/// The variance a wave of `m` cycles across the tile keeps, on the mean,
/// read bilinearly between texels: along an axis, (2 + cos ω) / 3 at ω
/// rad a texel.
pub fn response(m: [i32; 2]) -> f64 {
    let axis = |m: i32| (2.0 + (2.0 * PI * m as f64 / SIDE as f64).cos()) / 3.0;
    axis(m[0]) * axis(m[1])
}

/// The waves of a band's tile.
pub fn waves(band: usize) -> Vec<Wave> {
    let alpha = rotation(band);
    let key = tile_key(band);
    let mut waves = Vec::new();
    for m1 in -2 * ACROSS..=2 * ACROSS {
        for m2 in -2 * ACROSS..=2 * ACROSS {
            let r2 = m1 * m1 + m2 * m2;
            if r2 < ACROSS * ACROSS || r2 >= 4 * ACROSS * ACROSS {
                continue;
            }
            let phi = (m2 as f64).atan2(m1 as f64) - alpha;
            let (across, along) = phi.sin_cos();
            if along <= 0.0 {
                continue;
            }
            let r2 = r2 as f64;
            // Slope variance even in log k: a wave stands for the lattice's
            // cell around it, k dk dφ, which is r² of d(ln k) dφ.
            let boost = 1.0 / response([m1, m2]);
            let hash = xxh32(key.0, &[m1 as u32, m2 as u32]);
            waves.push(Wave {
                m: [m1, m2],
                along,
                across,
                kappa: r2.sqrt() / ACROSS as f64,
                even: (boost / r2).sqrt(),
                aligned: (boost * (1.0 + (2.0 * phi).cos()) / r2).sqrt(),
                phase: 2.0 * PI * (hash >> 8) as f64 / 16_777_216.0,
            });
        }
    }
    // Each field of unit slope variance as read: Σ a² r / 2 = 1, r the
    // response.
    let norm = |f: &dyn Fn(&Wave) -> f64| (waves.iter().map(|w| f(w).powi(2) * response(w.m) / 2.0).sum::<f64>()).sqrt();
    let (even, aligned) = (norm(&|w| w.even), norm(&|w| w.aligned));
    for w in &mut waves {
        w.even /= even;
        w.aligned /= aligned;
    }
    waves
}

/// What a field of a band's tile draws, as read: the slope variances
/// along and across the wind, which sum to 1, and the elevation
/// variance in units of 1 / k0².
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    pub upwind: f64,
    pub crosswind: f64,
    pub elevation: f64,
}

pub fn drawn(waves: &[Wave], field: Field) -> Drawn {
    let mut d = Drawn::default();
    for w in waves {
        let a = match field {
            Field::Even => w.even,
            Field::Aligned => w.aligned,
        };
        let v = a * a * response(w.m) / 2.0;
        d.upwind += v * w.along * w.along;
        d.crosswind += v * w.across * w.across;
        d.elevation += v / (w.kappa * w.kappa);
    }
    d
}

/// A band's layers: `LAYERS` of `SIDE` × `SIDE` texels, each four
/// values in units of `SCALE`'s, unquantized. Texel (i, j) is the field
/// at ((i + ½) / SIDE, (j + ½) / SIDE) of the tile, where the GPU reads
/// it.
pub fn layers(band: usize) -> Vec<[[f64; 4]; LAYERS]> {
    let n = SIDE;
    // e^{2πi j / n}, exact for every whole j.
    let turn: Vec<(f64, f64)> = (0..n).map(|j| (2.0 * PI * j as f64 / n as f64).sin_cos()).map(|(s, c)| (c, s)).collect();
    let e = |m: i32, i: usize| turn[(m as i64 * i as i64).rem_euclid(n as i64) as usize];
    let mul = |a: (f64, f64), b: (f64, f64)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let waves = waves(band);
    // Six complex sums a wave: of each field, the slope along and across
    // the wind, i a d e^{iθ}, and the elevation, (a / κ) e^{iθ}. The
    // aligned field's phase is a quarter turn on: i times the even's.
    // Each is gathered first along x for every m2 the waves have, then
    // summed along y.
    let rows: Vec<i32> = (-2 * ACROSS..=2 * ACROSS).collect();
    let mut along_x = vec![[(0.0, 0.0); 6]; rows.len() * n];
    for w in &waves {
        let r = (w.m[1] + 2 * ACROSS) as usize;
        // The half texel: the field at the texel's middle.
        let half = (PI * (w.m[0] + w.m[1]) as f64 / n as f64 + w.phase).sin_cos();
        let z0 = (half.1, half.0);
        let parts = [
            (0.0, w.even * w.along),
            (0.0, w.even * w.across),
            (w.even / w.kappa, 0.0),
            (-w.aligned * w.along, 0.0),
            (-w.aligned * w.across, 0.0),
            (0.0, w.aligned / w.kappa),
        ];
        for i in 0..n {
            let z = mul(z0, e(w.m[0], i));
            for (sum, part) in along_x[r * n + i].iter_mut().zip(parts) {
                let p = mul(part, z);
                sum.0 += p.0;
                sum.1 += p.1;
            }
        }
    }
    let mut out = vec![[[0.0; 4]; LAYERS]; n * n];
    for j in 0..n {
        for i in 0..n {
            let mut s = [(0.0, 0.0); 6];
            for (r, &m2) in rows.iter().enumerate() {
                let f = e(m2, j);
                for (sum, part) in s.iter_mut().zip(along_x[r * n + i]) {
                    let p = mul(part, f);
                    sum.0 += p.0;
                    sum.1 += p.1;
                }
            }
            let t = &mut out[j * n + i];
            t[0] = [s[0].0, s[0].1, s[1].0, s[1].1];
            t[1] = [s[3].0, s[3].1, s[4].0, s[4].1];
            t[2] = [s[2].0, s[2].1, s[5].0, s[5].1];
        }
    }
    out
}

/// A value as a texel's signed byte: the snorm of it over `SCALE`.
pub fn quantize(v: f64) -> i8 {
    (v / SCALE * 127.0).round().clamp(-127.0, 127.0) as i8
}

/// The file the module's documentation describes.
pub fn encode() -> Vec<u8> {
    let mut bytes = b"FSWT".to_vec();
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    let bands: Vec<_> = std::thread::scope(|scope| {
        let made: Vec<_> = (0..BANDS).map(|b| scope.spawn(move || layers(b))).collect();
        made.into_iter().map(|t| t.join().expect("a band's tile")).collect()
    });
    for texels in &bands {
        for layer in 0..LAYERS {
            for t in texels {
                bytes.extend(t[layer].map(|v| quantize(v) as u8));
            }
        }
    }
    bytes
}

/// The tiles as the shader reads them.
pub struct Tiles {
    /// Band by band, layer by layer, texel by texel.
    texels: Vec<[i8; 4]>,
}

impl Tiles {
    pub fn decode(bytes: &[u8]) -> Result<Tiles, String> {
        let texels = BANDS * LAYERS * SIDE * SIDE;
        if bytes.len() != 8 + 4 * texels || &bytes[..4] != b"FSWT" {
            return Err(format!("not the waves' tiles: {} bytes", bytes.len()));
        }
        let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        if version != VERSION {
            return Err(format!("the waves' tiles of version {version}, not {VERSION}"));
        }
        Ok(Tiles { texels: bytes[8..].chunks_exact(4).map(|t| [t[0], t[1], t[2], t[3]].map(|b| b as i8)).collect() })
    }

    /// The file's texels, for the GPU: band by band, layer by layer.
    pub fn bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.texels)
    }

    pub fn texel(&self, band: usize, layer: usize, i: usize, j: usize) -> [f64; 4] {
        let t = self.texels[((band * LAYERS + layer) * SIDE + j) * SIDE + i];
        t.map(|b| (b as f64 / 127.0).max(-1.0) * SCALE)
    }

    /// Layer `layer` of a band's tile at `q`, in tiles, read as the GPU
    /// reads it: bilinearly between the texels' middles, round the tile.
    pub fn sample(&self, band: usize, layer: usize, q: [f64; 2]) -> [f64; 4] {
        let n = SIDE as f64;
        let x = q[0].rem_euclid(1.0) * n - 0.5;
        let y = q[1].rem_euclid(1.0) * n - 0.5;
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let wrap = |v: f64| (v as i64).rem_euclid(SIDE as i64) as usize;
        let (i0, j0) = (wrap(x.floor()), wrap(y.floor()));
        let (i1, j1) = ((i0 + 1) % SIDE, (j0 + 1) % SIDE);
        let (a, b, c, d) = (self.texel(band, layer, i0, j0), self.texel(band, layer, i1, j0), self.texel(band, layer, i0, j1), self.texel(band, layer, i1, j1));
        std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
}

/// How a band's tile moves at `utc`: how far it has slid downwind, in
/// tiles along its own axes, and the phase it has turned by, rad, each
/// as cosine and sine; worked out in f64, so that the time's size loses
/// nothing.
pub fn motion(band: usize, utc: f64) -> [f64; 4] {
    let k = band_lowest(band) * 2f64.sqrt();
    let w = omega(k);
    // dω/dk of ω² = g k (1 + (k / k_m)²).
    let g = super::G;
    let group = g * (1.0 + 3.0 * (k / super::K_M).powi(2)) / (2.0 * w);
    let slid = (group * utc / tile(band)).rem_euclid(1.0);
    let psi = ((w - k * group) * utc).rem_euclid(2.0 * PI);
    let alpha = rotation(band);
    // The tile is read at R(α) (u - slid, c): it slides along R(α)'s
    // first column.
    let q = [(-slid * alpha.cos()).rem_euclid(1.0), (-slid * alpha.sin()).rem_euclid(1.0)];
    [q[0], q[1], psi.cos(), psi.sin()]
}

/// The tiles' constants for the shader, a vector a band: cos α / L and
/// sin α / L, L the tile, m; and what a unit of the elevation layer is,
/// m, per unit of the band's root slope variance: `SCALE` / k0.
pub fn frames() -> [[f32; 4]; BANDS] {
    std::array::from_fn(|b| {
        let (s, c) = rotation(b).sin_cos();
        let l = tile(b);
        [(c / l) as f32, (s / l) as f32, (SCALE / band_lowest(b)) as f32, 0.0]
    })
}

/// The region and how far through it a place is, from the place on the
/// origin's lattice: `Point::octave`, for octaves negative too.
pub fn region_of(place: noise::Point<3>, band: usize) -> noise::Point<3> {
    let octave = region_octave(band);
    if octave >= 0 {
        return place.octave(octave as u32);
    }
    let s = (-octave) as u32;
    let mut out = place;
    for axis in 0..3 {
        let cell = place.cell[axis] >> s;
        let within = place.cell[axis].wrapping_sub(cell << s);
        out.cell[axis] = cell;
        out.frac[axis] = (within as f64 + place.frac[axis]) / (1u64 << s) as f64;
    }
    out
}

/// The weight of the region further along an axis, `frac` through it:
/// none until the middle's zone, all after it, smoothly.
pub fn zone(frac: f64) -> f64 {
    let t = ((frac - 0.5) / ZONE + 0.5).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where a region's corner reads the tile from, in tiles.
pub fn corner_offset(hash: u32) -> [f64; 2] {
    [(hash & 0xffff) as f64 / 65536.0, (hash >> 16) as f64 / 65536.0]
}

/// The most a region's tile is turned from the band's, rad.
pub const TURN: f64 = 0.2;

/// How far a region's corner turns the tile it reads, as the sine and
/// cosine of the angle, from its hash: the tangent evenly within tan
/// `TURN` either way, so the angle within `TURN`, its density over that
/// 1 + tan², at most 4% more at the ends than in the middle (waves.wgsl,
/// `wave_turn`, which finds it so without a sine or cosine). A tile
/// holds its waves on a lattice of wavevectors, which every region
/// reading it shares; turned, the regions' lattices differ, and the sea
/// shows none.
pub fn corner_turn(hash: u32) -> (f64, f64) {
    let r = hash.wrapping_mul(0x9E37_79B9) >> 8;
    let t = (r as f64 / 16_777_216.0 * 2.0 - 1.0) * TURN.tan();
    let c = 1.0 / (1.0 + t * t).sqrt();
    (t * c, c)
}

/// What each field of a band's tile draws: `drawn` of its waves, worked
/// out once.
pub fn drawn_by(band: usize) -> [Drawn; 2] {
    static DRAWN: std::sync::OnceLock<[[Drawn; 2]; BANDS]> = std::sync::OnceLock::new();
    DRAWN.get_or_init(|| {
        std::array::from_fn(|b| {
            let w = waves(b);
            [drawn(&w, Field::Even), drawn(&w, Field::Aligned)]
        })
    })[band]
}
