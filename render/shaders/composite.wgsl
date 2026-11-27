// The clouds over the scene: for the tone curve's pass and the meter,
// which both read the scene through this. Stands alone, as tonemap.wgsl
// does.
//
// The clouds were marched at half the picture's size (cloud_march.wgsl),
// each texel to the nearest of the scene's pixels under it. A pixel of
// the picture takes the four texels around it, weighted as a bilinear
// filter would and, beyond that, by how near each texel's distance is
// to its own: a texel that stopped at the aircraft's nose does not lay
// its clear air over the cloud beside it, nor one that marched to the
// horizon its cloud over the nose.

@group(1) @binding(0) var scene: texture_2d<f32>;
// The clouds, packed: render/shaders/cloud_march.wgsl, `pack`.
@group(1) @binding(2) var clouds_packed: texture_2d<u32>;
// Not for the meter, which matches nothing by distance.
@group(1) @binding(4) var scene_distance: texture_2d<f32>;

// How quickly a texel's weight falls with the difference between its
// distance and the pixel's, per doubling.
const DEPTH_SHARPNESS = 4.0;

// A texel of the clouds: the light they add, exposed, and their
// transmittance; and log2 of the distance it was marched to.
struct CloudTexel {
    light: vec4f,
    depth: f32,
}

fn cloud_texel(q: vec2i) -> CloudTexel {
    let w = textureLoad(clouds_packed, q, 0);
    return CloudTexel(vec4f(unpack2x16float(w.x), unpack2x16float(w.y)), unpack2x16float(w.z).x);
}

// The clouds at a pixel of the picture: the light they add, exposed,
// and their transmittance. With `own` the log2 of the pixel's distance
// the texels are matched by it; `matched` false weighs them as a
// bilinear filter alone would.
fn clouds_around(pixel: vec2i, own: f32, matched: bool) -> vec4f {
    let size = vec2i(textureDimensions(clouds_packed));
    // The texel centres around the pixel's centre, in texels.
    let at = (vec2f(pixel) + 0.5) * 0.5 - 0.5;
    let corner = vec2i(floor(at));
    let f = at - floor(at);
    var sum = vec4f(0.0);
    var total = 0.0;
    for (var k = 0; k < 4; k++) {
        let o = vec2i(k & 1, k >> 1);
        let q = clamp(corner + o, vec2i(0), size - 1);
        let bilinear = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        let texel = cloud_texel(q);
        var w = max(bilinear, 1e-3);
        if matched {
            w *= exp2(-DEPTH_SHARPNESS * abs(texel.depth - own));
        }
        sum += w * texel.light;
        total += w;
    }
    if total <= 0.0 {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    return sum / total;
}

// The scene's exposed light from what its target holds, with clouds
// `c` laid over it.
fn laid_over(stored: vec3f, c: vec4f) -> vec3f {
    let m = min(max(max(stored.r, stored.g), stored.b), 1.0 - 1.0 / 1024.0);
    return stored / (1.0 - m) * c.a + c.rgb;
}

// The scene's exposed light at a pixel with the clouds over it.
fn composited(pixel: vec2i) -> vec3f {
    let own = textureLoad(scene_distance, pixel, 0).r;
    return laid_over(textureLoad(scene, pixel, 0).rgb, clouds_around(pixel, own, true));
}

// The same without matching by distance: for the meter, which reads a
// grid of points across the picture for its average.
fn composited_unmatched(pixel: vec2i) -> vec3f {
    return laid_over(textureLoad(scene, pixel, 0).rgb, clouds_around(pixel, 0.0, false));
}
