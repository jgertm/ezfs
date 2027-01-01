// What the landmarks' draws share: the mesh's uniform, its vertices, and
// how a part thinner than what is drawn whole is widened to it and
// faded. landmark.wgsl draws them as the camera sees them, where that is
// a pixel; landmark_shadow.wgsl as the sun does, into the cascades of
// its shadow maps, where it is a texel (render/src/shadow.rs).

// Two kinds of draw use these: one landmark at a time, its origin and
// lines in a uniform; and, with BATCH, every tile of the map's bridges
// at once (render/src/bridges.rs), where each vertex's `material`
// carries its deck's slot above the eighth bit, and the deck's tile
// origin, lines and fading are looked up in tables by it.

#if BATCH
// A deck: its first line and how many, its tile's slot; the pixel
// sizes, m, where it begins to fade with its road and is gone.
struct BridgePart {
    lines: vec4u,
    fade: vec4f,
}

@group(1) @binding(0) var<storage, read> bridge_parts: array<BridgePart>;
@group(1) @binding(1) var<storage, read> bridge_lines: array<PaintedLine>;
// The tile's slot in `lines.z`; over it, a building's block
// (`render::bridges::Building::block_word`).
const BRIDGE_SLOT = 32767u;
// Each tile's origin relative to the camera; and how much its buildings
// have the colours of their blocks (`Renderer::ease_buildings`).
@group(1) @binding(2) var<storage, read> bridge_tiles: array<vec4f>;

fn landmark_eased(tag: u32) -> vec2f {
    // `render::bridges::Eased::word`.
    let word = bridge_tiles[bridge_parts[tag].lines.z & BRIDGE_SLOT].w;
    let scale = floor(word);
    return vec2f((word - scale) / 0.99, scale / 256.0);
}

fn landmark_offset(tag: u32) -> vec3f {
    return bridge_tiles[bridge_parts[tag].lines.z & BRIDGE_SLOT].xyz;
}

// How much is left of a deck where a pixel on the ground is `pixel`
// metres: it goes with the road it carries (`road::rules::fade`).
fn landmark_fade(tag: u32, pixel: f32) -> f32 {
    let fade = bridge_parts[tag].fade;
    return 1.0 - smoothstep(fade.x, fade.y, pixel);
}

// A batched landmark has no regional window luminance of its own: its
// part's is that of no building, 0 (`render::gpu::upload_landmark`).
fn landmark_window(tag: u32) -> f32 {
    return bridge_parts[tag].fade.w;
}

fn landmark_line_count(tag: u32) -> u32 {
    return min(bridge_parts[tag].lines.y, MAX_LINES);
}

fn landmark_line(tag: u32, n: u32) -> PaintedLine {
    return bridge_lines[bridge_parts[tag].lines.x + n];
}
#else
struct Landmark {
    // The mesh's origin relative to the camera; w: how many lines.
    offset: vec4f,
    lines: array<PaintedLine, MAX_LINES>,
    // Its roadway lights: each head's middle from the mesh's origin, m,
    // and its lumens; then how many, and their white
    // (`render::landmark::Lamps`).
    lamps: array<vec4f, MAX_LAMPS>,
    lamp_info: vec4f,
    // The line the heads are sorted along (`render::landmark::lamp_order`).
    lamp_axis: vec4f,
    // x: a lit window's luminance in the regional buildings about it,
    // cd/m² (`render::landmark::Uniform::window`).
    window: vec4f,
}

const MAX_LAMPS = 96u;

@group(1) @binding(0) var<uniform> landmark: Landmark;

fn landmark_offset(tag: u32) -> vec3f {
    return landmark.offset.xyz;
}

fn landmark_fade(tag: u32, pixel: f32) -> f32 {
    return 1.0;
}

// A lit window's luminance in the regional buildings about the landmark, cd/m².
fn landmark_window(tag: u32) -> f32 {
    return landmark.window.x;
}

fn landmark_line_count(tag: u32) -> u32 {
    return min(u32(landmark.offset.w), MAX_LINES);
}

fn landmark_line(tag: u32, n: u32) -> PaintedLine {
    return landmark.lines[n];
}
#endif

// How the paint of a part's lines covers a point of a road surface: its
// reflectance in rgb, each line's weighted by its cover, and the cover
// of them all in a. Each line is read where it is used: a copy of them all
// in a variable is memory that the Deck's GPU sets aside for every group of
// fragments, those with no line too, and it then runs fewer groups.
fn material_lines(tag: u32, texture: vec2f, footprint: vec2f) -> vec4f {
    var paint = vec4f(0.0);
    let count = landmark_line_count(tag);
    for (var n = 0u; n < count; n++) {
        let line = landmark_line(tag, n);
        var cover = material_cover(texture.y, line.place.x - line.place.y, line.place.x + line.place.y, footprint.y);
        if line.place.z > 0.0 {
            cover *= material_cover_repeating(texture.x - line.paint.x, line.place.w, line.place.z, footprint.x);
        }
        paint += vec4f(line.paint.yzw, 1.0) * cover;
    }
    return paint / max(paint.a, 1.0);
}

struct VsIn {
    // Relative to the mesh's origin.
    @location(0) position: vec3f,
    // How far the cross-section the vertex is part of reaches from its
    // middle, along its two axes.
    @location(1) reach_right: vec3f,
    @location(2) reach_up: vec3f,
    // xy: where the vertex is in the cross-section, -1 to 1 of each
    // reach. z: half the part's length along its axis, m.
    @location(3) place: vec3f,
    // xyz: the surface normal. w: how much of the sky the vertex sees.
    @location(4) normal_light: vec4f,
    // Along and across, m.
    @location(5) texture: vec2f,
    // The material in the low eight bits; above, the deck's slot for
    // BATCH.
    @location(6) material: u32,
}

