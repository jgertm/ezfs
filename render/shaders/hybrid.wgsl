// The hybrid scene's two full-screen draws (`render::Tuning::hybrid`,
// render/src/gpu.rs): the scene's solid surfaces are drawn with one
// sample a pixel and what is thin with four, over them. Stands alone;
// common.wgsl is not prepended.
//
// Lines starting with # choose between variants; see render/src/shader.rs.

#if PRIME
// The solid surfaces' depth, a sample a pixel.
@group(1) @binding(0) var solid_depth: texture_depth_2d;
#endif
#if EDGES
// The solid surfaces as drawn with one sample a pixel, and their
// distance, log2 of m in `.r` (`distance_out`, common.wgsl).
@group(1) @binding(3) var solid: texture_2d<f32>;
@group(1) @binding(4) var solid_distance: texture_2d<f32>;
// Clamped to the edge, for gathers.
@group(1) @binding(5) var gather: sampler;
#if JUMPS
#else
// What a frame's tone buffer holds (composite.wgsl); here only the far
// buildings' (`calmed`, `render::gpu::far_calm`).
struct Tone {
    others: array<vec4f, 4>,
    far: vec4f,
}
@group(1) @binding(8) var<uniform> tone: Tone;
#endif
#if EDGE_MASK
// Where the edges are, worked out once (`render::Tuning::edge_mask`,
// `JUMPS` below): bit 0 between a pixel and the one to its right, bit 1
// between it and the one below.
@group(1) @binding(7) var edge_jumps: texture_2d<u32>;
#endif
#endif
#if COMPOSE
// The thin pass, its samples averaged: colour, exposed and compressed as
// `exposed` in common.wgsl stores it, and alpha how much of the pixel it
// covers; and its distance, metered light and own light, as
// `distance_out` writes them, alpha the same.
@group(1) @binding(1) var thin: texture_2d<f32>;
@group(1) @binding(2) var thin_distance: texture_2d<f32>;
#endif

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    return vec4f(corner, 0.0, 1.0);
}

#if EDGES
// The solid surfaces' edges (`Draw::Edges`). Drawn with one sample a
// pixel, an edge between two surfaces, a hill against the sky or
// against a farther hill, is a stair of whole pixels. Each pixel at one
// is mixed with its neighbour across it by how much of it lies on that
// side of the edge, the edge taken as a straight line through the
// stair's steps, as morphological anti-aliasing finds it (Reshetov,
// "Morphological antialiasing", HPG 2009): the line is found from where
// the edge's run ends and which way it turns there, not by blurring.
//
// An edge is where the distance jumps, a silhouette: the step in log2 of
// the distance between the two pixels more than EDGE_STEEPER times the
// slope on either side and more than EDGE_JUMP, so a ridge before a hill
// a few hundredths farther is one and a crease in the ground, where the
// slope changes but nothing jumps, is not; or where land meets water,
// which the solid pass writes in the colour's alpha (terrain.wgsl,
// `WET_ALPHA`): where it crosses a half between the two. So the
// inside of a surface, however steeply it recedes, the water's glitter,
// the roads and the paint, whose colours change but neither their
// distance nor their water, are left as drawn.

const EDGE_STEEPER = 3.0;
// A hundredth of the distance, in log2.
const EDGE_JUMP = 0.015;
// How far a run is followed each way, pixels: a shore or a ridge seen far
// off and nearly level makes steps tens of pixels long, and a run whose
// ends are not found is taken as straight, and not mixed.
const EDGE_SEARCH = 64;

fn distance_at(p: vec2i) -> f32 {
    let size = vec2i(textureDimensions(solid_distance));
    return textureLoad(solid_distance, clamp(p, vec2i(0), size - 1), 0).r;
}

fn water_at(p: vec2i) -> f32 {
    let size = vec2i(textureDimensions(solid));
    return clamp(textureLoad(solid, clamp(p, vec2i(0), size - 1), 0).a, 0.0, 1.0);
}

