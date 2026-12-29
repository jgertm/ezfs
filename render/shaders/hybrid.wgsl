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
// Where the edges are, worked out once for each pixel (`JUMPS` below),
// 255ths: `JUMP_RIGHT`, `JUMP_DOWN` and `MARKED`.
@group(1) @binding(7) var edge_jumps: texture_2d<f32>;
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

// The bits of `edge_jumps`: an edge between the pixel and the one to its
// right, and the one below; and whether it or one of the four beside it is
// a far building's (`calmed`).
const JUMP_RIGHT = 1u;
const JUMP_DOWN = 2u;
const MARKED = 4u;

fn distance_at(p: vec2i) -> f32 {
    let size = vec2i(textureDimensions(solid_distance));
    return textureLoad(solid_distance, clamp(p, vec2i(0), size - 1), 0).r;
}

#if JUMPS
// Whether an edge lies between two pixels side by side, by the distances
// of the one before them, of the two and of the one after, and by the two
// pixels' share of water.
fn jump(distances: vec4f, water: vec2f) -> bool {
    let across = abs(distances.z - distances.y);
    let silhouette = across > max(EDGE_JUMP, EDGE_STEEPER * max(abs(distances.y - distances.x), abs(distances.w - distances.z)));
    // A shore where the water's share crosses a half between the two:
    // one edge however many pixels its blend spans.
    let shares = clamp(water, vec2f(0.0), vec2f(1.0)) - 0.5;
    return silhouette || shares.x * shares.y < 0.0;
}

// Where the edges are (`render::Draw::EdgeJumps`): to the right and below,
// once for each pair of pixels, for the edges' pass to read for every step
// of every run it follows. A gather has the four texels about a corner:
// x at (-1, 0) from it, y at (0, 0), z at (0, -1), w at (-1, -1).
@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let p = vec2i(at.xy);
    let size = vec2f(textureDimensions(solid));
    let near = textureGather(0, solid_distance, gather, vec2f(p + 1) / size);
    let row = vec4f(distance_at(p - vec2i(1, 0)), near.w, near.z, distance_at(p + vec2i(2, 0)));
    let column = vec4f(distance_at(p - vec2i(0, 1)), near.w, near.x, distance_at(p + vec2i(0, 2)));
    let before = textureGather(3, solid, gather, vec2f(p) / size);
    let after = textureGather(3, solid, gather, vec2f(p + 1) / size);
    var bits = select(0u, JUMP_RIGHT, jump(row, after.wz)) | select(0u, JUMP_DOWN, jump(column, after.wx));
    if min(before.y, min(min(before.x, before.z), min(after.x, after.z))) < 0.0 {
        bits |= MARKED;
    }
    return vec4f(f32(bits) / 255.0, 0.0, 0.0, 1.0);
}
#else
// The bits about the corner `corner`, in the order of a gather.
fn jumps_about(corner: vec2i) -> vec4u {
    return vec4u(textureGather(0, edge_jumps, gather, vec2f(corner) / vec2f(textureDimensions(edge_jumps))) * 255.0 + 0.5);
}

// Where the edge between p and p + n runs out going one way along it, in
// pixels from p to the seam it ends at, less a half; and which way it
// turns there: a half towards p's side, a half away, or straight on.
struct End {
    reach: f32,
    turn: f32,
}

// A run that goes on to the picture's border, or beyond the search.
const ENDLESS = End(f32(EDGE_SEARCH) + 0.5, 0.0);

