// Everything random a shader draws: the `noise` crate again, in WGSL.
//
// A random value is hash(world seed, stream, place, time), never a
// generator's next number: see `noise/src/lib.rs` and the README's
// "Randomness". This file stands alone; a draw that wants it lists
// `noise` among its sources (`Draw::sources` in render/src/gpu.rs).
//
// Up to a lattice point's hash everything here is whole-number
// arithmetic modulo 2^32, which every GPU does alike, and
// `//noise:wgsl_test` runs it on the GPU and holds it to the crate bit
// for bit. Only the interpolation is floating point; the test holds
// that to 1e-5 of the crate's f64.
//
// A place is a cell of the earth-fixed lattice, whole numbers that wrap
// at 32 bits, and a fraction of the way through it. A shader's positions
// are f32 and relative to a floating origin, so the renderer sends the
// origin's place, worked out in f64 (`noise::Point::new`), as a uniform,
// and `noise_at3` adds a fragment's offset to it. A time comes the same
// way, or as the keys, ages and weights of its two epochs
// (`noise::epochs`), worked out on the CPU.

// The streams' keys, from the table in noise/src/stream.rs:
// `noise::wgsl()` writes these lines and a test holds them to it.
const NOISE_CLOUD_COVER: u32 = 0xb1cd5d95u; // stream 1, version 1
const NOISE_CLOUD_SHAPE: u32 = 0x0dab11d5u; // stream 2, version 2
const NOISE_TURBULENCE: u32 = 0x60518486u; // stream 3, version 1
const NOISE_WAVE_PHASE: u32 = 0x70346509u; // stream 4, version 2
const NOISE_GROUND_DETAIL: u32 = 0xf8e6b316u; // stream 5, version 1
const NOISE_WEATHERING: u32 = 0x7a1d1b69u; // stream 6, version 1
const NOISE_LIGHT_PHASE: u32 = 0x8d7c1449u; // stream 7, version 1
const NOISE_BUILDING_LOOK: u32 = 0x09755851u; // stream 8, version 1
const NOISE_BUILDING_WINDOWS: u32 = 0x5bf30b2du; // stream 9, version 1
const NOISE_BUILDING_MATERIALS: u32 = 0x0564c531u; // stream 10, version 1
const NOISE_ENGINE_SOUND: u32 = 0x2904aa1eu; // stream 11, version 1
const NOISE_VEGETATION: u32 = 0x09fe5a27u; // stream 12, version 1
const NOISE_CONTAINER_STORAGE: u32 = 0x94fc4382u; // stream 13, version 1
const NOISE_HOUSE_FORM: u32 = 0x0ac74267u; // stream 14, version 1
const NOISE_TURBINE_PHASE: u32 = 0x4dfd2730u; // stream 15, version 1
const NOISE_LEARNER: u32 = 0x3f985b60u; // stream 16, version 1
const NOISE_INDUSTRIAL_SITE: u32 = 0xd46c6308u; // stream 17, version 1
const NOISE_TRAFFIC: u32 = 0xd4320d4eu; // stream 18, version 1
const NOISE_LIGHT_COLOUR: u32 = 0xe2b8c033u; // stream 19, version 1
const NOISE_COMBAT_FIELD: u32 = 0xdf99c716u; // stream 20, version 1
const NOISE_GUN_DISPERSION: u32 = 0x06a15cfeu; // stream 21, version 1
const NOISE_COMBAT_LOOK: u32 = 0x0b97cbb3u; // stream 22, version 1
const NOISE_GROUND_COVER: u32 = 0x7aa659e3u; // stream 23, version 1
const NOISE_GUN_RATE: u32 = 0x30171010u; // stream 24, version 1
const NOISE_PARKED_AIRCRAFT: u32 = 0x8d3e0c54u; // stream 25, version 1

