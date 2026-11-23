// Sky and ground, drawn as one full-screen triangle. The ground is an
// infinite plane at y = 0, intersected analytically per pixel and
// textured procedurally: fields, a runway, and the aircraft's shadow.

const FIELD_SIZE = 320.0;
const RUNWAY_HALF_WIDTH = 15.0;
const RUNWAY_HALF_LENGTH = 500.0;
const VISIBILITY = 14000.0;

struct VsOut {
    @builtin(position) position: vec4f,
    @location(0) ndc: vec2f,
}

@vertex
fn vs(@builtin(vertex_index) index: u32) -> VsOut {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    return VsOut(vec4f(corner, 0.5, 1.0), corner);
}

fn hash(p: vec2f) -> f32 {
    var q = fract(vec3f(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec2f) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(cell), hash(cell + vec2f(1.0, 0.0)), u.x),
        mix(hash(cell + vec2f(0.0, 1.0)), hash(cell + vec2f(1.0, 1.0)), u.x),
        u.y,
    );
}

// How much of a pattern with the given feature size survives at this
// pixel footprint; fades detail out before it can alias.
fn visible(feature: f32, footprint: f32) -> f32 {
    return 1.0 - smoothstep(0.3 * feature, 1.2 * feature, footprint);
}

// 1 inside [lo, hi], with edges softened over one pixel footprint.
fn band(x: f32, lo: f32, hi: f32, footprint: f32) -> f32 {
    let soft = 0.5 * footprint + 1e-4;
    return smoothstep(lo - soft, lo + soft, x) * (1.0 - smoothstep(hi - soft, hi + soft, x));
}

fn field_color(id: f32) -> vec3f {
    if id < 0.3 { return vec3f(0.10, 0.20, 0.05); }   // pasture
    if id < 0.55 { return vec3f(0.16, 0.26, 0.07); }  // young crop
    if id < 0.75 { return vec3f(0.40, 0.34, 0.13); }  // wheat
    if id < 0.9 { return vec3f(0.19, 0.13, 0.07); }   // ploughed soil
    return vec3f(0.04, 0.10, 0.03);                   // woodland
}

fn fields(g: vec2f, footprint: f32) -> vec3f {
    // Bend the grid a little so field edges are not ruler straight.
    let warped = g + 70.0 * (vec2f(noise(g / 600.0), noise(g / 600.0 + 37.0)) - 0.5);
    let cell = floor(warped / FIELD_SIZE);
    let id = hash(cell);
    var color = field_color(id);

    // Crop rows, in a direction chosen per field.
    let angle = hash(cell + 11.0) * 3.14159;
    let rows = sin(dot(g, vec2f(cos(angle), sin(angle))) * 2.1);
    color *= 1.0 + 0.12 * rows * visible(3.0, footprint) * step(0.3, id);

    // Hedgerows along field edges.
    let f = fract(warped / FIELD_SIZE);
    let edge = min(min(f.x, 1.0 - f.x), min(f.y, 1.0 - f.y)) * FIELD_SIZE;
    let hedge = (1.0 - smoothstep(2.5, 4.0 + footprint, edge)) * visible(40.0, footprint);
    color = mix(color, vec3f(0.03, 0.08, 0.03), hedge);

    // Mottling at three scales, so there is texture at every altitude.
    let mottle = 0.5 * (noise(g / 90.0) - 0.5) * visible(90.0, footprint)
        + 0.4 * (noise(g / 6.0) - 0.5) * visible(6.0, footprint)
        + 0.4 * (noise(g * 2.5) - 0.5) * visible(0.4, footprint);
    return color * (1.0 + mottle);
}

// `footprint` is the pixel's extent along each ground axis, so markings
// stay crisp across the runway even where pixels stretch far along it.
fn runway(g: vec2f, footprint: vec2f, ground: vec3f) -> vec3f {
    let across = abs(g.x);
    let along = abs(g.y);
    let on_runway = band(across, -1.0, RUNWAY_HALF_WIDTH, footprint.x)
        * band(along, -1.0, RUNWAY_HALF_LENGTH, footprint.y);

    let grain = sqrt(footprint.x * footprint.y);
    let asphalt = vec3f(0.05, 0.05, 0.055)
        * (1.0 + 0.35 * (noise(g * 4.0) - 0.5) * visible(0.25, grain)
            + 0.25 * (noise(g / 7.0) - 0.5) * visible(7.0, grain));

    let dash = band(fract((g.y + RUNWAY_HALF_LENGTH) / 50.0), 0.0, 0.6, footprint.y / 50.0);
    let centre = band(across, -1.0, 0.45, footprint.x) * dash * band(along, -1.0, 440.0, footprint.y);
    let edges = band(across, 13.6, 14.4, footprint.x);
    let keys = band(fract(across / 3.6), 0.25, 0.75, footprint.x / 3.6)
        * band(across, 0.9, 12.6, footprint.x)
        * band(along, 465.0, 492.0, footprint.y);
    let aiming = band(across, 4.0, 9.0, footprint.x) * band(along, 330.0, 375.0, footprint.y);
    let paint = clamp(centre + edges + keys + aiming, 0.0, 1.0);

    return mix(ground, mix(asphalt, vec3f(0.62), paint), on_runway);
}

// 1 where the aircraft blocks the sun from a ground point.
fn shadow(point: vec3f) -> f32 {
    let origin = (frame.inv_model * vec4f(point, 1.0)).xyz;
    let dir = (frame.inv_model * vec4f(frame.sun_dir.xyz, 0.0)).xyz;
    let inv = 1.0 / (dir + vec3f(1e-6));
    var hit = 0.0;
    for (var i = 0u; i < frame.counts.x; i++) {
        let center = frame.cuboids[i].center.xyz;
        let half = frame.cuboids[i].half.xyz;
        let a = (center - half - origin) * inv;
        let b = (center + half - origin) * inv;
        let near = max(max(min(a.x, b.x), min(a.y, b.y)), min(a.z, b.z));
        let far = min(min(max(a.x, b.x), max(a.y, b.y)), max(a.z, b.z));
        if far >= max(near, 0.0) {
            hit = 1.0;
        }
    }
    return hit;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4f {
    let ray = normalize(
        frame.cam_forward.xyz + in.ndc.x * frame.cam_right.xyz + in.ndc.y * frame.cam_up.xyz,
    );

    // Intersect the ground plane. Computed for every pixel, sky included,
    // so the derivatives below are taken in uniform control flow.
    let height = max(frame.camera_pos.y, 0.1);
    let distance = height / max(-ray.y, 1e-5);
    let point = ray * distance;
    let g = frame.camera_pos.xz + point.xz;
    let footprint = fwidth(g);

    let sun_height = max(frame.sun_dir.y, 0.0);
    var ground = runway(g, footprint, fields(g, sqrt(footprint.x * footprint.y)));
    ground *= SUN_COLOR * sun_height * (1.0 - 0.6 * shadow(point)) + vec3f(0.22, 0.27, 0.36);

    // Aerial perspective: distant ground fades into the horizon.
    let haze = sky(normalize(vec3f(ray.x, 0.0, ray.z)));
    ground = mix(haze, ground, exp(-distance / VISIBILITY));

    return encode(select(sky(ray), ground, ray.y < -1e-5));
}