// Whether pixel p and the one `step` from it lie on either side of an
// edge.
#if EDGE_MASK
// Read from where `JUMPS` wrote it for the pair, the upper or left of the
// two: the same test of the same distances, either way round (its
// differences are taken whole, and its products and greatest are the
// same in either order). Where p, or the one beyond it, is off the
// picture along `step`, the clamped distances there are one and the same
// and there is none; across `step` the distances are the clamped
// pixel's, as the mask's are.
fn jump(p: vec2i, step: vec2i) -> bool {
    let size = vec2i(textureDimensions(edge_jumps));
    let q = p + step;
    let along_x = step.x != 0;
    let lim = select(size.y, size.x, along_x);
    let pa = select(p.y, p.x, along_x);
    let qa = select(q.y, q.x, along_x);
    if pa < 0 || pa >= lim || qa < 0 || qa >= lim {
        return false;
    }
    let at = clamp(min(p, q), vec2i(0), size - 1);
    return (textureLoad(edge_jumps, at, 0).r & select(2u, 1u, along_x)) != 0u;
}

// Whether there is an edge between p and each neighbour, down, up, right
// and left, from the mask.
fn jumps(p: vec2i) -> vec4<bool> {
    return vec4<bool>(jump(p, vec2i(0, 1)), jump(p, vec2i(0, -1)), jump(p, vec2i(1, 0)), jump(p, vec2i(-1, 0)));
}
#else
fn jump(p: vec2i, step: vec2i) -> bool {
    let a0 = distance_at(p - step);
    let a = distance_at(p);
    let b = distance_at(p + step);
    let b1 = distance_at(p + 2 * step);
    let across = abs(b - a);
    let silhouette = across > max(EDGE_JUMP, EDGE_STEEPER * max(abs(a - a0), abs(b1 - b)));
    // A shore where the water's share crosses a half between the two:
    // one edge however many pixels its blend spans.
    return silhouette || (water_at(p) - 0.5) * (water_at(p + step) - 0.5) < 0.0;
}

// The four texels of `t`'s channel `c` about the corner `corner`
// pixels from p, between pixels corner - 1 and corner on each axis: x
// at (-1, 0) from the corner, y at (0, 0), z at (0, -1), w at (-1, -1)
// (WGSL's `textureGather`).
fn gathered_distance(p: vec2i, corner: vec2i) -> vec4f {
    return textureGather(0, solid_distance, gather, vec2f(p + corner) / vec2f(textureDimensions(solid_distance)));
}

fn gathered_water(p: vec2i, corner: vec2i) -> vec4f {
    return clamp(textureGather(3, solid, gather, vec2f(p + corner) / vec2f(textureDimensions(solid))), vec4f(0.0), vec4f(1.0));
}

#endif

#if EDGE_MASK
#else
// Whether there is an edge between p and each neighbour, down, up, right
// and left (`jump` each way), from seven gathers rather than 24 loads:
// most pixels have none, and are done with this.
fn jumps(p: vec2i) -> vec4<bool> {
    let a = gathered_distance(p, vec2i(-1, 1));
    let b = gathered_distance(p, vec2i(1, 1));
    let c = gathered_distance(p, vec2i(2, 1));
    let e = gathered_distance(p, vec2i(1, -1));
    let f = gathered_distance(p, vec2i(1, 2));
    let g = gathered_water(p, vec2i(0, 0));
    let h = gathered_water(p, vec2i(1, 1));
    let here = b.w;
    // Distances along the row from -2 to 2, and along the column.
    let row = array<f32, 5>(a.w, a.z, here, b.z, c.z);
    let column = array<f32, 5>(e.w, e.x, here, b.x, f.x);
    let water_here = g.y;
    // Down (+y), up (-y), right (+x), left (-x).
    let sides = array<vec4f, 4>(
        vec4f(column[1], column[3], column[4], h.x),
        vec4f(column[3], column[1], column[0], g.z),
        vec4f(row[1], row[3], row[4], h.z),
        vec4f(row[3], row[1], row[0], g.x),
    );
    var out = vec4<bool>(false);
    for (var i = 0; i < 4; i++) {
        let s = sides[i];
        let across = abs(s.y - here);
        let silhouette = across > max(EDGE_JUMP, EDGE_STEEPER * max(abs(here - s.x), abs(s.z - s.y)));
        out[i] = silhouette || (water_here - 0.5) * (s.w - 0.5) < 0.0;
    }
    return out;
}
#endif

