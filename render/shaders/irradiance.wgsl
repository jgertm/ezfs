// The sky's illuminance on level ground, Bruneton's irradiance table
// made from Hillaire's scattering: for each height and sun angle, the
// light the sky sends down, summed over the hemisphere above. Five
// tiles side by side: four of four wavelengths each, then the colour.
// Filled once, after the multiple scattering.
//
// In slices (`SLICES`, render/src/gpu.rs `IRRADIANCE_SLICES`): each of
// the eight rings of directions about the zenith is a slice, its sum in
// 32-bit floats, the slices one under another; then the table sums them
// in the order they were made. The colour is the colour of the sum,
// which is the sum of the slices' colours. A pixel marching all 128
// directions at once, 2,048 steps, lost an iPhone's GPU device
// (2026-12-05); a slice is 256.
//
// Lines starting with # choose between variants; see render/src/shader.rs.

const RINGS = 8u;

#if SLICES
@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    // The slice, a ring of directions, and the texel of the table.
    let i = u32(at.y / IRRADIANCE_SIZE.y);
    let row = at.y - f32(i) * IRRADIANCE_SIZE.y;
    let tile = u32(at.x / IRRADIANCE_SIZE.x);
    let uv = vec2f(at.x - f32(tile) * IRRADIANCE_SIZE.x, row) / IRRADIANCE_SIZE;
    let mu_s = sun_from_coord(unit_from_texel(uv.x, IRRADIANCE_SIZE.x));
    let height = height_from_coord(unit_from_texel(uv.y, IRRADIANCE_SIZE.y));
    let r = R_TABLES + max(height, 1.0);
    let sin_s = sqrt(max(1.0 - mu_s * mu_s, 0.0));
    // How it is worked out, for finding what an iPhone's GPU cannot take
    // (`StartOptions::irradiance`, `irradiance=` in the page's address):
    // 0 as it is; 1 the march isotropic, without the multiple
    // scattering table and the phase functions; 2 a sixteenth of the
    // directions and a quarter of the steps. Not 0 is not the sky.
    let mode = u32(atmosphere.misc.w + 0.5) % 4u;
    var rings = RINGS;
    var segments = 16u;
    var steps = 16u;
    if mode == 2u {
        rings = 2u;
        segments = 4u;
        steps = 4u;
    }
    if i >= rings {
        return vec4f(0.0);
    }
    let d_theta = 0.5 * PI / f32(rings);
    let d_phi = 2.0 * PI / f32(segments);
    var irradiance = spectrum(0.0);
    let theta = (f32(i) + 0.5) * d_theta;
    let mu = cos(theta);
    for (var j = 0u; j < segments; j++) {
        let phi = (f32(j) + 0.5) * d_phi;
        let nu = sin(theta) * cos(phi) * sin_s + mu * mu_s;
        let sun = Light(mu_s, nu, 0.0);
        let path = through_air(r, mu, R_TABLES);
        let g = march(r, mu, max(path.y - path.x, 0.0), R_TABLES, sun, sun, steps, mode == 1u, false);
        for (var k = 0u; k < GROUPS; k++) {
            irradiance[k] += g.first[k] * mu * sin(theta) * d_theta * d_phi;
        }
    }
    if tile == GROUPS {
        return vec4f(colour(irradiance), 0.0);
    }
    return irradiance[tile];
}
#else
// The slices' sums (render/src/gpu.rs, `Group::Slices`).
@group(1) @binding(2) var slices: texture_2d<f32>;

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let texel = vec2i(at.xy);
    var irradiance = vec4f(0.0);
    for (var i = 0u; i < RINGS; i++) {
        irradiance += textureLoad(slices, texel + vec2i(0, i32(i) * i32(IRRADIANCE_SIZE.y)), 0);
    }
    if u32(at.x / IRRADIANCE_SIZE.x) == GROUPS {
        return vec4f(irradiance.rgb, 1.0);
    }
    return irradiance;
}
#endif
