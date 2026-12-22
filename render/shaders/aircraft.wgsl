// The aircraft: a model of rigid parts with flat materials, lit as
// `lit` in common.wgsl describes. Its rotors' blades are drawn as their
// own triangles at rest and as the disc they blur into turning
// (`ROTOR`), the one handed over to the other (`BLADES`): README, "The
// model that is drawn".
//
// Lines starting with # choose between variants; see render/src/shader.rs.

struct Material {
    // Reflectance, linear RGB; w is opacity, which is not drawn.
    color: vec4f,
    // x: metallic, y: roughness.
    surface: vec4f,
}

struct Aircraft {
    // Each node's own axes to the model's.
    nodes: array<mat4x4f, 64>,
    materials: array<Material, 32>,
    // The material of each band of each rotor's blades, four to an
    // element: rotor n's band i at [(n * ROTOR_BANDS + i) / 4][i % 4].
    rotor_materials: array<vec4u, 12>,
}

@group(1) @binding(0) var<uniform> aircraft: Aircraft;

#if ROTOR
// A rotor's disc: an annulus in its plane from the blades' root to their
// tip, in SEGMENTS pieces, its outer edge outside the tip's circle. No
// vertex buffer: each instance is a rotor, each vertex worked out from
// its index.
const SEGMENTS = 48u;

struct DiscOut {
    @builtin(position) clip: vec4f,
    // Relative to the camera.
    @location(0) position: vec3f,
    @location(1) @interpolate(flat) rotor: u32,
    // The sun the hills, the landmarks and the clouds leave it, at each
    // corner; and the haze between it and the eye, at its hub: worked
    // out a few hundred times a frame, not at every pixel it covers.
    @location(2) sunlit: f32,
    @location(3) @interpolate(flat) haze_added: vec3f,
    @location(4) @interpolate(flat) haze_through: vec3f,
}

@vertex
fn vs(@builtin(vertex_index) index: u32, @builtin(instance_index) n: u32) -> DiscOut {
    let rotor = rotors.rotors[n];
    // Two triangles a segment: inner, outer, outer next; inner, outer
    // next, inner next.
    let corner = index % 6u;
    let outer = array<bool, 6>(false, true, true, false, true, false)[corner];
    let next = array<u32, 6>(0u, 0u, 1u, 0u, 1u, 1u)[corner];
    let angle = 6.2831853 * f32(index / 6u + next) / f32(SEGMENTS);
    let radius = select(rotor.axis.w, rotor.first.w / cos(3.14159265 / f32(SEGMENTS)) + 0.01, outer);
    let position = rotor.hub.xyz + (rotor.first.xyz * cos(angle) + rotor.second.xyz * sin(angle)) * radius;
    var clip = frame.view_proj * vec4f(position, 1.0);
    // A rotor not there, or drawn as its blades: nothing.
    if rotor.hub.w <= 0.0 || rotor.turn.x <= 0.0 {
        clip = vec4f(2.0, 2.0, 2.0, 1.0);
    }
    let up = frame.up.xyz;
    let sunlit = terrain_shadow(position, frame.up.w + dot(position, up)) * landmark_shadow(position, rotor.axis.xyz, 0.0, 0.0)
        * clouds.aircraft.x;
    let hub = frame.view_proj * vec4f(rotor.hub.xyz, 1.0);
    let pixel = (hub.xy / max(hub.w, 1e-3) * vec2f(0.5, -0.5) + 0.5) * frame.viewport.xy;
    let distance = max(length(rotor.hub.xyz), 1e-3);
    let haze = haze(rotor.hub.xyz / distance, distance);
    return DiscOut(clip, position, n, sunlit, haze.added, haze.transmittance);
}

#if DISC_LAYER
// In the hybrid scene the disc is drawn with one sample a pixel into a
// target of its own, after the lights, and laid over the scene with its
// clouds, lights and glare (`disc_at`, composite.wgsl): all of those are
// behind it. The solid surfaces' depth hides it as the pass tests it;
// what the thin pass covers in front of it (the nose, from the cockpit)
// hides as much of it as it covers, as it hides a light (lights.wgsl):
// its distance, log2 of m, by its cover.
@group(2) @binding(0) var thin_distance: texture_2d<f32>;
@group(2) @binding(1) var solid_depth: texture_depth_2d;

