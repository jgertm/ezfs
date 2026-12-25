// Roads and railways, drawn on the ground by the ground's own shader.
// An airport's pavement and paint are meshes (pavement.wgsl).
//
// A road is a line with a width (the `road` crate). For each fragment
// of terrain this works out how much of the pixel roads cover, and
// what is there: the material (materials.wgsl) and the paint. So a
// road lies on whatever ground is drawn, at any level of detail, and
// an edge is the share of the pixel it covers: a stripe thinner than
// a pixel is as much fainter, neither thicker nor gone.
//
// At night it works out, too, the light of the street lights on the
// ground and the land's own light (`road::lighting`, `road::grid`'s
// far field and land's light).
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
    // How each rank of class is lit (`road::lighting::table`): a head's
    // lumens, their spacing, the head's height over the road and its
    // inset from the road's edge, m; then whether the heads are
    // staggered and the design's illuminance, lx.
    lighting: array<vec4f, 32>,
    // Linear sRGB of luminance 1: the street lights' white; then the kinds
    // of lamp of the land's other light (`road::lighting::OTHER_LAMPS`),
    // each with the sum of the shares to it in w; then their mean.
    light_colours: array<vec4f, 6>,
    // Each class of speed's odometer (`road::traffic::odometers`), and
    // in x the share of a day's traffic in this hour at the camera
    // (`road::traffic::hour_share`): rewritten every frame.
    traffic_odometers: array<vec4u, 8>,
    traffic: vec4f,
    // The lamps a vehicle shows the eye by the view (`road::traffic`,
    // "Lamps by the view"): each spread's mean way, a row to four
    // spreads (`spread_way`); then `lamp_table`, by spread and angle,
    // the heads and tails near the horizon and from 10 degrees up as
    // four halves, two entries to a row (`traffic_lamp`).
    traffic_ways: array<vec4f, 4>,
    traffic_lamps: array<vec4u, 728>,
}

@group(1) @binding(1) var<storage, read> road_table: array<u32>;
// The same words four at a time: a segment read as two of these is two
// reads to the GPU, word by word it is seven.
@group(1) @binding(9) var<storage, read> road_quads: array<vec4u>;
@group(1) @binding(2) var<uniform> road_styles: RoadStyles;
// The table's far field, the shares of dark and of light pavement, as
// a texture whose levels are the table's (`render::gpu::road_far`).
@group(1) @binding(7) var road_far: texture_2d_array<f32>;
@group(1) @binding(8) var road_far_sampler: sampler;

// `road::grid`: units along a tile's side, cells along the far field's
// finest grid, words to a segment and a cell, the deepest depth whose
// cells are all there and the deepest, and the margin roads are listed
// with.
const ROAD_SIDE = 256.0;
const ROAD_FAR = 64u;
const ROAD_SEGMENT = 8u;
const ROAD_CELL = 4u;
const ROAD_DENSE = 5u;
const ROAD_DEEPEST = 7u;
const ROAD_REACH = 2.0;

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

// What is on the ground at a fragment: the roads.
struct Ground {
    road: Road,
    // At night (0 where the lights are off): the illuminance the street
    // lights' pools shed here, lx, where the pixel is small beside them;
    // and the light that is seen as points, lm/m² (`land_points`): the
    // land's own, and the street lights' where the pixel is not small
    // beside their pools, at STREET_REFLECTANCE: all of it, what is not
    // the street lights', and of that the homes'.
    street: f32,
    land: vec3f,
    // The vehicles (`road_traffic`): the light of their lamps, as `fs`'s
    // colours are; and how much of the pixel their shadows cover.
    traffic: vec3f,
    traffic_shadow: f32,
}

// A cell of the table: `road::grid::cell_at`.
struct RoadCell {
    index: u32,
    depth: u32,
    // Its south-west corner, units.
    lo: vec2f,
}

// The reflectance of the ground that the street lights light, for the
// light it sends back up: `road::lighting::GROUND_REFLECTANCE`, which
// the far field's and the glow field's sums of upward light also take.
const STREET_REFLECTANCE = 0.1;

// A full cutoff roadway head's intensity per lumen at an angle from the
// nadir whose cosine is `c`: `lights::fixture::roadway`, the same shape
// and its integral, 2π ∫ shape sin γ dγ over the lower hemisphere. From 60
// degrees on it is cos²(3γ - 180°), which is (3c - 4c³)²: no angle is
// worked out for it.
fn roadway_shape(c: f32) -> f32 {
    let falling = c * (3.0 - 4.0 * c * c);
    return select(1.0, falling * falling, c < 0.5);
}

// The lumens per cd of peak the shape sends, worked out in Rust
// (`lights::fixture::roadway_flux`) and mirrored here.
const ROADWAY_FLUX = 4.66751;

// The illuminance on level ground a head of `lumens` hung `h` metres up
// sheds `lateral` and `along` metres from the point under it.
fn roadway_lux(lumens: f32, h: f32, lateral: f32, along: f32) -> f32 {
    let d2 = lateral * lateral + along * along + h * h;
    let c = h * inverseSqrt(d2);
    return lumens / ROADWAY_FLUX * roadway_shape(c) * c / d2;
}

// The illuminance a lit segment's heads shed over a pixel whose middle
// is `across` metres right of its line and `along` metres along its
// way, the pixel `footprint` metres long along the road and across it.
// Its heads are those that stand along it between `first` and `last`:
// each head belongs to one segment.
//
// Where the pixel is small beside the pools, the pools themselves,
// head by head, at the pixel's middle. Where it is not, what falls on
// the pixel on average: a head's light lands within the band of the
// road and LIGHT_THROW mounting heights either side, `lumens / spacing`
// lumens on each metre of the band's length, so the band's mean is
// that over its width, and the pixel has it over the share of the
// pixel the band and the segment cover (`material_cover`, a box
// filter, as the road's own edges have). A road seen from far is then
// as bright, over its pixels, as the light it sheds: not the pool's
// luminance spread over the whole pixel. Seen from far, too, the light
// is not an even band but points, the heads and their pools, so the
// two parts come back apart: the pools' in x, lit on what is there,
// and the mean's in y, which `roads` gives to `land_points`.
const LIGHT_THROW = 1.5;

fn street_lux(rank: u32, half_width: f32, across: f32, along: f32, first: f32, last: f32, footprint: vec2f) -> vec2f {
    let l = road_styles.lighting[rank];
    let m = road_styles.lighting[16u + rank];
    let lumens = l.x;
    let spacing = l.y;
    let h = l.z;
    let inset = l.w;
    let staggered = m.x > 0.5;
    if lumens <= 0.0 {
        return vec2f(0.0);
    }
    let band = half_width + LIGHT_THROW * h;
    let averaged = max(smoothstep(0.25 * spacing, spacing, footprint.x), smoothstep(0.25 * band, band, footprint.y));
    let mean = lumens / spacing / (2.0 * band)
        * material_cover(across, -band, band, footprint.y) * material_cover(along, first, last, footprint.x);
    var pools = 0.0;
    if averaged < 1.0 {
        let right = half_width - inset;
        // The poles from one before the pixel to two after it that are the
        // segment's, counted, so that the loop ends
        // (`render::gpu::UNBOUNDED_LOOPS`).
        let k0 = i32(floor(along / spacing));
        let end = min(k0 + 3, i32(ceil(last / spacing)));
        for (var k = max(k0 - 1, i32(ceil(first / spacing))); k < end; k++) {
            var side = right;
            if staggered && (k & 1) == 1 {
                side = -right;
            }
            pools += roadway_lux(lumens, h, across - side, along - f32(k) * spacing);
        }
    }
    // Allow for shielding, maintenance and uneven pavement response while
    // retaining the individual heads and brighter overlapping junctions.
    return 0.5 * vec2f(pools * (1.0 - averaged), mean * averaged);
}

fn road_float(at: u32) -> f32 {
    return bitcast<f32>(road_table[at]);
}

// A segment of the table, as `road::grid` packs it.
struct RoadSegment {
    // Its ends, units.
    a: vec2f,
    b: vec2f,
    // Half its road's width, and where it begins along its chain, m.
    half_width: f32,
    begins: f32,
    attributes: u32,
    // Its chain, its route segment and whether it is lit.
    chain: u32,
}

// The segment whose first word is `s`: a multiple of four (`road::grid`).
fn road_segment(s: u32) -> RoadSegment {
    let ends = bitcast<vec4f>(road_quads[s / 4u]);
    let rest = road_quads[s / 4u + 1u];
    return RoadSegment(ends.xy, ends.zw, bitcast<f32>(rest.x), bitcast<f32>(rest.y), rest.z, rest.w);
}

// How much of a class first held `above` levels over this tile's is
// left where a pixel is `pixel` metres: it is gone where a tile of the
// level above its first may be drawn instead, which is where a pixel
// is half that level's sample spacing (`road::rules`).
fn road_fade(above: f32, pixel: f32, spacing: f32) -> f32 {
    let first = spacing * exp2(above);
    return 1.0 - smoothstep(0.25 * first, 0.5 * first, pixel);
}

// The land's other light as it is seen: not an even glow but points,
// the windows, porch lights, signs and lamps it comes from. Every cell
// of a lattice of the noise (stream LIGHT_PHASE, version 1: the same
// place on any camera and any GPU) that the ground passes through
// holds one light, at a place in it and of a brightness its hash
// gives: an exponential draw of mean 1, times the exitance of the
// cell's ground times its area. So the mean over the ground is the
// land's exitance exactly, wherever the lights are seen from.
//
// Seen from near, the cells are LAND_CELL metres across, an octave of
// the renderer's 4096 m cells. Farther, a pixel spans more ground,
// and the cells are of the octave whose lights are about LAND_APART
// pixels apart along the pixel's longer side, each as bright as its cell's
// ground; between two octaves both are drawn, in proportion. Each light
// is a blur LAND_SIGMA pixels wide in the picture, whatever the angle
// the ground is seen at: its offset from the pixel is taken into the
// picture by the pixel's footprint on the ground. A city far off is
// then a field of points, as it is to an eye, and not an even glow.
// LAND_CELL and LAND_APART are choices: at 16 m and two pixels, the
// lights of a business district touch, and hide its streets and the dark
// ground between its car parks, which photographs from the air show.
//
// Which cells the ground passes through: those whose middle is within a
// cell of the level plane through the point, weighted by how near, a
// triangle that comes to a cell's size whatever the plane's slope
// through the lattice, so that the lights are as many to the square
// metre in any orientation.
const LAND_CELL = 32.0;
const LAND_FINEST = 7u;
const LAND_APART = 3.0;
const LAND_SIGMA = 0.6;
// The square of how far from a light it is drawn, pixels²: its blur is a
// 10,000th of its peak there.
const LAND_REACH = 7.0;
// The octave whose cells, 512 m, are a district, and the share of the
// lights that are of their district's kind: choices. Photographs from the
// air show whole estates and car parks in one colour.
const LAND_DISTRICT = 3u;
const LAND_ALIKE = 0.7;

