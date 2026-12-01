// The rotors' shadow on what is drawn solid (the ground, the water, the
// pavement), laid over it after it is drawn, multiplied into its colour
// in the edges' pass (`Draw::RotorDecal`): not in their shaders, where
// the read of the rotors' cover, at their GPU's register limit, cost the
// M1 Pro 0.9 ms a frame whether a fragment was in the shadow or not
// (2026-12-01). Here it costs only the pixels the shadow can fall on.
//
// Each rotor's disc is swept along the sunlight, away from the sun, as
// far as the ground can be: a slanted cylinder, whose inside faces are
// drawn, so that each pixel it covers is drawn once, the camera inside it
// or not. A pixel finds the point of the solid surfaces it shows from
// their distance (`Target::SceneDistanceResolved`, log2 of m along the
// view) and how much sunlight the blades let reach it (`rotor_through`,
// common.wgsl), and darkens the colour there by as much of it as the sun
// gives: 1 - (1 - through) * share, the share the sun's part of the
// surface's diffuse light, sun against sky, at the normal the distances
// around the pixel give. The colour multiplied is the scene's as stored,
// exposed and compressed (`compressed`): as if linear, which darkens a
// bright pixel a little less than it should.
//
// Lines starting with # choose between variants; see render/src/shader.rs.

// The solid surfaces' distance: `distance_out`, common.wgsl.
@group(1) @binding(0) var scene_distance: texture_2d<f32>;

// Segments round the disc.
const SEGMENTS = 24u;

struct DecalOut {
    @builtin(position) clip: vec4f,
}

// The rim of rotor `n`'s disc at segment `k`, and the axes it is drawn
// in: `second` turned so that the cylinder's outside faces wind
// counter-clockwise, the way WebGPU takes them as facing the camera.
fn rim(n: u32, k: u32, flip: f32) -> vec3f {
    let rotor = rotors.rotors[n];
    let angle = 6.2831853 * f32(k % SEGMENTS) / f32(SEGMENTS);
    let r = (rotor.first.w + rotor.turn.y) / cos(3.14159265 / f32(SEGMENTS));
    return rotor.hub.xyz + (rotor.first.xyz * cos(angle) + rotor.second.xyz * flip * sin(angle)) * r;
}

@vertex
fn vs(@builtin(vertex_index) index: u32, @builtin(instance_index) n: u32) -> DecalOut {
    let rotor = rotors.rotors[n];
    // Away from the sun, as far as `turn.z`.
    let away = -frame.sun_dir.xyz * rotor.turn.z;
    // Turned so that the axis of the rim's winding points towards the
    // sun: then each face below winds counter-clockwise seen from outside.
    let flip = select(-1.0, 1.0, dot(rotor.axis.xyz, frame.sun_dir.xyz) >= 0.0);
    // The sides: six corners a segment; then the cap at the disc and the
    // cap at the far end, three a segment each.
    var p: vec3f;
    let sides = 6u * SEGMENTS;
    if index < sides {
        let k = index / 6u;
        let corner = index % 6u;
        // Near k, far k, near k + 1; near k + 1, far k, far k + 1.
        let next = array<u32, 6>(0u, 0u, 1u, 1u, 0u, 1u)[corner];
        let far = array<bool, 6>(false, true, false, false, true, true)[corner];
        p = rim(n, k + next, flip) + select(vec3f(0.0), away, far);
    } else if index < sides + 3u * SEGMENTS {
        let k = (index - sides) / 3u;
        let corner = (index - sides) % 3u;
        p = select(rim(n, k + corner - 1u, flip), rotor.hub.xyz, corner == 0u);
    } else {
        let k = (index - sides - 3u * SEGMENTS) / 3u;
        let corner = (index - sides - 3u * SEGMENTS) % 3u;
        // The far cap winds the other way.
        p = select(rim(n, k + 2u - corner, flip), rotor.hub.xyz, corner == 0u) + away;
    }
    var clip = frame.view_proj * vec4f(p, 1.0);
    // No rotor, or no sun to cast its shadow.
    if rotor.hub.w <= 0.0 || rotor.turn.z <= 0.0 {
        clip = vec4f(2.0, 2.0, 2.0, 1.0);
    }
    return DecalOut(clip);
}

// The point of the solid surfaces a pixel shows, from the camera; none
// for the sky.
fn seen_at(pixel: vec2i) -> vec4f {
    let size = vec2i(textureDimensions(scene_distance));
    let p = clamp(pixel, vec2i(0), size - 1);
    let log2_distance = textureLoad(scene_distance, p, 0).r;
    let ndc = vec2f((f32(p.x) + 0.5) / f32(size.x) * 2.0 - 1.0, 1.0 - (f32(p.y) + 0.5) / f32(size.y) * 2.0);
    let ray = frame.cam_forward.xyz + ndc.x * frame.cam_right.xyz + ndc.y * frame.cam_up.xyz;
    return vec4f(ray * exp2(log2_distance), select(1.0, 0.0, log2_distance >= FARTHEST_LOG2 - 0.5));
}

// The factor the pixel's colour is multiplied by (blended so).
@fragment
fn fs(in: DecalOut) -> @location(0) vec4f {
    let pixel = vec2i(in.clip.xy);
    let here = seen_at(pixel);
    if here.w <= 0.0 {
        return vec4f(1.0);
    }
    let p = here.xyz;
    let through = rotor_through(p);
    if through >= 0.999 {
        return vec4f(1.0);
    }
    // The surface's normal from its neighbours across and down, facing
    // the camera.
    let across = seen_at(pixel + vec2i(1, 0)).xyz - p;
    let down = seen_at(pixel + vec2i(0, 1)).xyz - p;
    var normal = normalize(cross(down, across));
    normal = select(normal, -normal, dot(normal, p) > 0.0);
    let up = frame.up.xyz;
    let sun = frame.sun_dir.xyz;
    // What already keeps the sun off it: the hills, the aircraft, the
    // landmarks, the clouds (over the ground as over the aircraft).
    let sunlit = terrain_shadow(p, 0.0) * aircraft_shadow(p + normal * 0.02) * landmark_shadow(p, normal, 0.0, 0.0) * clouds.aircraft.x;
    let light = lighting(camera_radius() - ground_radius() + dot(p, up), up);
    let y = vec3f(0.2126, 0.7152, 0.0722);
    let from_sun = dot(light.sun, y) * max(dot(normal, sun), 0.0) * sunlit;
    let rest = dot(light.moon, y) * max(dot(normal, frame.moon_dir.xyz), 0.0) + dot(ambient(light, normal, up), y);
    let share = from_sun / max(from_sun + rest, 1e-9);
    return vec4f(vec3f(1.0 - (1.0 - through) * share), 1.0);
}
