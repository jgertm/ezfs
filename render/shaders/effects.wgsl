// The tracers, the flashes, the fire and the smoke of Air Combat, and its
// enemies' propellers (`render::combat::Sprite`): a quad each, laid
// over the scene from the farthest to the nearest. What they shine with
// is in shares of the picture's white (`Sprite::glow`), so that a tracer
// reads by day and keeps its colour at night.
//
// In the hybrid scene they are drawn into the target of the rotors'
// discs (`DISC_LAYER`, aircraft.wgsl), in front of the clouds.
//
// Lines starting with # choose between variants; see render/src/shader.rs.

struct SpriteIn {
    // Where it begins, from the camera, m, and its radius, m.
    @location(0) tail: vec4f,
    // Where it ends, and what it looks like (`LOOK_`).
    @location(1) head: vec4f,
    // What it shines with, in shares of the picture's white; and the
    // reflectance of its smoke.
    @location(2) glow: vec4f,
    // How much of what is behind it hides, its number, its age from 0 to
    // 1, and 0.
    @location(3) body: vec4f,
}

// `render::combat::Look`.
const LOOK_STREAK = 0.0;
const LOOK_FLASH = 1.0;
const LOOK_PUFF = 2.0;
const LOOK_DISC = 3.0;

struct SpriteOut {
    @builtin(position) clip: vec4f,
    // Across the quad, -1 to 1 each way; along a streak from its tail.
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) look: f32,
    @location(2) @interpolate(flat) glow: vec3f,
    @location(3) @interpolate(flat) body: vec4f,
    // The light the smoke sends to the eye, cd/m²: the sun's, what
    // comes from all round, and the haze between.
    @location(4) @interpolate(flat) sun: vec3f,
    @location(5) @interpolate(flat) sky: vec3f,
    // Its distance along the view, m, and its radius.
    @location(6) @interpolate(flat) far: vec2f,
    // Towards the sun: right and up in the picture, and at the eye.
    @location(7) @interpolate(flat) sunward: vec3f,
}

#if DISC_LAYER
@group(1) @binding(0) var thin_distance: texture_2d<f32>;
@group(1) @binding(1) var solid_depth: texture_depth_2d;
#endif

@vertex
fn vs(@builtin(vertex_index) index: u32, in: SpriteIn) -> SpriteOut {
    let corners = array(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0), vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0));
    let corner = corners[index];
    let look = in.head.w;
    let middle = 0.5 * (in.tail.xyz + in.head.xyz);
    let distance = max(length(middle), 0.05);
    let eye = middle / distance;
    let right = normalize(frame.cam_right.xyz);
    let over = normalize(frame.cam_up.xyz);
    // Along the streak as the eye sees it, and across it.
    var along = right;
    let seen = in.head.xyz / max(length(in.head.xyz), 0.05) - in.tail.xyz / max(length(in.tail.xyz), 0.05);
    if look == LOOK_STREAK && length(seen) > 1e-5 {
        along = normalize(seen);
    }
    let across = select(over, cross(eye, along), look == LOOK_STREAK);
    let end = select(in.tail.xyz, in.head.xyz, corner.x > 0.0);
    // No thinner than a pixel and a half: a tracer is seen as far as it
    // is followed.
    let pixel = sqrt(frame.viewport.z) * max(dot(end, normalize(frame.cam_forward.xyz)), 0.05);
    let radius = max(in.tail.w, 1.5 * pixel);
    var position = end + (along * corner.x + across * corner.y) * radius;
    if look == LOOK_DISC {
        // Square to its axis.
        let axis = normalize(in.head.xyz - in.tail.xyz);
        let side = normalize(cross(axis, select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 0.0, 1.0), abs(axis.x) > 0.7)));
        position = in.tail.xyz + (side * corner.x + cross(axis, side) * corner.y) * radius;
    }
    var clip = frame.view_proj * vec4f(position, 1.0);
    // A puff is before what it stands on by its own size.
    let deep = max(dot(end, normalize(frame.cam_forward.xyz)), 0.05);
    let far = max(deep - select(0.0, 0.9 * in.tail.w, look == LOOK_FLASH || look == LOOK_PUFF), 0.5 * deep);
    clip.z = clip.w * (frame.view_proj * vec4f(end * (far / deep), 1.0)).z / far;

    let up = frame.up.xyz;
    let height = max(camera_radius() - ground_radius() + dot(middle, up), 0.0);
    let light = lighting(height, up);
    let sunlit = terrain_shadow(middle, frame.up.w + dot(middle, up)) * cloud_shadow(middle, height);
    let haze = haze(eye, distance);
    let sun = in.glow.w / PI * light.sun * sunlit * haze.transmittance;
    let sky = in.glow.w / PI * (light.sky * 0.8 + PI * light.ground * 0.2) * haze.transmittance + haze.added;
    let s = frame.sun_dir.xyz;
    return SpriteOut(clip, corner, look, in.glow.rgb * haze.transmittance, in.body, sun, sky, vec2f(far, in.tail.w), vec3f(dot(s, right), dot(s, over), -dot(s, eye)));
}