// The octave of the lattice, fractional, for a pixel whose longer side on
// the ground is `longest` metres: that whose cells are LAND_APART of
// them across, and no finer than LAND_CELL. The coarsest, of one cell,
// serves until its cells are two pixels across; past that it is below 0,
// and the lights are their mean.
fn land_wanted(longest: f32) -> f32 {
    let apart = min(LAND_APART * longest, max(2.0 * longest, 4096.0));
    return log2(4096.0 / max(LAND_CELL, apart));
}

// The colour of the light in a cell of an octave, linear sRGB of
// luminance 1. The share `other.y` of the lights has a home's windows'.
// The rest of the share `other.x` has that of a kind of lamp, drawn by its
// share for the light alone or for its district (stream LIGHT_COLOUR). The
// others have the street lights' white.
fn land_lamp(cell: vec3i, octave: u32, other: vec2f) -> vec3f {
    let own = noise_hash3(noise_octave(NOISE_LIGHT_COLOUR, octave), bitcast<vec3u>(cell));
    let share = (f32(own & 255u) + 0.5) / 256.0;
    if share >= other.x {
        return road_styles.light_colours[0].rgb;
    }
    if share < other.y {
        return BUILDING_WARM;
    }
    var draw = own >> 16u;
    if (f32((own >> 8u) & 255u) + 0.5) / 256.0 < LAND_ALIKE {
        // Keyed apart from the lights' own, which are of octaves 0 to 7.
        let district = cell >> vec3u(max(octave, LAND_DISTRICT) - LAND_DISTRICT);
        draw = noise_hash3(noise_octave(NOISE_LIGHT_COLOUR, 16u + min(octave, LAND_DISTRICT)), bitcast<vec3u>(district)) >> 16u;
    }
    let at = (f32(draw) + 0.5) / 65536.0;
    for (var kind = 1; kind < 4; kind++) {
        if at < road_styles.light_colours[kind].w {
            return road_styles.light_colours[kind].rgb;
        }
    }
    return road_styles.light_colours[4].rgb;
}

// Whether the ground passes through the cell `along` from the pixel on the
// lattice's x, and its lights may reach the pixel. `row` is the rest of the
// cell's place: in pixels, and above the ground. One cell at a time: three
// as a vector took the shore at night, and the pavement, to more registers
// (deck/flights/README.md, "Read the shader registers"). And written out,
// not a loop: Apple's compiler keeps the loop.
fn land_near(along: f32, x: vec3f, row: vec3f, reach: vec2f) -> u32 {
    return select(0u, 1u, all(abs(along * x + row) < vec3f(reach, 1.0)));
}

// The lights of one octave of the lattice, as exitance at the pixel per
// unit of the land's exitance. `to_pixels` takes an offset on the
// level ground, along `e1` and `e2`, into pixels; `area` is the
// pixel's area on the ground, m²; `other` the shares of the lights that
// are not street lights, and that are homes'.
fn land_octave(at: NoiseAt3, octave: u32, up: vec3f, e1: vec3f, e2: vec3f, to_pixels: mat2x2f, area: f32, other: vec2f) -> vec3f {
    let size = 4096.0 / f32(1u << octave);
    let scaled = at.frac * f32(1u << octave);
    let cell = bitcast<vec3i>((bitcast<vec3u>(at.cell) << vec3u(octave)) + bitcast<vec3u>(vec3i(floor(scaled))));
    let frac = fract(scaled);
    let key = noise_octave(NOISE_LIGHT_PHASE, octave);
    // A cell's three edges in pixels, and how far its lights may be from
    // its middle.
    let edges = to_pixels * mat3x2f(vec2f(e1.x, e2.x) * size, vec2f(e1.y, e2.y) * size, vec2f(e1.z, e2.z) * size);
    let reach = 0.5 * (abs(edges[0]) + abs(edges[1]) + abs(edges[2])) + sqrt(LAND_REACH);
    // The cells that the ground passes through and whose lights may reach
    // the pixel, a bit each, in the order of x, then y, then z. Found
    // before any is worked out: pixels run in step, and so take as many
    // turns below as one of them has cells, not one for each cell that
    // any of them has.
    let x = vec3f(edges[0], up.x);
    let first = -0.5 - frac.x;
    var cells = 0u;
    for (var z = 0u; z < 3u; z++) {
        for (var y = 0u; y < 3u; y++) {
            let to = vec2f(f32(y), f32(z)) - 0.5 - frac.yz;
            let row = vec3f(to.x * edges[1] + to.y * edges[2], dot(to, up.yz));
            let near = land_near(first, x, row, reach) | (land_near(first + 1.0, x, row, reach) << 1u) | (land_near(first + 2.0, x, row, reach) << 2u);
            cells |= near << (3u * y + 9u * z);
        }
    }
    // Most turns below end at the distance, so all that a turn up to
    // there can share is worked out here: the first cell; where its
    // corner is from the pixel, in pixels, and its middle above the
    // ground, in cells; 256ths of a cell in pixels, of which a turn
    // counts whole ones; and the hash of each x (`noise_hash3`'s first
    // word). No corner is as far as the bound in `max`: it keeps the
    // Deck's compiler from working the corner out again in each turn.
    let start = bitcast<vec3u>(cell) - 1u;
    let corner = max(edges * (0.5 / 256.0 - 1.0 - frac), vec2f(-1e9));
    let above = dot(-0.5 - frac, up);
    let steps = edges * (1.0 / 256.0);
    let lines = noise_word(vec4u(key + NOISE_PRIME_5 + 12u), vec4u(start.x, start.x + 1u, start.x + 2u, 0u));
    var sum = vec3f(0.0);
    for (var turn = 0u; turn < 27u && cells != 0u; turn++) {
        // The bit's number is x + 3 y + 9 z, below 27: the divisions by 9
        // and by 3 as whole numbers.
        let bit = countTrailingZeros(cells) & 31u;
        cells &= cells - 1u;
        let z = (bit * 57u) >> 9u;
        let rest = (bit - 9u * z) & 15u;
        let y = (rest * 11u) >> 5u;
        let n = vec3u(rest - 3u * y, y, z);
        let line = select(select(lines.x, lines.y, n.x == 1u), lines.z, n.x == 2u);
        let hash = noise_avalanche(noise_word(noise_word(vec4u(line), vec4u(start.y + n.y)), vec4u(start.z + n.z))).x;
        let place = (n << vec3u(8u)) | vec3u(hash & 255u, (hash >> 8u) & 255u, (hash >> 16u) & 255u);
        let pixels = corner + steps * vec3f(place);
        let away = dot(pixels, pixels);
        if away > LAND_REACH {
            continue;
        }
        let window = max(0.0, 1.0 - abs(above + dot(vec3f(n), up)));
        let strength = -log((f32(hash >> 24u) + 0.5) / 256.0);
        sum += window * strength * exp(-away / (2.0 * LAND_SIGMA * LAND_SIGMA)) * land_lamp(bitcast<vec3i>(start + n), octave, other);
    }
    return sum * size * size / (2.0 * PI * LAND_SIGMA * LAND_SIGMA * area);
}

// The land's light at a fragment on average, lm/m² in linear sRGB, of the
// exitance `Ground::land` gives.
fn land_mean(exitance: vec3f) -> vec3f {
    return (exitance.x - exitance.y) * road_styles.light_colours[0].rgb + (exitance.y - exitance.z) * road_styles.light_colours[5].rgb
        + exitance.z * BUILDING_WARM;
}

// The land's light at a fragment, lm/m² in linear sRGB: `exitance`
// (`Ground::land`) gathered into its points. `dpdx` and `dpdy` are how the fragment's place changes from
// pixel to pixel.
fn land_points(at: NoiseAt3, up: vec3f, dpdx: vec3f, dpdy: vec3f, exitance: vec3f) -> vec3f {
    if exitance.x <= 0.0 {
        return vec3f(0.0);
    }
    // Its mean, not gathered into points, for a survey (`Tuning::no_land_points`).
    if tuned(TUNED_NO_LAND_POINTS) {
        return land_mean(exitance);
    }
    // The pixel's footprint on the level ground, in axes of its own.
    let x = dpdx - up * dot(dpdx, up);
    let y = dpdy - up * dot(dpdy, up);
    let e1 = normalize(x + vec3f(1e-9, 0.0, 0.0));
    let e2 = cross(up, e1);
    let footprint = mat2x2f(vec2f(dot(x, e1), dot(x, e2)), vec2f(dot(y, e1), dot(y, e2)));
    let det = determinant(footprint);
    let area = abs(det);
    if area < 1e-8 {
        return land_mean(exitance);
    }
    let to_pixels = mat2x2f(vec2f(footprint[1][1], -footprint[0][1]), vec2f(-footprint[1][0], footprint[0][0])) * (1.0 / det);
    let longest = max(length(x), length(y));
    let wanted = land_wanted(longest);
    if wanted < 0.0 {
        return land_mean(exitance);
    }
    let other = exitance.yz / exitance.x;
    // One octave alone for two thirds of the pixel sizes, and two mixed between:
    // an octave costs as much as the rest of the ground at night.
    let coarse = u32(floor(wanted));
    let f = select(0.0, clamp(3.0 * fract(wanted) - 1.0, 0.0, 1.0), coarse < LAND_FINEST);
    var sum = vec3f(0.0);
    if f < 1.0 {
        sum = (1.0 - f) * land_octave(at, coarse, up, e1, e2, to_pixels, area, other);
    }
    if f > 0.0 {
        sum += f * land_octave(at, coarse + 1u, up, e1, e2, to_pixels, area, other);
    }
    return exitance.x * sum;
}