fn thin_in_front(at: vec2f, distance: f32) -> f32 {
    // Along the view, as the thin pass's distance is (`distance_out`).
    let p = clamp(vec2i(at), vec2i(0), vec2i(textureDimensions(thin_distance)) - 1);
    let thin = textureLoad(thin_distance, p, 0);
    return select(0.0, clamp(thin.a, 0.0, 1.0), thin.a > 0.0 && thin.r / thin.a < log2(max(distance, 1e-3)));
}
#endif

// The disc, over what is behind it: lit as a blade's surface is where
// the blades pass, and as much of each pixel as they cover over the
// exposure (`rotor_cover`). In the hybrid scene its light, exposed and
// linear, and its cover, into its own target (`DISC_LAYER`); otherwise
// blended over what is behind, its distance left as that's (no colour
// is written there: `Draw::Rotor`).
#if DISC_LAYER
@fragment
fn fs(in: DiscOut) -> @location(0) vec4f {
#else
@fragment
fn fs(in: DiscOut) -> FsOut {
#endif
#if DISC_LAYER
    // What the thin pass covers in front first: from the cockpit the nose
    // hides most of the disc, and what it hides is not worked out.
    // And the solid surfaces in front, by their depth at the pixel
    // (reversed: the nearer, the greater).
    let solid = textureLoad(solid_depth, clamp(vec2i(in.clip.xy), vec2i(0), vec2i(textureDimensions(solid_depth)) - 1), 0);
    let open = select(1.0 - thin_in_front(in.clip.xy, dot(in.position, frame.cam_forward.xyz)), 0.0, solid > in.clip.z);
    if open <= 0.0 {
        return vec4f(0.0);
    }
#endif
    let n = in.rotor;
    let rotor = rotors.rotors[n];
    let at = in.position - rotor.hub.xyz;
    let x = dot(at, rotor.first.xyz);
    let y = dot(at, rotor.second.xyz);
    let r = max(length(vec2f(x, y)), 1e-3);
    let axis = rotor.axis.xyz;
    let tangent = (rotor.second.xyz * x - rotor.first.xyz * y) / r;
    let distance = length(in.position);
    let eye = in.position / distance;
    let along = dot(eye, axis);
    // Seen along the plane, as good as edge on: kept off infinity.
    let across = dot(eye, tangent) / select(-1.0, 1.0, along >= 0.0) / max(abs(along), 0.05);
    // How far a pixel reaches there, m.
    let pixel = sqrt(frame.viewport.z) * distance;
    let tip = rotor.first.w;
    let cover = rotor.turn.x * rotor_cover(n, r, atan2(y, x), across, pixel / r) * clamp((tip - r) / pixel + 0.5, 0.0, 1.0);

    // The blade's surface there: square to its plate, facing the eye.
    let band = rotor_band(n, r);
    var normal = normalize(axis - tangent * band.z);
    normal = select(normal, -normal, dot(normal, eye) > 0.0);
    let index = n * ROTOR_BANDS + min(u32(clamp((r - rotor.axis.w) / (tip - rotor.axis.w), 0.0, 1.0) * f32(ROTOR_BANDS)), ROTOR_BANDS - 1u);
    let material = aircraft.materials[aircraft.rotor_materials[index / 4u][index % 4u]];
    let surface = Surface(material.color.rgb, material.surface.x, material.surface.y, 0.04);
    let up = frame.up.xyz;
    let light = lighting(camera_radius() - ground_radius() + dot(in.position, up), up);
    let luminance = lit(surface, light, normal, -eye, up, in.sunlit) * in.haze_through + in.haze_added;
#if DISC_LAYER
    let seen = cover * open;
    return vec4f(compressed(luminance) * seen, seen);
#else
    var out = fs_out(luminance, dot(in.position, frame.cam_forward.xyz));
#if COUNT
#else
    out.color = vec4f(out.color.rgb * cover, cover);
#endif
    return out;
#endif
}
#else
struct VsIn {
    // In the axes of the node the vertex belongs to.
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    // x: the node; y: the material, and over 8 bits the rotor whose
    // blade it is, counted from 1 (0 for none).
    @location(2) ids: vec2u,
}

struct VsOut {
    @builtin(position) clip: vec4f,
    // Relative to the camera.
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) @interpolate(flat) color: vec3f,
    @location(3) @interpolate(flat) surface: vec2f,
    @location(4) distance: f32,
#if BLADES
    // The rotor whose blade it is, and how much of them its own triangles
    // keep in the hand-over to the disc. Only here: the rest of the
    // aircraft, a quarter of the picture from the cockpit, is shaded as
    // it was before there were rotors.
    @location(5) @interpolate(flat) rotor: u32,
    @location(6) @interpolate(flat) kept: f32,
#endif
}

