// The aircraft's shadow map: the model drawn from the sun, depth only,
// into a square that just holds it. `aircraft_shadow` in common.wgsl
// reads it, for the aircraft's own surfaces and the ground under it.

struct Aircraft {
    nodes: array<mat4x4f, 64>,
}

@group(1) @binding(0) var<uniform> aircraft: Aircraft;

@vertex
fn vs(@location(0) position: vec3f, @location(1) normal: vec3f, @location(2) ids: vec2u) -> @builtin(position) vec4f {
    let world = frame.model * aircraft.nodes[ids.x] * vec4f(position, 1.0);
    return frame.light_view_proj * world;
}