// A byte of the land's light or of the far field's illuminance, as
// `road::tile::glow_value` reads it, from its share of 255.
fn glow_value(share: vec4f, most: f32) -> vec4f {
    return share * share * most;
}

// The far field's shares of dark and of light pavement at `level`
// (fractional: between two of its levels), between its cells, for each
// of the four groups of fading: read from its texture, whose filter
// does what reading the table at the four cells about `q` at both
// levels and mixing them would.
fn road_far_shares(q: vec2f, level: f32) -> array<vec4f, 2> {
    let uv = q / ROAD_SIDE;
    return array<vec4f, 2>(
        textureSampleLevel(road_far, road_far_sampler, uv, 0, level),
        textureSampleLevel(road_far, road_far_sampler, uv, 1, level),
    );
}

#if ROADS_SKIP
// Whether any road may be near enough to `q` to cover it or light it,
// by the far field (`render::Tuning::roads_skip`): the shares of every
// group of fading, dark and light, in the finest cell about `q` and the
// eight beside it, four samples each, where a cell's list reaches two
// samples beyond it (`ROAD_REACH`) and a street light's pool as far
// beyond its road; and always at the tile's edge, whose far field does
// not hold its neighbour's roads. Where none is, the segments' walk
// would find nothing and is not made. A share is a byte: a road that
// grazed a cell by less than a 510th of it would be missed there, and
// found in the next.
fn road_paved_near(q: vec2f) -> bool {
    let cell = vec2i(floor(q / (ROAD_SIDE / f32(ROAD_FAR))));
    let last = i32(ROAD_FAR) - 1;
    if any(cell <= vec2i(0)) || any(cell >= vec2i(last)) {
        return true;
    }
    var shares = vec4f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            shares += textureLoad(road_far, cell + vec2i(x, y), 0, 0) + textureLoad(road_far, cell + vec2i(x, y), 1, 0);
        }
    }
    return any(shares > vec4f(0.0));
}
#endif

// The illuminance of the far field's lit roads, lx, at one level,
// between its cells, for each of the four groups of fading: from the
// table, each cell's made a square of its byte before they are mixed.
fn road_far_street_level(q: vec2f, level: u32) -> vec4f {
    let side = ROAD_FAR >> level;
    // Cells before this level: 64² + 32² + ... down to twice its side.
    let before = (ROAD_FAR * ROAD_FAR * 4u - side * side * 4u) / 3u;
    let at = clamp(q / ROAD_SIDE * f32(side) - 0.5, vec2f(0.0), vec2f(f32(side) - 1.0));
    let low = vec2u(floor(at));
    let high = min(low + 1u, vec2u(side - 1u));
    let f = at - floor(at);
    let base = road_table[4] + 3u * before + 2u;
    let sw = glow_value(unpack4x8unorm(road_table[base + 3u * (low.y * side + low.x)]), GLOW_MOST.x);
    let se = glow_value(unpack4x8unorm(road_table[base + 3u * (low.y * side + high.x)]), GLOW_MOST.x);
    let nw = glow_value(unpack4x8unorm(road_table[base + 3u * (high.y * side + low.x)]), GLOW_MOST.x);
    let ne = glow_value(unpack4x8unorm(road_table[base + 3u * (high.y * side + high.x)]), GLOW_MOST.x);
    return mix(mix(sw, se, f.x), mix(nw, ne, f.x), f.y);
}

// The same at a level that need not be whole: between the two levels
// beside it, the coarser read only where some of it is mixed in.
fn road_far_street(q: vec2f, level: f32) -> vec4f {
    var street = road_far_street_level(q, u32(floor(level)));
    if fract(level) > 0.0 {
        street = mix(street, road_far_street_level(q, min(u32(floor(level)) + 1u, 6u)), fract(level));
    }
    return street;
}

// `road::tile::GLOW` and `GLOW_MOST`: cells along a side of a tile's
// grid of the land's light, and the most its bytes hold.
const ROAD_GLOW = 64u;
// Where the land's light begins in the table: `road::grid::GLOW_WORD`.
const ROAD_GLOW_WORD = 10u;
// Set by the page where it draws buildings: `road::grid::BUILDINGS_WORD`.
const ROAD_BUILDINGS_WORD = 11u;
const GLOW_MOST = vec2f(32.0, 8.0);

// The land's light at one level of its grid, between its cells: the
// street lights' illuminance, lx, the other light's exitance, lm/m²,
// and the buildings' and residential shares of that.
fn road_glow_level(q: vec2f, level: u32) -> vec4f {
    let side = ROAD_GLOW >> level;
    let before = (ROAD_GLOW * ROAD_GLOW * 4u - side * side * 4u) / 3u;
    let at = clamp(q / ROAD_SIDE * f32(side) - 0.5, vec2f(0.0), vec2f(f32(side) - 1.0));
    let low = vec2u(floor(at));
    let high = min(low + 1u, vec2u(side - 1u));
    let f = at - floor(at);
    let base = road_table[ROAD_GLOW_WORD] + before;
    let sw = road_glow_cell(base + low.y * side + low.x);
    let se = road_glow_cell(base + low.y * side + high.x);
    let nw = road_glow_cell(base + high.y * side + low.x);
    let ne = road_glow_cell(base + high.y * side + high.x);
    return mix(mix(sw, se, f.x), mix(nw, ne, f.x), f.y);
}

// The street lights', the other light, and its buildings' and residential shares.
fn road_glow_cell(at: u32) -> vec4f {
    let bytes = unpack4x8unorm(road_table[at]);
    return bytes * bytes * vec4f(GLOW_MOST, GLOW_MOST.y, GLOW_MOST.y);
}