fn billows(p: vec3f, octaves: u32) -> f32 {
    let cell = floor(p);
    return noise_fractal_value3(NOISE_COMBAT_LOOK, vec3i(cell), p - cell, octaves, 0.55);
}

// Its light, cd/m², and how much of what is behind it it hides.
fn sprite(in: SpriteOut) -> vec4f {
    let white = 1.0 / frame.exposure.x;
    let r = length(in.at);
    let age = in.body.z;
    if in.look == LOOK_STREAK {
        // Brightest at its head, a hot middle in a glow.
        let head = smoothstep(-1.0, 0.8, in.at.x) * smoothstep(1.0, 0.85, in.at.x);
        let core = exp(-9.0 * in.at.y * in.at.y);
        let heat = head * core;
        return vec4f((in.glow * heat + vec3f(3.0) * pow(heat, 4.0)) * white, clamp(1.6 * heat, 0.0, 1.0) * in.body.x);
    }
    if in.look == LOOK_FLASH {
        let angle = atan2(in.at.y, in.at.x) + in.body.y;
        let spikes = 0.55 + 0.45 * cos(angle * 5.0 + 2.0 * sin(angle * 2.0 + in.body.y));
        let heat = exp(-r * r * (3.5 + 9.0 * spikes)) * (1.0 - age) * smoothstep(1.0, 0.7, r);
        return vec4f((in.glow + vec3f(2.0) * heat) * white * heat, clamp(2.0 * heat, 0.0, 1.0) * in.body.x);
    }
    if r >= 1.0 {
        return vec4f(0.0);
    }
    if in.look == LOOK_DISC {
        // The blades cover less of a wider ring.
        return vec4f(in.sun * 0.5 + in.sky, in.body.x * min(0.35 / r, 1.0) * smoothstep(1.0, 0.97, r));
    }
    // A ball of billows, which grow and turn as it ages.
    let n = billows(vec3f(in.at * 1.7 + in.body.y * 7.0, in.body.y * 3.0 + age * 1.6), 3u);
    let thick = smoothstep(0.0, 0.55, 1.02 - r + 1.1 * (n - 0.5) * smoothstep(0.0, 0.5, r) - 0.18) * smoothstep(1.0, 0.86, r);
    // Lit as a ball, by its billows too.
    let bump = vec3f(in.at * 0.9, sqrt(max(1.0 - r * r, 0.0)));
    let facing = clamp(dot(normalize(bump), normalize(in.sunward)) * 0.6 + 0.4 + 1.1 * (n - 0.5), 0.0, 1.0);
    var luminance = in.sun * facing + in.sky * (0.75 + 0.5 * n);
    // The fire in it: white-hot, then orange, then dull red.
    let heat = clamp(thick * 1.25 + 1.3 * (n - 0.5) - 0.9 * age, 0.0, 1.0);
    luminance += in.glow * vec3f(1.0, heat * heat, heat * heat * heat * heat) * heat * heat * white;
    return vec4f(luminance, thick * in.body.x);
}

#if DISC_LAYER
@fragment
fn fs(in: SpriteOut) -> @location(0) vec4f {
    let s = sprite(in);
    if s.a <= 0.002 {
        return vec4f(0.0);
    }
    let size = vec2i(textureDimensions(solid_depth));
    let p = clamp(vec2i(in.clip.xy), vec2i(0), size - 1);
    // How far the solid surface is: depth falls as 1 / distance.
    let solid = in.far.x * in.clip.z / max(textureLoad(solid_depth, p, 0), 1e-9);
    let thin = textureLoad(thin_distance, min(p, vec2i(textureDimensions(thin_distance)) - 1), 0);
    // A puff fades into what it meets; a streak and a flash are cut.
    let soft = select(0.01, 0.5 * in.far.y, in.look == LOOK_PUFF);
    var open = clamp((solid - in.far.x) / soft, 0.0, 1.0);
    if thin.a > 0.0 {
        let before = exp2(min(thin.r / thin.a, 60.0));
        open *= 1.0 - clamp(thin.a, 0.0, 1.0) * (1.0 - clamp((before - in.far.x) / soft, 0.0, 1.0));
    }
    let cover = s.a * open;
    return vec4f(compressed(s.rgb) * cover, cover);
}
#else
@fragment
fn fs(in: SpriteOut) -> FsOut {
    let s = sprite(in);
    var out = fs_out(s.rgb, in.far.x);
#if COUNT
#else
    out.color = vec4f(out.color.rgb * s.a, s.a);
#endif
    return out;
}
#endif
