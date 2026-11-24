// The sky, drawn as one full-screen triangle behind everything else: at
// the farthest depth there is, after the rest of the scene, so that only
// the pixels nothing else covered are shaded.

struct VsOut {
    @builtin(position) position: vec4f,
    @location(0) ndc: vec2f,
}

@vertex
fn vs(@builtin(vertex_index) index: u32) -> VsOut {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    return VsOut(vec4f(corner, BEHIND, 1.0), corner);
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4f {
    let ray = normalize(
        frame.cam_forward.xyz + in.ndc.x * frame.cam_right.xyz + in.ndc.y * frame.cam_up.xyz,
    );
    return exposed(sky(ray));
}
