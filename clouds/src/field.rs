//! Where the cloud water is: the extinction coefficient of cloud at a
//! place and a time, per metre.
//!
//! The same function is `cloud_extinction` in render/shaders/clouds.wgsl,
//! from the same `Setup`, and `//clouds:wgsl_test` holds the two
//! together. Both read the clouds' noise textures (`tables`), and both
//! read the map of cover from the same grid of texels (`WeatherGrid`):
//! the GPU draws the grid every frame, this works its texels out as
//! they are wanted.
//!
//! The shapes are Schneider's Nubis's (Schneider and Vos, "The Real-time
//! Volumetric Cloudscapes of Horizon Zero Dawn", SIGGRAPH 2015;
//! Schneider, "Nubis: Authoring Real-Time Volumetric Cloudscapes with the
//! Decima Engine", SIGGRAPH 2017; "Nubis, Evolved", SIGGRAPH 2022), held
//! to what a METAR says:
//!
//! - **The weather map** says how much of the sky each layer covers at a
//!   place: the layer's cover, made more in some places and less in
//!   others by value noise over cells of kilometres (stream
//!   `CLOUD_COVER`), so that a scattered layer has clear patches and
//!   crowded ones. The kind and the heights of a layer are the METAR
//!   group's own, the same everywhere.
//! - **The columns** are where the Perlin-Worley noise (`tables`, red)
//!   at the layer's base, straight below a place, is above the threshold
//!   at which that much of the sky is covered (`threshold`): a cell above
//!   it is a cloud. A cumulus rises from its base, the condensation level
//!   and so flat across the layer, to a dome as high as its column is
//!   far above the threshold; a sheet fills its column from base to top.
//! - **The billows**, Worley noise in sums of three octaves (`tables`,
//!   green, blue, alpha), push the surface out and in: the round lumps of
//!   cumulus, the rolls of stratocumulus.
//! - **The erosion**, finer Worley noise again, eats into the edges, in
//!   wisps near the base and in billows higher up, as Nubis's height
//!   gradient has it. Only the GPU has it: this field is the low
//!   frequencies, the GPU's at the cloud's inside, where the erosion
//!   leaves the cloud as it is (`cumulus`), so that the visibility and
//!   ceiling reported at the aircraft are the drawn cloud's; at the
//!   edges the drawn cloud is a little less.
//! - **The water** sets how much light the cloud takes out, by height
//!   above the base (`optics`).
//!
//! **Time.** The textures are fixed to the earth's lattice and carried by
//! the wind: a value of the field is the textures' at the place the wind
//! has carried it from since `SHAPE_SINCE`. The columns also change as
//! they go, in the two epochs of the README's "Randomness": each epoch's
//! columns are the texture seen from a place of its own, and the two are
//! mixed by the epochs' weights, so that a cloud lives about as long as
//! an epoch, `SHAPE_PERIOD`. The map of cover changes over `MAP_PERIOD`.
//! The two epochs' noise is mixed so as to keep its variance, so that a
//! layer is no thinner between epochs than at one.
//!
//! **The marine layer** (`marine`) has no map: it is wherever the
//! terrain lets the sea's air go, and its top is lumped by the columns'
//! noise, as stratocumulus's.

use std::cell::RefCell;
use std::collections::HashMap;

use glam::DVec3;
use noise::{CLOUD_COVER, CLOUD_SHAPE, Key, Point, fractal, value, volume, xxh32};

use crate::marine::{MarineMap, MarineSample};
use crate::optics;
use crate::tables::{self, HIGH, LOW};
use crate::{Clouds, Kind, Layer, MAX_LAYERS, Marine};

/// How long a cloud's column lives, s: an epoch of the columns. Fair
/// weather cumulus live for some tens of minutes.
pub const SHAPE_PERIOD: f64 = 1200.0;

/// How long a pattern of cover lasts, s.
pub const MAP_PERIOD: f64 = 3600.0;

/// The instant the wind has carried the textures from, UTC, s:
/// 2024-01-01T00:00Z. Any instant would do; a recent one keeps the
/// distances carried small.
pub const SHAPE_SINCE: f64 = 1_704_067_200.0;

/// How far from its mean the map's noise is stretched before it moves
/// the cover.
pub const MAP_STRETCH: f64 = 2.6;

/// How much the map moves a layer's cover about its mean, at a cover of
/// a half: by up to a third of the sky, mostly less.
pub const MAP_SPREAD: f64 = 0.6;

/// What a kind of cloud is made from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scales {
    /// The size of a texel of the shapes as the columns read them, m: the
    /// gradient noise's coarsest cells are 32 of them.
    pub texel: f64,
    /// The size of a texel of the shapes as the billows read them, m:
    /// the coarsest Worley cells are 32 of them.
    pub billow: f64,
    /// The size of a texel of the detail, m: its coarsest cells are 16.
    pub detail: f64,
    /// The size of a cell of the map of cover, m.
    pub map_cell: f64,
    /// How far the billows push the surface out and in, of the layer's
    /// depth.
    pub billows: f64,
    /// How much the detail eats into the edges, 0 to 1.
    pub erosion: f64,
}

