//! The far buildings calmed by day (`calmed` and `averaged` in
//! render/shaders/hybrid.wgsl), on the GPU: a compute pass in the pinned
//! headless Chrome runs them over a small picture. In a browser because
//! the shader needs a GPU's `textureGather`, whose order of texels it
//! depends on.
//!
//! A far building and what is beside it are averaged, as much as the
//! building is marked and as the pixel is a speck. What is much nearer, or
//! has no far building beside it, is left as drawn. The average neither
//! adds light nor loses any. A building of some pixels is no speck.

use std::io;

use compute::Pass;

const SIZE: usize = 16;

/// log2 of the distance of the land and the buildings, 4 km, and of a hill,
/// 256 m; and from where to where the average grows, and to how much.
const FAR: f64 = 12.0;
const NEAR: f64 = 8.0;
const GROWS: [f64; 2] = [10.0, 11.0];

/// The marked buildings: one alone, one below a near hill, one that covers
/// half of its pixel, and one where the average has grown by half.
const ALONE: (usize, usize) = (3, 3);
const BELOW: (usize, usize) = (8, 8);
const HILL: (usize, usize) = (8, 7);
const HALF: (usize, usize) = (12, 3);
const NEARER: (usize, usize) = (12, 12);
/// A building with four samples, which has no mark.
const PLAIN: (usize, usize) = (3, 11);
/// The south-west corner of a building three pixels across.
const WIDE: (usize, usize) = (6, 12);

const MAIN: &str = "
@group(0) @binding(0) var<storage, read> size_in: array<u32>;
@group(0) @binding(1) var<storage, read_write> out: array<f32>;
@group(1) @binding(3) var solid: texture_2d<f32>;
@group(1) @binding(4) var solid_distance: texture_2d<f32>;
@group(1) @binding(5) var gather: sampler;
struct Tone { others: array<vec4f, 4>, far: vec4f }
@group(1) @binding(8) var<uniform> tone: Tone;

@compute @workgroup_size(1)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2i(vec2u(id.x % size_in[0], id.x / size_in[0]));
    out[3u * id.x] = calmed(p);
    let average = averaged(p);
    out[3u * id.x + 1u] = average.g;
    out[3u * id.x + 2u] = average.a;
}
";

#[test]
fn far_buildings_are_averaged_and_nothing_else() -> io::Result<()> {
    let (_server, mut chrome) = compute::page("hybrid.wgsl")?;
    // The colour, with the mark as its alpha, and the distance.
    let mut solid = vec![[0.25, 0.25, 0.25, 0.0]; SIZE * SIZE];
    let mut distance = vec![[FAR, 0.0, 0.0, 1.0]; SIZE * SIZE];
    let index = |(x, y): (usize, usize)| y * SIZE + x;
    for (at, mark) in [(ALONE, -1.0), (BELOW, -1.0), (HALF, -0.5), (NEARER, -1.0), (PLAIN, 0.0)] {
        solid[index(at)] = [0.75, 0.75, 0.75, mark / 1024.0];
    }
    let wide = |x: usize, y: usize| (WIDE.0..WIDE.0 + 3).contains(&x) && (WIDE.1..WIDE.1 + 3).contains(&y);
    for y in 0..SIZE {
        for x in 0..SIZE {
            if wide(x, y) {
                solid[index((x, y))] = [0.75, 0.75, 0.75, 0.0];
            }
        }
    }
    distance[index(HILL)][0] = NEAR;
    distance[index(NEARER)][0] = (GROWS[0] + GROWS[1]) / 2.0;

    let shader = include_str!(concat!(env!("SHADERS"), "/hybrid.wgsl"));
    let part = |from: &str, to: &str| {
        let start = shader.find(from).unwrap_or_else(|| panic!("{from} in hybrid.wgsl"));
        let end = start + shader[start..].find(to).unwrap_or_else(|| panic!("{to} in hybrid.wgsl"));
        &shader[start..end]
    };
    let code = [part("fn distance_at(", "fn water_at("), part("const FAR_BESIDE", "fn smoothed("), MAIN].concat();
    // By day, late in twilight, and at night.
    for calm in [1.0, 0.25, 0.0] {
        let bindings = format!(
            "device => {{
                const texture = texels => {{
                    const made = device.createTexture({{size: [{SIZE}, {SIZE}], format: 'rgba16float', usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST}});
                    device.queue.writeTexture({{texture: made}}, new Float16Array(texels.flat()), {{bytesPerRow: {SIZE} * 8}}, [{SIZE}, {SIZE}]);
                    return made.createView();
                }};
                const uniform = device.createBuffer({{size: 80, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST}});
                device.queue.writeBuffer(uniform, 64, new Float32Array([{}, {}, {calm}, 0]));
                return [[], [
                    {{binding: 3, resource: texture({solid:?})}},
                    {{binding: 4, resource: texture({distance:?})}},
                    {{binding: 5, resource: device.createSampler()}},
                    {{binding: 8, resource: {{buffer: uniform}}}},
                ]];
            }}",
            GROWS[0], GROWS[1]
        );
        let pass = Pass { code: &code, input: &[SIZE as u32], output: 3 * SIZE * SIZE, workgroups: SIZE * SIZE, bindings: &bindings, gather: compute::FLOATS };
        let out = compute::run(&mut chrome, &pass)?;

        let beside = |(x, y): (usize, usize)| [(x, y), (x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
        for y in 0..SIZE {
            for x in 0..SIZE {
                let at = (x, y);
                let expected = match at {
                    HILL => 0.0,
                    _ if beside(ALONE).contains(&at) || beside(BELOW).contains(&at) => 1.0,
                    _ if beside(NEARER).contains(&at) => 0.5,
                    _ if beside(HALF).contains(&at) => 0.5,
                    _ => 0.0,
                };
                assert_eq!(out[3 * index(at)], expected * calm, "how much the pixel at {at:?} is averaged of {calm}");
            }
        }
        let light = solid.iter().map(|texel| texel[1]).sum::<f64>();
        let averaged = out.iter().skip(1).step_by(3).sum::<f64>();
        assert!((averaged - light).abs() < 1e-3 * light, "the average gives {averaged} of {light}");
        // The tent's middle and its neighbours.
        assert!((out[3 * index(ALONE) + 1] - (0.25 + 0.5 * 0.25)).abs() < 1e-3);
        assert!((out[3 * index((ALONE.0 + 1, ALONE.1)) + 1] - (0.25 + 0.5 * 0.125)).abs() < 1e-3);
        // A house alone is a speck; the ground beside it, and the wide
        // building's middle and side, are none. Its corner, with three
        // alike, is one in part.
        let speck = |at: (usize, usize)| out[3 * index(at) + 2];
        assert_eq!(speck(ALONE), 1.0);
        for at in [(ALONE.0 + 1, ALONE.1), (WIDE.0 + 1, WIDE.1 + 1), (WIDE.0 + 1, WIDE.1), (WIDE.0, WIDE.1 + 1)] {
            assert_eq!(speck(at), 0.0, "the pixel at {at:?} is no speck");
        }
        assert!((0.5..0.9).contains(&speck(WIDE)), "{}", speck(WIDE));
    }
    Ok(())
}
