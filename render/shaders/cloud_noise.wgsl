// The table of the clouds' shapes, made once: a period of the `clouds`
// crate's periodic fractal, 128 texels to a side, as `field::texel`
// works it out. Drawn as 128 slices of 128 by 128, sixteen across and
// eight down, then copied slice by slice into the 3D table that
// clouds.wgsl reads (render/src/gpu.rs).
//
// Red: the base, value noise of 8, 16 and 32 cells to the period, each
// half as strong as the one before. Green: the detail, of 32 and 64.
// A corner of a cell is hashed by its place within the period, so the
// table wraps around.

const CLOUD_NOISE_SLICES_ACROSS = 16u;

// Periodic value noise of `cells` cells along the period at a texel:
// `field::periodic_value`.
fn periodic_value(key: u32, cells: u32, texel: vec3u) -> f32 {
    let size = 128u / cells;
    let cell = texel / size;
    let frac = vec3f(texel % size) / f32(size);
    let t = noise_fade3(frac);
    var sum = 0.0;
    for (var corner = 0u; corner < 8u; corner++) {
        let further = vec3u(corner & 1u, (corner >> 1u) & 1u, (corner >> 2u) & 1u);
        let words = (cell + further) % cells;
        let w = select(1.0 - t, t, further == vec3u(1u));
        sum += w.x * w.y * w.z * f32(noise_hash3(key, words) >> 8u) / 16777216.0;
    }
    return sum;
}

// What a texel of the table holds: `field::texel`.
fn cloud_noise_texel(texel: vec3u) -> vec2f {
    let base = (periodic_value(noise_octave(NOISE_CLOUD_SHAPE, 0u), 8u, texel)
        + 0.5 * periodic_value(noise_octave(NOISE_CLOUD_SHAPE, 1u), 16u, texel)
        + 0.25 * periodic_value(noise_octave(NOISE_CLOUD_SHAPE, 2u), 32u, texel)) / 1.75;
    let detail = (periodic_value(noise_octave(NOISE_CLOUD_SHAPE, 3u), 32u, texel)
        + 0.5 * periodic_value(noise_octave(NOISE_CLOUD_SHAPE, 4u), 64u, texel)) / 1.5;
    return vec2f(base, detail);
}

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let pixel = vec2u(at.xy);
    let tile = pixel / 128u;
    let texel = vec3u(pixel % 128u, tile.y * CLOUD_NOISE_SLICES_ACROSS + tile.x);
    return vec4f(cloud_noise_texel(texel), 0.0, 1.0);
}