/// The scales of each kind, chosen by eye: cumulus a kilometre or so
/// across in fields of some kilometres with lumps of a few hundred
/// metres, stratocumulus a little larger and flatter, stratus and cirrus
/// broad and even.
pub fn scales(kind: Kind) -> Scales {
    match kind {
        Kind::Cumulus => Scales { texel: 40.0, billow: 12.0, detail: 3.0, map_cell: 8000.0, billows: 0.3, erosion: 0.45 },
        Kind::Stratocumulus => Scales { texel: 40.0, billow: 20.0, detail: 4.0, map_cell: 10_000.0, billows: 0.5, erosion: 0.4 },
        Kind::Stratus => Scales { texel: 80.0, billow: 40.0, detail: 6.0, map_cell: 20_000.0, billows: 0.3, erosion: 0.15 },
        Kind::Cirrus => Scales { texel: 100.0, billow: 60.0, detail: 12.0, map_cell: 30_000.0, billows: 0.5, erosion: 0.0 },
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

/// How far an epoch's wind has carried the field since the epoch's
/// instant, and where the camera is on the earth, for the field to be a
/// function of the place alone. The wind's direction is the camera's
/// north, east and down; at a place `offset` from the camera those turn,
/// to first order, by `up × offset / radius` (the vertical tilts as the
/// earth curves) and by `up (east · offset) tan(latitude) / radius` (the
/// meridians converge: north turns about the vertical going east), and
/// the field there is carried along the place's own wind: `drifted`
/// takes that turn off. Without it the
/// field moved as the camera did: carried for years from a fixed instant
/// in the camera's frame, 9 m of travel swung it by hundreds of metres
/// (south-bay-cumulus, 2026-12-01). An epoch's carry is at most its
/// period's: what is left at 30 km is a tenth of a metre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carry {
    /// The wind times the seconds since the epoch's instant, ECEF, m.
    pub carry: DVec3,
    /// Up at the camera, and its distance from the earth's centre, m;
    /// east at the camera times the tangent of its latitude over that
    /// distance, per m.
    pub up: DVec3,
    pub radius: f64,
    pub spin: DVec3,
}

impl Carry {
    pub fn at(carry: DVec3, camera: DVec3) -> Carry {
        let g = geodesy::from_ecef(camera);
        let frame = geodesy::ned_frame(g.lat, g.lon);
        let radius = camera.length();
        Carry { carry, up: frame * DVec3::NEG_Z, radius, spin: frame * DVec3::Y * (g.lat.tan() / radius) }
    }

    /// How the camera's north, east and down turn going `offset` from
    /// it: a rotation vector, rad.
    pub fn turn(&self, offset: DVec3) -> DVec3 {
        self.up.cross(offset) / self.radius + self.up * self.spin.dot(offset)
    }

    /// `offset` from the camera, less how much further the place's own
    /// wind has carried it than the camera's.
    pub fn drifted(&self, offset: DVec3) -> DVec3 {
        offset - self.turn(offset).cross(self.carry)
    }
}

/// One of the two epochs of a layer's shapes, as the camera sees it:
/// its weight; where the camera is in the shapes' texture for the
/// columns, the billows and the detail in that epoch, texels; and how
/// far the epoch's wind has carried them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeEpoch {
    pub weight: f64,
    pub column: [f64; 3],
    pub billow: [f64; 3],
    pub detail: [f64; 3],
    pub carry: Carry,
}

/// One of the two epochs of a layer's map: its weight, its key, and the
/// camera's place on its lattice, carried by the wind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapEpoch {
    pub weight: f64,
    pub key: u32,
    pub at: Point<3>,
    pub carry: Carry,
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

/// Texels along a side of the weather map.
pub const WEATHER_SIZE: u32 = 512;

/// The size of a texel of the weather map, m: the map is 300 km across,
/// as far as cloud is seen from any height it is drawn at; beyond, a
/// layer covers its mean.
pub const WEATHER_SPACING: f64 = 586.0;

/// How far the weather map's grid is held still while the camera moves,
/// m: it is moved by this much at once, so that its texels stay where
/// they are in between.
pub const WEATHER_SNAP: f64 = 20_000.0;

/// The weather map's grid: texel (i, j) has its middle at `origin` +
/// `east` (i + 1/2 - `WEATHER_SIZE`/2) `WEATHER_SPACING` + `north` the
/// same of j, on the plane at `origin` level with the ellipsoid there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeatherGrid {
    pub origin: DVec3,
    pub east: DVec3,
    pub north: DVec3,
}

impl WeatherGrid {
    /// The grid about a camera: its origin on the ellipsoid under the
    /// camera's place rounded to `WEATHER_SNAP` on each of the
    /// earth-fixed axes, which every camera nearby rounds to alike.
    pub fn about(camera: DVec3) -> WeatherGrid {
        let snapped = (camera / WEATHER_SNAP).round() * WEATHER_SNAP;
        let g = geodesy::Geodetic { height: 0.0, ..geodesy::from_ecef(snapped) };
        let frame = geodesy::ned_frame(g.lat, g.lon);
        WeatherGrid { origin: geodesy::to_ecef(g), east: frame * DVec3::Y, north: frame * DVec3::X }
    }

    /// Up from the grid's plane.
    pub fn up(&self) -> DVec3 {
        self.east.cross(self.north)
    }

    /// Where a place is on the grid, texels from its corner.
    pub fn texel_of(&self, place: DVec3) -> [f64; 2] {
        let rel = place - self.origin;
        let half = WEATHER_SIZE as f64 / 2.0;
        [rel.dot(self.east) / WEATHER_SPACING + half, rel.dot(self.north) / WEATHER_SPACING + half]
    }

    /// The middle of texel (i, j).
    pub fn middle(&self, i: u32, j: u32) -> DVec3 {
        let half = WEATHER_SIZE as f64 / 2.0;
        self.origin + self.east * ((i as f64 + 0.5 - half) * WEATHER_SPACING) + self.north * ((j as f64 + 0.5 - half) * WEATHER_SPACING)
    }
}

/// How the shapes' red is spread: its threshold for each 32nd of the
/// sky covered, `QUANTILES[k]` the value it exceeds over `k / 32` of the
/// sky... read through `threshold`; and the billows' mean.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeStats {
    /// The value of the red below which `k / 32` of it lies, k from 0 to
    /// 32, as 32-bit floats as the GPU has them.
    pub quantiles: [f32; 33],
    /// The billows' mean.
    pub billow_mean: f32,
    /// The red's mean, which two epochs' columns are mixed about.
    pub red_mean: f32,
    /// The detail's mean, which two epochs' detail is mixed about.
    pub detail_mean: f32,
}

