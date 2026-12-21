// The lights' glare beyond each light's own quad (render/src/glare.rs):
// the halvings of its pyramid, and the sum of the levels.
//
// Lines starting with # choose between variants; see render/src/shader.rs.
// GLARE_SUM is the sum, which has common.wgsl before it for the frame's
// uniform; the halvings stand alone.

#if GLARE_SUM
// The levels but the first, which no weight is given (`glare::weights`).
@group(1) @binding(1) var level1: texture_2d<f32>;
@group(1) @binding(2) var level2: texture_2d<f32>;
@group(1) @binding(3) var level3: texture_2d<f32>;
@group(1) @binding(4) var level4: texture_2d<f32>;
@group(1) @binding(5) var level5: texture_2d<f32>;
@group(1) @binding(6) var level6: texture_2d<f32>;
#else
// The level before.
@group(1) @binding(0) var source: texture_2d<f32>;
#endif
#if GLARE_FIRST
// The first level is in 16-bit floats, which filter: its halving reads
// two texels a fetch, clamped to its edges.
@group(1) @binding(1) var halving_sampler: sampler;
#endif

fn clamped(t: texture_2d<f32>, at: vec2i) -> vec4f {
    return textureLoad(t, clamp(at, vec2i(0), vec2i(textureDimensions(t)) - 1), 0);
}

// The weights of the four texels about a point of a cubic B-spline, `f`
// of the way from the second to the third: `glare::bspline_weights`.
fn bspline_weights(f: f32) -> vec4f {
    let f2 = f * f;
    let f3 = f2 * f;
    return vec4f((1.0 - f) * (1.0 - f) * (1.0 - f), 3.0 * f3 - 6.0 * f2 + 4.0, -3.0 * f3 + 3.0 * f2 + 3.0 * f + 1.0, f3) / 6.0;
}

// A level by the cubic B-spline through its texels at `c` texels, their
// centres at whole numbers plus a half: `glare::bspline`.
fn bspline(t: texture_2d<f32>, c: vec2f) -> vec4f {
    let u = c - 0.5;
    let i = vec2i(floor(u));
    let wx = bspline_weights(u.x - f32(i.x));
    let wy = bspline_weights(u.y - f32(i.y));
    var sum = vec4f(0.0);
    for (var b = 0; b < 4; b++) {
        var row = vec4f(0.0);
        for (var a = 0; a < 4; a++) {
            row += wx[a] * clamped(t, i + vec2i(a - 1, b - 1));
        }
        sum += wy[b] * row;
    }
    return sum;
}

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    return vec4f(corner, 0.0, 1.0);
}

#if GLARE_SUM
// What the splat was scaled by to keep in its 16-bit floats (lights.wgsl),
// which the levels keep: illuminance at the eye, not exposed. The sum
// takes it back and exposes it.
const GLARE_SPLAT_SCALE = 16.0;

// Each level read where this texel of the sum, which is over the picture
// alone at 2 pixels a texel, is in the first level's field (lights.wgsl,
// GLARE_FIELD), times its weight; held to what 16-bit floats hold.
@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let w = frame.glare_weights;
    let picture = frame.viewport.xy;
    let field = floor(picture * 3.0 / 4.0);
    let c = at.xy + 0.5 * (field - picture / 2.0);
    let sum = (w[0].y * bspline(level1, c / 2.0) + w[0].z * bspline(level2, c / 4.0) + w[0].w * bspline(level3, c / 8.0)
        + w[1].x * bspline(level4, c / 16.0) + w[1].y * bspline(level5, c / 32.0) + w[1].z * bspline(level6, c / 64.0)) * (frame.exposure.x / GLARE_SPLAT_SCALE);
    return min(sum, vec4f(60000.0));
}
#else
// The binomial of 8 a side, [1, 7, 21, 35, 35, 21, 7, 1] / 128, over
// the 8 by 8 texels of the level before about this texel's centre:
// `glare::HALVING`.
#if GLARE_FIRST
// The same weights, each pair of texels in one bilinear fetch at the
// point between them that their weights give: 1 and 7 at 7/8 of the
// way, 21 and 35 at 5/8, 35 and 21 at 3/8, 7 and 1 at 1/8. Those are
// eighths, which a filter's weights hold exactly. 16 fetches, not 64.
@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    var pairs = array<f32, 4>(8.0, 56.0, 56.0, 8.0);
    var offsets = array<f32, 4>(0.875, 0.625, 0.375, 0.125);
    let size = vec2f(textureDimensions(source));
    // The first texel's centre, as the loads below take them.
    let first = 2.0 * floor(at.xy) - 3.0 + 0.5;
    var sum = vec4f(0.0);
    for (var b = 0; b < 4; b++) {
        var row = vec4f(0.0);
        for (var a = 0; a < 4; a++) {
            let c = first + vec2f(f32(2 * a) + offsets[a], f32(2 * b) + offsets[b]);
            row += pairs[a] * textureSampleLevel(source, halving_sampler, c / size, 0.0);
        }
        sum += pairs[b] * row;
    }
    return sum / (128.0 * 128.0);
}
#else
@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    var weights = array<f32, 8>(1.0, 7.0, 21.0, 35.0, 35.0, 21.0, 7.0, 1.0);
    let first = 2 * vec2i(floor(at.xy)) - 3;
    var sum = vec4f(0.0);
    for (var b = 0; b < 8; b++) {
        var row = vec4f(0.0);
        for (var a = 0; a < 8; a++) {
            row += weights[a] * clamped(source, first + vec2i(a, b));
        }
        sum += weights[b] * row;
    }
    return sum / (128.0 * 128.0);
}
#endif
#endif
