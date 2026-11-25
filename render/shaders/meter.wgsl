// The light meter: the scene's average luminance, as the mean of its
// logarithm (the log-average of Reinhard et al., "Photographic Tone
// Reproduction for Digital Images", SIGGRAPH 2002) over a grid of
// points across the picture, written to a single pixel to be read back.
//
// Only the points between the 50th and the 95th percentile of
// luminance count, and none as darker than 8 stops below the 95th: as a
// camera's meter weighs the subject over a black background and over a
// few bright points. Space behind the earth's limb, or the moon in a
// night sky, would otherwise set the exposure.
// Stands alone, as tonemap.wgsl does, with the same bindings.

@group(0) @binding(0) var scene: texture_2d<f32>;

struct Tone {
    // x: the exposure the scene was stored with, `render::exposure`.
    exposure: vec4f,
}

@group(0) @binding(1) var<uniform> tone: Tone;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    return vec4f(corner, 0.0, 1.0);
}

// The range of log2 luminance, cd/m², that the pixel can hold: from
// starlight to the sun's disc.
const LOWEST = -24.0;
const RANGE = 48.0;

// The histogram's bins over the range, and the share of the points
// below the part that counts and above it.
const BINS = 64u;
const LOW = 0.5;
const HIGH = 0.95;

@fragment
fn fs() -> @location(0) vec4f {
    let size = vec2f(textureDimensions(scene));
    let columns = 48u;
    let rows = 27u;
    // How many points fall in each bin, and the sum of their logarithms.
    var count: array<f32, 64>;
    var sum: array<f32, 64>;
    let offset = log2(tone.exposure.x);
    for (var j = 0u; j < rows; j++) {
        for (var i = 0u; i < columns; i++) {
            let at = vec2i((vec2f(f32(i), f32(j)) + 0.5) / vec2f(f32(columns), f32(rows)) * size);
            let c = textureLoad(scene, at, 0).rgb;
            let y = dot(c, vec3f(0.2126, 0.7152, 0.0722));
            let l = clamp(log2(max(y, 1e-30)) - offset, LOWEST, LOWEST + RANGE - 1e-3);
            let bin = min(u32((l - LOWEST) / RANGE * f32(BINS)), BINS - 1u);
            count[bin] += 1.0;
            sum[bin] += l;
        }
    }
    // The mean over the points from LOW to HIGH, taking each bin's share
    // of them at its own mean.
    let total = f32(columns * rows);
    let start = LOW * total;
    let end = HIGH * total;
    // The 95th percentile, to the bin.
    var below = 0.0;
    var top = LOWEST;
    for (var b = 0u; b < BINS; b++) {
        if below < end && count[b] > 0.0 {
            top = sum[b] / count[b];
        }
        below += count[b];
    }
    below = 0.0;
    var weight = 0.0;
    var weighted = 0.0;
    for (var b = 0u; b < BINS; b++) {
        let n = count[b];
        let inside = max(min(below + n, end) - max(below, start), 0.0);
        if n > 0.0 {
            weighted += inside * max(sum[b] / n, top - 8.0);
        }
        weight += inside;
        below += n;
    }
    let mean = weighted / max(weight, 1.0);
    // In two bytes: the high one and what is left.
    let v = clamp((mean - LOWEST) / RANGE, 0.0, 1.0) * 255.0;
    let high = floor(v);
    return vec4f(high / 255.0, v - high, 0.0, 1.0);
}