impl ShapeStats {
    /// The statistics of the installed textures.
    pub fn of_tables() -> ShapeStats {
        let t = tables::installed();
        let cdf = tables::red_distribution(&t.low);
        let quantiles = std::array::from_fn(|k| {
            let share = k as f64 / 32.0;
            // The first value whose share at or below reaches `share`,
            // between it and the one before as the shares go.
            let v = cdf.iter().position(|&c| c >= share).unwrap_or(255);
            let below = if v == 0 { 0.0 } else { cdf[v - 1] };
            let within = if cdf[v] > below { ((share - below) / (cdf[v] - below)).clamp(0.0, 1.0) } else { 1.0 };
            ((v as f64 - 1.0 + within).max(0.0) / 255.0) as f32
        });
        let n = t.low.len() as f64;
        let mean: f64 = t.low.iter().map(|x| billows([x[1] as f64 / 255.0, x[2] as f64 / 255.0, x[3] as f64 / 255.0])).sum::<f64>() / n;
        let red: f64 = t.low.iter().map(|x| x[0] as f64 / 255.0).sum::<f64>() / n;
        let m = t.high.len() as f64;
        let detail: f64 = t.high.iter().map(|x| billows([x[0] as f64 / 255.0, x[1] as f64 / 255.0, x[2] as f64 / 255.0])).sum::<f64>() / m;
        ShapeStats { quantiles, billow_mean: mean as f32, red_mean: red as f32, detail_mean: detail as f32 }
    }
}

thread_local! {
    static STATS: ShapeStats = ShapeStats::of_tables();
}

/// The installed textures' statistics.
pub fn stats() -> ShapeStats {
    STATS.with(|s| *s)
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
    pub grid: WeatherGrid,
    pub stats: ShapeStats,
    /// The wind that carries the clouds, ECEF axes, m/s.
    pub wind: DVec3,
    /// Horizontal direction of cirrus strands at the camera, ECEF.
    pub cirrus_along: DVec3,
}

/// The fractional part of `x / period`, times `period`: from 0 up to
/// but not `period`.
fn wrap(x: f64, period: f64) -> f64 {
    let w = x.rem_euclid(period);
    if w >= period { 0.0 } else { w }
}

/// Where a key's field sees a texture from: a place within the period
/// `size` from the key, texels.
fn offset(key: Key, size: u32) -> [f64; 3] {
    [0u32, 1, 2].map(|axis| (xxh32(key.0, &[axis]) >> 8) as f64 / 16_777_216.0 * size as f64)
}

/// A place carried by the wind, in a texture `size` texels to a side of
/// `texel` m each, seen from `origin`: texels, wrapped.
fn in_texture(carried: DVec3, texel: f64, origin: [f64; 3], size: u32) -> [f64; 3] {
    let c = carried / texel;
    let n = size as f64;
    [wrap(c.x + origin[0], n), wrap(c.y + origin[1], n), wrap(c.z + origin[2], n)]
}

/// The two epochs of a layer's shapes: the layer's slot keeps layers
/// from seeing the same clouds. Each epoch's columns, billows and detail
/// are carried by the wind from the epoch's own instant, at most a
/// period: the two are mixed as the clouds change over it.
fn shape_epochs(slot: u32, scales: Scales, camera: DVec3, wind: DVec3, utc: f64) -> [ShapeEpoch; 2] {
    noise::epochs(utc, SHAPE_PERIOD).map(|epoch| {
        let carried = noise::advected(camera, wind, epoch.elapsed);
        let key = CLOUD_SHAPE.key().epoch(epoch.index).octave(slot);
        let billows = key.octave(100);
        ShapeEpoch {
            weight: epoch.weight,
            column: in_texture(carried, scales.texel, offset(key, LOW), LOW),
            billow: in_texture(carried, scales.billow, offset(billows, LOW), LOW),
            detail: in_texture(carried, scales.detail, offset(billows.octave(1), HIGH), HIGH),
            carry: Carry::at(wind * epoch.elapsed, camera),
        }
    })
}

impl Setup {
    /// Up at the place `offset` from the camera: the camera's up turned
    /// as the earth curves under the offset, to first order, so that a
    /// column stands along the place's own vertical whoever looks.
    pub fn up_at(&self, offset: DVec3) -> DVec3 {
        let across = offset - self.up * self.up.dot(offset);
        (self.up + across / self.camera.length()).normalize()
    }

    /// The field of `clouds` seen from `camera` (ECEF) at `utc`, in a
    /// wind of `wind` (north, east and down, m/s, as the weather has it)
    /// with the sun `sun_elevation` radians above the horizon.
    pub fn new(clouds: &Clouds, wind: DVec3, utc: f64, camera: DVec3, sun_elevation: f64) -> Setup {
        let g = geodesy::from_ecef(camera);
        let frame = geodesy::ned_frame(g.lat, g.lon);
        let wind_ecef = frame * wind;
        let cirrus_along = frame * DVec3::new(wind.x, wind.y, 0.0).try_normalize().unwrap_or(DVec3::Y);
        let mut layers = [None; MAX_LAYERS];
        for (slot, layer) in clouds.layers().enumerate().take(MAX_LAYERS) {
            let scales = scales(layer.kind);
            let map = noise::epochs(utc, MAP_PERIOD).map(|epoch| {
                let key = CLOUD_COVER.key().epoch(epoch.index).octave(slot as u32);
                let carried = noise::advected(camera, wind_ecef, epoch.elapsed);
                let carry = Carry::at(wind_ecef * epoch.elapsed, camera);
                MapEpoch { weight: epoch.weight, key: key.0, at: Point::new(volume(carried, scales.map_cell)), carry }
            });
            layers[slot] = Some(LayerSetup {
                layer: *layer,
                scales,
                shape: shape_epochs(slot as u32, scales, camera, wind_ecef, utc),
                map,
            });
        }
        let marine = clouds.marine.map(|marine| {
            let scales = scales(Kind::Stratocumulus);
            let slot = MAX_LAYERS as u32;
            MarineSetup {
                marine,
                rise: crate::marine::base_rise(&marine, wind.truncate().length(), sun_elevation),
                scales,
                shape: shape_epochs(slot, scales, camera, wind_ecef, utc),
            }
        });
        Setup {
            camera,
            up: frame * DVec3::NEG_Z,
            layers,
            marine,
            grid: WeatherGrid::about(camera),
            stats: stats(),
            wind: wind_ecef,
            cirrus_along,
        }
    }
}

