// Shared by every shader: the per-frame uniform and the sky model.
// Space is camera-relative, y up, unless a name says otherwise.

struct Cuboid {
    center: vec4f,
    half: vec4f,
}

struct Frame {
    view_proj: mat4x4f,
    // Aircraft body to camera-relative world, and back.
    model: mat4x4f,
    inv_model: mat4x4f,
    // Absolute camera position in the world.
    camera_pos: vec4f,
    // Camera basis, scaled so that forward + ndc.x * right + ndc.y * up is
    // the view ray through a pixel.
    cam_right: vec4f,
    cam_up: vec4f,
    cam_forward: vec4f,
    sun_dir: vec4f,
    // x: number of cuboids, y: 1 if the surface needs manual sRGB encoding.
    counts: vec4u,
    // The aircraft's shape in body space, for its shadow.
    cuboids: array<Cuboid, 24>,
}

@group(0) @binding(0) var<uniform> frame: Frame;

const SUN_COLOR = vec3f(1.0, 0.95, 0.85);

fn sky(dir: vec3f) -> vec3f {
    let zenith = vec3f(0.09, 0.22, 0.58);
    let horizon = vec3f(0.52, 0.66, 0.84);
    let height = clamp(dir.y, 0.0, 1.0);
    let toward_sun = max(dot(dir, frame.sun_dir.xyz), 0.0);
    let glow = pow(toward_sun, 6.0) * 0.18 + pow(toward_sun, 200.0) * 0.5;
    let disc = smoothstep(0.99985, 0.9999, toward_sun) * 8.0;
    return mix(horizon, zenith, pow(height, 0.5)) + SUN_COLOR * (glow + disc);
}

// Colours are computed in linear light; encode them for the surface.
fn encode(color: vec3f) -> vec4f {
    if frame.counts.y == 1u {
        return vec4f(pow(max(color, vec3f(0.0)), vec3f(1.0 / 2.2)), 1.0);
    }
    return vec4f(color, 1.0);
}
