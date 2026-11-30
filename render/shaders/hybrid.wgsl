// The hybrid scene's two full-screen draws (`render::Tuning::hybrid`,
// render/src/gpu.rs): the scene's solid surfaces are drawn with one
// sample a pixel and what is thin with four, over them. Stands alone;
// common.wgsl is not prepended.
//
// Lines starting with # choose between variants; see render/src/shader.rs.

#if PRIME
// The solid surfaces' depth, a sample a pixel.
@group(1) @binding(0) var solid_depth: texture_depth_2d;
#else
// The thin pass, its samples averaged: colour, exposed and compressed as
// `exposed` in common.wgsl stores it, and alpha how much of the pixel it
// covers; and its distance, metered light and own light, as
// `distance_out` writes them, alpha the same.
@group(1) @binding(1) var thin: texture_2d<f32>;
@group(1) @binding(2) var thin_distance: texture_2d<f32>;
#endif

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    return vec4f(corner, 0.0, 1.0);
}

#if PRIME
// The thin pass's depth, every sample of a pixel, made the solid
// surfaces' there (`Draw::DepthPrime`): what is thin is hidden by the
// ground as it would be in one pass.
@fragment
fn fs(@builtin(position) at: vec4f) -> @builtin(frag_depth) f32 {
    return textureLoad(solid_depth, vec2i(at.xy), 0);
}
#else
struct Composed {
    @location(0) color: vec4f,
    @location(1) distance: vec4f,
}

// What is thin over the solid surfaces (`Draw::Compose`), its colour and
// distance multiplied by its cover already, as the resolve averages
// them: blended `OVER`, as the samples of an edge are mixed in one pass.
@fragment
fn fs(@builtin(position) at: vec4f) -> Composed {
    let p = vec2i(at.xy);
    return Composed(textureLoad(thin, p, 0), textureLoad(thin_distance, p, 0));
}
#endif
