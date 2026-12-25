//! The clouds' uniform: `clouds::field::Setup` as render/shaders/clouds.wgsl
//! reads it, `Clouds`, and what the frame before's camera was, for
//! keeping the clouds from frame to frame (cloud_resolve.wgsl).

use bytemuck::{Pod, Zeroable};
use clouds::field::{LayerSetup, MapEpoch, Scales, Setup, ShapeEpoch, WEATHER_SIZE, WEATHER_SPACING, kind_index};
use clouds::{Kind, MAX_LAYERS, optics};

/// Mirrors `CloudLayer` in clouds.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct LayerUniform {
    pub heights: [f32; 4],
    pub scales: [f32; 4],
    pub optics: [f32; 4],
    pub column0: [f32; 4],
    pub column1: [f32; 4],
    pub billow0: [f32; 4],
    pub billow1: [f32; 4],
    pub detail0: [f32; 4],
    pub detail1: [f32; 4],
    pub carry0: [f32; 4],
    pub carry1: [f32; 4],
    pub map_carry0: [f32; 4],
    pub map_carry1: [f32; 4],
    pub map_weights: [f32; 4],
    pub map_keys: [u32; 4],
    pub map_cell0: [i32; 4],
    pub map_frac0: [f32; 4],
    pub map_cell1: [i32; 4],
    pub map_frac1: [f32; 4],
}

/// Mirrors `Clouds` in clouds.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Uniform {
    pub count: [u32; 4],
    pub marine: [f32; 4],
    pub aircraft: [f32; 4],
    pub earth: [f32; 4],
    pub spin: [f32; 4],
    pub cirrus_along: [f32; 4],
    pub grid_origin: [f32; 4],
    pub grid_east: [f32; 4],
    pub grid_north: [f32; 4],
    pub quantiles: [[f32; 4]; 9],
    pub previous_right: [f32; 4],
    pub previous_up: [f32; 4],
    pub previous_forward: [f32; 4],
    pub moved: [f32; 4],
    pub layers: [LayerUniform; MAX_LAYERS],
    pub marine_layer: LayerUniform,
}

fn v3(a: [f64; 3]) -> [f32; 4] {
    [a[0] as f32, a[1] as f32, a[2] as f32, 0.0]
}

fn v(a: glam::DVec3) -> [f32; 4] {
    v3(a.to_array())
}

fn shapes(u: &mut LayerUniform, scales: &Scales, shape: &[ShapeEpoch; 2]) {
    u.scales = [scales.texel as f32, scales.billow as f32, scales.detail as f32, scales.map_cell as f32];
    u.optics[1] = shape[0].weight as f32;
    u.optics[2] = shape[1].weight as f32;
    u.optics[3] = scales.billows as f32;
    u.column0 = v3(shape[0].column);
    u.column0[3] = scales.erosion as f32;
    u.column1 = v3(shape[1].column);
    u.billow0 = v3(shape[0].billow);
    u.billow1 = v3(shape[1].billow);
    u.detail0 = v3(shape[0].detail);
    u.detail1 = v3(shape[1].detail);
    u.carry0 = v(shape[0].carry.carry);
    u.carry1 = v(shape[1].carry.carry);
}

fn map(u: &mut LayerUniform, map: &[MapEpoch; 2]) {
    u.map_weights = [map[0].weight as f32, map[1].weight as f32, 0.0, 0.0];
    u.map_keys = [map[0].key, map[1].key, 0, 0];
    let cell = |e: &MapEpoch| [e.at.cell[0], e.at.cell[1], e.at.cell[2], 0];
    u.map_cell0 = cell(&map[0]);
    u.map_frac0 = v3(map[0].at.frac);
    u.map_cell1 = cell(&map[1]);
    u.map_frac1 = v3(map[1].at.frac);
    u.map_carry0 = v(map[0].carry.carry);
    u.map_carry1 = v(map[1].carry.carry);
}

fn layer(l: &LayerSetup) -> LayerUniform {
    let mut u = LayerUniform {
        heights: [l.layer.base as f32, l.layer.top as f32, l.layer.cover() as f32, kind_index(l.layer.kind) as f32],
        optics: [optics::optical_depth(l.layer.kind, l.layer.top - l.layer.base) as f32, 0.0, 0.0, 0.0],
        ..LayerUniform::default()
    };
    shapes(&mut u, &l.scales, &l.shape);
    map(&mut u, &l.map);
    u
}

/// What the frame before's camera was, for the clouds kept from it:
/// see `Uniform`'s fields of the same names. None for no frame before
/// to keep the clouds of.
#[derive(Clone, Copy, Debug)]
pub struct Previous {
    pub right: [f32; 4],
    pub up: [f32; 4],
    pub forward: [f32; 4],
    pub exposure: f32,
    /// The camera now less the camera then, less how far the wind has
    /// carried the clouds between, ECEF axes, m.
    pub moved: [f32; 3],
    /// Whether the clouds kept are to be kept as they are: settled, and
    /// nothing changed since but a still's exposure (cloud_resolve.wgsl).
    pub frozen: bool,
    /// Whether the camera and the clouds are where they were: each pixel's
    /// clouds are then its own of the frame before.
    pub still: bool,
}

