// Roads and railways, and an airport's pavement and paint, drawn on the
// ground by the ground's own shader.
//
// A road is a line with a width (the `road` crate); an area of pavement
// an outline with holes; a mark of paint a convex quadrilateral. For
// each fragment of terrain this works out how much of the pixel each
// covers, and what is there: the material (materials.wgsl) and the
// paint. So pavement lies on whatever ground is drawn, at any level of
// detail, and an edge is the share of the pixel it covers: a stripe
// thinner than a pixel is as much fainter, neither thicker nor gone.
//
// The table bound here is one tile of roads, laid out by
// `road::grid`, which documents every word; its twins there, `sample`,
// `area_at` and `mark_at`, are held to the same lines, outlines and
// marks in tests.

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
// finest grid, words to a segment, a side, a mark and a cell, the
// deepest depth whose cells are all there and the deepest, and the
// margin roads are listed with.
const ROAD_SIDE = 256.0;
const ROAD_FAR = 64u;
const ROAD_SEGMENT = 8u;
const ROAD_SIDE_WORDS = 5u;
const ROAD_MARK = 9u;
const ROAD_CELL = 4u;
const ROAD_DENSE = 5u;
const ROAD_DEEPEST = 12u;
const ROAD_REACH = 2.0;

// The reflectance of white and yellow traffic paint, as landmarks have
// them (`render::landmark`), and of a rail's worn head: steel polished
// by wheels, about 0.5 (chosen).
const ROAD_WHITE = vec3f(0.6, 0.6, 0.6);
const ROAD_YELLOW = vec3f(0.55, 0.38, 0.03);
const ROAD_RAIL = vec3f(0.5, 0.48, 0.45);

// What the roads, or the areas, make of a fragment.
struct Road {
    // How much of the pixel is road, or paved, 0 to 1.
    cover: f32,
    // What is there.
    surface: Surface,
}

// What is on the ground at a fragment: the roads, and an airport's
// pavement with its paint, which lies over them.
struct Ground {
    road: Road,
    paved: Road,
}