// How much of pixel p lies across the edge between it and the neighbour,
// from the run's two ends.
fn across(a: End, b: End) -> f32 {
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

// The first of `sides`' bits from `least` on, or 4.
fn next_side(sides: u32, least: u32) -> u32 {
    return min(firstTrailingBit((sides | 16u) & (~0u << least)), 4u);
}

// Pixel p, `here` in the solid surfaces, with its edges on `sides` (bits:
// down, up, right, left) smoothed.
//
// One loop for all sides and both ways along each, not a loop in a loop: the
// GPU takes as many turns as the pixel with the most in a group of them,
// and the longest runs of its pixels thus overlap. A turn reads two steps
// of the run, on both sides of the edge.
fn smoothed(p: vec2i, here: vec3f, sides: u32) -> vec3f {
    let size = vec2i(textureDimensions(edge_jumps));
    var sum = vec4f(0.0);
    var share = 0.0;
    var side = next_side(sides, 0u);
    // The way the run is followed: first against `s` below, then with it.
    var second = false;
    var turn = 0;
    // The bits either side of the edge a step before.
    var last = vec2u(0u);
    var first_end = ENDLESS;
    loop {
        // The run lies along x where the neighbour is above or below.
        let level = side < 2u;
        // The neighbour's way, and the way that is followed.
        let s = select(1, -1, (side & 1u) != 0u);
        let d = select(-s, s, second);
        let at = select(p.yx, p.xy, level);
        let end = select(size.y, size.x, level);
        // The two steps are at `high - 1` and `high`, along the run.
        let high = select(at.x - 1 - 2 * turn, at.x + 1 + 2 * turn, d > 0);
        let corner = vec2i(high, at.y + max(s, 0));
        let bits = jumps_about(select(corner.yx, corner, level));
        // On both sides of the edge, the lesser coordinate first.
        let below = select(bits.wz, bits.wx, level);
        let above = select(bits.xy, bits.zy, level);
        let run = select(JUMP_RIGHT, JUMP_DOWN, level);
        // The steps in the order they are taken: how far from p, where, the
        // bits there, and the bits of the pair that the run would turn in.
        let ahead = d > 0;
        let near_k = select(2 * turn + 1, 2 * turn, ahead);
        let near_bits = select(above, below, ahead);
        let near_turn = select(above, last, ahead);
        let far_bits = select(below, above, ahead);
        let near_at = at.x + d * near_k;
        let far_at = near_at + d;
        var found = ENDLESS;
        var pair = vec2u(0u);
        var done = true;
        if near_at < 0 || near_at >= end {
        } else if near_k > 0 && ((near_bits.x & run) == 0u || near_k > EDGE_SEARCH) {
            found.reach = f32(near_k) - 0.5;
            pair = near_turn;
        } else if far_at < 0 || far_at >= end {
        } else if (far_bits.x & run) == 0u || near_k + 1 > EDGE_SEARCH {
            found.reach = f32(near_k) + 0.5;
            pair = below;
        } else {
            done = false;
        }
        last = above;
        turn += 1;
        if !done {
            continue;
        }
        let turns = (pair & vec2u(run ^ (JUMP_RIGHT | JUMP_DOWN))) != vec2u(0u);
        if turns.x != turns.y {
            found.turn = select(-0.5, 0.5, select(turns.y, turns.x, s > 0));
        }
        turn = 0;
        if !second {
            first_end = found;
            second = true;
            continue;
        }
        second = false;
        let w = across(first_end, found);
        if w > 0.0 {
            let n = select(vec2i(s, 0), vec2i(0, s), level);
            sum += w * vec4f(textureLoad(solid, p + n, 0).rgb, 1.0);
            share += w;
        }
        side = next_side(sides, side + 1u);
        if side > 3u {
            break;
        }
    }
    if share <= 0.0 {
        return here;
    }
    let total = max(share, 1.0);
    return ((sum + vec4f(here, 1.0) * (total - share)) / total).rgb;
}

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

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let p = vec2i(at.xy);
#if EDGES_OFF
    return vec4f(textureLoad(solid, p, 0).rgb, 1.0);
#else
    let here = textureLoad(solid, p, 0).rgb;
    let bits = jumps_about(p);
    // Nothing is above the first row, nor left of the first column.
    let sides = select(0u, 1u, (bits.y & JUMP_DOWN) != 0u)
        | select(0u, 2u, p.y > 0 && (bits.z & JUMP_DOWN) != 0u)
        | select(0u, 4u, (bits.y & JUMP_RIGHT) != 0u)
        | select(0u, 8u, p.x > 0 && (bits.x & JUMP_RIGHT) != 0u);
    var sharp = here;
    if sides != 0u {
        sharp = smoothed(p, here, sides);
    }
    var calm = 0.0;
    if (bits.y & MARKED) != 0u {
        calm = calmed(p);
    }
    if calm <= 0.0 {
        return vec4f(sharp, 1.0);
    }
    let average = averaged(p);
    return vec4f(mix(sharp, average.rgb, calm * average.a), 1.0);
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
    let color = textureLoad(thin, p, 0);
    let distance = textureLoad(thin_distance, p, 0);
    // Where nothing is thin, the blend would leave what is there as it is.
    if all(color == vec4f(0.0)) && all(distance == vec4f(0.0)) {
        discard;
    }
    return Composed(color, distance);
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
