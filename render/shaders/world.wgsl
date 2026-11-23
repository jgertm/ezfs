// Sky and ground, drawn as one full-screen triangle. The ground is a
// smooth sphere fitted to the earth under the camera, intersected
// analytically per pixel and textured procedurally: fields, a runway, and
// the aircraft's shadow.

const FIELD_SIZE = 320.0;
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
    let hedge = band(edge, -1.0, 3.0, footprint) * visible(25.0, footprint);
    color = mix(color, vec3f(0.03, 0.08, 0.03), hedge);

    // Mottling at three scales, so there is texture at every altitude.
    let mottle = 0.5 * (noise(g / 90.0) - 0.5) * visible(90.0, footprint)
        + 0.4 * (noise(g / 6.0) - 0.5) * visible(6.0, footprint)
        + 0.4 * (noise(g * 2.5) - 0.5) * visible(0.4, footprint);
    return color * (1.0 + mottle);
}

// `r` is the position relative to the runway centre as (across, along)
// and `footprint` the pixel's extent along each, so markings stay crisp
// across the runway even where pixels stretch far along it.
fn runway(r: vec2f, footprint: vec2f, g: vec2f, ground: vec3f) -> vec3f {
    let half_width = frame.runway_size.x;
    let half_length = frame.runway_size.y;
    let across = abs(r.x);
    let along = abs(r.y);
    let on_runway = band(across, -1.0, half_width, footprint.x)
        * band(along, -1.0, half_length, footprint.y);

    let grain = sqrt(footprint.x * footprint.y);
    let asphalt = vec3f(0.05, 0.05, 0.055)
        * (1.0 + 0.35 * (noise(g * 4.0) - 0.5) * visible(0.25, grain)
            + 0.25 * (noise(g / 7.0) - 0.5) * visible(7.0, grain));

    let dash = band(fract((r.y + half_length) / 50.0), 0.0, 0.6, footprint.y / 50.0);
    let centre = band(across, -1.0, 0.45, footprint.x)
        * dash
        * band(along, -1.0, half_length - 60.0, footprint.y);
    let edges = band(across, half_width - 1.4, half_width - 0.6, footprint.x);
    let keys = band(fract(across / 3.0), 0.25, 0.75, footprint.x / 3.0)
        * band(across, 0.9, half_width - 2.4, footprint.x)
        * band(along, half_length - 35.0, half_length - 8.0, footprint.y);
    let aiming = band(across, 0.3 * half_width, 0.6 * half_width, footprint.x)
        * band(along, half_length - 170.0, half_length - 125.0, footprint.y);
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

    // Intersect the ground sphere: the nearer root of the ray equation,
    // written so that it stays accurate when the camera is a metre above
    // a sphere millions of metres across. Computed for every pixel, sky
    // included, so the derivatives below are taken in uniform control flow.
    let up = frame.up.xyz;
    let sine = dot(ray, up);
    let reach = frame.sphere.x;
    let below_horizon = sine < 0.0 && sine * sine > frame.sphere.z;
    let root = reach * sqrt(max(sine * sine - frame.sphere.z, 0.0));
    let distance = frame.sphere.y / (reach * max(-sine, 1e-6) + root);
    let point = ray * distance;

    // Where that is on the ground, east and north of the camera.
    let offset = vec2f(dot(point, frame.ground_east.xyz), dot(point, frame.ground_north.xyz));
    let g = frame.ground_camera.zw + offset;
    let from_runway = frame.ground_camera.xy + offset;
    let r = vec2f(dot(from_runway, frame.runway_axes.xy), dot(from_runway, frame.runway_axes.zw));
    let grain = sqrt(fwidth(g.x) * fwidth(g.y));

    let sun_height = max(dot(frame.sun_dir.xyz, up), 0.0);
    var ground = runway(r, fwidth(r), g, fields(g, grain));
    ground *= SUN_COLOR * sun_height * (1.0 - 0.6 * shadow(point)) + vec3f(0.22, 0.27, 0.36);

    // Aerial perspective: distant ground fades into the horizon.
    let haze = sky(normalize(ray - up * sine));
    ground = mix(haze, ground, exp(-distance / VISIBILITY));

    return encode(select(sky(ray), ground, below_horizon));
}
