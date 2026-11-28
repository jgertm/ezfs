//! Where the cloud water is: the extinction coefficient of cloud at a
//! place and a time, per metre.
//!
//! The same function is `cloud_extinction` in render/shaders/clouds.wgsl,
//! from the same `Setup`, and `//clouds:wgsl_test` holds the two
//! together. A shader cannot afford the hashes a field of several
//! octaves takes at every step of a march, so the shapes come from a
//! table of noise made once, `texel`; here they are worked out from the
//! same lattice, as the table holds them.
//!
//! **A layer** (`Layer`) is cloud where three things agree:
//!
//! - *The map* says how much of the sky is covered there: the layer's
//!   cover, made more in some places and less in others by value noise
//!   over cells of kilometres (stream `CLOUD_COVER`), so that a
//!   scattered layer has clear patches and crowded ones.
//! - *The shape* says where within it the cloud is: a fractal of value
//!   noise on a lattice fixed to the earth (stream `CLOUD_SHAPE`),
//!   higher than the cover's threshold where there is cloud, shaped in
//!   height by the kind (`profile`), and eaten into at its edges by a
//!   finer fractal, the detail.
//! - *The water* sets how much light the cloud takes out, by height
//!   above the base (`optics`).
//!
//! **Time.** Both fields move with the wind and change as they go, in
//! the two patterns of the README's "Randomness": each is, for each of
//! the two epochs at the time, that epoch's field carried by the wind
//! for the time since, and the two are mixed by the epochs' weights. A
//! cloud lives about as long as an epoch of the shapes,
//! `SHAPE_PERIOD`; the pattern of cover changes over `MAP_PERIOD`. The
//! two epochs' noise is mixed so as to keep its variance, so that a
//! layer is no thinner between epochs than at one.
//!
//! **The shapes' table** is periodic: a fractal on a lattice of
//! `PERIOD` texels to a side that wraps around, each octave's cells a
//! whole fraction of it (`BASE_CELLS`, `DETAIL_CELLS`), and each corner
//! hashed by its place within the period. A field of it repeats every
//! `PERIOD` texels, 5 km for cumulus; each layer and each epoch sees the
//! table from a place of its own, offset by a hash of the epoch, and the
//! map, which does not repeat, decides where cloud is. A value of the
//! shapes is still a pure function of the stream, the place and the
//! time: of the place within the period.
//!
//! **The marine layer** (`marine`) has no map: it is wherever the
//! terrain lets the sea's air go, and its shapes are those of
//! stratocumulus, lumping its top.

use std::cell::RefCell;

use glam::DVec3;
use noise::{CLOUD_COVER, CLOUD_SHAPE, Key, Point, fractal, value, volume, xxh32};

use crate::marine::{MarineMap, MarineSample};
use crate::optics;
use crate::{Clouds, Kind, Layer, MAX_LAYERS, Marine};

/// Texels along a side of the table of shapes.
pub const PERIOD: u32 = 128;

/// The cells along a period of each octave of the shapes' fractal, and
/// of the detail's. Each octave is twice as fine as the one before and
/// half as strong.
pub const BASE_CELLS: [u32; 3] = [8, 16, 32];
pub const DETAIL_CELLS: [u32; 2] = [32, 64];

/// How long a cloud's shape lives, s: an epoch of the shapes. Fair
/// weather cumulus live for some tens of minutes.
pub const SHAPE_PERIOD: f64 = 1200.0;

/// How long a pattern of cover lasts, s.
pub const MAP_PERIOD: f64 = 3600.0;

/// How far from its mean the shapes' fractal is stretched before it is
/// held to the cover, so that a layer covers about as much of the sky as
/// its oktas say (`tests::a_layer_covers_what_its_oktas_say`).
pub const SHAPE_STRETCH: f64 = 2.6;

/// How far from its mean the map's noise is stretched before it moves
/// the cover.
pub const MAP_STRETCH: f64 = 2.6;

/// How much the map moves a layer's cover about its mean, at a cover of
/// a half.
pub const MAP_SPREAD: f64 = 1.5;


/// What a kind of cloud is made from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scales {
    /// The size of a texel of the shapes, m: an octave of the base's
    /// cells is `PERIOD / BASE_CELLS` texels.
    pub texel: f64,
    /// The size of a texel of the detail, m.
    pub detail: f64,
    /// The size of a cell of the map of cover, m.
    pub map_cell: f64,
    /// How much the detail eats into the shapes' edges, 0 to 1.
    pub erosion: f64,
}

