// Compute multiple scattering for each altitude and sun angle (Hillaire 2020, section 5.5, Ψms).
// Sum single scattering over the sphere and apply the geometric series 1 / (1 - f_ms).
// The table has four tiles with four wavelengths each. Fill it after the transmittance table.
// Each of eight slices contains one row of directions. Store each sum in 32-bit floats and combine the slices in order.
// Each slice takes 160 steps per pixel. Keep `SLICES` consistent with `MULTIPLE_SCATTERING_SLICES` in render/src/gpu.rs.

// The directions: N by N evenly over the sphere, a slice a row of them.
const N = 8u;
const STEPS = 20u;

#if SLICES
struct Slice {
    @location(0) light: vec4f,
    @location(1) share: vec4f,
}

@fragment
fn fs(@builtin(position) at: vec4f) -> Slice {
    // The slice, a row of directions, and the texel of the table.
    let i = u32(at.y / MULTIPLE_SCATTERING_SIZE.y);
    let row = at.y - f32(i) * MULTIPLE_SCATTERING_SIZE.y;
    let tile = u32(at.x / MULTIPLE_SCATTERING_SIZE.x);
    let uv = vec2f(at.x - f32(tile) * MULTIPLE_SCATTERING_SIZE.x, row) / MULTIPLE_SCATTERING_SIZE;
    let mu_s = sun_from_coord(unit_from_texel(uv.x, MULTIPLE_SCATTERING_SIZE.x));
    let height = height_from_coord(unit_from_texel(uv.y, MULTIPLE_SCATTERING_SIZE.y));
    let r = R_TABLES + max(height, 1.0);
    let sin_s = sqrt(max(1.0 - mu_s * mu_s, 0.0));
    var light = vec4f(0.0);
    var fraction = vec4f(0.0);
    let mu = 1.0 - 2.0 * (f32(i) + 0.5) / f32(N);
    let sin_v = sqrt(max(1.0 - mu * mu, 0.0));
    for (var j = 0u; j < N; j++) {
        let phi = 2.0 * PI * (f32(j) + 0.5) / f32(N);
        let nu = sin_v * cos(phi) * sin_s + mu * mu_s;
        let sun = Light(mu_s, nu, 0.0);
        let path = through_air(r, mu, R_TABLES);
        let length = max(path.y - path.x, 0.0);
        var g = march(r, mu, length, R_TABLES, sun, sun, STEPS, true, false);
        var once = g.first[tile];
        // Light the ground sends back up.
        if to_ground(r, mu, R_TABLES) >= 0.0 {
            let mu_ground = (r * mu_s + length * nu) / R_TABLES;
            once += g.transmittance[tile] * light_through(0.0, mu_ground, 0.0)[tile] * max(mu_ground, 0.0)
                * atmosphere.misc.z / PI;
        }
        light += once;
        fraction += g.scattered[tile];
    }
    return Slice(light, fraction);
}
#else
// The slices' sums (render/src/gpu.rs, `Group::Slices`).
@group(1) @binding(0) var slice_light: texture_2d<f32>;
@group(1) @binding(1) var slice_share: texture_2d<f32>;

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let texel = vec2i(at.xy);
    var light = vec4f(0.0);
    var fraction = vec4f(0.0);
    for (var i = 0u; i < N; i++) {
        let at_slice = texel + vec2i(0, i32(i) * i32(MULTIPLE_SCATTERING_SIZE.y));
        light += textureLoad(slice_light, at_slice, 0);
        fraction += textureLoad(slice_share, at_slice, 0);
    }
    let count = f32(N * N);
    let second = light / count;
    let f_ms = fraction / count;
    return second / (1.0 - f_ms);
}
#endif