/// Two epochs' values of a field of mean a half, mixed by their weights
/// so as to keep the variance of either.
pub fn blend(weights: [f64; 2], values: [f64; 2]) -> f64 {
    blend_about(weights, values, 0.5)
}

/// The same for a field of mean `mean`: mixed about any other, the mix
/// would move away from it between epochs.
pub fn blend_about(weights: [f64; 2], values: [f64; 2], mean: f64) -> f64 {
    let norm = (weights[0] * weights[0] + weights[1] * weights[1]).sqrt().max(1e-6);
    mean + (weights[0] * (values[0] - mean) + weights[1] * (values[1] - mean)) / norm
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The nearest IEEE binary16 to `x`, as a GPU's 16-bit float texel holds
/// it, for the values from 0 to 1 the weather map has.
fn half(x: f64) -> f64 {
    let x = x as f32;
    let bits = x.to_bits();
    let e = ((bits >> 23) & 0xff) as i32 - 127;
    if x == 0.0 || e < -14 {
        return ((x * 16_777_216.0).round() / 16_777_216.0) as f64;
    }
    let step = 2f32.powi(e - 10);
    ((x / step).round_ties_even() * step) as f64
}

/// How sheets are held in height, at `y` of the way from a layer's base
/// to its top: the shapes are multiplied by it. Sheets are even, with
/// soft tops and bases. Cumulus are not shaped so: see `cumulus`.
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

/// The map's value for a layer at `offset` from the camera: two epochs
/// of two octaves of value noise.
fn map_value(l: &LayerSetup, offset: DVec3) -> f64 {
    blend(
        [l.map[0].weight, l.map[1].weight],
        [0, 1].map(|e| {
            let at = l.map[e].at.offset((l.map[e].carry.drifted(offset) / l.scales.map_cell).to_array());
            fractal(value, Key(l.map[e].key), at, 2, 0.5)
        }),
    )
}

/// What texel (i, j) of the weather map holds for a layer: its local
/// cover at the texel's middle, at the layer's base above the grid's
/// plane, as the GPU's 16-bit float holds it.
pub fn weather_texel(setup: &Setup, l: &LayerSetup, i: u32, j: u32) -> f64 {
    let offset = setup.grid.middle(i, j) + setup.grid.up() * l.layer.base - setup.camera;
    half(local_cover(l.layer.cover(), map_value(l, offset)))
}

thread_local! {
    /// Texels of the weather map worked out so far, by the layer's map
    /// and the texel: a cache, which their being pure functions of these
    /// makes safe. Emptied when it grows large.
    static WEATHER: RefCell<HashMap<(u64, u32, u32), f64>> = RefCell::new(HashMap::new());
}

/// A number for everything a layer's weather texels depend on.
fn weather_key(setup: &Setup, l: &LayerSetup) -> u64 {
    let mut words = vec![l.layer.cover().to_bits(), l.scales.map_cell.to_bits()];
    for e in &l.map {
        words.extend([e.weight.to_bits(), e.key as u64]);
        words.extend(e.at.cell.iter().map(|c| *c as u64));
        words.extend(e.at.frac.iter().map(|f| f.to_bits()));
    }
    words.extend([setup.camera.x, setup.camera.y, setup.camera.z, setup.grid.origin.x, setup.grid.origin.y, setup.grid.origin.z].map(f64::to_bits));
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for w in words {
        h = (h ^ w).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// How much of the sky layer `l` covers at `offset` from the camera: the
/// weather map there, filtered between its texels as the GPU filters it;
/// beyond the map, the layer's mean, which the map fades to over its
/// last twentieth.
pub fn cover_at(setup: &Setup, l: &LayerSetup, offset: DVec3) -> f64 {
    let mean = l.layer.cover();
    if mean <= 0.0 || mean >= 1.0 {
        return mean;
    }
    let [x, y] = setup.grid.texel_of(setup.camera + offset);
    let n = WEATHER_SIZE as f64;
    let inside = ((x / n - 0.5).abs()).max((y / n - 0.5).abs());
    let reach = 1.0 - smoothstep(0.45, 0.495, inside);
    if reach <= 0.0 {
        return mean;
    }
    let (cx, cy) = ((x - 0.5).clamp(0.0, n - 1.0), (y - 0.5).clamp(0.0, n - 1.0));
    let (i, j) = (cx.floor().min(n - 2.0) as u32, cy.floor().min(n - 2.0) as u32);
    let (fx, fy) = (cx - i as f64, cy - j as f64);
    let key = weather_key(setup, l);
    let texel = |i: u32, j: u32| {
        WEATHER.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.len() > 1 << 20 {
                cache.clear();
            }
            *cache.entry((key, i, j)).or_insert_with(|| weather_texel(setup, l, i, j))
        })
    };
    let mapped = (1.0 - fy) * ((1.0 - fx) * texel(i, j) + fx * texel(i + 1, j)) + fy * ((1.0 - fx) * texel(i, j + 1) + fx * texel(i + 1, j + 1));
    mean + (mapped - mean) * reach
}

/// The value the shapes' red exceeds over `cover` of the sky: the
/// quantiles' piecewise line.
pub fn threshold(stats: &ShapeStats, cover: f64) -> f64 {
    let x = ((1.0 - cover) * 32.0).clamp(0.0, 32.0);
    let k = (x.floor() as usize).min(31);
    let f = x - k as f64;
    stats.quantiles[k] as f64 * (1.0 - f) + stats.quantiles[k + 1] as f64 * f
}

/// The share of the sky covered whose threshold a column must clear for
/// its tower to reach the layer's top: the strongest hundredth.
pub const TOP_SHARE: f64 = 0.01;

/// The least crown where the layer covers the whole sky, of the depth:
/// there every column has cloud, and a weak one is a low dome in the
/// deck the towers rise from.
pub const LEAST_RISE: f64 = 0.2;

/// How strong a column of `column` is where its layer covers `cover`:
/// how far above the threshold, of the way to the top's (`TOP_SHARE`).
/// Above 0 there is cloud in the column. An overcast layer has no gaps.
pub fn strength(stats: &ShapeStats, column: f64, cover: f64) -> f64 {
    let t = threshold(stats, cover);
    let top = threshold(stats, TOP_SHARE);
    let s = (column - t) / (top - t).max(1e-6);
    if cover >= 1.0 { s.max(LEAST_RISE * LEAST_RISE) } else { s }
}

/// The billows of a texel's three Worley sums: `tables::WORLEY_WEIGHTS`
/// again over the three, each twice as fine.
pub fn billows(gba: [f64; 3]) -> f64 {
    0.625 * gba[0] + 0.25 * gba[1] + 0.125 * gba[2]
}

/// How a cumulus's crown rises with its column's strength: as this power
/// of it, of the layer's depth. Below 1 its sides are steeper than its
/// top, a dome; at a half, the square root, they would be walls.
pub const CROWN: f64 = 0.65;
/// How deep the rounding of a cumulus's top is, of the layer's depth.
pub const ROUNDING: f64 = 0.08;
/// How soft a cloud's edge is across its column, in strength.
pub const EDGE: f64 = 0.03;
/// How far the billows push a cumulus's sides out and in, in strength,
/// for each unit of the billows from their mean.
pub const BULGES: f64 = 0.15;
/// How soft a cumulus's base is, of the layer's depth.
pub const BASE_SOFTNESS: f64 = 0.02;

/// Nubis's erosion: how much the detail `detail` (0 to 1) eats into a
/// cloud of `d0` of its full extinction, `y` of the way up its layer,
/// with `erosion` its strength: wisps of the inverted detail near the
/// base, billows of it higher up, and a remap that takes off the edges
/// and leaves the inside, where `d0` is 1, as it was.
pub fn eroded(d0: f64, detail: f64, y: f64, erosion: f64) -> f64 {
    if erosion <= 0.0 {
        return d0;
    }
    let shaped = detail + (1.0 - 2.0 * detail) * smoothstep(0.15, 0.6, y);
    let e = shaped * erosion;
    ((d0 - e) / (1.0 - e)).clamp(0.0, 1.0)
}

/// How much of a cumulus layer's full extinction there is, 0 to 1, at
/// `y` of the way from its base to its top, where the column through
/// the place has `column` of the shapes' red and the place itself
/// `billow` of the billows, the layer `cover` of the sky, its edges
/// no sharper across than `soft[0]` in strength and up than `soft[1]`
/// of the depth: 0 here, and in the shader as soft as a sample sees.
///
/// A cumulus is a column of rising air, its base the condensation level
/// and so flat across the layer, its top as high as the column is
/// strong: its crown rises to its strength to the power `CROWN` of the
/// depth, steep at its edge and round over its middle, a dome; only the
/// strongest reach the top. The billows push its surface out and in,
/// more higher up and on a higher crown. Seen from straight above, the towers cover the sky as
/// the oktas say; between them is clear air down to the ground.
pub fn cumulus(stats: &ShapeStats, column: f64, billow: f64, y: f64, cover: f64, billows_depth: f64, soft: [f64; 2]) -> f64 {
    let lump = billow - stats.billow_mean as f64;
    // The billows push its sides out and in above the base, which is the
    // column's.
    let s = strength(stats, column, cover) + BULGES * lump * smoothstep(0.0, 0.2, y);
    if s <= 0.0 {
        return 0.0;
    }
    let crown = s.min(1.0).powf(CROWN);
    // And its top, as far as the crown is high, and not at all at the
    // column's edge, which they would otherwise make a wall.
    let reach = crown - y + billows_depth * crown * lump * smoothstep(0.0, 0.25, y);
    smoothstep(0.0, ROUNDING.max(soft[1]), reach) * smoothstep(0.0, BASE_SOFTNESS, y) * smoothstep(0.0, EDGE.max(soft[0]), s)
}

/// How soft the edge of a sheet's cell is, in strength.
fn sheet_edge(kind: Kind) -> f64 {
    match kind {
        Kind::Stratocumulus => 0.25,
        Kind::Cirrus => 0.4,
        _ => 0.1,
    }
}

/// How much of a sheet's full extinction there is, 0 to 1: as
/// `cumulus`, a column has cloud if it clears the threshold, and then
/// from the sheet's base to its top as `profile` has them, lumped by the
/// billows.
pub fn sheet(stats: &ShapeStats, kind: Kind, column: f64, billow: f64, y: f64, cover: f64, billows_depth: f64) -> f64 {
    // A sheet that covers the sky is full everywhere: its column is not
    // wanted.
    let s = if cover >= 1.0 { 1.0 } else { strength(stats, column, cover) };
    if s <= 0.0 {
        return 0.0;
    }
    smoothstep(0.0, sheet_edge(kind), s) * profile(kind, y + billows_depth * (billow - stats.billow_mean as f64))
}

/// The columns' red at `offset` from the camera, of two epochs mixed
/// about the red's mean, by the spline (`tables::sample_spline`).
pub fn column_at(stats: &ShapeStats, shape: &[ShapeEpoch; 2], texel: f64, offset: DVec3) -> f64 {
    let t = tables::installed();
    let values = [0, 1].map(|e| {
        let (o, d) = (shape[e].column, shape[e].carry.drifted(offset));
        tables::sample_spline(&t.low, LOW, [o[0] + d.x / texel, o[1] + d.y / texel, o[2] + d.z / texel])[0]
    });
    blend_about([shape[0].weight, shape[1].weight], values, stats.red_mean as f64)
}

/// The billows at `offset` from the camera: two epochs mixed about their
/// mean, as the columns are.
pub fn billow_at(stats: &ShapeStats, shape: &[ShapeEpoch; 2], texel: f64, offset: DVec3) -> f64 {
    let t = tables::installed();
    let values = [0, 1].map(|e| {
        let (o, d) = (shape[e].billow, shape[e].carry.drifted(offset));
        let s = tables::sample_smooth(&t.low, LOW, [o[0] + d.x / texel, o[1] + d.y / texel, o[2] + d.z / texel]);
        billows([s[1], s[2], s[3]])
    });
    blend_about([shape[0].weight, shape[1].weight], values, stats.billow_mean as f64)
}

/// The detail at `offset` from the camera: its three sums as the
/// billows are summed, two epochs mixed about their mean.
pub fn detail_at(stats: &ShapeStats, shape: &[ShapeEpoch; 2], texel: f64, offset: DVec3) -> f64 {
    let t = tables::installed();
    let values = [0, 1].map(|e| {
        let (o, d) = (shape[e].detail, shape[e].carry.drifted(offset));
        let s = tables::sample(&t.high, HIGH, [o[0] + d.x / texel, o[1] + d.y / texel, o[2] + d.z / texel]);
        billows([s[0], s[1], s[2]])
    });
    blend_about([shape[0].weight, shape[1].weight], values, stats.detail_mean as f64)
}

/// Seed clusters and finer strands share the same advected texture.
fn cirrus_shape(setup: &Setup, l: &LayerSetup, below: DVec3, y: f64, cover: f64) -> (f64, f64) {
    let turn = l.shape[0].carry.turn(below);
    let along = setup.cirrus_along + turn.cross(setup.cirrus_along);
    let across = setup.up_at(below).cross(along);
    let fall = 1.0 - y;
    // Height-dependent wind shear draws small ice clusters into long
    // tails. Little sideways drift keeps the blue gaps between tails.
    let trailing = below - fall * fall * (5800.0 * along + 240.0 * across);
    let tap = (650.0 / l.scales.texel) * along;
    let trailing_turn = l.shape[0].carry.turn(trailing);
    let tables = tables::installed();
    let red = |at: DVec3| tables::sample_red(&tables.low, LOW, at.to_array());
    let coords = l.shape.map(|e| {
        let drifted = trailing - trailing_turn.cross(e.carry.carry);
        DVec3::from_array(e.column) + drifted / l.scales.texel
    });
    let weights = l.shape.map(|e| e.weight);
    let mean = setup.stats.red_mean as f64;
    let column = blend_about(weights, coords.map(|c| 0.5 * (red(c - tap) + red(c + tap))), mean);
    let s = strength(&setup.stats, mean + 1.42 * (column - mean), cover);
    let minimum_cut = 0.08 + 0.14 * fall;
    if s <= minimum_cut {
        return (0.0, s);
    }
    let profile = smoothstep(0.04, 0.64, y) * (1.0 - smoothstep(0.68, 0.98, y));
    // Once even the widest gap is filled, these reads cannot change the core.
    if s >= minimum_cut + 0.42 + 0.52 {
        return (profile, s);
    }
    // Peel finer fallstreaks off the body. A late crosswind turn bends
    // the ribs around the stronger heads that persist into the tail.
    let curl = smoothstep(0.45, 1.11, s);
    let rib_offset = (fall * fall / l.scales.texel) * (180.0 * along - 5900.0 * fall * fall * curl * across);
    let ribs = blend_about(weights, coords.map(|c| red(3.0 * c + rib_offset)), mean);
    let cut = minimum_cut + 0.42 * (1.0 - smoothstep(0.49, 0.83, ribs));
    let filament = smoothstep(cut, cut + 0.52, s);
    (filament * profile, s)
}

/// The extinction coefficient of one layer at `offset` from the camera
/// (ECEF axes, m), `height` m above mean sea level, per m.
pub fn layer_extinction(setup: &Setup, l: &LayerSetup, offset: DVec3, height: f64) -> f64 {
    let layer = &l.layer;
    let y = (height - layer.base) / (layer.top - layer.base);
    if !(0.0..=1.0).contains(&y) {
        return 0.0;
    }
    let cover = cover_at(setup, l, offset);
    if cover <= 0.0 {
        return 0.0;
    }
    let below = offset - setup.up_at(offset) * (height - layer.base);
    if layer.kind == Kind::Cirrus && cover < 1.0 {
        return cirrus_shape(setup, l, below, y, cover).0
            * optics::extinction(layer.kind, height - layer.base);
    }
    // The column through the place, at the layer's base below it; none
    // for a sheet that covers the sky.
    let column = if layer.kind != Kind::Cumulus && cover >= 1.0 {
        0.0
    } else {
        column_at(&setup.stats, &l.shape, l.scales.texel, below)
    };
    let billow = billow_at(&setup.stats, &l.shape, l.scales.billow, offset);
    let d = match layer.kind {
        Kind::Cumulus => cumulus(&setup.stats, column, billow, y, cover, l.scales.billows, [0.0, 0.0]),
        kind => sheet(&setup.stats, kind, column, billow, y, cover, l.scales.billows),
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

/// The marine layer's lumps at a place, 0 to 1, from the shapes' red
/// there.
pub fn marine_lumps(stats: &ShapeStats, m: &MarineSetup, offset: DVec3) -> f64 {
    let red = column_at(stats, &m.shape, m.scales.texel, offset);
    ((red - 0.5) * 2.5 + 0.5).clamp(0.0, 1.0)
}

/// The marine layer's extinction coefficient at `offset` from
/// `camera`, `height` m above mean sea level, per m, with its reach
/// from `map`.
pub fn marine_extinction(stats: &ShapeStats, m: &MarineSetup, camera: DVec3, map: &MarineMap, offset: DVec3, height: f64) -> f64 {
    let Some(at) = map.sample(camera + offset) else {
        return 0.0;
    };
    let Some((bottom, top)) = marine_deck(m, at, marine_lumps(stats, m, offset)) else {
        return 0.0;
    };
    if height <= bottom || height >= top {
        return 0.0;
    }
    // A soft top; it fades out at the edge of the map.
    let d = smoothstep(top, top - crate::marine::SOFT_TOP, height);
    d * at.reach * optics::extinction(Kind::Stratus, height - bottom)
}

/// The extinction coefficient of all the cloud at `offset` from the
/// camera (ECEF axes, m), `height` m above mean sea level, per m: what
/// the renderer draws there, but for the detail's erosion at the edges.
pub fn extinction(setup: &Setup, marine: Option<&MarineMap>, offset: DVec3, height: f64) -> f64 {
    let layers: f64 = setup.layers.iter().flatten().map(|l| layer_extinction(setup, l, offset, height)).sum();
    let sea = match (&setup.marine, marine) {
        (Some(m), Some(map)) => marine_extinction(&setup.stats, m, setup.camera, map, offset, height),
        _ => 0.0,
    };
    layers + sea
}

#[cfg(test)]
pub(crate) fn install_for_tests() {
    // The build's file, where the test is given it; made here otherwise.
    if let Ok(path) = std::env::var("CLOUD_NOISE") {
        let path = std::env::var("TEST_SRCDIR").map(|root| format!("{root}/_main/{path}")).unwrap_or(path);
        if let Ok(bytes) = std::fs::read(&path) {
            tables::install(&bytes).expect("the build's noise");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> DVec3 {
        geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.46, -122.11, 0.0))
    }

    /// A layer of one kind and amount seen from a setup at the camera,
    /// with its axes there.
    fn layer(kind: Kind, oktas: u8) -> (Setup, DVec3, DVec3, DVec3, f64) {
        layer_at(kind, oktas, 1.8e9)
    }

    /// The same at `utc`.
    fn layer_at(kind: Kind, oktas: u8, utc: f64) -> (Setup, DVec3, DVec3, DVec3, f64) {
        install_for_tests();
        let depth = kind.default_depth();
        let layer = Layer { kind, oktas, base: 1000.0, top: 1000.0 + depth };
        let clouds = Clouds { layers: [Some(layer), None, None, None], marine: None };
        let setup = Setup::new(&clouds, DVec3::ZERO, utc, camera(), 0.5);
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
            (layer_extinction(setup, &l, p, height) > 0.0).then_some(height - 1000.0)
        })
    }

    /// The share of lines of a grid over 120 km, many cells of the map,
    /// that meet cloud, going down through the layer at `elevation`
    /// below level towards the east; and for those straight down, the
    /// heights above the base where they meet it.
    fn seen(kind: Kind, oktas: u8, elevation: f64) -> (f64, Vec<f64>) {
        seen_at(kind, oktas, elevation, 1.8e9)
    }

    /// The same at `utc`.
    fn seen_at(kind: Kind, oktas: u8, elevation: f64, utc: f64) -> (f64, Vec<f64>) {
        let (setup, east, north, up, depth) = layer_at(kind, oktas, utc);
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
    fn the_thresholds_cover_what_they_say() {
        install_for_tests();
        let stats = stats();
        // Over the shapes' texels, the share above each threshold is the
        // cover it is for, to the bytes' resolution.
        let t = tables::installed();
        for cover in [0.125, 0.25, 0.5, 0.75, 0.875] {
            let th = threshold(&stats, cover);
            let above = t.low.iter().filter(|x| x[0] as f64 / 255.0 > th).count() as f64 / t.low.len() as f64;
            assert!((above - cover).abs() < 0.02, "{cover}: {above} above {th}");
        }
        assert!(stats.billow_mean > 0.2 && stats.billow_mean < 0.8, "{}", stats.billow_mean);
    }

    #[test]
    fn from_straight_above_a_layer_covers_what_its_oktas_say() {
        // At an epoch of the columns, and half-way between two, where the
        // two are mixed.
        for utc in [1.8e9, 1.8e9 + SHAPE_PERIOD / 2.0] {
            for kind in [Kind::Cumulus, Kind::Stratocumulus, Kind::Stratus] {
                for oktas in [2u8, 4, 6, 8] {
                    let (got, _) = seen_at(kind, oktas, std::f64::consts::FRAC_PI_2, utc);
                    assert!((got - oktas as f64 / 8.0).abs() < 0.1, "{kind:?} {oktas} at {utc}: {got} from above");
                }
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
    fn scattered_cirrus_is_longer_along_the_wind() {
        install_for_tests();
        let layer = Layer { kind: Kind::Cirrus, oktas: 4, base: 7600.0, top: 9400.0 };
        let clouds = Clouds { layers: [Some(layer), None, None, None], marine: None };
        let setup = Setup::new(&clouds, DVec3::new(4.0, 3.0, 0.0), 1.8e9 + 321.0, camera(), 0.5);
        let l = setup.layers[0].unwrap();
        let along = setup.cirrus_along;
        let across = setup.up.cross(along);
        let (mut lengthwise, mut crosswise, mut covered, mut visible) = (0.0, 0.0, 0, 0);
        // Compare equal separations in the two directions at mid-layer,
        // over many streaks at an otherwise fixed scattered coverage.
        let shape_at = |p| cirrus_shape(&setup, &l, p, 0.6, 0.5);
        for j in 0..60 {
            for i in 0..60 {
                let p = setup.up * layer.base + along * (371.0 * i as f64) + across * (307.0 * j as f64);
                let (density, s) = shape_at(p);
                covered += usize::from(s > 0.0);
                visible += usize::from(density > 0.05);
                lengthwise += (s - shape_at(p + 750.0 * along).1).powi(2);
                crosswise += (s - shape_at(p + 750.0 * across).1).powi(2);
            }
        }
        assert!((1440..2160).contains(&covered), "{covered} of 3600 points in cloud");
        assert!(lengthwise < 0.7 * crosswise, "variation along {lengthwise}, across {crosswise}");
        assert!((covered / 3..4 * covered / 5).contains(&visible), "{visible} visible strands among {covered} points under the envelope");
    }

    /// Two viewers at different places see the same cloud at the same
    /// instant: the same places in the world, from cameras 50 m and 3 km
    /// apart, in a wind of 10 kt, have the same density. On 2026-12-01
    /// a camera 9 m on saw a different field: the wind was turned into
    /// the earth's axes at the camera and the shapes carried from 2024.
    #[test]
    fn two_viewers_see_the_same_cloud() {
        install_for_tests();
        let layer = Layer { kind: Kind::Cumulus, oktas: 5, base: 1000.0, top: 2500.0 };
        let clouds = Clouds { layers: [Some(layer), None, None, None], marine: None };
        let utc = 1.8e9 + 100.0;
        let g = geodesy::from_ecef(camera());
        let frame = geodesy::ned_frame(g.lat, g.lon);
        let (north, east, up) = (frame * DVec3::X, frame * DVec3::Y, frame * DVec3::NEG_Z);
        // 10 kt from 300 degrees, north, east and down.
        let wind = DVec3::new(-2.57, 4.45, 0.0);
        let a = Setup::new(&clouds, wind, utc, camera(), 0.5);
        for moved in [(east + north) * 35.0 - up * 5.0, east * 3000.0 - north * 1000.0 + up * 800.0] {
            let b = Setup::new(&clouds, wind, utc, camera() + moved, 0.5);
            assert_eq!(a.grid, b.grid, "the weather map's grid moved");
            let (n, mut differ, mut seen) = (400, 0, 0.0f64);
            for k in 0..n {
                let world = east * (k as f64 * 37.0) - north * 4000.0 + up * 1200.0;
                let from_a = layer_extinction(&a, &a.layers[0].unwrap(), world, 1200.0);
                let from_b = layer_extinction(&b, &b.layers[0].unwrap(), world - moved, 1200.0);
                if (from_a - from_b).abs() > 0.02 * from_a.max(from_b).max(1e-9) {
                }
                differ += ((from_a - from_b).abs() > 0.02 * from_a.max(from_b).max(1e-9)) as usize;
                seen = seen.max(from_a);
            }
            assert!(seen > 0.0, "no cloud along the line");
            assert!(differ <= 2, "{differ} of {n} places differ with the camera {:.0} m away", moved.length());
        }
    }

    #[test]
    fn the_field_moves_with_the_wind() {
        install_for_tests();
        let layer = Layer { kind: Kind::Cumulus, oktas: 5, base: 1000.0, top: 2500.0 };
        let clouds = Clouds { layers: [Some(layer), None, None, None], marine: None };
        let wind = DVec3::new(0.0, 10.0, 0.0);
        let utc = 1.8e9 + 100.0;
        let a = Setup::new(&clouds, wind, utc, camera(), 0.5);
        let mut b = Setup::new(&clouds, wind, utc + 30.0, camera(), 0.5);
        // The same weather map's grid, as a camera that has not moved
        // far has.
        b.grid = a.grid;
        let g = geodesy::from_ecef(camera());
        let east = geodesy::ned_frame(g.lat, g.lon) * DVec3::Y;
        let up = geodesy::ned_frame(g.lat, g.lon) * DVec3::NEG_Z;
        // Thirty seconds later, the same cloud 300 m downwind: but for a
        // few places at the edge of a cloud, which the columns' slow
        // change over their epoch moves across.
        let n = 400;
        let mut differ = 0;
        let mut seen = 0.0f64;
        for k in 0..n {
            let p = east * (k as f64 * 37.0) + up * 1200.0;
            let now = layer_extinction(&a, &a.layers[0].unwrap(), p, 1200.0);
            let later = layer_extinction(&b, &b.layers[0].unwrap(), p + east * 300.0, 1200.0);
            differ += ((now - later).abs() > 0.25 * now.max(later)) as usize;
            seen = seen.max(now);
        }
        assert!(seen > 0.0, "no cloud along the line");
        assert!(differ * 20 <= n, "{differ} of {n} places changed");
    }

    #[test]
    fn the_weather_map_is_its_texels_between_them() {
        install_for_tests();
        let (setup, east, north, _, _) = layer(Kind::Cumulus, 5);
        let l = setup.layers[0].unwrap();
        // At a texel's middle, the texel; between, a straight line.
        let middle = setup.grid.middle(300, 200) - setup.camera;
        assert!((cover_at(&setup, &l, middle) - weather_texel(&setup, &l, 300, 200)).abs() < 1e-12);
        let next = setup.grid.middle(301, 200) - setup.camera;
        let halfway = cover_at(&setup, &l, (middle + next) * 0.5);
        let want = 0.5 * (weather_texel(&setup, &l, 300, 200) + weather_texel(&setup, &l, 301, 200));
        assert!((halfway - want).abs() < 1e-9, "{halfway} {want}");
        // And the texels follow the map's noise: within a texel's worth
        // of it, the cover the noise gives on the grid's plane.
        let _ = (east, north);
        for (i, j) in [(256, 256), (100, 400), (480, 30)] {
            let p = setup.grid.middle(i, j) + setup.grid.east * 210.0 + setup.grid.north * 140.0 - setup.camera;
            let direct = local_cover(l.layer.cover(), map_value(&l, p + setup.grid.up() * l.layer.base));
            assert!((cover_at(&setup, &l, p) - direct).abs() < 0.01, "{} {direct}", cover_at(&setup, &l, p));
        }
    }
}