// Where the edge between p and p + n runs out going along `along`, in
// pixels from p to the seam it ends at, less a half; and which way it
// turns there: a half towards p's side, a half away, or straight on.
struct End {
    reach: f32,
    turn: f32,
}

fn end_of(p: vec2i, n: vec2i, along: vec2i) -> End {
    var k = 1;
    for (; k <= EDGE_SEARCH; k++) {
        if !jump(p + along * k, n) {
            break;
        }
    }
    let last = p + along * (k - 1);
    let near = jump(last, along);
    let far = jump(last + n, along);
    let turn = select(0.0, select(-0.5, 0.5, near), near != far);
    return End(f32(k) - 0.5, turn);
}

// How much of pixel p lies across the edge between it and p + n.
fn across(p: vec2i, n: vec2i) -> f32 {
    if !jump(p, n) {
        return 0.0;
    }
    let along = vec2i(n.y, n.x);
    let a = end_of(p, n, -along);
    let b = end_of(p, n, along);
    var h: f32;
    if a.turn != 0.0 && a.turn == b.turn {
        // Turning the same way at both ends: two lines, each from its end
        // to the run's middle; p is on the nearer one's.
        let half = 0.5 * (a.reach + b.reach);
        let near = min(a.reach, b.reach);
        h = a.turn * max(1.0 - near / half, 0.0);
    } else {
        h = mix(a.turn, b.turn, a.reach / (a.reach + b.reach));
    }
    return max(h, 0.0);
}

#if JUMPS
// Where the edges are (`render::Draw::EdgeJumps`, `Tuning::edge_mask`):
// `jump` to the right and below, once for each pair of pixels, for the
// edges' pass to read for every step of every run it follows.
@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) u32 {
    let p = vec2i(at.xy);
    return select(0u, 1u, jump(p, vec2i(1, 0))) | select(0u, 2u, jump(p, vec2i(0, 1)));
}
#else
// The far buildings, smaller than a pixel in part and drawn with one
// sample, sparkle as they pass from pixel to pixel: the edges' pass has
// no straight edge to find among them. `render::gpu::MARKS_FAR` writes
// how much of a pixel is theirs, as a small negative water share. A pixel
// with more water than that has no mark. By day each
// such pixel, and each beside one, is averaged with its neighbours by a
// tent two pixels wide each way, as much as it is a speck among them
// (`averaged`).
// The nearest are left as drawn, and the average grows with the distance
// (`far`), so that no building turns soft or sharp from one frame to the
// next as it passes from four samples to one.

// How much nearer than the far buildings beside it a pixel may be to be
// averaged with them, in log2 of the distance: half as far. A hill or a
// large building nearer than that keeps its edge.
const FAR_BESIDE = 1.0;
// The mark of a pixel that is theirs whole (`render::gpu::FAR_MARK`).
const FAR_MARK = 1.0 / 1024.0;
// Up to where two pixels are alike whole (`averaged`); and how many of the
// eight a speck has at the most, and what is no speck at the least. Chosen
// by the shimmer of a flight and the sharpness of a picture.
const ALIKE = 0.3;
const FEW = 2.0;
const ENOUGH = 5.0;

// How much of pixel p is averaged if it is a speck: the most that it and the four beside it
// ask for.
fn calmed(p: vec2i) -> f32 {
    // From which distance, log2 of m, to which it grows, and to how much.
    let far = tone.far;
    if far.z <= 0.0 {
        return 0.0;
    }
    let size = vec2f(textureDimensions(solid));
    // The four about the corner before p, and about the one after it.
    let before = textureGather(3, solid, gather, vec2f(p) / size);
    let after = textureGather(3, solid, gather, vec2f(p + 1) / size);
    let beside = vec4f(before.x, before.z, after.x, after.z);
    if min(before.y, min(min(beside.x, beside.y), min(beside.z, beside.w))) >= 0.0 {
        return 0.0;
    }
    let here = distance_at(p);
    let distances = vec4f(distance_at(p - vec2i(1, 0)), distance_at(p - vec2i(0, 1)), distance_at(p + vec2i(0, 1)), distance_at(p + vec2i(1, 0)));
    let own = clamp(-before.y / FAR_MARK, 0.0, 1.0) * smoothstep(far.x, far.y, here);
    let grown = clamp(-beside / FAR_MARK, vec4f(0.0), vec4f(1.0)) * smoothstep(vec4f(far.x), vec4f(far.y), distances);
    let theirs = select(grown, vec4f(0.0), distances > vec4f(here + FAR_BESIDE));
    return far.z * max(own, max(max(theirs.x, theirs.y), max(theirs.z, theirs.w)));
}

