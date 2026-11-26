// The waves drawn on water: render/src/waves.rs's `surface`, band by
// band, a pure function of the place on the noise lattice, the wind's
// axes and the time's phases in the uniform. water.wgsl draws them;
// //render:waves_wgsl_test holds them to the crate from two origins.
// Needs noise.wgsl before it, and PI.

// Mirrors `waves::Uniform` in render/src/waves.rs: the waves drawn for
// the weather's wind and the time.
struct Waves {
    // x: the wind, m/s, 0 for none drawn; y: the standard normal height
    // above which whitecaps' share of a Gaussian lies; z: the foam's
    // reflectance at 550 and 440 nm, w: at 680 nm.
    misc: vec4f,
    // For each of WAVE_ROWS ages of the sea and each band: its
    // components' slope amplitude, Δ, and slope variances along and
    // across the wind; then its elevation variance as drawn.
    rows: array<vec4f, 176>,
    // The elevation variance outside the bands, for each age.
    outside: array<vec4f, 2>,
    // Each band's wavenumbers, rad/m, and the phase each has reached at
    // the time, turns.
    wavenumbers: array<vec4f, 22>,
    phases: array<vec4f, 22>,
    // The directions a component may take, cosine and sine from the way
    // the wind blows, two to a vector.
    directions: array<vec4f, 8>,
}

const WAVE_BANDS = 11u;
const WAVE_ROWS = 8u;
const WAVE_COMPONENTS = 4u;
const WAVE_DIRECTIONS = 16u;
const WAVE_WAVENUMBERS = 8u;
const WAVE_LONGEST = 512.0;
const WAVE_ORIGIN_CELL = 4096.0;
const WAVE_YOUNGEST = 5.0;
// The fetch beyond the map and the longest it counts, m.
const WAVE_FETCH_LIMIT = 2.0e6;

@group(0) @binding(17) var<uniform> waves: Waves;

// A component of the waves' uniform tables, by its number.
fn wave_scalar_k(i: u32) -> f32 {
    return waves.wavenumbers[i / 4u][i % 4u];
}

fn wave_scalar_phase(i: u32) -> f32 {
    return waves.phases[i / 4u][i % 4u];
}

// waves::mix: Wellons's lowbias32 of a corner's hash and a component.
fn wave_mix(hash: u32, component: u32) -> u32 {
    var x = hash + component * 0x9E3779B9u;
    x = (x ^ (x >> 16u)) * 0x7feb352du;
    x = (x ^ (x >> 15u)) * 0x846ca68bu;
    return x ^ (x >> 16u);
}

// Band b of the waves at the place `base` on the origin's lattice (cells
// of WAVE_ORIGIN_CELL): the slope ∇η as a vector along `wu` and `wc`,
// the way the wind blows and across it, and in w the elevation, m. `band`
// is its row of the tables: the components' slope amplitude and Δ.
fn wave_band(base: NoiseAt3, b: u32, wu: vec3f, wc: vec3f, band: vec4f) -> vec4f {
    // The band's lattice, the octave b + 1 of the origin's.
    let octave = b + 1u;
    let along = base.frac * f32(1u << octave);
    let whole = floor(along);
    let cell = (bitcast<vec3u>(base.cell) << vec3u(octave)) + bitcast<vec3u>(vec3i(whole));
    let frac = along - whole;
    let size = WAVE_ORIGIN_CELL / f32(1u << octave);
    let hashes = noise_corners3(noise_octave(NOISE_WAVE_PHASE, octave), cell);
    let fade = noise_fade3(frac);
    var slope = vec3f(0.0);
    var height = 0.0;
    var squares = 0.0;
    for (var corner = 0u; corner < 8u; corner++) {
        let bits = vec3f(vec3u(corner & 1u, (corner >> 1u) & 1u, corner >> 2u));
        let weights = mix(1.0 - fade, fade, bits);
        let weight = weights.x * weights.y * weights.z;
        let hash = hashes[corner / 4u][corner % 4u];
        let offset = (frac - bits) * size;
        for (var j = 0u; j < WAVE_COMPONENTS; j++) {
            let mixed = wave_mix(hash, j);
            let m = j * (WAVE_DIRECTIONS / WAVE_COMPONENTS) + (mixed & 3u);
            let n = b * WAVE_WAVENUMBERS + ((mixed >> 2u) & 7u);
            let phase = f32(mixed >> 8u) / 16777216.0;
            let cs = select(waves.directions[m / 2u].xy, waves.directions[m / 2u].zw, (m & 1u) == 1u);
            let k = wave_scalar_k(n);
            let dir = cs.x * wu + cs.y * wc;
            let amplitude = band.x * sqrt(max(1.0 + band.y * (cs.x * cs.x - cs.y * cs.y), 0.0));
            let theta = k * dot(offset, dir) + 2.0 * PI * (phase - wave_scalar_phase(n));
            slope -= weight * amplitude * sin(theta) * dir;
            height += weight * amplitude / k * cos(theta);
        }
        squares += weight * weight;
    }
    return vec4f(slope, height) * inverseSqrt(squares);
}
