// Roads and railways, drawn on the ground by the ground's own shader.
//
// A road is a line with a width (the `road` crate). For each fragment of
// terrain this works out how much of the pixel the roads near it cover,
// and what is there: the road's material (materials.wgsl) and the paint
// its class and jurisdiction put on it (`road::rules`). So a road lies
// on whatever ground is drawn, at any level of detail, and an edge is
// the share of the pixel it covers: a road thinner than a pixel is as
// much fainter, neither thicker nor gone.
//
// The table bound here is one tile of roads, laid out by
// `road::grid`, which documents every word; its twin there, `sample`,
// is held to the same lines in tests.

// What a style paints: `road::rules::Paint`.
struct RoadStyle {
    // Half a line's width, a broken line's stripe and cycle, and from
    // the middle of a double line to the middle of each of its two, m.
    line: vec4f,
    // Whether there is a centre line, edge lines, lane lines; and
    // whether the lines are rails. 0 or 1 each.
    kind: vec4f,
}

struct RoadStyles {
    styles: array<RoadStyle, 8>,
}

@group(1) @binding(1) var<storage, read> road_table: array<u32>;
@group(1) @binding(2) var<uniform> road_styles: RoadStyles;

// `road::grid`: units along a tile's side, cells along the far field's
// finest grid, and words to a segment.
const ROAD_SIDE = 256.0;
const ROAD_FAR = 64u;
const ROAD_SEGMENT = 8u;

// The reflectance of white and yellow traffic paint, as landmarks have
// them (`render::landmark`), and of a rail's worn head: steel polished
// by wheels, about 0.5 (chosen).
const ROAD_WHITE = vec3f(0.6, 0.6, 0.6);
const ROAD_YELLOW = vec3f(0.55, 0.38, 0.03);
const ROAD_RAIL = vec3f(0.5, 0.48, 0.45);

// What the roads make of a fragment.
struct Road {
    // How much of the pixel is road, 0 to 1.
    cover: f32,
    // What is there.
    surface: Surface,
}

fn road_float(at: u32) -> f32 {
    return bitcast<f32>(road_table[at]);
}

// How much of a class first held `above` levels over this tile's is
// left where a pixel is `pixel` metres: it is gone where a tile of the
// level above its first may be drawn instead, which is where a pixel
// is half that level's sample spacing (`road::rules`).
fn road_fade(above: f32, pixel: f32, spacing: f32) -> f32 {
    let first = spacing * exp2(above);
    return 1.0 - smoothstep(0.25 * first, 0.5 * first, pixel);
}

// The far field at one level, between its cells: for each of the four
// groups of fading, the share of ground that is dark pavement, and in
// the second, light.
fn road_far_level(q: vec2f, level: u32) -> array<vec4f, 2> {
    let side = ROAD_FAR >> level;
    // Cells before this level: 64² + 32² + ... down to twice its side.
    let before = (ROAD_FAR * ROAD_FAR * 4u - side * side * 4u) / 3u;
    let at = clamp(q / ROAD_SIDE * f32(side) - 0.5, vec2f(0.0), vec2f(f32(side) - 1.0));
    let low = vec2u(floor(at));
    let high = min(low + 1u, vec2u(side - 1u));
    let f = at - floor(at);
    let base = road_table[4] + 2u * before;
    var out: array<vec4f, 2>;
    for (var half = 0u; half < 2u; half++) {
        let sw = unpack4x8unorm(road_table[base + 2u * (low.y * side + low.x) + half]);
        let se = unpack4x8unorm(road_table[base + 2u * (low.y * side + high.x) + half]);
        let nw = unpack4x8unorm(road_table[base + 2u * (high.y * side + low.x) + half]);
        let ne = unpack4x8unorm(road_table[base + 2u * (high.y * side + high.x) + half]);
        out[half] = mix(mix(sw, se, f.x), mix(nw, ne, f.x), f.y);
    }
    return out;
}

