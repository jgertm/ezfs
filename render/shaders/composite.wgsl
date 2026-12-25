// The clouds over the scene: for the tone curve's pass and the meter,
// which both read the scene through this. Stands alone, as tonemap.wgsl
// does.
//
// The clouds are at the picture's full size (cloud_resolve.wgsl), each
// pixel's own: a pixel takes its texel.

@group(1) @binding(0) var scene: texture_2d<f32>;
// The clouds, packed: render/shaders/cloud_resolve.wgsl, `pack`.
@group(1) @binding(2) var clouds_packed: texture_2d<u32>;
// The lights' glare beyond their own quads, half the picture's size
// (glare.wgsl, render/src/glare.rs): exposed, and in alpha its mean
// over the lights' flashes, for the meter.
@group(1) @binding(3) var glare: texture_2d<f32>;
// The rotors' discs (`render::gpu`, "rotor disc"): their light, exposed
// and compressed as the scene's is, by their cover, and in alpha their
// cover. In front of the
// clouds, the lights and their glare, all of which are behind them.
@group(1) @binding(6) var disc: texture_2d<f32>;

// The discs at a pixel: their exposed light, linear, by their cover, and
// their cover; none where none was drawn this frame (`disc_here`, which
// the tone curve and the meter each have).
fn disc_at(pixel: vec2i) -> vec4f {
    if !disc_here(pixel) {
        return vec4f(0.0);
    }
    let d = textureLoad(disc, pixel, 0);
    if d.a <= 0.0 {
        return vec4f(0.0);
    }
    // The compression undone, as `laid_over` undoes the scene's. Light and
    // cover are rounded to a 255th each: of a faint cover's light no more
    // is taken than so few steps can tell, or it would be white. Four
    // steps, or a bright fire's faint edge shows the rounding as rings.
    let c = d.rgb / d.a;
    let m = min(max(max(c.r, c.g), c.b), 1.0 - 4.0 / (255.0 * d.a + 4.0));
    return vec4f(c / (1.0 - m) * d.a, d.a);
}

// The glare at a pixel: its sum, which is over the picture at 2 pixels a
// texel, by the cubic B-spline through its texels, as glare.wgsl's
// `bspline` reads a level (`glare::bspline`); none where it was not
// drawn (`glare_drawn`).
fn glare_at(pixel: vec2i) -> vec4f {
    return glare_at_point(vec2f(pixel) + 0.5);
}

// The same anywhere in the picture: `point` in pixels from its corner.
fn glare_at_point(point: vec2f) -> vec4f {
    if !glare_drawn() {
        return vec4f(0.0);
    }
    let u = point / 2.0 - 0.5;
    let i = vec2i(floor(u));
    let f = u - vec2f(i);
    let f2 = f * f;
    let f3 = f2 * f;
    let wx = vec4f((1.0 - f.x) * (1.0 - f.x) * (1.0 - f.x), 3.0 * f3.x - 6.0 * f2.x + 4.0, -3.0 * f3.x + 3.0 * f2.x + 3.0 * f.x + 1.0, f3.x) / 6.0;
    let wy = vec4f((1.0 - f.y) * (1.0 - f.y) * (1.0 - f.y), 3.0 * f3.y - 6.0 * f2.y + 4.0, -3.0 * f3.y + 3.0 * f2.y + 3.0 * f.y + 1.0, f3.y) / 6.0;
    let last = vec2i(textureDimensions(glare)) - 1;
    var sum = vec4f(0.0);
    for (var b = 0; b < 4; b++) {
        var row = vec4f(0.0);
        for (var a = 0; a < 4; a++) {
            row += wx[a] * textureLoad(glare, clamp(i + vec2i(a - 1, b - 1), vec2i(0), last), 0);
        }
        sum += wy[b] * row;
    }
    return sum;
}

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

// The scene's exposed light at a pixel with the lights' glare in it and
// the clouds over it, and the rotors' discs over all of it: the glare is
// laid under the clouds as each light's own quad is, in the scene.
fn composited(pixel: vec2i) -> vec3f {
    let c = clouds_at(pixel);
    let d = disc_at(pixel);
    return d.rgb + (laid_over(textureLoad(scene, pixel, 0).rgb, c) + glare_at(pixel).rgb * c.a) * (1.0 - d.a);
}
