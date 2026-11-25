// The vertex shader of the passes that fill a table: one triangle over
// the whole target. Prepended, after common.wgsl and atmosphere.wgsl,
// to each of them.

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    return vec4f(corner, 0.0, 1.0);
}