@vertex
fn vs(in: VsIn) -> VsOut {
    // Nodes turn and slide but never stretch, so normals go the same way
    // as positions.
    let to_world = frame.model * aircraft.nodes[in.ids.x];
    let world = to_world * vec4f(in.position, 1.0);
    var clip = frame.view_proj * world;
    let material = aircraft.materials[in.ids.y & 255u];
#if BLADES
    let rotor = max(in.ids.y >> 8u, 1u) - 1u;
    let kept = 1.0 - rotors.rotors[rotor].turn.x;
    // A rotor wholly drawn as its disc: nothing of its blades.
    if kept <= 0.0 {
        clip = vec4f(2.0, 2.0, 2.0, 1.0);
    }
#endif
    return VsOut(
        clip,
        world.xyz,
        (to_world * vec4f(in.normal, 0.0)).xyz,
        material.color.rgb,
        material.surface.xy,
        clip.w,
#if BLADES
        rotor,
        kept,
#endif
    );
}

// The aircraft lit as a product is in a studio, where nothing but sky is
// round it (`terrain=sky`): even white light from everywhere, less of it
// from below, and a wide lamp over the camera's left shoulder that casts
// no shadow. No side is then too bright or too dark to see its detail.
// As much light in all as there is outdoors, for the exposure.
fn studio(surface: Surface, outdoors: Lighting, normal: vec3f, to_eye: vec3f, up: vec3f) -> vec3f {
    let e = dot(outdoors.sun * max(dot(up, frame.sun_dir.xyz), 0.0) + outdoors.sky, vec3f(0.2126, 0.7152, 0.0722));
    let dome = vec3f(0.5 * e);
    let even = lit(surface, Lighting(vec3f(0.0), vec3f(0.0), dome, 0.6 * dome / PI), normal, to_eye, up, 0.0);
    let lamp = normalize(0.6 * up - 0.6 * normalize(frame.cam_forward.xyz) - normalize(frame.cam_right.xyz));
    let f0 = mix(vec3f(surface.f0), surface.color, surface.metallic);
    // A lamp as wide as a softbox: its highlight is never sharp.
    let a2 = pow(max(surface.roughness, 0.5), 4.0);
    return even + direct(f0, surface.color * (1.0 - surface.metallic), a2, normal, to_eye, lamp, vec3f(0.6 * e));
}

fn shade(in: VsOut) -> FsOut {
    let surface = Surface(in.color, in.surface.x, in.surface.y, 0.04);
    let up = frame.up.xyz;
    let normal = normalize(in.normal);
    // In the shadow of the hills, of the landmarks, and of itself: the point is moved a
    // little out along its normal so as not to shadow itself where it
    // faces the sun.
    let sunlit = terrain_shadow(in.position, frame.up.w + dot(in.position, up))
#if BLADES
        * aircraft_shadow(in.position + normal * 0.02)
#else
        * aircraft_shadow(in.position + normal * 0.02)
#if SELF_ROTOR_SHADOW
        // The rotors' shadow on itself, in the hybrid scene; with one
        // scene pass the decal over it all lays it (rotor_decal.wgsl).
        * rotor_through(in.position + normal * 0.02)
#endif
#endif
        * landmark_shadow(in.position, normal, 0.0, 0.0)
        // The clouds' shadow, worked out for the aircraft on the CPU.
        * clouds.aircraft.x;
    let light = lighting(camera_radius() - ground_radius() + dot(in.position, up), up);
    var luminance = vec3f(0.0);
    if tuned(TUNED_SKY_ALL_ROUND) {
        luminance = studio(surface, light, normal, normalize(-in.position), up);
    } else {
        luminance = lit(surface, light, normal, normalize(-in.position), up, sunlit);
    }
    let haze = haze(normalize(in.position), length(in.position));
    return fs_out(luminance * haze.transmittance + haze.added, in.distance);
}

#if BLADES
// The blades in the hand-over: as much of them as they keep, blended
// over all that is behind them and drawn before them, writing no depth,
// and the disc laid over them for the rest (`Draw::Blades`). A cross
// fade, smooth however the frames fall in it.
@fragment
fn fs(in: VsOut) -> FsOut {
    var out = shade(in);
#if COUNT
#else
    let kept = clamp(in.kept, 0.0, 1.0);
    out.color = vec4f(out.color.rgb * kept, kept);
    out.distance = out.distance * kept;
#endif
    return out;
}
#else
@fragment
fn fs(in: VsOut) -> FsOut {
    return shade(in);
}
#endif
#endif