// XXH32 (Yann Collet, "xxHash fast digest algorithm", version 0.2.0,
// https://github.com/Cyan4973/xxHash/blob/dev/doc/xxhash_spec.md) of
// one to four 32-bit words, as `noise::xxh32`.
const NOISE_PRIME_1: u32 = 0x9E3779B1u;
const NOISE_PRIME_2: u32 = 0x85EBCA77u;
const NOISE_PRIME_3: u32 = 0xC2B2AE3Du;
const NOISE_PRIME_4: u32 = 0x27D4EB2Fu;
const NOISE_PRIME_5: u32 = 0x165667B1u;

fn noise_rotl(x: vec4u, by: u32) -> vec4u {
    return (x << vec4u(by)) | (x >> vec4u(32u - by));
}

// One more word into the hash of an input shorter than 16 bytes.
fn noise_word(acc: vec4u, word: vec4u) -> vec4u {
    return noise_rotl(acc + word * NOISE_PRIME_3, 17u) * NOISE_PRIME_4;
}

// A lane of a 16-byte stripe into its accumulator.
fn noise_lane(acc: u32, lane: vec2u) -> vec2u {
    let sum = vec4u(acc + lane * NOISE_PRIME_2, 0u, 0u);
    return (noise_rotl(sum, 13u) * NOISE_PRIME_1).xy;
}

fn noise_avalanche(acc: vec4u) -> vec4u {
    var h = acc;
    h = (h ^ (h >> vec4u(15u))) * NOISE_PRIME_2;
    h = (h ^ (h >> vec4u(13u))) * NOISE_PRIME_3;
    return h ^ (h >> vec4u(16u));
}

fn noise_hash1(seed: u32, word: u32) -> u32 {
    return noise_avalanche(noise_word(vec4u(seed + NOISE_PRIME_5 + 4u), vec4u(word))).x;
}

fn noise_hash2(seed: u32, words: vec2u) -> u32 {
    let x = noise_word(vec4u(seed + NOISE_PRIME_5 + 8u), vec4u(words.x));
    return noise_avalanche(noise_word(x, vec4u(words.y))).x;
}

fn noise_hash3(seed: u32, words: vec3u) -> u32 {
    let x = noise_word(vec4u(seed + NOISE_PRIME_5 + 12u), vec4u(words.x));
    let y = noise_word(x, vec4u(words.y));
    return noise_avalanche(noise_word(y, vec4u(words.z))).x;
}

fn noise_hash4(seed: u32, words: vec4u) -> u32 {
    return noise_corners4(seed, words)[0].x;
}

// The key of the `octave`th term of a fractal sum: `Key::octave`.
fn noise_octave(key: u32, octave: u32) -> u32 {
    return noise_hash1(key, octave);
}

// The hashes of the corners of a cell. Corner i is a cell further along
// x where bit 0 of i is set, along y for bit 1, z for bit 2 and w for
// bit 3: four corners to a vector, in order. What corners share of the
// hash is worked out once.
fn noise_corners2(key: u32, cell: vec2u) -> vec4u {
    let x = noise_word(vec4u(key + NOISE_PRIME_5 + 8u), vec4u(cell.x, cell.x + 1u, cell.x, cell.x + 1u));
    return noise_avalanche(noise_word(x, vec4u(cell.y, cell.y, cell.y + 1u, cell.y + 1u)));
}

fn noise_corners3(key: u32, cell: vec3u) -> array<vec4u, 2> {
    let x = noise_word(vec4u(key + NOISE_PRIME_5 + 12u), vec4u(cell.x, cell.x + 1u, cell.x, cell.x + 1u));
    let xy = noise_word(x, vec4u(cell.y, cell.y, cell.y + 1u, cell.y + 1u));
    return array<vec4u, 2>(
        noise_avalanche(noise_word(xy, vec4u(cell.z))),
        noise_avalanche(noise_word(xy, vec4u(cell.z + 1u))),
    );
}

