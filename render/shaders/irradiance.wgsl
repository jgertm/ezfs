// Compute sky illuminance on level ground for each height and sun angle. Use Bruneton’s irradiance table with Hillaire’s scattering.
// Four tiles each store four wavelengths. The fifth tile stores the colour of their sum. Fill the table after multiple scattering.
// Sum light over the upper hemisphere in eight rings. Store each ring as a slice of 32-bit floats.
// Combine the slices in order. Each slice takes 256 steps per pixel.
// Keep `SLICES` consistent with `IRRADIANCE_SLICES` in render/src/gpu.rs.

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
    let segments = 16u;
    let d_theta = 0.5 * PI / f32(RINGS);
    let d_phi = 2.0 * PI / f32(segments);
    var irradiance = spectrum(0.0);
    let theta = (f32(i) + 0.5) * d_theta;
    let mu = cos(theta);
    for (var j = 0u; j < segments; j++) {
        let phi = (f32(j) + 0.5) * d_phi;
        let nu = sin(theta) * cos(phi) * sin_s + mu * mu_s;
        let sun = Light(mu_s, nu, 0.0);
        let path = through_air(r, mu, R_TABLES);
        let g = march(r, mu, max(path.y - path.x, 0.0), R_TABLES, sun, sun, 16u, false, false);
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