/// Whether any of the clouds may rain: the march then has the rain too.
pub fn rains(setup: &Setup) -> bool {
    setup.layers.iter().flatten().any(|l| clouds::rain::may(&l.layer))
}

/// The uniform for a frame's clouds, `setup` none for no clouds, with
/// `aircraft` of the sun's light reaching the aircraft through them,
/// the frame's number since the clouds began to be kept, and the frame
/// before's camera.
pub fn uniform(setup: Option<&Setup>, aircraft: f32, frame: u64, previous: Option<Previous>) -> Uniform {
    let mut u = Uniform {
        count: [0, 0, frame as u32, previous.map_or(0, |p| if p.frozen { 2 } else if p.still { 3 } else { 1 })],
        marine: [0.0; 4],
        aircraft: [aircraft, 0.5, 0.0, 0.5],
        earth: [0.0, 0.0, 1.0, 0.0],
        spin: [0.0; 4],
        cirrus_along: [0.0; 4],
        grid_origin: [0.0, 0.0, 0.0, WEATHER_SPACING as f32],
        grid_east: [1.0, 0.0, 0.0, WEATHER_SIZE as f32],
        grid_north: [0.0, 1.0, 0.0, 0.0],
        quantiles: [[0.0; 4]; 9],
        previous_right: [0.0; 4],
        previous_up: [0.0; 4],
        previous_forward: [0.0; 4],
        moved: [0.0; 4],
        layers: [LayerUniform::default(); MAX_LAYERS],
        marine_layer: LayerUniform::default(),
    };
    if let Some(p) = previous {
        u.previous_right = p.right;
        u.previous_up = p.up;
        u.previous_forward = [p.forward[0], p.forward[1], p.forward[2], p.exposure];
        u.moved = [p.moved[0], p.moved[1], p.moved[2], 0.0];
    }
    let Some(setup) = setup else {
        return u;
    };
    u.aircraft[1] = setup.stats.billow_mean;
    u.aircraft[2] = setup.stats.red_mean;
    u.aircraft[3] = setup.stats.detail_mean;
    // The camera's up and the meridians' turn, which every epoch's
    // carry shares (`field::Carry`).
    let carry = clouds::field::Carry::at(glam::DVec3::ZERO, setup.camera);
    u.earth = [carry.up.x as f32, carry.up.y as f32, carry.up.z as f32, (1.0 / carry.radius) as f32];
    u.spin = v(carry.spin);
    u.cirrus_along = v(setup.cirrus_along);
    for k in 0..33 {
        u.quantiles[k / 4][k % 4] = setup.stats.quantiles[k];
    }
    let origin = setup.grid.origin - setup.camera;
    u.grid_origin = [origin.x as f32, origin.y as f32, origin.z as f32, WEATHER_SPACING as f32];
    u.grid_east = [setup.grid.east.x as f32, setup.grid.east.y as f32, setup.grid.east.z as f32, WEATHER_SIZE as f32];
    u.grid_north = [setup.grid.north.x as f32, setup.grid.north.y as f32, setup.grid.north.z as f32, 0.0];
    for l in setup.layers.iter().flatten() {
        u.layers[u.count[0] as usize] = layer(l);
        u.count[0] += 1;
    }
    let rain = if rains(setup) { 1.0 } else { 0.0 };
    u.marine[3] = rain;
    if let Some(m) = &setup.marine {
        u.count[1] = 1;
        u.marine = [m.marine.inversion as f32, m.marine.base() as f32, m.rise as f32, rain];
        let mut l = LayerUniform {
            heights: [m.marine.base() as f32, m.marine.inversion as f32, 1.0, kind_index(Kind::Stratus) as f32],
            optics: [optics::optical_depth(Kind::Stratus, m.marine.thickness) as f32, 0.0, 0.0, 0.0],
            ..LayerUniform::default()
        };
        shapes(&mut l, &m.scales, &m.shape);
        u.marine_layer = l;
    }
    u
}

/// Droplets' asymmetry and the marine deck's optical depth per square
/// metre of its depth below its top: `CLOUD_G`, and
/// `CLOUD_EXTINCTION_PER_WATER * CLOUD_WATER_GRADIENT * 0.5`, clouds.wgsl.
const CLOUD_G: f64 = 0.85;
const MARINE_DEPTH_PER_SQUARE: f64 = 150.0 * 1e-6 * 0.5;

/// The least share of the clear sky's light the clouds of `setup` leave
/// any point under them, however deep under each layer it is: each layer
/// at its whole optical depth over its cover, its clouds letting through
/// the two-stream transmission `cloud_pass_through` (clouds.wgsl) gives
/// them, and the marine deck all over at the depth it has over the open
/// sea. The sunlight the clouds let through diffusely, which only adds,
/// left out.
pub fn sky_share(setup: &Setup) -> f64 {
    let through = |cover: f64, tau: f64| 1.0 - cover + cover / (1.0 + 0.75 * (1.0 - CLOUD_G) * tau);
    let layers: f64 = setup.layers.iter().flatten().map(|l| through(l.layer.cover(), optics::optical_depth(l.layer.kind, l.layer.top - l.layer.base))).product();
    let marine = setup.marine.map_or(1.0, |m| through(1.0, MARINE_DEPTH_PER_SQUARE * m.marine.thickness.powi(2)));
    layers * marine
}