// The paint at a point of a road: its reflectance in rgb and how much
// of the pixel it covers in a. `across` is metres right of the road's
// middle, `along` metres along its way, `footprint` the pixel's size
// along and across.
fn road_paint(attributes: u32, half_width: f32, across: f32, along: f32, footprint: vec2f) -> vec4f {
    let style = road_styles.styles[(attributes >> 9u) & 7u];
    let lanes = f32((attributes >> 4u) & 15u);
    if lanes < 1.0 || style.line.x <= 0.0 {
        return vec4f(0.0);
    }
    let one_way = ((attributes >> 8u) & 1u) == 1u;
    let left = f32((attributes >> 20u) & 63u) * 0.2;
    let right = f32((attributes >> 26u) & 63u) * 0.2;
    // The travelled way, between the shoulders, in lanes of one width;
    // the line nearest this point is number `k` from the left.
    let lane = (2.0 * half_width - left - right) / lanes;
    let u = across + half_width - left;
    let k = clamp(round(u / lane), 0.0, lanes);
    let from_line = u - k * lane;
    let half = style.line.x;
    let double = style.line.w;
    let single = material_cover(from_line, -half, half, footprint.y);
    let stripes = material_cover_repeating(along, style.line.y, style.line.z, footprint.x);

    if k == 0.0 || k == lanes {
        // An edge: white, and yellow on the left of a one-way roadway.
        if style.kind.w > 0.5 {
            return vec4f(ROAD_RAIL, single);
        }
        if k == 0.0 && one_way {
            return vec4f(ROAD_YELLOW, single * style.kind.y);
        }
        return vec4f(ROAD_WHITE, single * style.kind.y);
    }
    if !one_way {
        let middle = 0.5 * lanes;
        let pair_low = material_cover(from_line, -double - half, -double + half, footprint.y);
        let pair_high = material_cover(from_line, double - half, double + half, footprint.y);
        if k == middle {
            // The centre: a double solid line.
            return vec4f(ROAD_YELLOW, (pair_low + pair_high) * style.kind.x);
        }
        if lanes >= 3.0 && abs(k - middle) == 0.5 {
            // Either side of a two-way left-turn lane: solid outside,
            // broken towards the lane.
            let inner_is_high = k < middle;
            let solid = select(pair_high, pair_low, inner_is_high);
            let broken = select(pair_low, pair_high, inner_is_high) * stripes;
            return vec4f(ROAD_YELLOW, (solid + broken) * style.kind.x);
        }
    }
    // Between lanes going the same way: a broken white line.
    return vec4f(ROAD_WHITE, single * stripes * style.kind.z);
}