#if PLACED
struct Placement {
    @location(7) translation: vec3f,
    @location(8) ordinal: u32,
    @location(9) rotation: vec4f,
    @location(10) scale: vec3f,
}

fn placed_rotate(q: vec4f, v: vec3f) -> vec3f {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

fn placed_vertex(raw: VsIn, p: Placement) -> VsIn {
    if p.scale.x == 0.0 { return raw; }
    var v = raw;
    var rotation = p.rotation;
    let material = raw.material & 255u;
    if material == 78u || material == 79u {
        let wind = frame.turbine[4].zw;
        let yaw = 0.5 * atan2(wind.y, wind.x);
        let q = vec4f(0.0, 0.0, sin(yaw), cos(yaw));
        var turn = q;
        if material == 79u {
            let family = u32(raw.texture.x);
            // The bits taken a component at a time: Firefox's Metal refuses a
            // cast of the struct's packed vec3f to a vec3u ("of different size").
            let phase = noise_hash3(NOISE_TURBINE_PHASE, vec3u(bitcast<u32>(p.translation.x), bitcast<u32>(p.translation.y), bitcast<u32>(p.translation.z)));
            let a = 0.5 * (frame.turbine[family / 4u][family % 4u]
                + 6.2831853 * f32(phase >> 8u) / 16777216.0);
            turn = vec4f(q.w*sin(a), q.z*sin(a), q.z*cos(a), q.w*cos(a));
        }
        rotation = vec4f(rotation.w * turn.xyz + turn.w * rotation.xyz + cross(rotation.xyz, turn.xyz),
                         rotation.w * turn.w - dot(rotation.xyz, turn.xyz));
    }
    v.position = p.translation + placed_rotate(rotation, p.scale * raw.position);
    v.reach_right = placed_rotate(rotation, p.scale * raw.reach_right);
    v.reach_up = placed_rotate(rotation, p.scale * raw.reach_up);
    v.normal_light = vec4f(normalize(placed_rotate(rotation, raw.normal_light.xyz / p.scale)), raw.normal_light.w);
    v.place.z *= length(p.scale * part_axis(raw));
    return v;
}
#endif

// The vertex's place in its cross-section, from the middle of it.
fn from_middle(in: VsIn) -> vec3f {
    return in.place.x * in.reach_right + in.place.y * in.reach_up;
}

// The axis the part runs along.
fn part_axis(in: VsIn) -> vec3f {
    return normalize(cross(in.reach_up, in.reach_right) + vec3f(1e-12, 0.0, 0.0));
}

// How far the part reaches either way from its middle across a line of
// sight `sight`, square to its axis: half its thickness as seen from
// there. `aside` is a direction across the sight for a part seen end on.
fn half_thickness(in: VsIn, sight: vec3f, aside: vec3f) -> f32 {
    var thin = cross(part_axis(in), sight);
    if dot(thin, thin) < 1e-8 {
        thin = aside;
    }
    thin = normalize(thin);
    return abs(dot(in.reach_right, thin)) + abs(dot(in.reach_up, thin));
}

// How much of what is drawn whole a part of half thickness `half` covers
// when it is widened to it: 1 if it is at least that thick, its share if
// less, faded out as it comes to nothing.
fn coverage(half: f32, whole: f32) -> f32 {
    if half <= 0.0 {
        return 1.0;
    }
    let widen = max(1.0, 0.5 * whole / half);
    return smoothstep(GONE, 2.0 * GONE, 2.0 * half / whole) / widen;
}

// A vertex of a part as drawn when the least that is drawn whole is
// `whole` metres across, seen along `sight` from far enough for it to
// be the same for the whole part: where it is moved to, and how much
// of what it is drawn over the part really covers.
struct Widened {
    moved: vec3f,
    cover: f32,
}

// Two directions across the line of sight: `thin`, square to the part's
// axis too, in which the part is as thick as its cross-section, and
// `long`, in which it is as long as it is seen. It is widened to half of
// `whole` either side of its middle where it is less; the length is
// widened only where the whole part is shorter than that, as a pole seen
// from above is. `aside` is a direction across the sight for a part
// seen end on.
fn widened(in: VsIn, sight: vec3f, whole: f32, aside: vec3f) -> Widened {
    let axis = part_axis(in);
    var thin = cross(axis, sight);
    if dot(thin, thin) < 1e-8 {
        thin = aside;
    }
    thin = normalize(thin);
    let long = cross(sight, thin);
    let half_thin = abs(dot(in.reach_right, thin)) + abs(dot(in.reach_up, thin));
    let half_long_section = abs(dot(in.reach_right, long)) + abs(dot(in.reach_up, long));
    let half_long_axis = in.place.z * abs(dot(axis, long));

    var widen = 1.0;
    var lengthen = 1.0;
    var cover = 1.0;
    if half_thin > 0.0 {
        widen = max(1.0, 0.5 * whole / half_thin);
        cover = coverage(half_thin, whole);
    }
    if half_long_section > 0.0 {
        lengthen = max(1.0, (0.5 * whole - half_long_axis) / half_long_section);
        cover *= (half_long_axis + half_long_section) / (half_long_axis + lengthen * half_long_section);
    }
    let middle = from_middle(in);
    let moved = (widen - 1.0) * dot(middle, thin) * thin + (lengthen - 1.0) * dot(middle, long) * long;
    return Widened(moved, cover);
}
