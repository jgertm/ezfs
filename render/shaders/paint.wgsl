// What is laid on the ground: pavement and the paint on it, as flat
// shapes in a plan (`landmark::paint` has the format and the reasons).
// The terrain's shader asks `paint_at` what covers each pixel of
// ground it draws, so pavement is on the drawn ground at every level
// of detail and costs no triangles.
//
// The arithmetic of `paint_side` and `paint_cover` is that of `side`
// and `Shape::cover` in landmark/src/paint.rs, which the tests hold to
// what a stripe and a seam must do.

// A sheet in sight.
struct PaintSheet {
    // The plan's origin relative to the camera, m.
    origin: vec4f,
    // The plan's east and north, unit vectors.
    east: vec4f,
    north: vec4f,
    // West, south, east and north of everything on it, plan
    // coordinates, m.
    bounds: vec4f,
}

// How many sheets may be in sight at once. Mirrored in render/src/paint.rs.
const MAX_SHEETS = 4u;

struct Paints {
    // x: how many sheets.
    count: vec4u,
    // Where each sheet's words begin.
    base: vec4u,
    sheets: array<PaintSheet, MAX_SHEETS>,
}

@group(2) @binding(0) var<uniform> paints: Paints;
@group(2) @binding(1) var<storage, read> paint_words: array<u32>;

const PAINT_ASPHALT = 0u;
const PAINT_CONCRETE = 1u;
const PAINT_WHITE = 2u;
const PAINT_YELLOW = 3u;
const PAINT_BLACK = 4u;

// Words to a level in a sheet's table: `landmark::paint::LEVEL_WORDS`.
const PAINT_LEVEL = 6u;

// What covers a point of the ground.
struct Painted {
    // How much of the pixel is paved, and with what: PAINT_ASPHALT or
    // PAINT_CONCRETE.
    paved: f32,
    surface: u32,
    // The paint on it: its reflectance, weighted by how much of the
    // pavement in the pixel each colour covers, and how much they
    // cover of it together.
    paint: vec4f,
    // Where the point is on its sheet, m, and a pixel's size there:
    // what the pavement's material is laid out by.
    at: vec2f,
    footprint: vec2f,
}

fn paint_float(at: u32) -> f32 {
    return bitcast<f32>(paint_words[at]);
}

// How far `p` is inside the line from `a` to `b`, positive to its
// left, worked out from the lesser corner to the greater so that the
// two triangles either side of a seam get exactly opposite numbers.
// y: 1 if the corners were swapped.
fn paint_side(a: vec2f, b: vec2f, p: vec2f) -> vec2f {
    let swapped = a.x > b.x || (a.x == b.x && a.y > b.y);
    let lesser = select(a, b, swapped);
    let greater = select(b, a, swapped);
    let along = greater - lesser;
    let d = (along.x * (p.y - lesser.y) - along.y * (p.x - lesser.x)) / length(along);
    return vec2f(select(d, -d, swapped), f32(swapped));
}

// How much of a pixel at `p` the shape at `at` covers; `dx` and `dy`
// are a pixel's two sides on the ground.
fn paint_cover(at: u32, p: vec2f, dx: vec2f, dy: vec2f) -> f32 {
    var corners: array<vec2f, 4>;
    for (var n = 0u; n < 4u; n++) {
        corners[n] = vec2f(paint_float(at + 2u * n), paint_float(at + 2u * n + 1u));
    }
    // Nothing of a pixel that is further from the shape's box than
    // half its reach.
    let half = 0.5 * (abs(dx) + abs(dy));
    let least = min(min(corners[0], corners[1]), min(corners[2], corners[3]));
    let most = max(max(corners[0], corners[1]), max(corners[2], corners[3]));
    if any(p < least - half) || any(p > most + half) {
        return 0.0;
    }
    let soft = paint_words[at + 8u] >> 8u;
    var sides: array<f32, 4>;
    for (var n = 0u; n < 4u; n++) {
        let a = corners[n];
        let b = corners[(n + 1u) % 4u];
        if all(a == b) {
            sides[n] = 1.0;
            continue;
        }
        let d = paint_side(a, b, p);
        if ((soft >> n) & 1u) == 1u {
            let normal = normalize(vec2f(a.y - b.y, b.x - a.x));
            let reach = abs(dot(dx, normal)) + abs(dot(dy, normal)) + 1e-6;
            sides[n] = clamp(0.5 + d.x / reach, 0.0, 1.0);
        } else if d.y > 0.5 {
            // The other triangle of the seam has the point on it.
            sides[n] = f32(d.x > 0.0);
        } else {
            sides[n] = f32(d.x >= 0.0);
        }
    }
    return max(sides[0] + sides[2] - 1.0, 0.0) * max(sides[1] + sides[3] - 1.0, 0.0);
}

// The reflectance of a colour of paint, as worn paint on pavement is:
// materials.wgsl says where the numbers are from.
fn paint_colour(kind: u32) -> vec3f {
    switch kind {
        case PAINT_WHITE: { return vec3f(0.6); }
        case PAINT_YELLOW: { return vec3f(0.55, 0.38, 0.03); }
        default: { return vec3f(0.03); }
    }
}

// How many samples a pixel takes along its long side at most.
const PAINT_SAMPLES = 4.0;