// A cell of the table: `road::grid::cell_at`.
struct RoadCell {
    index: u32,
    depth: u32,
    // Its south-west corner, units.
    lo: vec2f,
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

// The side of a cell at a depth, and how far beyond it the cell lists
// things, units: `road::grid::cell` and `margin`.
fn road_cell_side(depth: u32) -> f32 {
    return ROAD_SIDE / f32(1u << depth);
}

fn road_margin(depth: u32) -> f32 {
    if depth <= ROAD_DENSE {
        return 64.0 / f32(1u << depth);
    }
    return min(road_cell_side(depth), ROAD_REACH);
}

// The cell a fragment at `q` reads whose footprint reaches `reach`
// units from it: the deepest that holds it whose margin is at least
// that. Depths to `ROAD_DENSE` are all there; below, a cell's quarters
// are there where it says so.
fn road_cell(q: vec2f, reach: f32) -> RoadCell {
    var depth = u32(clamp(floor(log2(64.0 / max(reach, 1e-6))), 0.0, f32(ROAD_DENSE)));
    let side = road_cell_side(depth);
    let column = floor(q / side);
    var index = ((1u << (2u * depth)) - 1u) / 3u + u32(column.y) * (1u << depth) + u32(column.x);
    var lo = column * side;
    loop {
        if depth >= ROAD_DEEPEST || road_margin(depth + 1u) < reach {
            break;
        }
        let quarters = road_table[road_table[1] + index * ROAD_CELL + 2u];
        if quarters == 0u {
            break;
        }
        depth++;
        let finer = road_cell_side(depth);
        let k = floor(q / finer);
        index = quarters + (u32(k.x) & 1u) + 2u * (u32(k.y) & 1u);
        lo = k * finer;
    }
    return RoadCell(index, depth, lo);
}

// Where a cell's reference may be, as shares of its side:
// `road::grid::REFERENCES`.
fn road_reference(which: u32) -> vec2f {
    switch which {
        case 1u: { return vec2f(0.3137, 0.6713); }
        case 2u: { return vec2f(0.7071, 0.2929); }
        case 3u: { return vec2f(0.2071, 0.8142); }
        default: { return vec2f(0.5123, 0.5071); }
    }
}

// The reflectance of a colour of paint on pavement: `road::tile::Paint`.
fn road_paint_colour(paint: u32) -> vec3f {
    switch paint {
        case 0u: { return ROAD_WHITE; }
        case 1u: { return ROAD_YELLOW; }
        default: { return vec3f(0.03); }
    }
}

// The roads at a fragment, and the pavement of areas over them. `q` is
// where it is in the table's tile, east and north, 0 to 256, and
// `dqdx`, `dqdy` how that changes from pixel to pixel; `metres` is the
// length of a unit east and north, m; `at` the fragment's place on the
// lattice of noise, for the materials.
fn roads(q: vec2f, dqdx: vec2f, dqdy: vec2f, metres: vec2f, at: NoiseAt3) -> Ground {
    let nothing = Road(0.0, Surface(vec3f(0.0), 0.0, 0.85, 0.04));
    var out = Ground(nothing, nothing);
    if road_table[0] == 0u {
        return out;
    }
    let spacing = metres.y;
    let dx = dqdx * metres;
    let dy = dqdy * metres;
    // A pixel's size on the ground: the square root of its area, and
    // its longer side.
    let pixel = sqrt(abs(dx.x * dy.y - dx.y * dy.x)) + 1e-6;
    let longest = max(length(dx), length(dy));
    // How far the pixel reaches from its middle, east or north, units:
    // what decides the cell it reads.
    let reach = 0.5 * max(abs(dqdx.x) + abs(dqdy.x), abs(dqdx.y) + abs(dqdy.y));
    // Segments are listed for pixels up to four samples across
    // (`road::grid::REACH`); from 1.4 samples on the longer side the
    // far field takes over, and has it all by 2.8.
    let far = smoothstep(1.4 * spacing, 2.8 * spacing, longest);
    // The cells are looked up where the fragment is, held to the tile: a
    // fragment on the edge of a triangle at the tile's edge is shaded
    // where its pixel's middle is, which may be a hair outside, and is
    // still within the margin of the cell at the edge.
    let held = clamp(q, vec2f(0.0), vec2f(ROAD_SIDE - 1e-3));
    // The cell for the areas and the marks, which serves the roads too
    // where the pixel is small enough for them.
    let cell = road_cell(held, reach);

    var near_cover = 0.0;
    var near_surface = nothing.surface;
    if far < 1.0 {
        var roads_cell = cell;
        if reach > ROAD_REACH {
            roads_cell = road_cell(held, ROAD_REACH);
        }
        let words = road_table[1] + roads_cell.index * ROAD_CELL;
        let first = road_table[2] + road_table[words];
        let count = road_table[words + 1u] & 1023u;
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

    out.road.cover = mix(near_cover, far_cover, far);
    if out.road.cover > 0.0 {
        let share = far_cover * far / max(near_cover * (1.0 - far) + far_cover * far, 1e-6);
        out.road.surface = near_surface;
        out.road.surface.color = mix(near_surface.color, far_color, share);
    }

    // The areas. Which one the fragment is in: the cell's reference's,
    // changed by every side crossed on the way from there. How much of
    // the pixel it covers: the share inside the nearest side, and
    // inside the nearest that faces it, which together are exact
    // across a strip of pavement narrower than the pixel.
    let words = road_table[1] + cell.index * ROAD_CELL;
    let counts = road_table[words + 1u];
    let sides = (counts >> 10u) & 2047u;
    let marks = counts >> 21u;
    let first = road_table[2] + road_table[words] + (counts & 1023u);
    let reference = road_table[words + 3u];
    var area = reference & 0xffffffu;
    if area == 0u && sides == 0u {
        return out;
    }
    let c = cell.lo + road_cell_side(cell.depth) * road_reference(reference >> 24u);
    let to = q - c;
    // The nearest side and the nearest facing it: distance, distance
    // inside (negative outside), the pixel's reach across it, its
    // normal into its area, and its area.
    var near = vec4f(1e9, 0.0, 1.0, 0.0);
    var near_normal = vec2f(0.0);
    var near_area = 0u;
    var facing = vec4f(1e9, 0.0, 1.0, 0.0);
    var facing_normal = vec2f(0.0);
    for (var n = 0u; n < sides; n++) {
        let s = road_table[6] + road_table[first + n] * ROAD_SIDE_WORDS;
        let a = vec2f(road_float(s), road_float(s + 1u));
        let b = vec2f(road_float(s + 2u), road_float(s + 3u));
        let side_area = road_table[s + 4u];
        // Crossed on the way from the reference: `road::grid::crosses`.
        let ab = b - a;
        let o1 = ab.x * (c.y - a.y) - ab.y * (c.x - a.x) > 0.0;
        let o2 = ab.x * (q.y - a.y) - ab.y * (q.x - a.x) > 0.0;
        let o3 = to.x * (a.y - c.y) - to.y * (a.x - c.x) > 0.0;
        let o4 = to.x * (b.y - c.y) - to.y * (b.x - c.x) > 0.0;
        if o1 != o2 && o3 != o4 {
            area ^= side_area;
        }
        let d = (q - a) * metres;
        let e = ab * metres;
        let t = clamp(dot(d, e) / dot(e, e), 0.0, 1.0);
        let distance = length(d - e * t);
        // The area is on the left of a side.
        let normal = vec2f(-e.y, e.x) * inverseSqrt(dot(e, e));
        let signed = select(-distance, distance, dot(normal, d) > 0.0);
        let across = abs(dot(dx, normal)) + abs(dot(dy, normal)) + 1e-6;
        let found = vec4f(distance, signed, across, 0.0);
        if distance < near.x {
            if dot(normal, near_normal) < -0.5 {
                facing = near;
                facing_normal = near_normal;
            }
            near = found;
            near_normal = normal;
            near_area = side_area;
        } else if distance < facing.x && dot(normal, near_normal) < -0.5 {
            facing = found;
            facing_normal = normal;
        }
    }
    var cover = select(0.0, 1.0, area != 0u);
    if near.x < 0.5 * near.z {
        cover += clamp(0.5 + near.y / near.z, 0.0, 1.0) - select(0.0, 1.0, near.y > 0.0);
    }
    if facing.x < 0.5 * facing.z && dot(near_normal, facing_normal) < -0.5 {
        cover += clamp(0.5 + facing.y / facing.z, 0.0, 1.0) - select(0.0, 1.0, facing.y > 0.0);
    }
    let paved_area = select(near_area, area, area != 0u);
    if paved_area == 0u {
        return out;
    }
    let attributes = road_table[road_table[8] + paved_area - 1u];
    cover = clamp(cover, 0.0, 1.0) * road_fade(f32((attributes >> 4u) & 15u), pixel, spacing);
    if cover <= 0.0 {
        return out;
    }
    var material = MATERIAL_ROAD;
    if (attributes & 15u) == 1u {
        material = MATERIAL_CONCRETE;
    }
    let footprint = vec2f(length(dx), length(dy));
    var surface = material_surface(material, q * metres, footprint, at, at, 0.0, vec4f(0.0));

    // The paint on it, later marks over earlier: how much of the pixel
    // each covers is the product of its two pairs of opposite sides'
    // shares, which for a stripe is exact across it and along it.
    var paint = vec4f(0.0);
    let box = 0.5 * (abs(dx) + abs(dy));
    for (var n = 0u; n < marks; n++) {
        let m = road_table[7] + road_table[first + sides + n] * ROAD_MARK;
        var corners: array<vec2f, 4>;
        for (var k = 0u; k < 4u; k++) {
            corners[k] = (vec2f(road_float(m + 2u * k), road_float(m + 2u * k + 1u)) - q) * metres;
        }
        // Nothing of a pixel further from the mark's box than half its
        // reach: two sides meeting at a sharp corner would otherwise
        // both half cover it a long way past.
        let least = min(min(corners[0], corners[1]), min(corners[2], corners[3]));
        let most = max(max(corners[0], corners[1]), max(corners[2], corners[3]));
        if any(least > box) || any(most < -box) {
            continue;
        }
        var shares: array<f32, 4>;
        for (var k = 0u; k < 4u; k++) {
            let a = corners[k];
            let e = corners[(k + 1u) % 4u] - a;
            let normal = vec2f(-e.y, e.x) * inverseSqrt(max(dot(e, e), 1e-12));
            // The fragment is at the origin; inside is on the left.
            let inside_by = -dot(a, normal);
            let across = abs(dot(dx, normal)) + abs(dot(dy, normal)) + 1e-6;
            shares[k] = clamp(0.5 + inside_by / across, 0.0, 1.0);
        }
        let mark_cover = max(shares[0] + shares[2] - 1.0, 0.0) * max(shares[1] + shares[3] - 1.0, 0.0)
            * road_fade(f32((road_table[m + 8u] >> 4u) & 15u), pixel, spacing);
        paint = paint * (1.0 - mark_cover) + vec4f(road_paint_colour(road_table[m + 8u] & 15u), 1.0) * mark_cover;
    }
    // Paint wears off in patches a few decimetres across, down to
    // three quarters of what was laid.
    let worn = 1.0 - 0.25 * material_noise(at, 14u) * material_visible(0.25, sqrt(footprint.x * footprint.y));
    surface.color = surface.color * (1.0 - paint.a * worn) + paint.rgb * worn;
    out.paved = Road(cover, surface);
    return out;
}