/// The scales of each kind, chosen by eye: cumulus a kilometre or so
/// across in fields of some kilometres, stratocumulus a little larger,
/// stratus and cirrus broad and even.
pub fn scales(kind: Kind) -> Scales {
    match kind {
        Kind::Cumulus => Scales { texel: 80.0, detail: 15.0, map_cell: 8000.0, erosion: 0.35 },
        Kind::Stratocumulus => Scales { texel: 50.0, detail: 12.5, map_cell: 10_000.0, erosion: 0.3 },
        Kind::Stratus => Scales { texel: 80.0, detail: 20.0, map_cell: 20_000.0, erosion: 0.15 },
        Kind::Cirrus => Scales { texel: 150.0, detail: 40.0, map_cell: 30_000.0, erosion: 0.45 },
    }
}

/// A kind's number in the shader.
pub fn kind_index(kind: Kind) -> u32 {
    match kind {
        Kind::Cumulus => 0,
        Kind::Stratocumulus => 1,
        Kind::Stratus => 2,
        Kind::Cirrus => 3,
    }
}

/// One of the two epochs of a layer's shapes, as the camera sees it:
/// its weight, and where the camera is in the table of shapes and of
/// detail, texels from 0 to `PERIOD`, for that epoch's field carried by
/// the wind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeEpoch {
    pub weight: f64,
    pub base: [f64; 3],
    pub detail: [f64; 3],
}

/// One of the two epochs of a layer's map: its weight, its key, and the
/// camera's place on its lattice, carried by the wind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapEpoch {
    pub weight: f64,
    pub key: u32,
    pub at: Point<3>,
}

/// A layer as the camera sees it at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerSetup {
    pub layer: Layer,
    pub scales: Scales,
    pub shape: [ShapeEpoch; 2],
    pub map: [MapEpoch; 2],
}

/// The marine layer as the camera sees it at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarineSetup {
    pub marine: Marine,
    /// How far the deck's base rises for each kilometre the air has come
    /// over land, m: `marine::base_rise`.
    pub rise: f64,
    /// Its shapes, as a layer of stratocumulus's.
    pub scales: Scales,
    pub shape: [ShapeEpoch; 2],
}

/// Everything the field needs from the weather, the time and the
/// camera, worked out once a frame: what the shader's uniform holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    pub camera: DVec3,
    /// Which way is up at the camera: cumulus stand along it.
    pub up: DVec3,
    pub layers: [Option<LayerSetup>; MAX_LAYERS],
    pub marine: Option<MarineSetup>,
}

/// The fractional part of `x / period`, times `period`: from 0 up to
/// but not `period`.
fn wrap(x: f64, period: f64) -> f64 {
    let w = x.rem_euclid(period);
    if w >= period { 0.0 } else { w }
}

/// Where an epoch's field sees the table from: a place within the
/// period from the epoch's key, texels.
fn offset(key: Key) -> [f64; 3] {
    [0u32, 1, 2].map(|axis| (xxh32(key.0, &[axis]) >> 8) as f64 / 16_777_216.0 * PERIOD as f64)
}

/// The two epochs of a layer's shapes: the layer's slot keeps layers
/// from seeing the same clouds.
fn shape_epochs(slot: u32, scales: Scales, camera: DVec3, wind: DVec3, utc: f64) -> [ShapeEpoch; 2] {
    noise::epochs(utc, SHAPE_PERIOD).map(|epoch| {
        let key = CLOUD_SHAPE.key().epoch(epoch.index).octave(slot);
        let o = offset(key);
        let carried = noise::advected(camera, wind, epoch.elapsed);
        let at = |texel: f64| {
            let c = carried / texel;
            [wrap(c.x + o[0], PERIOD as f64), wrap(c.y + o[1], PERIOD as f64), wrap(c.z + o[2], PERIOD as f64)]
        };
        ShapeEpoch { weight: epoch.weight, base: at(scales.texel), detail: at(scales.detail) }
    })
}

