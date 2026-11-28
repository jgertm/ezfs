// The clouds over the scene: for the tone curve's pass and the meter,
// which both read the scene through this. Stands alone, as tonemap.wgsl
// does.
//
// The clouds are at the picture's full size (cloud_resolve.wgsl), each
// pixel's own: a pixel takes its texel.

@group(1) @binding(0) var scene: texture_2d<f32>;
// The clouds, packed: render/shaders/cloud_resolve.wgsl, `pack`.
@group(1) @binding(2) var clouds_packed: texture_2d<u32>;

// The clouds at a pixel of the picture: the light they add, exposed,
// and their transmittance.
fn clouds_at(pixel: vec2i) -> vec4f {
    // A clear sky's clouds are not drawn, and their target is a texel
    // (`clouds_drawn`, which the tone curve and the meter each have).
    if !clouds_drawn() {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    let w = textureLoad(clouds_packed, pixel, 0);
    return vec4f(unpack2x16float(w.x), unpack2x16float(w.y));
}

// The scene's exposed light from what its target holds, with clouds
// `c` laid over it.
fn laid_over(stored: vec3f, c: vec4f) -> vec3f {
    let m = min(max(max(stored.r, stored.g), stored.b), 1.0 - 1.0 / 1024.0);
    return stored / (1.0 - m) * c.a + c.rgb;
}

// The scene's exposed light at a pixel with the clouds over it.
fn composited(pixel: vec2i) -> vec3f {
    return laid_over(textureLoad(scene, pixel, 0).rgb, clouds_at(pixel));
}