// The average about pixel p, and in alpha how much of a speck p is: 1 where
// few of the eight pixels about it are like it, 0 where enough are. Two
// are alike by how far apart their colours are over half the range of the
// nine. The side of a building some pixels wide has many alike along its
// edge and keeps it; a house of a pixel or two has not.
fn averaged(p: vec2i) -> vec4f {
    let last = vec2i(textureDimensions(solid)) - 1;
    let here = textureLoad(solid, p, 0).rgb;
    var apart: array<f32, 9>;
    var sum = vec3f(0.0);
    var least = here;
    var most = here;
    for (var i = 0; i < 9; i++) {
        let step = vec2i(i % 3, i / 3) - 1;
        let colour = textureLoad(solid, clamp(p + step, vec2i(0), last), 0).rgb;
        sum += f32((2 - abs(step.x)) * (2 - abs(step.y))) / 16.0 * colour;
        least = min(least, colour);
        most = max(most, colour);
        let d = abs(colour - here);
        apart[i] = max(d.r, max(d.g, d.b));
    }
    let range = most - least;
    let half = max(0.5 * max(range.r, max(range.g, range.b)), 1e-4);
    // Less itself.
    var alike = -1.0;
    for (var i = 0; i < 9; i++) {
        alike += 1.0 - smoothstep(ALIKE, 1.0, apart[i] / half);
    }
    return vec4f(sum, 1.0 - smoothstep(FEW, ENOUGH, alike));
}

// Pixel p with its edges smoothed.
fn smoothed(p: vec2i) -> vec4f {
    // The colour's alpha is the solid pass's water share; the scene's
    // is 1.
    let here = vec4f(textureLoad(solid, p, 0).rgb, 1.0);
    if !any(jumps(p)) {
        return here;
    }
    var sum = vec4f(0.0);
    var share = 0.0;
    for (var side = 0; side < 4; side++) {
        let n = array<vec2i, 4>(vec2i(0, 1), vec2i(0, -1), vec2i(1, 0), vec2i(-1, 0))[side];
        let w = across(p, n);
        if w > 0.0 {
            sum += w * vec4f(textureLoad(solid, p + n, 0).rgb, 1.0);
            share += w;
        }
    }
    if share <= 0.0 {
        return here;
    }
    let total = max(share, 1.0);
    return (sum + here * (total - share)) / total;
}

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let p = vec2i(at.xy);
#if EDGES_OFF
    return vec4f(textureLoad(solid, p, 0).rgb, 1.0);
#else
    let calm = calmed(p);
    let sharp = smoothed(p);
    if calm <= 0.0 {
        return sharp;
    }
    let average = averaged(p);
    return vec4f(mix(sharp.rgb, average.rgb, calm * average.a), 1.0);
#endif
}
#endif
#endif

#if PRIME
// The thin pass's depth, every sample, made the solid surfaces' there
// (`Draw::DepthPrime`): what is thin is hidden by the ground as it
// would be in one pass. A pixel's depth is the solid surface's at its
// middle; each sample's is carried from there along the surface's depth
// across the pixel, from whichever neighbour each way is on the same
// surface (the nearer in depth), so that the foot of a house on a
// slope is cut by the slope, not by a stair of whole pixels.

// Where the four samples of a pixel are, in pixels from its middle: the
// standard pattern, which WebGPU's four-sample count uses (D3D11's and
// Metal's; "Standard sample locations", D3D11_STANDARD_MULTISAMPLE_PATTERN).
const SAMPLE_AT = array<vec2f, 4>(vec2f(-2.0, -6.0) / 16.0, vec2f(6.0, -2.0) / 16.0, vec2f(-6.0, 2.0) / 16.0, vec2f(2.0, 6.0) / 16.0);