impl Setup {
    /// The field of `clouds` seen from `camera` (ECEF) at `utc`, in a
    /// wind of `wind` (north, east and down, m/s, as the weather has it)
    /// with the sun `sun_elevation` radians above the horizon.
    pub fn new(clouds: &Clouds, wind: DVec3, utc: f64, camera: DVec3, sun_elevation: f64) -> Setup {
        let g = geodesy::from_ecef(camera);
        let wind_ecef = geodesy::ned_frame(g.lat, g.lon) * wind;
        let mut layers = [None; MAX_LAYERS];
        for (slot, layer) in clouds.layers().enumerate().take(MAX_LAYERS) {
            let scales = scales(layer.kind);
            let map = noise::epochs(utc, MAP_PERIOD).map(|epoch| {
                let key = CLOUD_COVER.key().epoch(epoch.index).octave(slot as u32);
                let carried = noise::advected(camera, wind_ecef, epoch.elapsed);
                MapEpoch { weight: epoch.weight, key: key.0, at: Point::new(volume(carried, scales.map_cell)) }
            });
            layers[slot] = Some(LayerSetup { layer: *layer, scales, shape: shape_epochs(slot as u32, scales, camera, wind_ecef, utc), map });
        }
        let marine = clouds.marine.map(|marine| {
            let scales = scales(Kind::Stratocumulus);
            MarineSetup {
                marine,
                rise: crate::marine::base_rise(&marine, wind.truncate().length(), sun_elevation),
                scales,
                shape: shape_epochs(MAX_LAYERS as u32, scales, camera, wind_ecef, utc),
            }
        });
        Setup { camera, up: geodesy::ned_frame(g.lat, g.lon) * DVec3::NEG_Z, layers, marine }
    }
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Periodic value noise of `cells` cells along a period, at a texel of
/// the table: `noise::value` on a lattice whose corners are hashed by
/// their place within the period.
fn periodic_value(key: Key, cells: u32, texel: [u32; 3]) -> f64 {
    let size = (PERIOD / cells) as f64;
    let mut cell = [0u32; 3];
    let mut frac = [0.0; 3];
    for axis in 0..3 {
        let x = texel[axis] as f64 / size;
        cell[axis] = x.floor() as u32;
        frac[axis] = x - x.floor();
    }
    let mut sum = 0.0;
    for corner in 0..8usize {
        let mut words = [0u32; 3];
        let mut weight = 1.0;
        for axis in 0..3 {
            let further = (corner >> axis & 1) as u32;
            words[axis] = (cell[axis] + further) % cells;
            let towards = fade(frac[axis]);
            weight *= if further == 1 { towards } else { 1.0 - towards };
        }
        sum += weight * (xxh32(key.0, &words) >> 8) as f64 / 16_777_216.0;
    }
    sum
}

/// What a texel of the table of shapes holds: the base's fractal and
/// the detail's, each 0 to 1. `render/shaders/cloud_noise.wgsl` makes
/// the table the same way.
pub fn texel(at: [u32; 3]) -> [f64; 2] {
    let key = CLOUD_SHAPE.key();
    let sum = |cells: &[u32], first: u32| {
        let (mut sum, mut total, mut amplitude) = (0.0, 0.0, 1.0);
        for (i, &c) in cells.iter().enumerate() {
            sum += amplitude * periodic_value(key.octave(first + i as u32), c, at);
            total += amplitude;
            amplitude *= 0.5;
        }
        sum / total
    };
    [sum(&BASE_CELLS, 0), sum(&DETAIL_CELLS, BASE_CELLS.len() as u32)]
}

thread_local! {
    /// The table as worked out so far, texel by texel as it is wanted:
    /// a cache of `stored`, which a value's being a pure function of the
    /// texel makes safe. NaN for a texel not yet worked out.
    static TABLE: RefCell<Vec<[f32; 2]>> = const { RefCell::new(Vec::new()) };
}

/// The nearest IEEE binary16 to `x`, as the GPU's table of 16-bit
/// floats holds it, for the values from 0 to 1 the table has.
fn half(x: f64) -> f32 {
    let x = x as f32;
    let bits = x.to_bits();
    let e = ((bits >> 23) & 0xff) as i32 - 127;
    if x == 0.0 || e < -14 {
        // Below the smallest normal: in steps of 2^-24.
        return (x * 16_777_216.0).round() / 16_777_216.0;
    }
    let step = 2f32.powi(e - 10);
    (x / step).round_ties_even() * step
}

/// A texel of the table as the GPU's 16-bit floats hold it.
pub fn stored(at: [u32; 3]) -> [f64; 2] {
    let n = PERIOD as usize;
    let k = (at[2] as usize * n + at[1] as usize) * n + at[0] as usize;
    TABLE.with(|table| {
        let mut table = table.borrow_mut();
        if table.is_empty() {
            table.resize(n * n * n, [f32::NAN; 2]);
        }
        if table[k][0].is_nan() {
            let t = texel(at);
            table[k] = [half(t[0]), half(t[1])];
        }
        table[k].map(|v| v as f64)
    })
}

/// The table between its texels, as a GPU filters it: the texel
/// values at whole numbers of `c`, texels, mixed linearly, wrapping
/// around the period. `channel` 0 is the base, 1 the detail.
pub fn sample(c: [f64; 3], channel: usize) -> f64 {
    let base = c.map(|x| x.floor());
    let f: Vec<f64> = (0..3).map(|a| c[a] - base[a]).collect();
    let mut sum = 0.0;
    for corner in 0..8usize {
        let mut at = [0u32; 3];
        let mut weight = 1.0;
        for axis in 0..3 {
            let further = (corner >> axis & 1) as f64;
            at[axis] = (base[axis] + further).rem_euclid(PERIOD as f64) as u32;
            weight *= if further == 1.0 { f[axis] } else { 1.0 - f[axis] };
        }
        if weight > 0.0 {
            sum += weight * stored(at)[channel];
        }
    }
    sum
}

/// The uniform cubic B-spline's weights for the four texels around a
/// place `t` of the way from the second to the third.
fn bspline(t: f64) -> [f64; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [(1.0 - t).powi(3) / 6.0, (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0, (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0, t3 / 6.0]
}

/// The table between its texels smoothly: a tricubic B-spline over the
/// 64 texels around `c`, which has continuous slopes and curvature
/// where linear filtering has a crease at every texel, and the crease a
/// ridge of light on a cloud's flank. The shader has it from eight
/// filtered reads (Sigg and Hadwiger, "Fast Third-Order Texture
/// Filtering", GPU Gems 2, chapter 20, 2005); the same weights.
pub fn smooth(c: [f64; 3], channel: usize) -> f64 {
    let base = c.map(|x| x.floor());
    let w: Vec<[f64; 4]> = (0..3).map(|a| bspline(c[a] - base[a])).collect();
    let mut sum = 0.0;
    for k in 0..4 {
        for j in 0..4 {
            for i in 0..4 {
                let at = [i, j, k].map(|o| o as f64 - 1.0);
                let texel: [u32; 3] = std::array::from_fn(|a| (base[a] + at[a]).rem_euclid(PERIOD as f64) as u32);
                sum += w[0][i] * w[1][j] * w[2][k] * stored(texel)[channel];
            }
        }
    }
    sum
}

/// Two epochs' values of a field of mean a half, mixed by their weights
/// so as to keep the variance of either.
pub fn blend(weights: [f64; 2], values: [f64; 2]) -> f64 {
    let norm = (weights[0] * weights[0] + weights[1] * weights[1]).sqrt().max(1e-6);
    0.5 + (weights[0] * (values[0] - 0.5) + weights[1] * (values[1] - 0.5)) / norm
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How a layer's shapes are held in height, at `y` of the way from its
/// base to its top: the shapes are multiplied by it, so that where it is
/// small only the strongest reach the cover's threshold. Sheets are
/// even, with soft tops and bases. Cumulus are not shaped so: see
/// `cumulus`.
pub fn profile(kind: Kind, y: f64) -> f64 {
    match kind {
        Kind::Cumulus => 1.0,
        Kind::Stratocumulus => smoothstep(0.0, 0.12, y) * (1.0 - 0.3 * smoothstep(0.4, 1.0, y)) * (1.0 - smoothstep(0.8, 1.0, y)),
        Kind::Stratus | Kind::Cirrus => smoothstep(0.0, 0.1, y) * (1.0 - smoothstep(0.85, 1.0, y)),
    }
}

/// How much of the sky a layer of `cover` covers where the map has
/// `map`, both 0 to 1.
pub fn local_cover(cover: f64, map: f64) -> f64 {
    let stretched = 0.5 + (map - 0.5) * MAP_STRETCH;
    (cover + (stretched - 0.5) * MAP_SPREAD * (cover * (1.0 - cover)).sqrt()).clamp(0.0, 1.0)
}

/// The shapes of two epochs at `offset` from the camera: the base, and
/// the detail.
fn shapes(scales: &Scales, epochs: &[ShapeEpoch; 2], offset: DVec3) -> (f64, f64) {
    let at = |origin: [f64; 3], size: f64| [origin[0] + offset.x / size, origin[1] + offset.y / size, origin[2] + offset.z / size];
    let weights = [epochs[0].weight, epochs[1].weight];
    let base = blend(weights, [0, 1].map(|e| smooth(at(epochs[e].base, scales.texel), 0)));
    let detail = blend(weights, [0, 1].map(|e| smooth(at(epochs[e].detail, scales.detail), 1)));
    (base, detail)
}

/// How a column's strength sets the height of its tower, as a fraction
/// of the layer's depth: 1 - (1 - strength)^TOWER, so that the
/// strongest cells reach the top, the weakest barely rise from the
/// base, and every cell is a dome, steep at its edge and rounded over
/// its middle.
pub const TOWER: f64 = 2.0;
/// How deep the rounding of a tower's top is, of the layer's depth.
pub const ROUNDING: f64 = 0.12;
/// How far billows push a tower's surface in and out, of the layer's
/// depth.
pub const BILLOWS: f64 = 0.35;
/// How soft a cumulus's base is, of the layer's depth.
pub const BASE_SOFTNESS: f64 = 0.02;

/// How much of a cumulus layer's full extinction there is, 0 to 1, at
/// `y` of the way from its base to its top, where the column through
/// the place has `column` of the shapes, the place itself `billow` of
/// them (both 0 to 1, the shapes at the layer's base straight below
/// and at the place), the detail `detail`, and the layer `cover` of the
/// sky.
///
/// A cumulus is a column of rising air, its base the condensation level
/// and so flat across the layer, its top as high as the column is
/// strong: a cell of the shapes above the cover's threshold is a tower,
/// as tall as it is far above it. Seen from straight above, the towers
/// cover the sky as the oktas say; between them is clear air down to
/// the ground.
pub fn cumulus(column: f64, billow: f64, detail: f64, y: f64, cover: f64, erosion: f64) -> f64 {
    let strength = strength(column, cover);
    if strength <= 0.0 {
        return 0.0;
    }
    let top = 1.0 - (1.0 - strength.min(1.0)).powf(TOWER);
    let reach = top - y + BILLOWS * (billow - 0.5) * smoothstep(0.0, 0.1, y);
    let d0 = smoothstep(0.0, ROUNDING, reach) * smoothstep(0.0, BASE_SOFTNESS, y);
    let e = detail * erosion;
    ((d0 - e) / (1.0 - e)).clamp(0.0, 1.0)
}

/// The billows on a tower at `offset`: the base's table, smoothly, at
/// twice its scale, of two epochs.
pub fn billow(scales: &Scales, epochs: &[ShapeEpoch; 2], offset: DVec3) -> f64 {
    let size = scales.texel * 0.5;
    let at = |origin: [f64; 3]| [origin[0] * 2.0 + offset.x / size, origin[1] * 2.0 + offset.y / size, origin[2] * 2.0 + offset.z / size];
    blend([epochs[0].weight, epochs[1].weight], [0, 1].map(|e| smooth(at(epochs[e].base), 0)))
}

/// How far above the cover's threshold a column's shapes are, of the
/// way from the threshold to the strongest: above 0 there is cloud in
/// the column. An overcast layer has no gaps.
pub fn strength(column: f64, cover: f64) -> f64 {
    if cover >= 1.0 {
        return 1.0;
    }
    let s = 0.5 + (column - 0.5) * SHAPE_STRETCH;
    (s - (1.0 - cover)) / cover.max(1e-6)
}

/// How soft the edge of a sheet's cell is, in strength, and how far
/// its lumps push its top and base, of its depth.
fn sheet_shape(kind: Kind) -> (f64, f64) {
    match kind {
        Kind::Stratocumulus => (0.25, 0.3),
        Kind::Cirrus => (0.4, 0.3),
        _ => (0.1, 0.15),
    }
}

/// How much of a sheet's full extinction there is, 0 to 1: as
/// `cumulus`, a column has cloud if its shapes are above the cover's
/// threshold, and then from the sheet's base to its top as `profile`
/// has them, lumped by the billows.
pub fn sheet(kind: Kind, column: f64, billow: f64, detail: f64, y: f64, cover: f64, erosion: f64) -> f64 {
    let strength = strength(column, cover);
    if strength <= 0.0 {
        return 0.0;
    }
    let (edge, lumps) = sheet_shape(kind);
    let d0 = smoothstep(0.0, edge, strength) * profile(kind, y + lumps * (billow - 0.5));
    let e = detail * erosion;
    ((d0 - e) / (1.0 - e)).clamp(0.0, 1.0)
}

/// The extinction coefficient of one layer at `offset` from the camera
/// (ECEF axes, m), `height` m above mean sea level, per m, with `up`
/// the setup's.
pub fn layer_extinction(l: &LayerSetup, up: DVec3, offset: DVec3, height: f64) -> f64 {
    let layer = &l.layer;
    let y = (height - layer.base) / (layer.top - layer.base);
    if !(0.0..=1.0).contains(&y) {
        return 0.0;
    }
    let map = blend(
        [l.map[0].weight, l.map[1].weight],
        [0, 1].map(|e| {
            let at = l.map[e].at.offset((offset / l.scales.map_cell).to_array());
            fractal(value, Key(l.map[e].key), at, 2, 0.5)
        }),
    );
    let cover = local_cover(layer.cover(), map);
    if cover <= 0.0 {
        return 0.0;
    }
    // The column through the place, at the layer's base below it.
    let (column, _) = shapes(&l.scales, &l.shape, offset - up * (height - layer.base));
    let (_, detail) = shapes(&l.scales, &l.shape, offset);
    let billow = billow(&l.scales, &l.shape, offset);
    let d = match layer.kind {
        Kind::Cumulus => cumulus(column, billow, detail, y, cover, l.scales.erosion),
        kind => sheet(kind, column, billow, detail, y, cover, l.scales.erosion),
    };
    d * optics::extinction(layer.kind, height - layer.base)
}

/// The heights of the marine layer's cloud at a place: its base and its
/// top, m above mean sea level, or None where the sea's air does not
/// reach. `lumps` is the shapes there, 0 to 1, which lump its top.
pub fn marine_deck(m: &MarineSetup, at: MarineSample, lumps: f64) -> Option<(f64, f64)> {
    let inversion = m.marine.inversion;
    if at.spill >= inversion || at.reach <= 0.0 {
        return None;
    }
    // Over the sill it came across, the air runs down the slope beyond
    // as deep as it was over the sill: its top follows the ground. Where
    // nothing higher than the ground lay on its way, the top is the
    // inversion's.
    let top = (at.ground + (inversion - at.spill)).min(inversion) - crate::marine::LUMPS * lumps;
    let base = m.marine.base() + m.rise * at.distance / 1000.0;
    (base < top).then_some((base, top))
}

/// The marine layer's extinction coefficient at `offset` from
/// `camera`, `height` m above mean sea level, per m, with its reach
/// from `map`.
pub fn marine_extinction(m: &MarineSetup, camera: DVec3, map: &MarineMap, offset: DVec3, height: f64) -> f64 {
    let Some(at) = map.sample(camera + offset) else {
        return 0.0;
    };
    let (base, detail) = shapes(&m.scales, &m.shape, offset);
    let lumps = (0.5 + (base - 0.5) * SHAPE_STRETCH).clamp(0.0, 1.0);
    let Some((bottom, top)) = marine_deck(m, at, lumps) else {
        return 0.0;
    };
    if height <= bottom || height >= top {
        return 0.0;
    }
    // A soft top, and the detail at its edges; all of it fades out at
    // the edge of the map.
    let d = smoothstep(top, top - crate::marine::SOFT_TOP, height) * (1.0 - m.scales.erosion * detail);
    d * at.reach * optics::extinction(Kind::Stratus, height - bottom)
}

/// The extinction coefficient of all the cloud at `offset` from the
/// camera (ECEF axes, m), `height` m above mean sea level, per m: what
/// the renderer draws there.
pub fn extinction(setup: &Setup, marine: Option<&MarineMap>, offset: DVec3, height: f64) -> f64 {
    let layers: f64 = setup.layers.iter().flatten().map(|l| layer_extinction(l, setup.up, offset, height)).sum();
    let sea = match (&setup.marine, marine) {
        (Some(m), Some(map)) => marine_extinction(m, setup.camera, map, offset, height),
        _ => 0.0,
    };
    layers + sea
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> DVec3 {
        geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.46, -122.11, 0.0))
    }

    #[test]
    fn the_table_wraps_around() {
        for at in [[0, 5, 17], [127, 0, 64], [3, 127, 127]] {
            let wrapped = sample([at[0] as f64 + 128.0, at[1] as f64 - 128.0, at[2] as f64 + 256.0], 0);
            assert!((wrapped - stored(at)[0]).abs() < 1e-12);
        }
        // Between texels, a straight line.
        let (a, b) = (stored([10, 20, 30])[1], stored([11, 20, 30])[1]);
        assert!((sample([10.25, 20.0, 30.0], 1) - (0.75 * a + 0.25 * b)).abs() < 1e-12);
        // Continuous across the period's end.
        let (end, start) = (sample([127.999, 3.0, 3.0], 0), sample([0.0, 3.0, 3.0], 0));
        assert!((end - start).abs() < 1e-2, "{end} {start}");
    }

    /// A layer of one kind and amount seen from a setup at the camera,
    /// with its axes there.
    fn layer(kind: Kind, oktas: u8) -> (Setup, DVec3, DVec3, DVec3, f64) {
        let depth = kind.default_depth();
        let layer = Layer { kind, oktas, base: 1000.0, top: 1000.0 + depth };
        let clouds = Clouds { layers: [Some(layer), None, None, None], marine: None };
        let setup = Setup::new(&clouds, DVec3::ZERO, 1.8e9, camera(), 0.5);
        let g = geodesy::from_ecef(camera());
        let frame = geodesy::ned_frame(g.lat, g.lon);
        (setup, frame * DVec3::Y, frame * DVec3::X, frame * DVec3::NEG_Z, depth)
    }

    /// Whether a straight line through a layer, from `start` (m above
    /// the camera's ground, horizontally from it) along `along`, meets
    /// cloud between the layer's base and top, in steps of 10 m; and
    /// how high above the base it first does.
    fn meets(setup: &Setup, up: DVec3, start: DVec3, along: DVec3, depth: f64) -> Option<f64> {
        let l = setup.layers[0].unwrap();
        let rise = along.dot(up);
        let length = (depth / rise.abs()).min(20_000.0);
        let steps = (length / 10.0) as usize;
        (0..steps).find_map(|k| {
            let p = start + along * (k as f64 * 10.0);
            let height = 1000.0 + p.dot(up) - start.dot(up) + if rise < 0.0 { depth } else { 0.0 };
            let p = p - up * p.dot(up) + up * height;
            (layer_extinction(&l, setup.up, p, height) > 0.0).then_some(height - 1000.0)
        })
    }

    /// The share of lines of a grid over 120 km, many cells of the map,
    /// that meet cloud, going down through the layer at `elevation`
    /// below level towards the east; and for those straight down, the
    /// heights above the base where they meet it.
    fn seen(kind: Kind, oktas: u8, elevation: f64) -> (f64, Vec<f64>) {
        let (setup, east, north, up, depth) = layer(kind, oktas);
        let along = (east * elevation.cos() - up * elevation.sin()).normalize();
        let hits = over_the_grid(|start| meets(&setup, up, start(east, north), along, depth));
        let met: Vec<f64> = hits.iter().flatten().copied().collect();
        (met.len() as f64 / hits.len() as f64, met)
    }

    /// The lines' starts are a grid of `GRID_LINES` by `GRID_LINES`,
    /// `GRID_STEP` m apart: 625 lines, which give a share of cover to
    /// 0.02 (one standard deviation, the lines being cells apart).
    const GRID_LINES: usize = 25;
    const GRID_STEP: f64 = 4800.0;

    /// `meet` for each line of the grid, in the grid's order, given where
    /// the line starts for an east and a north. The lines are marched on
    /// `THREADS` threads: each is up to 300 steps of the
    /// field, and one after another they took a minute.
    fn over_the_grid<F>(meet: F) -> Vec<Option<f64>>
    where
        F: Fn(&dyn Fn(DVec3, DVec3) -> DVec3) -> Option<f64> + Sync,
    {
        const THREADS: usize = 8;
        let n = GRID_LINES;
        let line = |k: usize| meet(&move |east: DVec3, north: DVec3| east * ((k % n) as f64 * GRID_STEP + 37.0) + north * ((k / n) as f64 * GRID_STEP + 11.0));
        let lines: Vec<usize> = (0..n * n).collect();
        std::thread::scope(|scope| {
            let marching: Vec<_> = lines
                .chunks((n * n).div_ceil(THREADS))
                .map(|chunk| scope.spawn(|| chunk.iter().map(|&k| line(k)).collect::<Vec<_>>()))
                .collect();
            marching.into_iter().flat_map(|thread| thread.join().expect("a thread of lines")).collect()
        })
    }

    #[test]
    fn from_straight_above_a_layer_covers_what_its_oktas_say() {
        for kind in [Kind::Cumulus, Kind::Stratocumulus, Kind::Stratus] {
            for oktas in [2u8, 4, 6, 8] {
                let (got, _) = seen(kind, oktas, std::f64::consts::FRAC_PI_2);
                assert!((got - oktas as f64 / 8.0).abs() < 0.1, "{kind:?} {oktas}: {got} from above");
            }
        }
    }

    #[test]
    fn broken_cumulus_have_gaps_seen_obliquely_and_flat_bases() {
        // Seen from 30 degrees above the horizon, scattered and broken
        // cumulus cover more of the view than from straight above, their
        // sides showing, and still leave gaps to see the ground through.
        for oktas in [4u8, 6] {
            let (above, _) = seen(Kind::Cumulus, oktas, std::f64::consts::FRAC_PI_2);
            let (oblique, _) = seen(Kind::Cumulus, oktas, 30f64.to_radians());
            assert!(oblique > above && oblique < 0.97, "{oktas} oktas: {oblique} at 30 degrees, {above} from above");
        }
        // Seen from straight below, a cumulus is met at its base: flat,
        // the condensation level, within a few tens of metres.
        let (setup, east, north, up, depth) = layer(Kind::Cumulus, 6);
        let bases: Vec<f64> = over_the_grid(|start| meets(&setup, up, start(east, north), up, depth)).into_iter().flatten().collect();
        let flat = bases.iter().filter(|h| **h <= 40.0).count() as f64 / bases.len() as f64;
        assert!(flat > 0.8, "{flat} of bases within 40 m of the layer's");
        // And its towers are of all heights: the tops, met from straight
        // above, spread over the layer's depth.
        let (_, tops) = seen(Kind::Cumulus, 6, std::f64::consts::FRAC_PI_2);
        let mean = tops.iter().sum::<f64>() / tops.len() as f64;
        let spread = (tops.iter().map(|t| (t - mean).powi(2)).sum::<f64>() / tops.len() as f64).sqrt();
        assert!(spread > 0.15 * depth, "the towers' tops spread by {spread} m about {mean} m");
        assert!(tops.iter().any(|t| *t > 0.8 * depth), "no tower near the layer's top");
    }

    #[test]
    fn the_field_moves_with_the_wind() {
        let layer = Layer { kind: Kind::Cumulus, oktas: 5, base: 1000.0, top: 2500.0 };
        let clouds = Clouds { layers: [Some(layer), None, None, None], marine: None };
        let wind = DVec3::new(0.0, 10.0, 0.0);
        let utc = 1.8e9 + 100.0;
        let a = Setup::new(&clouds, wind, utc, camera(), 0.5);
        let b = Setup::new(&clouds, wind, utc + 30.0, camera(), 0.5);
        let g = geodesy::from_ecef(camera());
        let east = geodesy::ned_frame(g.lat, g.lon) * DVec3::Y;
        let up = geodesy::ned_frame(g.lat, g.lon) * DVec3::NEG_Z;
        // Thirty seconds later, the same cloud 300 m downwind: within
        // what the epochs' weights change in that time.
        let mut differ = 0.0f64;
        let mut seen = 0.0f64;
        for k in 0..200 {
            let p = east * (k as f64 * 37.0) + up * 1200.0;
            let now = layer_extinction(&a.layers[0].unwrap(), a.up, p, 1200.0);
            let later = layer_extinction(&b.layers[0].unwrap(), b.up, p + east * 300.0, 1200.0);
            differ = differ.max((now - later).abs());
            seen = seen.max(now);
        }
        assert!(seen > 0.0, "no cloud along the line");
        assert!(differ < 0.25 * seen, "{differ} of {seen}");
    }
}
