//! The clouds' uniform: `clouds::field::Setup` as render/shaders/clouds.wgsl
//! reads it, `Clouds`.

use bytemuck::{Pod, Zeroable};
use clouds::field::{LayerSetup, MapEpoch, Scales, Setup, ShapeEpoch, kind_index};
use clouds::{Kind, MAX_LAYERS, optics};

/// Mirrors `CloudLayer` in clouds.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct LayerUniform {
    pub heights: [f32; 4],
    pub scales: [f32; 4],
    pub optics: [f32; 4],
    pub base0: [f32; 4],
    pub base1: [f32; 4],
    pub detail0: [f32; 4],
    pub detail1: [f32; 4],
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
    pub layers: [LayerUniform; MAX_LAYERS],
    pub marine_layer: LayerUniform,
}

fn v3(a: [f64; 3]) -> [f32; 4] {
    [a[0] as f32, a[1] as f32, a[2] as f32, 0.0]
}

fn shapes(u: &mut LayerUniform, scales: &Scales, shape: &[ShapeEpoch; 2]) {
    u.scales = [scales.texel as f32, scales.detail as f32, scales.map_cell as f32, scales.erosion as f32];
    u.optics[1] = shape[0].weight as f32;
    u.optics[2] = shape[1].weight as f32;
    u.base0 = v3(shape[0].base);
    u.base1 = v3(shape[1].base);
    u.detail0 = v3(shape[0].detail);
    u.detail1 = v3(shape[1].detail);
}

fn map(u: &mut LayerUniform, map: &[MapEpoch; 2]) {
    u.map_weights = [map[0].weight as f32, map[1].weight as f32, 0.0, 0.0];
    u.map_keys = [map[0].key, map[1].key, 0, 0];
    let cell = |e: &MapEpoch| [e.at.cell[0], e.at.cell[1], e.at.cell[2], 0];
    u.map_cell0 = cell(&map[0]);
    u.map_frac0 = v3(map[0].at.frac);
    u.map_cell1 = cell(&map[1]);
    u.map_frac1 = v3(map[1].at.frac);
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

/// The uniform for a frame's clouds, `setup` none for no clouds, with
/// `aircraft` of the sun's light reaching the aircraft through them.
pub fn uniform(setup: Option<&Setup>, aircraft: f32) -> Uniform {
    let mut u = Uniform {
        count: [0; 4],
        marine: [0.0; 4],
        aircraft: [aircraft, 0.0, 0.0, 0.0],
        layers: [LayerUniform::default(); MAX_LAYERS],
        marine_layer: LayerUniform::default(),
    };
    let Some(setup) = setup else {
        return u;
    };
    for l in setup.layers.iter().flatten() {
        u.layers[u.count[0] as usize] = layer(l);
        u.count[0] += 1;
    }
    if let Some(m) = &setup.marine {
        u.count[1] = 1;
        u.marine = [m.marine.inversion as f32, m.marine.base() as f32, m.rise as f32, 0.0];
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
