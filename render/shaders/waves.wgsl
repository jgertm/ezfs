// The waves drawn on water: render/src/waves.rs's `surface`, band by
// band, a pure function of the place on the noise lattice, the wind's
// axes and the time's motions in the uniform, read from the bands'
// tiles (render/src/waves/tiles.rs). water.wgsl draws them;
// //render:waves_wgsl_test holds them to the crate from two origins.
// Needs noise.wgsl before it, and PI.

// Mirrors `waves::Uniform` in render/src/waves.rs: the waves drawn for
// the weather's wind and the time.
struct Waves {
    // x: the wind, m/s, 0 for none drawn; y: the standard normal height
    // above which whitecaps' share of a Gaussian lies; z: the foam's
    // reflectance at 550 and 440 nm, w: at 680 nm.
    misc: vec4f,
    // For each of WAVE_ROWS ages of the sea and each band: its root slope
    // variance, Δ, and slope variances along and across the wind as
    // drawn; then its elevation variance as drawn.
    rows: array<vec4f, 176>,
    // The sea's whole elevation variance, the bands' and that outside
    // them, for each age.
    whole: array<vec4f, 2>,
    // For each band, its tile's axes from the wind's, over the tile's
    // size, cos α / L and sin α / L, 1/m; and a unit of its elevation
    // layer, m: `tiles::frames`.
    frames: array<vec4f, 11>,
    // For each band at the time: how far its tile has slid, in tiles,
    // and the cosine and sine of the phase it has turned by:
    // `tiles::motion`.
    motion: array<vec4f, 11>,
}

const WAVE_BANDS = 11u;
const WAVE_ROWS = 8u;
const WAVE_LONGEST = 512.0;
const WAVE_ORIGIN_CELL = 4096.0;
const WAVE_YOUNGEST = 5.0;
// The fetch beyond the map and the longest it counts, m.
const WAVE_FETCH_LIMIT = 2.0e6;
// tiles::SCALE and tiles::ZONE.
const WAVE_TILE_SCALE = 4.0;
const WAVE_ZONE = 0.0625;

@group(0) @binding(17) var<uniform> waves: Waves;
// The bands' tiles, three layers a band (`tiles`), read round and round.
@group(1) @binding(3) var wave_tiles: texture_2d_array<f32>;
@group(1) @binding(4) var wave_sampler: sampler;

// The region of band b's tile a place is in, and how far through it:
// `tiles::region_of`, a cell of the origin's lattice's octave
// b - WAVE_REGION_LAG (`tiles::region_octave`).
const WAVE_REGION_LAG = 0u;
fn wave_region(base: NoiseAt3, b: u32) -> NoiseAt3 {
    if b >= WAVE_REGION_LAG {
        let s = b - WAVE_REGION_LAG;
        let along = base.frac * f32(1u << s);
        let whole = floor(along);
        let cell = (bitcast<vec3u>(base.cell) << vec3u(s)) + bitcast<vec3u>(vec3i(whole));
        return NoiseAt3(bitcast<vec3i>(cell), along - whole);
    }
    let s = WAVE_REGION_LAG - b;
    let cell = base.cell >> vec3u(s);
    let within = bitcast<vec3i>(bitcast<vec3u>(base.cell) - (bitcast<vec3u>(cell) << vec3u(s)));
    return NoiseAt3(cell, (vec3f(within) + base.frac) / f32(1u << s));
}

// The sine and cosine of the angle a region's corner turns the tile it
// reads by, from its hash: `tiles::corner_turn`, within WAVE_TURN either
// way.
const WAVE_TURN = 0.2;
// tan WAVE_TURN.
const WAVE_TURN_TAN = 0.20271003550867248;
// The tangent of the angle: evenly within tan WAVE_TURN either way. No
// sine or cosine, which cost the M1 Pro 0.6 to 0.9 ms (2026-12-01); the
// cosine is 1 / sqrt(1 + t²), worked out where it is used, so that only
// the tangent is held through the corner's reads.
fn wave_turn(hash: u32) -> f32 {
    let r = (hash * 0x9E3779B9u) >> 8u;
    return (f32(r) / 16777216.0 * 2.0 - 1.0) * WAVE_TURN_TAN;
}

// tiles::zone: the weight of the region further along, none until the
// middle's zone and all after it.
fn wave_zone(frac: vec3f) -> vec3f {
    let t = clamp((frac - 0.5) / WAVE_ZONE + 0.5, vec3f(0.0), vec3f(1.0));
    return t * t * (3.0 - 2.0 * t);
}

// Band b of the waves at the place `base` on the origin's lattice (cells
// of WAVE_ORIGIN_CELL): the slope ∇η as a vector along `wu` and `wc`,
// the way the wind blows and across it, and in w the elevation, m. `band`
// is its row of the tables: its root slope variance and Δ.
fn wave_band(base: NoiseAt3, b: u32, wu: vec3f, wc: vec3f, band: vec4f) -> vec4f {
    let r = wave_band_read(base, b, wu, wc, band, true);
    return vec4f(r.x * wu + r.y * wc, r.z);
}