fn solid_at(p: vec2i) -> f32 {
    let size = vec2i(textureDimensions(solid_depth));
    return textureLoad(solid_depth, clamp(p, vec2i(0), size - 1), 0);
}

// The depth's change a pixel along `step`, from the neighbour that side
// or the other, whichever is nearer in depth to this pixel's.
fn slope(p: vec2i, step: vec2i, here: f32) -> f32 {
    let ahead = solid_at(p + step) - here;
    let behind = here - solid_at(p - step);
    return select(behind, ahead, abs(ahead) < abs(behind));
}

// The depth, and the pass's two colours, which the pipeline's write
// masks leave as they are. They are named because Safari (27.2, iOS)
// refuses a fragment stage whose only output is `frag_depth` where the
// pass has colour targets ("color target pixel format(0) for
// location(115) is incompatible with shader output data type of 3").
struct Primed {
    @location(0) color: vec4f,
    @location(1) distance: vec4f,
    @builtin(frag_depth) depth: f32,
}

@fragment
fn fs(@builtin(position) at: vec4f, @builtin(sample_index) sample: u32) -> Primed {
    let p = vec2i(at.xy);
    let here = solid_at(p);
    let offset = SAMPLE_AT[sample & 3u];
    let depth = clamp(here + slope(p, vec2i(1, 0), here) * offset.x + slope(p, vec2i(0, 1), here) * offset.y, 0.0, 1.0);
    return Primed(vec4f(0.0), vec4f(0.0), depth);
}
#endif

#if COMPOSE
struct Composed {
    @location(0) color: vec4f,
    @location(1) distance: vec4f,
}

// What is thin over the solid surfaces (`Draw::Compose`), its colour and
// distance multiplied by its cover already, as the resolve averages
// them: blended `OVER`, as the samples of an edge are mixed in one pass.
@fragment
fn fs(@builtin(position) at: vec4f) -> Composed {
    let p = vec2i(at.xy);
    return Composed(textureLoad(thin, p, 0), textureLoad(thin_distance, p, 0));
}
#endif

#if MASK
// The first draw of the depth-first hybrid scene's solid pass
// (`render::gpu::Draw::ThinMask`, `depth_first`): where the thin pass
// covers a pixel whole, and its four neighbours, which the edges' pass
// mixes it into, and the solid surface there is the terrain's, the
// solid pass leaves the pixel out. Its depth there is made nearest of
// all, and what the edges' pass reads of it, the distance and the
// water's share, written as the terrain's draws would have (`under`,
// from the "scene under" pass). The composition then lays the thin
// pass over the pixel whole, and over its neighbours too, so that the
// colour left out is never seen.
@group(1) @binding(1) var thin_cover: texture_2d<f32>;
@group(1) @binding(6) var under: texture_2d<f32>;

@vertex
fn vs_mask(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    // Reversed depth: 1 is the near plane, which nothing passes.
    return vec4f(corner, 1.0, 1.0);
}

fn covered(p: vec2i) -> bool {
    let size = vec2i(textureDimensions(thin_cover));
    return textureLoad(thin_cover, clamp(p, vec2i(0), size - 1), 0).a >= 1.0;
}

struct Masked {
    @location(0) color: vec4f,
    @location(1) distance: vec4f,
}

@fragment
fn fs(@builtin(position) at: vec4f) -> Masked {
    let p = vec2i(at.xy);
    let below = textureLoad(under, p, 0);
    let whole = below.b >= 1.0 && covered(p) && covered(p + vec2i(1, 0)) && covered(p - vec2i(1, 0)) && covered(p + vec2i(0, 1)) && covered(p - vec2i(0, 1));
    if !whole {
        discard;
    }
#if COUNT
    // Counted as the scene's draws are (`counted`, common.wgsl, which
    // this file does without): a fragment, and no loop.
    return Masked(vec4f(1.0, 0.0, 1.0, 0.0), vec4f(1.0, 0.0, 1.0, 0.0));
#else
    return Masked(vec4f(0.0, 0.0, 0.0, below.g), vec4f(below.r, 0.0, 0.0, 1.0));
#endif
}
#endif
