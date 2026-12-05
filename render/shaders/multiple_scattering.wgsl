// The table of light scattered more than once, Hillaire's Ψms (2020,
// section 5.5): for each height and sun angle, the light scattered
// once towards a point from every direction, evenly, carried to any
// number of orders by the geometric series 1 / (1 - f_ms). Four tiles
// side by side, each four of the wavelengths. Filled once, after the
// transmittance.
//
// In slices (`SLICES`, render/src/gpu.rs `MULTIPLE_SCATTERING_SLICES`):
// each of the eight rows of directions over the sphere is a slice, its
// sums of the light and of the share scattered in 32-bit floats, the
// slices one under another; then the table sums them in the order they
// were made and finishes. A pixel marching all 64 directions at once,
// 1,280 steps, lost an iPhone's GPU device (2026-12-05); a slice is 160.
//
// Lines starting with # choose between variants; see render/src/shader.rs.

// The directions: N by N evenly over the sphere, a slice a row of them.
const N = 8u;
const STEPS = 20u;

// With `ms=small` in the page's address (`StartOptions::multiple_scattering`),
// a sixteenth of the directions and a fifth of the steps: for finding
// what a GPU cannot take; not the sky.
fn small() -> bool {
    return u32(atmosphere.misc.w + 0.5) / 4u == 1u;
}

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
    var n = N;
    var steps = STEPS;
    if small() {
        n = 2u;
        steps = 4u;
    }
    if i >= n {
        return Slice(light, fraction);
    }
    let mu = 1.0 - 2.0 * (f32(i) + 0.5) / f32(n);
    let sin_v = sqrt(max(1.0 - mu * mu, 0.0));
    for (var j = 0u; j < n; j++) {
        let phi = 2.0 * PI * (f32(j) + 0.5) / f32(n);
        let nu = sin_v * cos(phi) * sin_s + mu * mu_s;
        let sun = Light(mu_s, nu, 0.0);
        let path = through_air(r, mu, R_TABLES);
        let length = max(path.y - path.x, 0.0);
        var g = march(r, mu, length, R_TABLES, sun, sun, steps, true, false);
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
    var n = N;
    if small() {
        n = 2u;
    }
    let count = f32(n * n);
    let second = light / count;
    let f_ms = fraction / count;
    return second / (1.0 - f_ms);
}
#endif