fn noise_corners4(key: u32, cell: vec4u) -> array<vec4u, 4> {
    // Four words are one stripe: each axis has an accumulator of its
    // own, and a corner's hash is of the sum of its four.
    let x = noise_rotl(vec4u(noise_lane(key + NOISE_PRIME_1 + NOISE_PRIME_2, vec2u(cell.x, cell.x + 1u)), 0u, 0u), 1u);
    let y = noise_rotl(vec4u(noise_lane(key + NOISE_PRIME_2, vec2u(cell.y, cell.y + 1u)), 0u, 0u), 7u);
    let z = noise_rotl(vec4u(noise_lane(key, vec2u(cell.z, cell.z + 1u)), 0u, 0u), 12u);
    let w = noise_rotl(vec4u(noise_lane(key - NOISE_PRIME_1, vec2u(cell.w, cell.w + 1u)), 0u, 0u), 18u);
    let xy = x.xyxy + y.xxyy + 16u;
    return array<vec4u, 4>(
        noise_avalanche(xy + z.x + w.x),
        noise_avalanche(xy + z.y + w.x),
        noise_avalanche(xy + z.x + w.y),
        noise_avalanche(xy + z.y + w.y),
    );
}

// A place: a cell and the fraction of the way through it, 0 to 1.
struct NoiseAt1 {
    cell: i32,
    frac: f32,
}

struct NoiseAt2 {
    cell: vec2i,
    frac: vec2f,
}

struct NoiseAt3 {
    cell: vec3i,
    frac: vec3f,
}

// The place `offset` cells from the place (cell, frac): `Point::offset`.
// Give it the floating origin's place from the renderer and a
// fragment's offset from the origin divided by the cell's size. The
// offset is as exact as an f32 can make it at its size, so detail finer
// than a ten-thousandth of the distance to the origin is lost; the
// cell's number is exact.
fn noise_at1(cell: i32, frac: f32, offset: f32) -> NoiseAt1 {
    let along = frac + offset;
    let whole = floor(along);
    return NoiseAt1(bitcast<i32>(bitcast<u32>(cell) + bitcast<u32>(i32(whole))), along - whole);
}

fn noise_at2(cell: vec2i, frac: vec2f, offset: vec2f) -> NoiseAt2 {
    let along = frac + offset;
    let whole = floor(along);
    return NoiseAt2(bitcast<vec2i>(bitcast<vec2u>(cell) + bitcast<vec2u>(vec2i(whole))), along - whole);
}

fn noise_at3(cell: vec3i, frac: vec3f, offset: vec3f) -> NoiseAt3 {
    let along = frac + offset;
    let whole = floor(along);
    return NoiseAt3(bitcast<vec3i>(bitcast<vec3u>(cell) + bitcast<vec3u>(vec3i(whole))), along - whole);
}

