// The aircraft: a model of rigid parts with flat materials, lit as
// `lit` in common.wgsl describes.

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
}

@group(1) @binding(0) var<uniform> aircraft: Aircraft;

struct VsIn {
    // In the axes of the node the vertex belongs to.
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    // x: the node, y: the material.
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
}

@vertex
fn vs(in: VsIn) -> VsOut {
    // Nodes turn and slide but never stretch, so normals go the same way
    // as positions.
    let to_world = frame.model * aircraft.nodes[in.ids.x];
    let world = to_world * vec4f(in.position, 1.0);
    let clip = frame.view_proj * world;
    let material = aircraft.materials[in.ids.y];
    return VsOut(
        clip,
        world.xyz,
        (to_world * vec4f(in.normal, 0.0)).xyz,
        material.color.rgb,
        material.surface.xy,
        clip.w,
    );
}

@fragment
fn fs(in: VsOut) -> FsOut {
    let surface = Surface(in.color, in.surface.x, in.surface.y, 0.04);
    // The aircraft does not shade itself yet: every part of it is in the sun.
    let luminance = lit(surface, normalize(in.normal), normalize(-in.position), frame.up.xyz, 1.0);
    return fs_out(luminance, in.distance);
}