// The same, its slope along `wu` and `wc` in x and y and its elevation
// in z, the elevation read only if `heights`: 0 without, and a third
// fewer reads.
fn wave_band_read(base: NoiseAt3, b: u32, wu: vec3f, wc: vec3f, band: vec4f, heights: bool) -> vec4f {
    let region = wave_region(base, b);
    let size = WAVE_ORIGIN_CELL * exp2(f32(WAVE_REGION_LAG) - f32(b));
    let key = noise_octave(NOISE_WAVE_PHASE, WAVE_BANDS + b + 1u);
    let upper = wave_zone(region.frac);
    let frame = waves.frames[b];
    let motion = waves.motion[b];
    let spread = clamp(band.y, 0.0, 1.0);
    let even = sqrt(1.0 - spread);
    let aligned = sqrt(spread);
    let layer = 3u * b;
    var slope = vec2f(0.0);
    var height = 0.0;
    var squares = 0.0;
#if WAVES_ONE_CORNER
    // To time the regions' blending (`Tuning`): the nearest corner alone.
    for (var corner = 0u; corner < 1u; corner++) {
        let bits = vec3u(upper > vec3f(0.5));
        let weight = 1.0;
#else
    // The corners of nonzero weight, counted in order: on each axis
    // outside the zone the one region it is in, on each inside it both.
    // So the GPU's lanes, which run a loop together, all read their first
    // corner on the first trip, and a group of them makes as many trips
    // as its most blended lane needs, not one for every corner any of
    // them needs (on 2026-11-30 the eight trips skipped by weight cost
    // the open Pacific 6 ms of its waves' 14 on the M1 Pro).
    let zone = (upper > vec3f(0.0)) & (upper < vec3f(1.0));
    let fixed = vec3u(upper >= vec3f(1.0));
    let blended = u32(zone.x) + u32(zone.y) + u32(zone.z);
#if WATER_COUNTS
    wave_counts.y += f32((1u << blended) * (2u + u32(heights)));
#endif
    for (var corner = 0u; corner < (1u << blended); corner++) {
        var bits = fixed;
        var next = 0u;
        if zone.x {
            bits.x = corner & 1u;
            next = 1u;
        }
        if zone.y {
            bits.y = (corner >> next) & 1u;
            next += 1u;
        }
        if zone.z {
            bits.z = (corner >> next) & 1u;
        }
        let weights = mix(1.0 - upper, upper, vec3f(bits));
        let weight = weights.x * weights.y * weights.z;
#endif
        let hash = noise_hash3(key, bitcast<vec3u>(region.cell) + bits);
        // The place from the corner, m, in the wind's axes turned by the
        // corner's own angle (`tiles::corner_turn`), and in the tile's.
        let off = (region.frac - vec3f(bits)) * size;
        let turn = wave_turn(hash);
        let u0 = dot(off, wu);
        let c0 = dot(off, wc);
        let cosine = inverseSqrt(1.0 + turn * turn);
        let u = (u0 - turn * c0) * cosine;
        let c = (turn * u0 + c0) * cosine;
        let q = vec2f(frame.x * u - frame.y * c, frame.y * u + frame.x * c) + vec2f(f32(hash & 0xffffu), f32(hash >> 16u)) / 65536.0 + motion.xy;
#if WAVES_NO_READS
        // To time the tiles' reads (`Tuning`): a value from the place
        // instead.
        let e = vec4f(fract(q), fract(q.yx));
        let a = e.wzyx;
        let h = e.zwxy;
#else
        let e = textureSampleLevel(wave_tiles, wave_sampler, q, layer, 0.0);
        let a = textureSampleLevel(wave_tiles, wave_sampler, q, layer + 1u, 0.0);
        var h = vec4f(0.0);
        if heights {
            h = textureSampleLevel(wave_tiles, wave_sampler, q, layer + 2u, 0.0);
        }
#endif
        // Re(Z e^{-iψ}) of each.
        // The slope of the field turned is the tile's turned back.
        let s = even * vec2f(dot(e.xy, motion.zw), dot(e.zw, motion.zw)) + aligned * vec2f(dot(a.xy, motion.zw), dot(a.zw, motion.zw));
        slope += weight * inverseSqrt(1.0 + turn * turn) * vec2f(s.x + turn * s.y, s.y - turn * s.x);
        height += weight * (even * dot(h.xy, motion.zw) + aligned * dot(h.zw, motion.zw));
        squares += weight * weight;
    }
    let n = band.x * inverseSqrt(squares);
    return vec4f(slope * (n * WAVE_TILE_SCALE), height * n * frame.z, 0.0);
}