// Perlin's fade, 6t^5 - 15t^4 + 10t^3 ("Improving Noise", SIGGRAPH 2002).
fn noise_fade2(t: vec2f) -> vec2f {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

fn noise_fade3(t: vec3f) -> vec3f {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

fn noise_fade4(t: vec4f) -> vec4f {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

// Four corners' values, interpolated along x and y.
fn noise_mix(corners: vec4f, towards: vec2f) -> f32 {
    return mix(mix(corners.x, corners.y, towards.x), mix(corners.z, corners.w, towards.x), towards.y);
}

// A lattice point's value from its hash: the top 24 bits, which an f32
// holds exactly, from 0 up to but not 1.
fn noise_unit(hash: vec4u) -> vec4f {
    return vec4f(hash >> vec4u(8u)) / 16777216.0;
}

// Value noise, 0 to 1: `noise::value`.
fn noise_value2(key: u32, cell: vec2i, frac: vec2f) -> f32 {
    return noise_mix(noise_unit(noise_corners2(key, bitcast<vec2u>(cell))), noise_fade2(frac));
}

fn noise_value3(key: u32, cell: vec3i, frac: vec3f) -> f32 {
    let corners = noise_corners3(key, bitcast<vec3u>(cell));
    let towards = noise_fade3(frac);
    return mix(noise_mix(noise_unit(corners[0]), towards.xy), noise_mix(noise_unit(corners[1]), towards.xy), towards.z);
}

fn noise_value4(key: u32, cell: vec4i, frac: vec4f) -> f32 {
    let corners = noise_corners4(key, bitcast<vec4u>(cell));
    let towards = noise_fade4(frac);
    return mix(
        mix(noise_mix(noise_unit(corners[0]), towards.xy), noise_mix(noise_unit(corners[1]), towards.xy), towards.z),
        mix(noise_mix(noise_unit(corners[2]), towards.xy), noise_mix(noise_unit(corners[3]), towards.xy), towards.z),
        towards.w,
    );
}

// The slopes that four corners' gradients give, each along its own
// offset (x, y, z): Perlin's twelve gradients, chosen from sixteen by
// the top four bits of the hash as his reference implementation does.
// See `slope` in noise/src/field.rs.
fn noise_slope3(hash: vec4u, x: vec4f, y: vec4f, z: vec4f) -> vec4f {
    let h = hash >> vec4u(28u);
    let u = select(y, x, h < vec4u(8u));
    let v = select(select(z, x, (h == vec4u(12u)) | (h == vec4u(14u))), y, h < vec4u(4u));
    return select(u, -u, (h & vec4u(1u)) != vec4u(0u)) + select(v, -v, (h & vec4u(2u)) != vec4u(0u));
}

// On four axes: the thirty-two gradients with one axis zero and the
// others ±1, by the top five bits, divided by 1.5.
fn noise_slope4(hash: vec4u, x: vec4f, y: vec4f, z: vec4f, w: vec4f) -> vec4f {
    let h = hash >> vec4u(27u);
    let out = h >> vec4u(3u);
    let a = select(x, y, out == vec4u(0u));
    let b = select(y, z, out <= vec4u(1u));
    let c = select(w, z, out == vec4u(3u));
    return (select(a, -a, (h & vec4u(1u)) != vec4u(0u))
        + select(b, -b, (h & vec4u(2u)) != vec4u(0u))
        + select(c, -c, (h & vec4u(4u)) != vec4u(0u))) / 1.5;
}

// Gradient noise, about -1 to 1: `noise::gradient`.
fn noise_gradient2(key: u32, cell: vec2i, frac: vec2f) -> f32 {
    let x = frac.x - vec4f(0.0, 1.0, 0.0, 1.0);
    let y = frac.y - vec4f(0.0, 0.0, 1.0, 1.0);
    return noise_mix(noise_slope3(noise_corners2(key, bitcast<vec2u>(cell)), x, y, vec4f(0.0)), noise_fade2(frac));
}

fn noise_gradient3(key: u32, cell: vec3i, frac: vec3f) -> f32 {
    let corners = noise_corners3(key, bitcast<vec3u>(cell));
    let towards = noise_fade3(frac);
    let x = frac.x - vec4f(0.0, 1.0, 0.0, 1.0);
    let y = frac.y - vec4f(0.0, 0.0, 1.0, 1.0);
    return mix(
        noise_mix(noise_slope3(corners[0], x, y, vec4f(frac.z)), towards.xy),
        noise_mix(noise_slope3(corners[1], x, y, vec4f(frac.z - 1.0)), towards.xy),
        towards.z,
    );
}

fn noise_gradient4(key: u32, cell: vec4i, frac: vec4f) -> f32 {
    let corners = noise_corners4(key, bitcast<vec4u>(cell));
    let towards = noise_fade4(frac);
    let x = frac.x - vec4f(0.0, 1.0, 0.0, 1.0);
    let y = frac.y - vec4f(0.0, 0.0, 1.0, 1.0);
    let z = vec2f(frac.z, frac.z - 1.0);
    let w = vec2f(frac.w, frac.w - 1.0);
    return mix(
        mix(
            noise_mix(noise_slope4(corners[0], x, y, vec4f(z.x), vec4f(w.x)), towards.xy),
            noise_mix(noise_slope4(corners[1], x, y, vec4f(z.y), vec4f(w.x)), towards.xy),
            towards.z,
        ),
        mix(
            noise_mix(noise_slope4(corners[2], x, y, vec4f(z.x), vec4f(w.y)), towards.xy),
            noise_mix(noise_slope4(corners[3], x, y, vec4f(z.y), vec4f(w.y)), towards.xy),
            towards.z,
        ),
        towards.w,
    );
}

// Fractal sums, `noise::fractal`: `octaves` terms, each on a lattice
// twice as fine with a key of its own and `gain` times the amplitude,
// over the sum of the amplitudes. A finer lattice's cell is whole-number
// arithmetic on the first's, and its fraction exact. Up to 16 octaves.
fn noise_fractal_value2(key: u32, cell: vec2i, frac: vec2f, octaves: u32, gain: f32) -> f32 {
    var sum = 0.0;
    var total = 0.0;
    var amplitude = 1.0;
    for (var octave = 0u; octave < octaves; octave++) {
        let along = frac * f32(1u << octave);
        let finer = bitcast<vec2i>((bitcast<vec2u>(cell) << vec2u(octave)) + bitcast<vec2u>(vec2i(floor(along))));
        sum += amplitude * noise_value2(noise_octave(key, octave), finer, fract(along));
        total += amplitude;
        amplitude *= gain;
    }
    return sum / total;
}

fn noise_fractal_value3(key: u32, cell: vec3i, frac: vec3f, octaves: u32, gain: f32) -> f32 {
    var sum = 0.0;
    var total = 0.0;
    var amplitude = 1.0;
    for (var octave = 0u; octave < octaves; octave++) {
        let along = frac * f32(1u << octave);
        let finer = bitcast<vec3i>((bitcast<vec3u>(cell) << vec3u(octave)) + bitcast<vec3u>(vec3i(floor(along))));
        sum += amplitude * noise_value3(noise_octave(key, octave), finer, fract(along));
        total += amplitude;
        amplitude *= gain;
    }
    return sum / total;
}

fn noise_fractal_value4(key: u32, cell: vec4i, frac: vec4f, octaves: u32, gain: f32) -> f32 {
    var sum = 0.0;
    var total = 0.0;
    var amplitude = 1.0;
    for (var octave = 0u; octave < octaves; octave++) {
        let along = frac * f32(1u << octave);
        let finer = bitcast<vec4i>((bitcast<vec4u>(cell) << vec4u(octave)) + bitcast<vec4u>(vec4i(floor(along))));
        sum += amplitude * noise_value4(noise_octave(key, octave), finer, fract(along));
        total += amplitude;
        amplitude *= gain;
    }
    return sum / total;
}

fn noise_fractal_gradient2(key: u32, cell: vec2i, frac: vec2f, octaves: u32, gain: f32) -> f32 {
    var sum = 0.0;
    var total = 0.0;
    var amplitude = 1.0;
    for (var octave = 0u; octave < octaves; octave++) {
        let along = frac * f32(1u << octave);
        let finer = bitcast<vec2i>((bitcast<vec2u>(cell) << vec2u(octave)) + bitcast<vec2u>(vec2i(floor(along))));
        sum += amplitude * noise_gradient2(noise_octave(key, octave), finer, fract(along));
        total += amplitude;
        amplitude *= gain;
    }
    return sum / total;
}

fn noise_fractal_gradient3(key: u32, cell: vec3i, frac: vec3f, octaves: u32, gain: f32) -> f32 {
    var sum = 0.0;
    var total = 0.0;
    var amplitude = 1.0;
    for (var octave = 0u; octave < octaves; octave++) {
        let along = frac * f32(1u << octave);
        let finer = bitcast<vec3i>((bitcast<vec3u>(cell) << vec3u(octave)) + bitcast<vec3u>(vec3i(floor(along))));
        sum += amplitude * noise_gradient3(noise_octave(key, octave), finer, fract(along));
        total += amplitude;
        amplitude *= gain;
    }
    return sum / total;
}

fn noise_fractal_gradient4(key: u32, cell: vec4i, frac: vec4f, octaves: u32, gain: f32) -> f32 {
    var sum = 0.0;
    var total = 0.0;
    var amplitude = 1.0;
    for (var octave = 0u; octave < octaves; octave++) {
        let along = frac * f32(1u << octave);
        let finer = bitcast<vec4i>((bitcast<vec4u>(cell) << vec4u(octave)) + bitcast<vec4u>(vec4i(floor(along))));
        sum += amplitude * noise_gradient4(noise_octave(key, octave), finer, fract(along));
        total += amplitude;
        amplitude *= gain;
    }
    return sum / total;
}