// The light seen as points at a fragment, lm/m² (`Ground::land`): the
// street lights' light `street` (lx) that is seen as points, and the
// land's light, which is the street lights of the classes too fine for
// this tile and the rest, read at the level whose cells, four samples
// across at the finest, are nearest the pixel's `longest` side. Where
// the page draws buildings near the camera, their share goes out of
// their windows instead (`buildings_near`, landmark.wgsl), and is left
// out here: `distance` is the fragment's from the camera, m. `windows` of
// the buildings' light is on (`windows_on`), and the rest of it where it
// is `night` to the photocells. All of it in x, what is not the
// street lights' in y, and of that the homes' in z.
//
// The homes' light that this gives in place of drawn windows is as the
// walls send it: a wall is seen by the cosine of the sight's elevation
// and the ground by its sine, so the light grows with the cotangent.
// HOMES_WALLS is its factor and the most it may be, where the houses are
// drawn, which hide some of the ground, and where they have faded: fitted
// to pictures of four times the pixels each way of four towns at 1 to
// 12 km, from 300 to 1,200 m above them.
const HOMES_WALLS = vec3f(0.8, 3.0, 2.0);
fn road_land_light(q: vec2f, longest: f32, spacing: f32, street: f32, distance: f32, night: bool, windows: f32) -> vec3f {
    var points = street;
    var land = 0.0;
    var homes = 0.0;
    if road_table[ROAD_GLOW_WORD] != 0u {
        let level = clamp(log2(longest / (4.0 * spacing)), 0.0, 6.0);
        var glow = road_glow_level(q, u32(floor(level)));
        // The coarser level only where some of it is mixed in: near the
        // camera, where the segments are walked, none is.
        if fract(level) > 0.0 {
            glow = mix(glow, road_glow_level(q, min(u32(floor(level)) + 1u, 6u)), fract(level));
        }
        // These are the street lights of road classes too fine for this
        // tile. Match the attenuation of the explicitly drawn roads.
        points += select(0.0, 0.5 * glow.x, night);
        let built = road_table[ROAD_BUILDINGS_WORD] != 0u;
        let drawn = select(0.0, buildings_near(distance), built);
        // One over the sine of the sight's elevation.
        let pixel = distance * sqrt(frame.viewport.z);
        let slant = max(longest / max(pixel, 1e-6), 1.0);
        let most = mix(HOMES_WALLS.y, HOMES_WALLS.z, low_gone(pixel));
        let walls = mix(1.0, min(HOMES_WALLS.x * sqrt(slant * slant - 1.0), most), drawn);
        homes = windows * (1.0 - select(0.0, homes_near(distance), built)) * walls * glow.w * residential_occupancy() / OVERNIGHT;
        land = select(0.0, max(glow.y - glow.z, 0.0), night)
            + windows * (1.0 - drawn) * max(glow.z - glow.w, 0.0) + homes;
    }
    return vec3f(land + STREET_REFLECTANCE * points, land, homes);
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

// The reflectance of a colour of paint on an airport's pavement:
// `landmark::pavement::kind`, less its two kinds of pavement.
fn road_paint_colour(paint: u32) -> vec3f {
    switch paint {
        case 0u: { return ROAD_WHITE; }
        case 1u: { return ROAD_YELLOW; }
        default: { return vec3f(0.03); }
    }
}

// How much of a pixel the roads' far field has, 0 to 1, by its longer
// side `longest` and the table's `spacing`, m. Segments are listed for
// pixels up to four samples across (`road::grid::REACH`); from 1.4
// samples on the longer side the far field takes over, and has it all
// by 2.8.
fn road_far_share(longest: f32, spacing: f32) -> f32 {
    // Only the far field (`Tuning::far_roads`): no segment is looked at.
    if tuned(TUNED_ROADS_FAR) {
        return 1.0;
    }
    // None of it (`Tuning::near_roads`): the lanes' light to measure the
    // far field's against.
    if tuned(TUNED_ROADS_NEAR) {
        return 0.0;
    }
#if ROADS_NEARER
    // Nearer the camera (`render::Tuning::roads_far`): all of it from
    // `frame.tuning.z` tenths of a sample a pixel, from half that on.
    let whole = f32(frame.tuning.z) * 0.1;
    return smoothstep(0.5 * whole * spacing, whole * spacing, longest);
#else
    return smoothstep(1.4 * spacing, 2.8 * spacing, longest);
#endif
}

// The roads at a fragment. `q` is
// where it is in the table's tile, east and north, 0 to 256, and
// `dqdx`, `dqdy` how that changes from pixel to pixel; `metres` is the
// length of a unit east and north, m; `at` the fragment's place on the
// lattice of noise, for the materials; `switch_light` the illuminance
// their photocells see (terrain.wgsl), lx; `night` whether the street
// lights and the land's light are on; `position` the fragment's
// relative to the camera, m.
// `walk` is the first word of the cell whose segments it walks, or 0
// (`road_walk`); `vehicles` are the vehicles there (`road_vehicles`).
fn roads(q: vec2f, dqdx: vec2f, dqdy: vec2f, metres: vec2f, at: NoiseAt3, night: bool, switch_light: f32, position: vec3f, walk: u32, vehicles: Traffic) -> Ground {
    let nothing = Road(0.0, Surface(vec3f(0.0), 0.0, 0.85, 0.04));
    var out = Ground(nothing, 0.0, vec3f(0.0), vec3f(0.0), 0.0);
    // No roads at all (`Tuning::roads_off`).
    if tuned(TUNED_ROADS_OFF) {
        return out;
    }
    let spacing = metres.y;
    let dx = dqdx * metres;
    let dy = dqdy * metres;
    // A pixel's size on the ground: the square root of its area, and
    // its longer side.
    let pixel = sqrt(abs(dx.x * dy.y - dx.y * dy.x)) + 1e-6;
    let longest = max(length(dx), length(dy));
    if road_table[0] == 0u {
        // No roads, but perhaps the land's light.
        if night {
            out.land = road_land_light(q, longest, spacing, 0.0, length(position), true, windows_on(2.0 * switch_light));
        } else if !DAY_ONLY {
            let windows = windows_on(2.0 * switch_light);
            if windows > 0.0 {
                out.land = road_land_light(q, longest, spacing, 0.0, length(position), false, windows);
            }
        }
        return out;
    }
    let far = road_far_share(longest, spacing);

    var near_cover = 0.0;
    var near_surface = nothing.surface;
    var near_street = vec2f(0.0);
    if walk != 0u {
        let words = walk;
        let first = road_table[2] + road_table[words];
        let count = road_table[words + 1u] & 1023u;
        let segments = road_table[3];
        // The segment on top, and how much of the pixel segments of
        // other chains cover.
        var best = 0u;
        var best_score = 0.0;
        var best_cover = 0.0;
        var best_chain = 0u;
        var others = 0.0;
        for (var n = 0u; n < count; n++) {
            let s = segments + road_table[first + n] * ROAD_SEGMENT;
            let segment = road_segment(s);
            let a = segment.a;
            let b = segment.b;
            let d = (q - a) * metres;
            let e = (b - a) * metres;
            let t = clamp(dot(d, e) / dot(e, e), 0.0, 1.0);
            let off = d - e * t;
            let distance = length(off);
            let half_width = segment.half_width;
            // Across the road: from the segment to the fragment, or
            // square to the segment where the fragment is on it.
            var normal = vec2f(-e.y, e.x) * inverseSqrt(dot(e, e));
            if distance > 1e-3 {
                normal = off / distance;
            }
            let footprint = abs(dot(dx, normal)) + abs(dot(dy, normal));
            let attributes = segment.attributes;
            let fade = road_fade(f32((attributes >> 12u) & 15u), pixel, spacing);
            // Its street lights, wherever their light falls within reach
            // of it: as far as the cells list it, fading out before.
            if night && (segment.chain >> 31u) == 1u {
                let length_e = length(e);
                let tangent = e / length_e;
                let across = tangent.y * d.x - tangent.x * d.y;
                let begins = segment.begins;
                let beyond = max(abs(across) - half_width, 0.0);
                let reach_m = ROAD_REACH * spacing;
                let falls = 1.0 - smoothstep(0.6 * reach_m, reach_m, beyond);
                // Where the light falls to nothing, as in much of a cell,
                // it is not worked out. The pools are left out for a
                // survey (`Tuning::no_pools`).
                if falls * fade > 0.0 && !tuned(TUNED_NO_POOLS) {
                    let pixel_on_road = vec2f(
                        abs(dot(dx, tangent)) + abs(dot(dy, tangent)),
                        abs(dx.x * tangent.y - dx.y * tangent.x) + abs(dy.x * tangent.y - dy.y * tangent.x),
                    );
                    near_street += falls * fade
                        * street_lux((attributes >> 16u) & 15u, half_width, across, begins + dot(d, tangent), begins, begins + length_e, pixel_on_road);
                }
            }
            let cover = material_cover(distance, -half_width, half_width, footprint) * fade;
            if cover <= 0.0 {
                continue;
            }
            // What covers half the pixel or more is on top by its
            // rank; under that, by how much it covers.
            let rank = f32((attributes >> 16u) & 15u);
            let score = select(cover, 1.0 + rank + cover, cover >= 0.5);
            // The chain, without the bit that says it is lit.
            let chain = segment.chain & 0xffffu;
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
            // Its material's colour only, where the roads are shaded matt
            // (`Tuning::roads_matt`).
            if tuned(TUNED_ROADS_MATT) {
                near_surface = Surface(vec3f(0.12), 0.0, 0.85, 0.04);
            } else {
                near_surface = material_surface(material, vec2f(along, across), footprint, at, at, 0.0, vec4f(0.0));
            }
            near_surface.color = mix(near_surface.color, paint.rgb, paint.a);
            // The vehicles' bodies over the paint.
            let bodies = min(vehicles.seen.a, 1.0);
            if bodies > 0.0 {
                near_surface.color = mix(near_surface.color, vehicles.seen.rgb / vehicles.seen.a, bodies);
            }
        }
    }

    var far_cover = 0.0;
    var far_color = vec3f(0.0);
    var far_street = 0.0;
    if far > 0.0 {
        // Between the two levels whose cells are nearest the pixel's
        // longer side; the finest has cells four samples across.
        let level = clamp(log2(longest / (4.0 * spacing)), 0.0, 6.0);
        let shares = road_far_shares(q, level);
        let fades = vec4f(
            road_fade(0.0, pixel, spacing),
            road_fade(1.0, pixel, spacing),
            road_fade(2.0, pixel, spacing),
            road_fade(3.0, pixel, spacing),
        );
        let dark = dot(shares[0], fades);
        let light = dot(shares[1], fades);
        if night {
            far_street = 0.5 * dot(road_far_street(q, level), fades);
        }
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
    if night {
        // The pools where they are seen as pools; the rest, the far
        // field's included, as points.
        out.street = near_street.x * (1.0 - far);
        out.land = road_land_light(q, longest, spacing, mix(near_street.y, far_street, far), length(position), true, windows_on(2.0 * switch_light));
    } else if !DAY_ONLY {
        // Before the street lights, the windows alone.
        let windows = windows_on(2.0 * switch_light);
        if windows > 0.0 {
            out.land = road_land_light(q, longest, spacing, 0.0, length(position), false, windows);
        }
    }
    out.traffic = select(vec3f(0.0), vehicles.seen.rgb, night) * (1.0 - far);
    out.traffic_shadow = min(vehicles.shadow, 1.0) * (1.0 - far);
    // The far field's share of the lamps, last, where little else is
    // held: at the far field's level, as above.
    if night && far > 0.0 {
        let level = clamp(log2(longest / (4.0 * spacing)), 0.0, 6.0);
        out.traffic += far * road_far_traffic(q, dx, dy, metres, level, pixel, position);
    }

    return out;
}

// The light at a fragment at night of what is laid over the roads (an
// airport's pavement, pavement.wgsl): `roads`' `street` and `land`, the
// street lights' pools and the light seen as points, without the
// roads themselves; less the buildings' share where the page draws
// buildings near, which their windows send out instead. `q`, `dqdx`,
// `dqdy`, `metres` and `distance` as for `roads`, `windows` as for
// `road_land_light`.
fn road_light(q: vec2f, dqdx: vec2f, dqdy: vec2f, metres: vec2f, distance: f32, windows: f32) -> vec4f {
    let spacing = metres.y;
    let dx = dqdx * metres;
    let dy = dqdy * metres;
    let pixel = sqrt(abs(dx.x * dy.y - dx.y * dy.x)) + 1e-6;
    let longest = max(length(dx), length(dy));
    if road_table[0] == 0u {
        return vec4f(0.0, road_land_light(q, longest, spacing, 0.0, distance, true, windows));
    }
    let reach = 0.5 * max(abs(dqdx.x) + abs(dqdy.x), abs(dqdx.y) + abs(dqdy.y));
    let far = road_far_share(longest, spacing);
    let held = clamp(q, vec2f(0.0), vec2f(ROAD_SIDE - 1e-3));
    var near_street = vec2f(0.0);
    // The pools left out for a survey (`Tuning::no_pools`): no segment
    // is looked at.
#if ROADS_SKIP
    if far < 1.0 && !tuned(TUNED_NO_POOLS) && road_paved_near(held) {
#else
    if far < 1.0 && !tuned(TUNED_NO_POOLS) {
#endif
        let cell = road_cell(held, min(reach, ROAD_REACH));
        let words = road_table[1] + cell.index * ROAD_CELL;
        let first = road_table[2] + road_table[words];
        let count = road_table[words + 1u] & 1023u;
        let segments = road_table[3];
        for (var n = 0u; n < count; n++) {
            let s = segments + road_table[first + n] * ROAD_SEGMENT;
            let segment = road_segment(s);
            if (segment.chain >> 31u) != 1u {
                continue;
            }
            let a = segment.a;
            let b = segment.b;
            let d = (q - a) * metres;
            let e = (b - a) * metres;
            let half_width = segment.half_width;
            let attributes = segment.attributes;
            let fade = road_fade(f32((attributes >> 12u) & 15u), pixel, spacing);
            let length_e = length(e);
            let tangent = e / length_e;
            let across = tangent.y * d.x - tangent.x * d.y;
            let begins = segment.begins;
            let beyond = max(abs(across) - half_width, 0.0);
            let reach_m = ROAD_REACH * spacing;
            let falls = 1.0 - smoothstep(0.6 * reach_m, reach_m, beyond);
            let pixel_on_road = vec2f(
                abs(dot(dx, tangent)) + abs(dot(dy, tangent)),
                abs(dx.x * tangent.y - dx.y * tangent.x) + abs(dy.x * tangent.y - dy.y * tangent.x),
            );
            near_street += falls * fade
                * street_lux((attributes >> 16u) & 15u, half_width, across, begins + dot(d, tangent), begins, begins + length_e, pixel_on_road);
        }
    }
    var far_street = 0.0;
    if far > 0.0 {
        let level = clamp(log2(longest / (4.0 * spacing)), 0.0, 6.0);
        let fades = vec4f(
            road_fade(0.0, pixel, spacing),
            road_fade(1.0, pixel, spacing),
            road_fade(2.0, pixel, spacing),
            road_fade(3.0, pixel, spacing),
        );
        far_street = 0.5 * dot(road_far_street(q, level), fades);
    }
    return vec4f(near_street.x * (1.0 - far), road_land_light(q, longest, spacing, mix(near_street.y, far_street, far), distance, true, windows));
}

// Vehicles: the slot rule of `road::traffic` (traffic.wgsl) on the
// routes' segments of the table (`road::grid`). Worked out only for a
// segment with a route that covers some of the pixel or whose lamps
// reach it (`road_vehicles`), so ground without such a road pays only
// a read of its cell's word 3.
//
// By day a vehicle near the camera is a flat body of its paint with
// darker glass, and its shadow on the road is the body shifted away
// from the sun by its height (the sun's shadows of the terrain take no
// vehicle). Where a pixel is longer than half a slot, bodies fade out:
// what is left would move the road's colour by under 1 %.
//
// At night each vehicle has two head lamps at its front and two tail
// lamps at its back, `TRAFFIC_LAMP_APART` of its width apart: white to
// a viewer ahead of it, red to one behind. Each lamp is a point of
// light, drawn as the land's lights are (`land_octave`): a blur
// `TRAFFIC_POINT` pixels wide in the picture, whose light over the
// pixels is the lamp's. A lamp near the camera is far brighter than
// the display shows; the tone curve would take it to white, red or
// not. So a pixel's light from a lamp is held to `TRAFFIC_GLARE` times
// the exposure's white in its brightest colour: a near lamp is a small
// disc of its own colour, larger the brighter it is, as the eye sees
// one. The renderer's glare (render/src/glare.rs) is for the lights it
// lists, and vehicles are too many for it. Where a pixel spans many
// slots, it reads super-slots (traffic.wgsl), whose lights are as many
// on average. Where a pixel is longer than `TRAFFIC_MEAN` slots, the
// lamps are their mean over each lane instead (`traffic_far`); where
// the far field has the pixel, their mean over its cells
// (`road_far_traffic`). The low
// beams light nothing: an unlit road at night is dark between its
// vehicles' lamps.

// The intensity of a pair of lamps, cd, from 49 CFR 571.108 (FMVSS
// 108), read at https://www.ecfr.gov/current/title-49/subtitle-B/chapter-V/part-571/subpart-B/section-571.108:
// low beams towards a viewer 10 degrees or more above them, the most
// Table XIX allows from 10U to 90U, 125 cd a lamp; nearer the horizon,
// up to the most it allows at 1U, 1.5L to L, 700 cd a lamp. Tail
// lamps, the most Table VIII allows a lamp of one section at H or
// above, 18 cd (real lamps are from 2 cd to that: chosen at the bound).
const TRAFFIC_HEAD_HIGH = 250.0;
const TRAFFIC_HEAD_LOW = 1400.0;
const TRAFFIC_TAIL = 36.0;
// How far apart an end's two lamps are, as a share of the vehicle's
// width; how wide a lamp's blur is, pixels, as the land's lights'
// (`LAND_SIGMA`); and the most a lamp gives a pixel in its brightest
// colour, exposed (chosen: where the tone curve still shows red).
const TRAFFIC_LAMP_APART = 0.75;
const TRAFFIC_POINT = 0.6;
const TRAFFIC_GLARE = 4.0;
// The light of a lamp that is not looked for, exposed: a tenth of the
// least step of a display above black (1 / 255 / 12.92 in sRGB).
const TRAFFIC_FAINT = 3e-5;
// Where lamps stop being points and become their mean: pixels this
// many slots long (chosen from stills of US 101 at rising heights).
const TRAFFIC_POINTS = 2.0;
const TRAFFIC_MEAN = 4.0;
// The colours of the lamps, linear sRGB of luminance 1: a cool white
// and the red of SAE J578's tail lamp, near the spectrum's red end.
const TRAFFIC_WHITE = vec3f(0.97, 1.0, 1.06);
const TRAFFIC_RED = vec3f(4.6, 0.03, 0.0);
// The heights of a car, a van, a truck and a bus, m, for their shadows.
const TRAFFIC_HEIGHTS = vec4f(1.45, 2.0, 3.4, 3.1);
// The reflectance of a vehicle's glass seen from above.
const TRAFFIC_GLASS = vec3f(0.03, 0.035, 0.04);

// A part of the vehicles' work left out, to time it
// (`render::Tuning::traffic_part`, `traffic=...`), in
// `frame.tuning.w`: no segment walked, but the cell's word 3 read; each
// segment's route read, nothing drawn; the lanes worked out, no slot
// read; no lamp as a point; no lane's mean light.
const TRAFFIC_NO_WALK = 1u;
const TRAFFIC_NO_DRAWING = 2u;
const TRAFFIC_NO_SLOTS = 3u;
const TRAFFIC_NO_LAMPS = 4u;
const TRAFFIC_NO_MEAN = 5u;

fn traffic_left_out(part: u32) -> bool {
    return frame.tuning.w == part;
}

// Where the routes' segments begin, which side traffic keeps to, and
// where the far field's vehicles begin, in the table's header:
// `road::grid::ROUTES_WORD`, `SIDE_WORD`, `VEHICLES_WORD`.
const ROAD_ROUTES_WORD = 12u;
const ROAD_SIDE_WORD = 13u;
const ROAD_VEHICLES_WORD = 14u;

// The cell of the table whose segments a fragment at `q` walks, as
// the index of its first word; 0 where it walks none: where there are
// no roads, or the far field has the whole pixel (`road_far_share`).
// `roads` and `road_vehicles` take it, so that it is looked up once.
// `q`, `dqdx`, `dqdy` and `metres` as for `roads`.
fn road_walk(q: vec2f, dqdx: vec2f, dqdy: vec2f, metres: vec2f) -> u32 {
    // No roads at all (`Tuning::roads_off`).
    if tuned(TUNED_ROADS_OFF) || road_table[0] == 0u {
        return 0u;
    }
    let longest = max(length(dqdx * metres), length(dqdy * metres));
    // How far the pixel reaches from its middle, east or north, units:
    // what decides the cell it reads.
    let reach = 0.5 * max(abs(dqdx.x) + abs(dqdy.x), abs(dqdx.y) + abs(dqdy.y));
    // The cells are looked up where the fragment is, held to the tile: a
    // fragment on the edge of a triangle at the tile's edge is shaded
    // where its pixel's middle is, which may be a hair outside, and is
    // still within the margin of the cell at the edge.
    let held = clamp(q, vec2f(0.0), vec2f(ROAD_SIDE - 1e-3));
    // Less than 1, so that a pixel whose share is not a number, as at
    // the horizon, walks no segment.
#if ROADS_SKIP
    if road_far_share(longest, metres.y) < 1.0 && road_paved_near(held) {
#else
    if road_far_share(longest, metres.y) < 1.0 {
#endif
        let cell = road_cell(held, min(reach, ROAD_REACH));
        return road_table[1] + cell.index * ROAD_CELL;
    }
    return 0u;
}

// The vehicles at a fragment (`road_traffic`): the sum over the
// segments of its cell `walk` (`road_walk`) that are on a route, where
// a segment covers the pixel or its lamps reach it. Only the segments
// that the cell marks as on a route are read (`road::grid`, a cell's
// word 3). `roads` takes the sum. The ground's shader works it out
// first, where it holds few other values: a GPU holds every fragment
// of a draw to the registers of its longest path, and inside `roads`
// the vehicles would make that path longer (deck/flights/README.md,
// "Read the shader registers"). `q`, `dqdx`, `dqdy`,
// `metres` and `night` as for `roads`; `position`, the fragment's
// relative to the camera.
fn road_vehicles(walk: u32, q: vec2f, dqdx: vec2f, dqdy: vec2f, metres: vec2f, night: bool, position: vec3f) -> Traffic {
    var vehicles = Traffic(vec4f(0.0), 0.0);
    // No segment on a route, or no vehicles (`Tuning::no_traffic`).
    if walk == 0u || road_table[walk + 3u] == 0u || tuned(TUNED_NO_TRAFFIC) || traffic_left_out(TRAFFIC_NO_WALK) {
        return vehicles;
    }
    let spacing = metres.y;
    let dx = dqdx * metres;
    let dy = dqdy * metres;
    let pixel = sqrt(abs(dx.x * dy.y - dx.y * dy.x)) + 1e-6;
    // How far from a road its vehicles' lamps may light a pixel
    // (`traffic_halo`), and how much of their light is their mean
    // (`traffic_far`).
    var halo = vec2f(0.0);
    var mean = 0.0;
    if night {
        mean = traffic_far(dx, dy);
        halo = traffic_halo(dx, dy, position) * (1.0 - mean);
    }
    let first = road_table[2] + road_table[walk];
    let count = road_table[walk + 1u] & 1023u;
    let segments = road_table[3];
    // The marked segments below 31, then each from 31 on where bit 31
    // is set, in the order of the cell's list.
    let routed = road_table[walk + 3u];
    var marked = routed & 0x7fffffffu;
    var rest = 31u;
    let end = select(31u, count, (routed >> 31u) == 1u);
    loop {
        var n = rest;
        if marked != 0u {
            n = countTrailingZeros(marked);
            marked &= marked - 1u;
        } else if rest < end {
            rest++;
        } else {
            break;
        }
        let s = segments + road_table[first + n] * ROAD_SEGMENT;
        let segment = road_segment(s);
        let entry = (segment.chain >> 16u) & 0x7fffu;
        if entry == 0u {
            continue;
        }
        let a = segment.a;
        let b = segment.b;
        let d = (q - a) * metres;
        let e = (b - a) * metres;
        let t = clamp(dot(d, e) / dot(e, e), 0.0, 1.0);
        let off = d - e * t;
        let distance = length(off);
        let half_width = segment.half_width;
        var normal = vec2f(-e.y, e.x) * inverseSqrt(dot(e, e));
        if distance > 1e-3 {
            normal = off / distance;
        }
        let footprint = abs(dot(dx, normal)) + abs(dot(dy, normal));
        let fade = road_fade(f32((segment.attributes >> 12u) & 15u), pixel, spacing);
        let cover = material_cover(distance, -half_width, half_width, footprint) * fade;
        let reached = cover > 0.0 || distance - half_width < traffic_reach(halo, dx, dy, normal);
        // A loop that runs once or not at all, so that the count of what
        // fragments run (`shader::instrument`) charges them only where
        // they run.
        for (var once = select(0u, 1u, reached); once > 0u; once--) {
            let these = road_traffic(s, entry, q, metres, dx, dy, night, position, halo, mean);
            vehicles.seen += these.seen * fade;
            vehicles.shadow += these.shadow * fade;
        }
    }
    return vehicles;
}

// Bodies are drawn by day only and lamps at night only, so one value
// holds either: the ground's shader holds five values from
// `road_vehicles` to `roads`.
struct Traffic {
    // By day, the bodies: their reflectance times how much of the pixel
    // they cover, and that cover. At night, the lamps' light seen at
    // the pixel, as `fs`'s colours are, and 0.
    seen: vec4f,
    // How much of the pixel is in the bodies' shadow, and not under a
    // body: 0 at night.
    shadow: f32,
}

// The vehicles of segment `s` (its first word in the table) at a
// fragment at `q`, whose segment and route segment are `entry`. As
// `roads` has them: `metres`, `dx` and `dy`; `night`; and `position`,
// the fragment's relative to the camera.
fn road_traffic(s: u32, entry: u32, q: vec2f, metres: vec2f, dx: vec2f, dy: vec2f, night: bool, position: vec3f, halo: vec2f, mean: f32) -> Traffic {
    var out = Traffic(vec4f(0.0), 0.0);
    let a = vec2f(road_float(s), road_float(s + 1u));
    let b = vec2f(road_float(s + 2u), road_float(s + 3u));
    let e = (b - a) * metres;
    let length_e = length(e);
    let tangent = e / length_e;
    let right = vec2f(tangent.y, -tangent.x);
    let d = (q - a) * metres;
    let t = dot(d, tangent);
    let across = dot(d, right);
    let fa = abs(dot(dx, tangent)) + abs(dot(dy, tangent));
    let fc = abs(dot(dx, right)) + abs(dot(dy, right));
    // By day only bodies, and only where a pixel is under a slot.
    let bodies = 1.0 - smoothstep(0.5 * TRAFFIC_SLOT, TRAFFIC_SLOT, fa);
    if !night && bodies <= 0.0 {
        return out;
    }
    let route = road_table[road_table[ROAD_ROUTES_WORD] + (entry - 1u) * 4u];
    let begins = road_table[road_table[ROAD_ROUTES_WORD] + (entry - 1u) * 4u + 1u];
    let change = bitcast<i32>(road_table[road_table[ROAD_ROUTES_WORD] + (entry - 1u) * 4u + 2u]);
    let classes = road_table[road_table[ROAD_ROUTES_WORD] + (entry - 1u) * 4u + 3u];
    if change == 0 || traffic_left_out(TRAFFIC_NO_DRAWING) {
        return out;
    }
    // Metres of route to a metre of segment, and the route's place here.
    let stretch = f32(change) / 256.0 / length_e;
    let s_here = begins + bitcast<u32>(i32(t / length_e * f32(change))) * 256u;
    let speed_class = classes & 255u;
    // A lane's volume, times its share where the route is wider than
    // usual (`road::grid::share_lanes`).
    let share = (classes >> 16u) & 255u;
    let volume = exp2(f32((classes >> 8u) & 255u) / 16.0) * select(f32(share) / 255.0, 1.0, share == 0u);
    let hour = road_styles.traffic.x;

    let attributes = road_table[s + 6u];
    let half_width = road_float(s + 4u);
    let lanes = max((attributes >> 4u) & 15u, 1u);
    let one_way = ((attributes >> 8u) & 1u) == 1u;
    let left = f32((attributes >> 20u) & 63u) * 0.2;
    let right_shoulder = f32((attributes >> 26u) & 63u) * 0.2;
    let lane_width = (2.0 * half_width - left - right_shoulder) / f32(lanes);
    let keep_left = road_table[ROAD_SIDE_WORD] == 1u;
    let edge = across + half_width - left;
    // How far across from a lane's middle its vehicles reach: half the
    // widest body, or the whole lane where the lamps are their mean.
    let strip = select(1.3, max(1.3, 0.5 * lane_width), mean > 0.0)
        // And how far their lamps light a pixel, across the road.
        + traffic_reach(halo, dx, dy, right);
    let first = u32(clamp(floor((edge - 0.5 * fc - strip) / lane_width), 0.0, f32(lanes - 1u)));
    let last = min(u32(clamp(floor((edge + 0.5 * fc + strip) / lane_width), 0.0, f32(lanes - 1u))), first + 7u);
    let each = lanes / 2u;
    // The octaves of super-slots the pixel reads, and how much of each.
    let wanted = log2(max(fa / TRAFFIC_SLOT, 1.0));
    let low = min(u32(floor(wanted)), TRAFFIC_MOST_OCTAVE);
    let high_share = select(fract(wanted), 0.0, low >= TRAFFIC_MOST_OCTAVE);
    // What depends on the view and the sun alone is worked out where it
    // is used, inside the loops, not held through them: a GPU holds
    // every fragment of the draw to the registers of its longest path
    // (`traffic_view`).
    for (var n = first; n <= last; n++) {
        // The lane from the median and its travel along the points, as
        // `road::traffic::lanes` has them.
        var lane = n;
        var travel = 1;
        if one_way {
            if keep_left {
                lane = lanes - 1u - n;
            }
        } else {
            let on_right = select(n >= each, n > each, (lanes & 1u) == 1u);
            let on_left = n < each;
            if !on_right && !on_left {
                continue;
            }
            lane = select(each - 1u - n, n - (lanes - each), on_right);
            travel = select(-1, 1, on_right != keep_left);
        }
        let middle = -half_width + left + (f32(n) + 0.5) * lane_width;
        // Nothing of this lane's vehicles reaches the pixel.
        if material_cover(across, middle - strip, middle + strip, fc) <= 0.0 {
            continue;
        }
        let lane_class = traffic_lane_class(speed_class, lane);
        let odometer = road_styles.traffic_odometers[lane_class / 4u][lane_class % 4u];
        // `road::traffic::density`.
        let flow = min(volume * hour, TRAFFIC_CAPACITY) / 3600.0;
        let p = min(flow / traffic_speed(lane_class) * TRAFFIC_SLOT, 1.0);
        if p <= 0.0 {
            continue;
        }
        // Far: the lane's mean light where it covers the pixel, its
        // vehicles' lamps spread over its area, without a slot read.
        // Over this segment's length alone: the next segment has the
        // rest, so a pixel across a joint has each lamp once.
        for (var once = select(0u, 1u, mean > 0.0 && !traffic_left_out(TRAFFIC_NO_MEAN)); once > 0u; once--) {
            let view = traffic_view(traffic_ground(position, normalize(-position)), tangent);
            let shown = traffic_shown(f32(travel) * view.z, view.y);
            let lane_cover = material_cover(across, middle - 0.5 * lane_width, middle + 0.5 * lane_width, fc)
                * material_cover(t, 0.0, length_e, fa);
            let per_area = mean * p / (TRAFFIC_SLOT * lane_width) * lane_cover;
            let area = abs(dx.x * dy.y - dx.y * dy.x) + 1e-9;
            out.seen += vec4f(traffic_lamps_seen(per_area * shown.x, view.y, TRAFFIC_WHITE, area, view.x)
                + traffic_lamps_seen(per_area * shown.y, TRAFFIC_TAIL, TRAFFIC_RED, area, view.x), 0.0);
        }
        if (night && mean >= 1.0) || traffic_left_out(TRAFFIC_NO_SLOTS) {
            continue;
        }
        let travel_s = select(-travel, travel, change > 0);
        let u = traffic_place(s_here, odometer, travel_s);
        let outer = lane > 0u || lanes == 1u || (!one_way && each == 1u);
        for (var step = 0u; step < 2u; step++) {
            let octave = low + step;
            let share = select(1.0 - high_share, high_share, step == 1u);
            // By day only the finest octave has bodies drawn.
            if share <= 0.0 || octave > TRAFFIC_MOST_OCTAVE || (!night && octave != 0u) {
                continue;
            }
            let bits = TRAFFIC_SLOT_SHIFT + octave;
            let unit = TRAFFIC_SLOT * f32(1u << octave);
            let k = u >> bits;
            let within = f32(u & ((1u << bits) - 1u)) / 65536.0;
            // The super-slots the pixel's footprint reaches, in metres of
            // route.
            let reach = (0.5 * fa + traffic_reach(halo, dx, dy, tangent)) * abs(stretch);
            let i0 = max(i32(floor((within - reach) / unit)), -2);
            let i1 = min(i32(floor((within + reach) / unit)), 2);
            let mask = select((1u << (32u - bits)) - 1u, 0xffffffffu, bits == 0u);
            let row = traffic_row(route, traffic_lane_word(lane, travel_s, octave));
            let chance = traffic_chance(p, octave);
            for (var i = i0; i <= i1; i++) {
                let v = traffic_vehicle(row, octave, (k + bitcast<u32>(i)) & mask, p, chance, outer);
                if !v.occupied {
                    continue;
                }
                // Its middle, m along the segment from the pixel; its
                // own, from the segment's beginning.
                let x = (f32(i) * unit + v.middle - within) / stretch;
                if t + x < 0.0 || t + x >= length_e {
                    continue;
                }
                let forward = f32(travel);
                // The lamps by night, the bodies by day: each a loop
                // that runs once or not at all, as in `roads`.
                for (var once = select(0u, 1u, night && !traffic_left_out(TRAFFIC_NO_LAMPS)); once > 0u; once--) {
                    let view = traffic_view(traffic_ground(position, normalize(-position)), tangent);
                    let shown = traffic_shown(forward * view.z, view.y);
                    // From metres east and north to pixels, and a
                    // pixel's area on the ground, m².
                    let area = abs(dx.x * dy.y - dx.y * dy.x) + 1e-9;
                    let to_pixels = mat2x2f(vec2f(dy.y, -dx.y), vec2f(-dy.x, dx.x)) * (1.0 / (dx.x * dy.y - dx.y * dy.x + 1e-12));
                    for (var end = 0u; end < 2u; end++) {
                        // Along from the pixel, m; intensity of a lamp, cd.
                        let lamp_x = select(x - forward * 0.5 * v.size.x, x + forward * 0.5 * v.size.x, end == 0u);
                        let lamp_cd = select(0.5 * TRAFFIC_TAIL * shown.y, 0.5 * view.y * shown.x, end == 0u);
                        if lamp_cd <= 0.0 {
                            continue;
                        }
                        // The lamp's light over the pixels, cd/m² times
                        // pixels.
                        let light = (1.0 - mean) * share * v.weight * lamp_cd / (area * view.x);
                        let colour = select(TRAFFIC_RED, TRAFFIC_WHITE, end == 0u);
                        let brightest = max(colour.r, max(colour.g, colour.b));
                        for (var side = -1.0; side <= 1.0; side += 2.0) {
                            let off = tangent * lamp_x + right * (middle + side * 0.5 * TRAFFIC_LAMP_APART * v.size.y - across);
                            let pixels = to_pixels * off;
                            let here = light * exp(-dot(pixels, pixels) / (2.0 * TRAFFIC_POINT * TRAFFIC_POINT)) / (2.0 * PI * TRAFFIC_POINT * TRAFFIC_POINT);
                            out.seen += vec4f(colour * min(here, TRAFFIC_GLARE / (frame.exposure.x * brightest)), 0.0);
                        }
                    }
                }
                for (var once = select(0u, 1u, !night && octave == 0u); once > 0u; once--) {
                    let along = material_cover(0.0, x - 0.5 * v.size.x, x + 0.5 * v.size.x, fa);
                    let wide = material_cover(across, middle - 0.5 * v.size.y, middle + 0.5 * v.size.y, fc);
                    let cover = along * wide * share * bodies;
                    var colour = traffic_paint(v.paint);
                    if v.kind == 2u {
                        // A truck's box is white.
                        colour = vec3f(0.6);
                    }
                    var glass = 0.0;
                    if v.kind <= 1u {
                        // The windscreen and the rear window.
                        let front = x + forward * 0.5 * v.size.x;
                        let screen = front - forward * 0.30 * v.size.x;
                        let rear = front - forward * 0.85 * v.size.x;
                        let inner = material_cover(across, middle - 0.42 * v.size.y, middle + 0.42 * v.size.y, fc);
                        glass = inner * (material_cover(0.0, screen - 0.08 * v.size.x, screen + 0.08 * v.size.x, fa)
                            + material_cover(0.0, rear - 0.05 * v.size.x, rear + 0.05 * v.size.x, fa)) * share * bodies;
                    }
                    out.seen += vec4f(colour * (cover - glass) + TRAFFIC_GLASS * glass, cover);
                    let sun = traffic_ground(position, frame.sun_dir.xyz);
                    if sun.z > 0.05 {
                        // The shadow: the body swept away from the sun by
                        // its height.
                        let h = TRAFFIC_HEIGHTS[v.kind];
                        let shift = -sun.xy / max(sun.z, 0.05);
                        let sa = dot(shift, tangent) * h;
                        let sc = dot(shift, right) * h;
                        let shade = material_cover(0.0, min(x, x + sa) - 0.5 * v.size.x, max(x, x + sa) + 0.5 * v.size.x, fa)
                            * material_cover(across, min(middle, middle + sc) - 0.5 * v.size.y, max(middle, middle + sc) + 0.5 * v.size.y, fc);
                        out.shadow += max(shade * share * bodies - cover, 0.0);
                    }
                }
            }
        }
    }
    return out;
}

// A direction `v` at a fragment at `position`, relative to the camera,
// in east, north and up there. The vehicles work it out where they use
// it, not hold it through their loops (`traffic_view`).
fn traffic_ground(position: vec3f, v: vec3f) -> vec3f {
    let up = normalize(position + frame.up.xyz * frame.sphere.x);
    return vec3f(dot(v, frame.ground_east.xyz), dot(v, frame.ground_north.xyz), dot(v, up));
}

// The far field's vehicles (`road::grid`, "The far field's
// vehicles"): for the four cells nearest `q` at the levels on either
// side of `level`, weighted between them, the cell's vehicles spread
// evenly over its strip, box-filtered by the pixel's footprint `dx`,
// `dy` (m). `fades` weights the groups of fading (`road_fade`), a byte
// each: one register through the loop, worked out once; `eye` is the view,
// flat, east and north, a unit vector, and in z the head lamps'
// intensity towards it (`traffic_view`). Vehicles a square metre at an
// hour share of 1, times the head lamps they show in x and the tail
// lamps in y (`traffic_shown`). One loop over the eight
// cells, whose count the compiler cannot know: unrolled, it held every
// cell's words at once (registers.json).
fn road_far_vehicles(q: vec2f, level: f32, metres: vec2f, dx: vec2f, dy: vec2f, fades: u32, eye: vec3f) -> vec2f {
    let cells = select(4u, 8u, fract(level) > 0.0 && level < 6.0);
    var out = vec2f(0.0);
    for (var n = 0u; n < cells; n++) {
        // The level and its weight worked out here, not held through
        // the loop.
        let at_level = u32(floor(level)) + n / 4u;
        let side = ROAD_FAR >> at_level;
        let size = ROAD_SIDE / f32(side) * metres;
        let near = clamp(vec2u(floor(q / ROAD_SIDE * f32(side) - 0.5)), vec2u(0u), vec2u(side - 1u));
        let cell = min(near + vec2u(n & 1u, (n >> 1u) & 1u), vec2u(side - 1u));
        // Cells before this level, as `road_far_street` counts them;
        // `road::grid::encode_vehicles`.
        let before = (ROAD_FAR * ROAD_FAR * 4u - side * side * 4u) / 3u;
        let word = road_table[ROAD_VEHICLES_WORD] + 3u * (before + cell.y * side + cell.x);
        // The cell's first word alone where it has no vehicles.
        let head = road_table[word];
        if (head & 0xffffu) == 0u {
            continue;
        }
        let shares = unpack4x8unorm(road_table[word + 1u]);
        let per_hectare = unpack2x16float(head).x * dot(vec4f(shares.xyz, max(1.0 - shares.x - shares.y - shares.z, 0.0)), unpack4x8unorm(fades));
        if !(per_hectare > 0.0) {
            continue;
        }
        let tail = road_table[word + 2u];
        let angle = f32(((head >> 24u) << 3u) | ((tail >> 25u) & 7u)) * (PI / 2048.0) - 0.5 * PI;
        let axis = vec2f(cos(angle), sin(angle));
        let across_axis = vec2f(-axis.y, axis.x);
        let extent = 4.0 * exp2(-vec2f(unpack4x8unorm(tail).z, shares.w) * (255.0 / 16.0)) * size.y;
        let offset = q * metres - (vec2f(cell) + 0.5 + 0.5 * unpack4x8snorm(tail).xy) * size;
        let cover = material_cover(dot(offset, axis), -0.5 * extent.x, 0.5 * extent.x, abs(dot(dx, axis)) + abs(dot(dy, axis)))
            * material_cover(dot(offset, across_axis), -0.5 * extent.y, 0.5 * extent.y, abs(dot(dx, across_axis)) + abs(dot(dy, across_axis)));
        // Vehicles a square metre of the strip: the cell's, over it,
        // weighted by its level's share.
        let weight = select(1.0 - fract(level), fract(level), n >= 4u);
        let vehicles = weight * per_hectare * 1e-4 * size.x * size.y / max(extent.x * extent.y, 1.0) * cover;
        // The lamps the cell's vehicles show the eye (`traffic_shown`):
        // their ways spread evenly about the axis as their alignment
        // says, a share along it by the mean way and the rest the other
        // way (`road::traffic::lamp_table`).
        let spread = tail >> 28u;
        let along = 0.5 + 0.5 * clamp(unpack4x8snorm(head).z / road_styles.traffic_ways[spread >> 2u][spread & 3u], -1.0, 1.0);
        out += vehicles * traffic_shown_spread(dot(axis, eye.xy), along, eye.z, spread);
    }
    return out;
}

// Whether the four cells nearest `q` at either level beside `level`
// have any vehicles (`road_far_vehicles`).
fn road_far_any(q: vec2f, level: f32) -> bool {
    var any = 0u;
    for (var at_level = u32(floor(level)); at_level <= min(u32(ceil(level)), 6u); at_level++) {
        let side = ROAD_FAR >> at_level;
        let near = clamp(vec2u(floor(q / ROAD_SIDE * f32(side) - 0.5)), vec2u(0u), vec2u(side - 1u));
        let before = (ROAD_FAR * ROAD_FAR * 4u - side * side * 4u) / 3u;
        any |= road_table[road_table[ROAD_VEHICLES_WORD] + 3u * (before + near.y * side + near.x) + 2u] >> 24u;
    }
    return (any & 1u) != 0u;
}

// The vehicles' lamps where the far field has the pixel, at night.
// `roads` takes its share of the pixel from here (`road_far_share`)
// and the rest from the lanes (`road_traffic`), so the light is the
// same where the one hands over to the other. Each cell's vehicles lie
// evenly on its strip, the rectangle of their mean place and spread:
// on the road where the cell holds one road. Their light is that of a
// lane's lamps far off (`mean` in `road_traffic`, `traffic_lamps_seen`).
// A cell's vehicles show their lamps as the lanes' do, by their ways'
// spread about its axis (`road_far_vehicles`, `traffic_shown`). `q` and
// `metres` as for `roads`, `dx` and `dy` the pixel's sides, m; `level`
// the far field's; `pixel` the pixel's size, m; `position`, the fragment's relative to
// the camera.
fn road_far_traffic(q: vec2f, dx: vec2f, dy: vec2f, metres: vec2f, level: f32, pixel: f32, position: vec3f) -> vec3f {
    if road_table[ROAD_VEHICLES_WORD] == 0u || tuned(TUNED_NO_TRAFFIC) {
        return vec3f(0.0);
    }
    // Nothing more where neither level's four cells have vehicles: the
    // last byte of the first cell's third word (`road::grid`).
    if !road_far_any(q, level) {
        return vec3f(0.0);
    }
    let eye = traffic_ground(position, normalize(-position));
    let fades = pack4x8unorm(vec4f(
        road_fade(0.0, pixel, metres.y),
        road_fade(1.0, pixel, metres.y),
        road_fade(2.0, pixel, metres.y),
        road_fade(3.0, pixel, metres.y),
    ));
    let lamps = road_far_vehicles(q, level, metres, dx, dy, fades, vec3f(eye.xy / (length(eye.xy) + 1e-4), traffic_view(eye, vec2f(1.0, 0.0)).y));
    if !(lamps.x + lamps.y > 0.0) {
        return vec3f(0.0);
    }
    let view = traffic_view(eye, vec2f(1.0, 0.0));
    let hour = road_styles.traffic.x;
    let area = abs(dx.x * dy.y - dx.y * dy.x) + 1e-9;
    return traffic_lamps_seen(hour * lamps.x, view.y, TRAFFIC_WHITE, area, view.x)
        + traffic_lamps_seen(hour * lamps.y, TRAFFIC_TAIL, TRAFFIC_RED, area, view.x);
}

// The mean light of vehicles' lamps as the points show them: `per_area`
// vehicles a square metre, each with two lamps of `cd` in all towards
// the eye, in `colour`, on a pixel of `area` m² seen at the cosine
// `view_x` from the zenith. A point is a Gaussian blur of σ =
// `TRAFFIC_POINT` pixels whose light stops at `C`, `TRAFFIC_GLARE`
// (`road_traffic`). A lamp whose blur would peak at P > C is a disc at
// C as far as P e^(-r²/2σ²) = C, and the blur beyond: 2πσ² C (1 +
// ln(P / C)) over the pixels in all, against 2πσ² P unheld. The mean
// of the lamps over the lanes and over the far field gives each lamp
// that much, and is as bright as the points beside it.
fn traffic_lamps_seen(per_area: f32, cd: f32, colour: vec3f, area: f32, view_x: f32) -> vec3f {
    // A lamp's light over the pixels, cd/2 over area × view_x; and the
    // most it has unheld, 2πσ² C.
    let brightest = max(colour.r, max(colour.g, colour.b));
    let most = 2.0 * PI * TRAFFIC_POINT * TRAFFIC_POINT * TRAFFIC_GLARE / (frame.exposure.x * brightest);
    let lamp = 0.5 * cd / (view_x * area);
    let shown = select(most * (1.0 + log(lamp / most)), lamp, lamp <= most);
    // Two lamps a vehicle, per_area × area vehicles on the pixel.
    return colour * (per_area * 2.0 * area * shown);
}

// What the view gives a lane whose way is `tangent`, east and north:
// x, the cosine of the view from the zenith, no less than 0.05; y, the
// low beams' intensity towards the eye, cd, by its angle above them,
// Table XIX's bounds at 1 and at 10 degrees up; z, the cosine of the
// angle between the way and the view, flat.
fn traffic_view(eye: vec3f, tangent: vec2f) -> vec3f {
    let head_cd = mix(TRAFFIC_HEAD_LOW, TRAFFIC_HEAD_HIGH, smoothstep(sin(radians(1.0)), sin(radians(10.0)), eye.z));
    let eye_flat = length(eye.xy) + 1e-4;
    return vec3f(max(eye.z, 0.05), head_cd, dot(eye.xy, tangent) / eye_flat);
}

// How much of its head and of its tail lamps' intensity a vehicle
// shows the eye, x and y, 0 to 1 (`road::traffic`, "Lamps by the
// view"): `c` is the cosine of the angle between its way and the view,
// flat, and `head_cd` is `traffic_view`'s y. Near the horizon the lamps
// aim along the way, so a road seen across shows few; from 10 degrees
// up, heads ahead and tails behind. Worked out from the points of
// `road::traffic::HEAD` and `TAIL`, which row 15 of the table holds;
// so no read per lamp.
fn traffic_shown(c: f32, head_cd: f32) -> vec2f {
    let angle = degrees(acos(clamp(c, -1.0, 1.0)));
    let head = select(
        select(mix(0.128, 0.0, saturate((angle - 8.0) / 12.0)), mix(0.27, 0.128, (angle - 4.0) / 4.0), angle < 8.0),
        mix(1.0, 0.27, angle / 4.0),
        angle < 4.0,
    );
    let back = 180.0 - angle;
    let tail = select(
        select(mix(0.15, 0.025, saturate((back - 20.0) / 60.0)) * saturate((90.0 - back) / 10.0), mix(0.4, 0.15, (back - 10.0) / 10.0), back < 20.0),
        mix(1.0, 0.4, back / 10.0),
        back < 10.0,
    );
    let ahead = smoothstep(-0.3, 0.3, c);
    return mix(vec2f(head, tail), vec2f(ahead, 1.0 - ahead), traffic_up(head_cd));
}

// How far the view is from near the horizon to 10 degrees up, 0 to 1,
// from `traffic_view`'s y.
fn traffic_up(head_cd: f32) -> f32 {
    return saturate((TRAFFIC_HEAD_LOW - head_cd) / (TRAFFIC_HEAD_LOW - TRAFFIC_HEAD_HIGH));
}

// The same for vehicles whose ways spread evenly about an axis at the
// cosine `c` to the view, as row `spread` of the lamps' table gives
// (`road::traffic::lamp_table`): a share `along` of them along it and
// the rest the other way. One angle; the other way's is its
// supplement, the table's mirror.
fn traffic_shown_spread(c: f32, along: f32, head_cd: f32, spread: u32) -> vec2f {
    let angle = degrees(acos(clamp(c, -1.0, 1.0))) / TRAFFIC_LAMP_STEP;
    let n = min(u32(angle), TRAFFIC_LAMP_ANGLES - 2u);
    let f = angle - f32(n);
    let row = spread * TRAFFIC_LAMP_ANGLES;
    let last = TRAFFIC_LAMP_ANGLES - 1u;
    let along_way = mix(traffic_lamp(row + n), traffic_lamp(row + n + 1u), f);
    let against = mix(traffic_lamp(row + last - n), traffic_lamp(row + last - n - 1u), f);
    let lamps = mix(against, along_way, along);
    return mix(lamps.xy, lamps.zw, traffic_up(head_cd));
}

// An entry of the lamps' table: four halves in two words.
fn traffic_lamp(at: u32) -> vec4f {
    let row = road_styles.traffic_lamps[at >> 1u];
    let pair = select(row.xy, row.zw, (at & 1u) == 1u);
    return vec4f(unpack2x16float(pair.x), unpack2x16float(pair.y));
}

// The lamps' table's steps (`road::traffic::LAMP_STEP`, `LAMP_ANGLES`).
const TRAFFIC_LAMP_STEP = 2.0;
const TRAFFIC_LAMP_ANGLES = 91u;

// How far from a pixel a vehicle's lamp may be and still light it, for
// `traffic_reach`: x, in any direction, m, three of its blurs
// (`road_traffic`) on the pixel's longer side; y, in pixels, where the
// blur of the brightest lamp at the fragment, at `position` relative to
// the camera, falls to TRAFFIC_FAINT.
fn traffic_halo(dx: vec2f, dy: vec2f, position: vec3f) -> vec2f {
    let view = traffic_view(traffic_ground(position, normalize(-position)), vec2f(1.0, 0.0));
    let area = abs(dx.x * dy.y - dx.y * dy.x) + 1e-9;
    let peak = 0.5 * view.y * TRAFFIC_WHITE.b * frame.exposure.x / (area * view.x * 2.0 * PI * TRAFFIC_POINT * TRAFFIC_POINT);
    return TRAFFIC_POINT * vec2f(3.0 * max(length(dx), length(dy)), sqrt(2.0 * max(log(peak / TRAFFIC_FAINT), 0.0)));
}

// The same along the unit vector `way`, m. A blur is round in the
// picture, so on the ground it is an ellipse, long only the way the
// pixel is: a lamp that is farther than this along any one way does not
// light the pixel.
fn traffic_reach(halo: vec2f, dx: vec2f, dy: vec2f, way: vec2f) -> f32 {
    return min(halo.x, halo.y * length(vec2f(dot(dx, way), dot(dy, way))));
}

// How much of the lamps' light a pixel takes as their mean over the
// lanes, 0 to 1: none where its longer side is under `TRAFFIC_POINTS`
// slots, all where it is over `TRAFFIC_MEAN` slots, mixed between. A
// pixel that long holds lamps of many vehicles, which no one sees
// apart: their mean lights only the pixels the lanes cover, and no slot
// is read.
fn traffic_far(dx: vec2f, dy: vec2f) -> f32 {
    let slots = max(length(dx), length(dy)) / TRAFFIC_SLOT;
    return smoothstep(TRAFFIC_POINTS, TRAFFIC_MEAN, slots);
}
