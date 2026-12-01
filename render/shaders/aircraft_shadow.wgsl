// The aircraft's shadow map: the model drawn from the sun, depth only,
// into a square that just holds it, but for its rotors' blades; then
// (`ROTOR`) the share of the sunlight each rotor's blades let through,
// over the same square: the time-average of the blades over the frame,
// as the disc that is seen is (`rotor_cover`, common.wgsl).
// `aircraft_shadow` in common.wgsl reads both, for the aircraft's own
// surfaces and the ground under it.
//
// Lines starting with # choose between variants; see render/src/shader.rs.

struct Aircraft {
    nodes: array<mat4x4f, 64>,
}

@group(1) @binding(0) var<uniform> aircraft: Aircraft;

#if ROTOR
// The disc, as aircraft.wgsl's, seen from the sun: an annulus from the
// root to past the tip, an instance a rotor.
const SEGMENTS = 48u;

struct DiscOut {
    @builtin(position) clip: vec4f,
    @location(0) position: vec3f,
    @location(1) @interpolate(flat) rotor: u32,
}

@vertex
fn vs(@builtin(vertex_index) index: u32, @builtin(instance_index) n: u32) -> DiscOut {
    let rotor = rotors.rotors[n];
    let corner = index % 6u;
    let outer = array<bool, 6>(false, true, true, false, true, false)[corner];
    let next = array<u32, 6>(0u, 0u, 1u, 0u, 1u, 1u)[corner];
    let angle = 6.2831853 * f32(index / 6u + next) / f32(SEGMENTS);
    let soft = rotor.turn.y;
    let radius = select(rotor.axis.w, (rotor.first.w + soft) / cos(3.14159265 / f32(SEGMENTS)), outer);
    let position = rotor.hub.xyz + (rotor.first.xyz * cos(angle) + rotor.second.xyz * sin(angle)) * radius;
    var clip = frame.light_view_proj * vec4f(position, 1.0);
    if rotor.hub.w <= 0.0 {
        clip = vec4f(2.0, 2.0, 2.0, 1.0);
    }
    return DiscOut(clip, position, n);
}

// What the blades let through where the sunlight crosses the plane,
// seen along it, softened by a texel of the map; multiplied into what
// is there, so that two rotors' shadows over each other both take their
// share.
@fragment
fn fs(in: DiscOut) -> @location(0) vec4f {
    let rotor = rotors.rotors[in.rotor];
    let at = in.position - rotor.hub.xyz;
    let x = dot(at, rotor.first.xyz);
    let y = dot(at, rotor.second.xyz);
    let r = max(length(vec2f(x, y)), 1e-3);
    let sun = frame.sun_dir.xyz;
    let towards = dot(sun, rotor.axis.xyz);
    let tangent = (rotor.second.xyz * x - rotor.first.xyz * y) / r;
    let across = dot(sun, tangent) / select(-1.0, 1.0, towards >= 0.0) / max(abs(towards), 0.05);
    let soft = rotor.turn.y;
    let cover = rotor_cover(in.rotor, r, atan2(y, x), across, soft / r) * clamp((rotor.first.w - r) / soft + 0.5, 0.0, 1.0);
    return vec4f(1.0 - cover);
}
#else
@vertex
fn vs(@location(0) position: vec3f, @location(1) normal: vec3f, @location(2) ids: vec2u) -> @builtin(position) vec4f {
    let world = frame.model * aircraft.nodes[ids.x] * vec4f(position, 1.0);
    return frame.light_view_proj * world;
}
#endif