// The roads at a fragment. `q` is where it is in the table's tile, east
// and north, 0 to 256, and `dqdx`, `dqdy` how that changes from pixel
// to pixel; `metres` is the length of a unit east and north, m; `at`
// the fragment's place on the lattice of noise, for the materials.
fn roads(q: vec2f, dqdx: vec2f, dqdy: vec2f, metres: vec2f, at: NoiseAt3) -> Road {
    var out = Road(0.0, Surface(vec3f(0.0), 0.0, 0.85, 0.04));
    let cells = road_table[0];
    if cells == 0u {
        return out;
    }
    let spacing = metres.y;
    let dx = dqdx * metres;
    let dy = dqdy * metres;
    // A pixel's size on the ground: the square root of its area, and
    // its longer side.
    let pixel = sqrt(abs(dx.x * dy.y - dx.y * dy.x)) + 1e-6;
    let longest = max(length(dx), length(dy));
    // Segments are listed for pixels up to four samples across
    // (`road::grid::REACH`); from 1.4 samples on the longer side the
    // far field takes over, and has it all by 2.8.
    let far = smoothstep(1.4 * spacing, 2.8 * spacing, longest);

    var near_cover = 0.0;
    var near_surface = out.surface;
    let inside = all(q >= vec2f(0.0)) && all(q < vec2f(ROAD_SIDE));
    if far < 1.0 && inside {
        let cell = vec2u(q / ROAD_SIDE * f32(cells));
        let entry = road_table[road_table[1] + cell.y * cells + cell.x];
        let first = road_table[2] + (entry >> 8u);
        let count = entry & 255u;
        // The segment on top, and how much of the pixel segments of
        // other chains cover.
        var best = 0u;
        var best_score = 0.0;
        var best_cover = 0.0;
        var best_chain = 0u;
        var others = 0.0;
        for (var n = 0u; n < count; n++) {
            let s = road_table[3] + road_table[first + n] * ROAD_SEGMENT;
            let a = vec2f(road_float(s), road_float(s + 1u));
            let b = vec2f(road_float(s + 2u), road_float(s + 3u));
            let d = (q - a) * metres;
            let e = (b - a) * metres;
            let t = clamp(dot(d, e) / dot(e, e), 0.0, 1.0);
            let off = d - e * t;
            let distance = length(off);
            let half_width = road_float(s + 4u);
            // Across the road: from the segment to the fragment, or
            // square to the segment where the fragment is on it.
            var normal = vec2f(-e.y, e.x) * inverseSqrt(dot(e, e));
            if distance > 1e-3 {
                normal = off / distance;
            }
            let footprint = abs(dot(dx, normal)) + abs(dot(dy, normal));
            let attributes = road_table[s + 6u];
            let cover = material_cover(distance, -half_width, half_width, footprint)
                * road_fade(f32((attributes >> 12u) & 15u), pixel, spacing);
            if cover <= 0.0 {
                continue;
            }
            // What covers half the pixel or more is on top by its
            // rank; under that, by how much it covers.
            let rank = f32((attributes >> 16u) & 15u);
            let score = select(cover, 1.0 + rank + cover, cover >= 0.5);
            let chain = road_table[s + 7u];
            if score > best_score {
                if chain != best_chain {
                    others = max(others, best_cover);
                }
                best = s;
                best_score = score;
                best_cover = cover;
                best_chain = chain;
            } else if chain != best_chain {
                others = max(others, cover);
            }
            near_cover = max(near_cover, cover);
        }
        if near_cover > 0.0 {
            // The one on top again, for its paint and its material.
            let a = vec2f(road_float(best), road_float(best + 1u));
            let b = vec2f(road_float(best + 2u), road_float(best + 3u));
            let d = (q - a) * metres;
            let e = (b - a) * metres;
            let length_e = length(e);
            let tangent = e / length_e;
            let t = clamp(dot(d, tangent), 0.0, length_e);
            // To the right of a way running north is east.
            let across = tangent.y * d.x - tangent.x * d.y;
            let along = road_float(best + 5u) + t;
            let footprint = vec2f(
                abs(dot(dx, tangent)) + abs(dot(dy, tangent)),
                abs(dx.x * tangent.y - dx.y * tangent.x) + abs(dy.x * tangent.y - dy.y * tangent.x),
            );
            let attributes = road_table[best + 6u];
            var paint = road_paint(attributes, road_float(best + 4u), across, along, footprint);
            // Paint stops where another road crosses or joins.
            paint.a = clamp(paint.a, 0.0, 1.0) * (1.0 - others);
            var material = MATERIAL_ROAD;
            switch attributes & 15u {
                case 1u: { material = MATERIAL_CONCRETE; }
                case 2u: { material = MATERIAL_GRAVEL; }
                case 3u: { material = MATERIAL_BALLAST; }
                default: {}
            }
            near_surface = material_surface(material, vec2f(along, across), footprint, at, at, 0.0, vec4f(0.0));
            near_surface.color = mix(near_surface.color, paint.rgb, paint.a);
        }
    }

    var far_cover = 0.0;
    var far_color = vec3f(0.0);
    if far > 0.0 {
        // Between the two levels whose cells are nearest the pixel's
        // longer side; the finest has cells four samples across.
        let level = clamp(log2(longest / (4.0 * spacing)), 0.0, 6.0);
        let low = road_far_level(q, u32(floor(level)));
        let high = road_far_level(q, min(u32(floor(level)) + 1u, 6u));
        let fades = vec4f(
            road_fade(0.0, pixel, spacing),
            road_fade(1.0, pixel, spacing),
            road_fade(2.0, pixel, spacing),
            road_fade(3.0, pixel, spacing),
        );
        let dark = dot(mix(low[0], high[0], fract(level)), fades);
        let light = dot(mix(low[1], high[1], fract(level)), fades);
        far_cover = min(dark + light, 1.0);
        // Asphalt, and between concrete and gravel: materials.wgsl.
        far_color = (dark * vec3f(0.12, 0.12, 0.125) + light * vec3f(0.29, 0.27, 0.24)) / max(dark + light, 1e-6);
    }

    out.cover = mix(near_cover, far_cover, far);
    if out.cover > 0.0 {
        let share = far_cover * far / max(near_cover * (1.0 - far) + far_cover * far, 1e-6);
        out.surface = near_surface;
        out.surface.color = mix(near_surface.color, far_color, share);
    }
    return out;
}