// The finest level of the sheet at `base` whose lists serve a sample
// that reaches `reach` metres; the number of levels if none does.
fn paint_level(base: u32, reach: f32) -> u32 {
    let levels = paint_words[base + 1u];
    var level = 0u;
    while level < levels && reach > paint_float(base + 8u + PAINT_LEVEL * level + 5u) {
        level++;
    }
    return level;
}

// What covers the ground at `position`, relative to the camera, where
// a pixel's sides on the ground are `ddx` and `ddy`.
//
// A pixel that grazes the ground is long and thin there. It is taken
// as up to PAINT_SAMPLES pieces along its long side, each no longer
// than four times its width where that many are enough, and each
// reads the lists its own size asks for: an apron's edge 100 m ahead
// is then drawn from the lists that have it as surveyed. What a pixel
// pays for is the lists it walks, so no more pieces are taken than
// bring the lists down to the two finest levels: a piece that would
// still need a coarser one gains nothing a pixel that long can show,
// and the pixel is taken whole, with one walk.
fn paint_at(position: vec3f, ddx: vec3f, ddy: vec3f) -> Painted {
    var out = Painted(0.0, PAINT_ASPHALT, vec4f(0.0), vec2f(0.0), vec2f(1.0));
    for (var s = 0u; s < min(paints.count.x, MAX_SHEETS); s++) {
        let sheet = paints.sheets[s];
        let offset = position - sheet.origin.xyz;
        let p = vec2f(dot(offset, sheet.east.xyz), dot(offset, sheet.north.xyz));
        let dx = vec2f(dot(ddx, sheet.east.xyz), dot(ddx, sheet.north.xyz));
        let dy = vec2f(dot(ddy, sheet.east.xyz), dot(ddy, sheet.north.xyz));
        // The pixel's long side and its short one.
        let x_longer = dot(dx, dx) > dot(dy, dy);
        let long = select(dy, dx, x_longer);
        let short = select(dx, dy, x_longer);
        let whole = length(long);
        let across = length(short);
        // Half the pixel's reach either side of its middle: no shape
        // further off covers any of it.
        let lo = sheet.bounds.xy - 0.5 * (whole + across);
        let hi = sheet.bounds.zw + 0.5 * (whole + across);
        if p.x < lo.x || p.y < lo.y || p.x > hi.x || p.y > hi.y {
            continue;
        }
        let base = paints.base[s];
        let shapes = base + paint_words[base + 2u];
        let levels = paint_words[base + 1u];
        var samples = clamp(ceil(whole / (4.0 * max(across, 1e-4))), 1.0, PAINT_SAMPLES);
        // How far a sample reaches across any line: a shape covers
        // some of it only within half that of its middle.
        var level = paint_level(base, whole / samples + across);
        if level > 1u && samples > 1.0 {
            samples = 1.0;
            level = paint_level(base, whole + across);
        }
        let piece = long / samples;
        var paved = 0.0;
        var paint = vec4f(0.0);
        for (var k = 0.0; k < samples; k += 1.0) {
            let q = p + long * ((k + 0.5) / samples - 0.5);
            // The one list above the levels, unless a level serves.
            var first = base + paint_words[base + 3u] + 1u;
            var last = first + paint_words[base + paint_words[base + 3u]];
            if level < levels {
                if q.x < sheet.bounds.x || q.y < sheet.bounds.y || q.x >= sheet.bounds.z || q.y >= sheet.bounds.w {
                    // Beyond the cells, and too small a sample to reach them.
                    continue;
                }
                let t = base + 8u + PAINT_LEVEL * level;
                let cell = paint_float(t);
                let columns = paint_words[t + 1u];
                let rows = paint_words[t + 2u];
                let column = min(u32((q.x - sheet.bounds.x) / cell), columns - 1u);
                let row = min(u32((q.y - sheet.bounds.y) / cell), rows - 1u);
                let cells = base + paint_words[t + 3u] + row * columns + column;
                let lists = base + paint_words[t + 4u];
                first = lists + paint_words[cells];
                last = lists + paint_words[cells + 1u];
            }
            var sample_paved = 0.0;
            var sample_paint = vec4f(0.0);
            for (var n = first; n < last; n++) {
                let at = shapes + 9u * paint_words[n];
                let cover = paint_cover(at, q, piece, short);
                if cover <= 0.0 {
                    continue;
                }
                let kind = paint_words[at + 8u] & 0xffu;
                if kind <= PAINT_CONCRETE {
                    // Triangles of one area share no pixel but along
                    // their outer edges, where the most covered speaks
                    // for all.
                    if cover > sample_paved {
                        sample_paved = cover;
                        out.surface = kind;
                    }
                } else {
                    // Later paint over earlier.
                    sample_paint = sample_paint * (1.0 - cover) + vec4f(paint_colour(kind), 1.0) * cover;
                }
            }
            paved += sample_paved;
            // Paint is on pavement, or nowhere.
            paint += sample_paint * sample_paved;
        }
        if paved > 0.0 && paved / samples > out.paved {
            out.paved = paved / samples;
            // As a share of the pavement it is on.
            out.paint = paint / paved;
            out.at = p;
            out.footprint = vec2f(length(dx), length(dy));
        }
    }
    return out;
}
