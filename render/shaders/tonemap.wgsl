// The last pass: from the scene's exposed linear light to the colours the
// display is sent. Stands alone; common.wgsl is not prepended.
//
// Lines starting with # choose between variants; see render/src/shader.rs.

// The scene, resolved, is `scene` in composite.wgsl, which comes
// first: linear Rec. 709 light times the camera's exposure, compressed
// as `exposed` in common.wgsl stores it, with the clouds laid over it.

struct Tone {
    // x: the exposure the scene was stored with, `render::exposure`; y:
    // 1 if there are clouds to lay over the scene, 0 for a clear sky.
    exposure: vec4f,
    // The picture's size over the canvas's, across and down, and in z 1
    // where they differ (`Renderer::set_scale`): the scene drawn smaller
    // and scaled up here; in w 1 by the Catmull-Rom spline, 0 bilinearly
    // (`composited_between`).
    picture: vec4f,
    // The rectangle the rotors' discs fall in, pixels of the picture:
    // min x, min y, max x, max y (`render::gpu::disc_rect`).
    disc: vec4f,
}

@group(1) @binding(1) var<uniform> tone: Tone;

fn clouds_drawn() -> bool {
    return tone.exposure.y > 0.5;
}

// z: 1 if the lights' glare was drawn (render/src/glare.rs), 0 where no
// light's could be seen.
fn glare_drawn() -> bool {
    return tone.exposure.z > 0.5;
}

// Whether the rotors' discs may be at a pixel: drawn this frame (w), and
// it within their rectangle (`disc_at`, composite.wgsl).
fn disc_here(pixel: vec2i) -> bool {
    let p = vec2f(pixel);
    return tone.exposure.w > 0.5 && all(p >= tone.disc.xy) && all(p <= tone.disc.zw);
}

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    return vec4f(corner, 0.0, 1.0);
}

// The tone curve: the ACES reference rendering and output transforms for
// an sRGB display, as fitted by Stephen Hill (the "ACESFitted" function of
// BakingLab, github.com/TheRealMJP/BakingLab, ACES.hlsl; MIT licence).
//
// Scene light has no upper bound and a display does. This curve has the
// shoulder of film, so that sunlit white paint and the sky near the sun
// roll off towards white instead of clipping, and a toe that keeps
// contrast in shade. Unlike the per-channel fits of the same curve
// (Narkowicz, "ACES Filmic Tone Mapping Curve", 2016) it works in the ACES
// primaries, so a bright saturated colour loses saturation as it nears
// white instead of shifting hue. It renders middle grey 0.8 of a stop
// darker than it was exposed (0.18 comes out as 0.106), which the
// exposure chosen in app/src/scene.rs allows for.
//
// Takes and returns linear Rec. 709; the result is within 0 to 1.
fn tone_curve(exposed: vec3f) -> vec3f {
    // sRGB to XYZ, D65 to D60, to the AP1 primaries, and the rendering
    // transform's desaturation.
    let to_aces = mat3x3f(
        vec3f(0.59719, 0.07600, 0.02840),
        vec3f(0.35458, 0.90834, 0.13383),
        vec3f(0.04823, 0.01566, 0.83777),
    );
    // The output transform's desaturation, AP1 to XYZ, D60 to D65, to sRGB.
    let from_aces = mat3x3f(
        vec3f(1.60475, -0.10208, -0.00327),
        vec3f(-0.53108, 1.10813, -0.07276),
        vec3f(-0.07367, -0.00605, 1.07602),
    );
    let v = to_aces * exposed;
    // Below TOE the fit falls faster than the light, to nothing at 0.0034,
    // 6 stops under middle grey, where it crosses zero: a night scene, all
    // of it down there, would be black. There it goes as the light does,
    // through the fit's value at TOE: shadows above it are the fit's.
    let fitted = rrt_odt(max(v, vec3f(TOE)));
    let toe = v * (rrt_odt(vec3f(TOE)) / TOE);
    let curve = select(fitted, toe, v < vec3f(TOE));
    return clamp(from_aces * curve, vec3f(0.0), vec3f(1.0));
}

// Where the tone curve's toe begins, exposed: 2.1 stops under the
// middle grey of 0.26.
const TOE = 0.06;

// Hill's rational fit of the reference rendering and output transforms,
// in the ACES primaries.
fn rrt_odt(v: vec3f) -> vec3f {
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return a / b;
}

// The sRGB encoding of linear light: IEC 61966-2-1:1999.
fn srgb(light: vec3f) -> vec3f {
    let low = light * 12.92;
    let high = 1.055 * pow(light, vec3f(1.0 / 2.4)) - 0.055;
    return select(high, low, light <= vec3f(0.0031308));
}

// Night vision. In dim light the rods take over from the cones: colour
// fades and what is left takes a blue cast, the Purkinje shift. This is
// the model of Krawczyk, Myszkowski and Seidel, "Perceptual Effects in
// Real-time Tone Mapping", Spring Conference on Computer Graphics 2005:
// the rods' share σ = 0.04 / (0.04 + Y) for a luminance Y in cd/m², and
// their response, the scotopic luminance V = Y (1.33 (1 + (Y + Z) / X) -
// 1.68), seen in the blue-grey (1.05, 0.97, 1.27). V is taken relative to
// its value for white (D65), 2.57 times Y: the shift is in colour, and
// how bright night looks is the exposure's business (metering.rs).
fn night_vision(exposed: vec3f) -> vec3f {
    // sRGB to XYZ (IEC 61966-2-1:1999).
    let xyz = mat3x3f(
        vec3f(0.4124, 0.2126, 0.0193),
        vec3f(0.3576, 0.7152, 0.1192),
        vec3f(0.1805, 0.0722, 0.9505),
    ) * exposed;
    let y = xyz.y / tone.exposure.x;
    let rods = 0.04 / (0.04 + max(y, 0.0));
    let scotopic = max(xyz.y * (1.33 * (1.0 + (xyz.y + xyz.z) / max(xyz.x, 1e-9)) - 1.68), 0.0) / 2.57;
    return mix(exposed, scotopic * vec3f(1.05, 0.97, 1.27), rods);
}

// The scene's exposed light comes from what its target holds by the
// inverse of the compression in `exposed` (common.wgsl), in
// `composited`. 16-bit floats resolve 1 - 1/1024 below 1, so nothing
// comes back brighter than about 1000 times the exposure's middle grey,
// which is far beyond white.

// The scene's exposed light at a point of a picture drawn smaller than
// the canvas, `point` in the picture's pixels, the clouds and the discs
// laid over each pixel first: by the Catmull-Rom spline through the
// sixteen pixels around it (Catmull and Rom, "A class of local
// interpolating splines", 1974; the cubic of Mitchell and Netravali's
// family with B = 0, C = 1/2), less its four corners, whose weights are
// under 0.6% each, the rest made whole again; and held within the
// least and the most of the four nearest, so that its negative lobes
// ring around nothing, a light 1000 times the sky's among them. Nearer
// the full size than the bilinear mix, and 0.6 to 0.7 ms dearer on the
// bench's 3060 at the user's canvas (2026-12-04): where `tone.picture.w`
// is 1 (`upscale=spline`, `Tuning::upscale_spline`); bilinear otherwise,
// as drawn. The glare, which is smooth, is read where the point is,
// through the clouds of the four nearest mixed bilinearly.
fn composited_between(point: vec2f) -> vec3f {
    if tone.picture.w < 0.5 {
        return composited_bilinear(point);
    }
    let u = point - 0.5;
    let i = vec2i(floor(u));
    let f = u - floor(u);
    let f2 = f * f;
    let f3 = f2 * f;
    let wx = vec4f(-0.5 * f3.x + f2.x - 0.5 * f.x, 1.5 * f3.x - 2.5 * f2.x + 1.0, -1.5 * f3.x + 2.0 * f2.x + 0.5 * f.x, 0.5 * f3.x - 0.5 * f2.x);
    let wy = vec4f(-0.5 * f3.y + f2.y - 0.5 * f.y, 1.5 * f3.y - 2.5 * f2.y + 1.0, -1.5 * f3.y + 2.0 * f2.y + 0.5 * f.y, 0.5 * f3.y - 0.5 * f2.y);
    let last = vec2i(textureDimensions(scene)) - 1;
    var light = vec3f(0.0);
    var weights = 0.0;
    var least = vec3f(1e30);
    var most = vec3f(-1e30);
    var through = 0.0;
    for (var b = 0; b < 4; b++) {
        for (var a = 0; a < 4; a++) {
            let corner = (a == 0 || a == 3) && (b == 0 || b == 3);
            if corner {
                continue;
            }
            let pixel = clamp(i + vec2i(a - 1, b - 1), vec2i(0), last);
            let c = clouds_at(pixel);
            let over = disc_at(pixel);
            let here = over.rgb + laid_over(textureLoad(scene, pixel, 0).rgb, c) * (1.0 - over.a);
            let w = wx[a] * wy[b];
            light += w * here;
            weights += w;
            let inner = (a == 1 || a == 2) && (b == 1 || b == 2);
            if inner {
                least = min(least, here);
                most = max(most, here);
                let bilinear = mix(1.0 - f.x, f.x, f32(a - 1)) * mix(1.0 - f.y, f.y, f32(b - 1));
                through += bilinear * c.a * (1.0 - over.a);
            }
        }
    }
    return clamp(light / weights, least, most) + glare_at_point(point).rgb * through;
}

// The same, the four pixels around the point mixed bilinearly.
fn composited_bilinear(point: vec2f) -> vec3f {
    let u = point - 0.5;
    let i = vec2i(floor(u));
    let f = u - floor(u);
    let last = vec2i(textureDimensions(scene)) - 1;
    var light = vec3f(0.0);
    var through = 0.0;
    for (var k = 0; k < 4; k++) {
        let d = vec2i(k & 1, k >> 1u);
        let pixel = clamp(i + d, vec2i(0), last);
        let w = mix(1.0 - f.x, f.x, f32(d.x)) * mix(1.0 - f.y, f.y, f32(d.y));
        let c = clouds_at(pixel);
        let over = disc_at(pixel);
        light += w * (over.rgb + laid_over(textureLoad(scene, pixel, 0).rgb, c) * (1.0 - over.a));
        through += w * c.a * (1.0 - over.a);
    }
    return light + glare_at_point(point).rgb * through;
}

@fragment
fn fs(@builtin(position) position: vec4f) -> @location(0) vec4f {
    var light: vec3f;
    if tone.picture.z > 0.5 {
        light = composited_between(position.xy * tone.picture.xy);
    } else {
        light = composited(vec2i(position.xy));
    }
    let display = tone_curve(night_vision(light));
    // The canvas takes encoded values as they are: WebGPU offers no sRGB
    // format for it (`Renderer::new`).
    return vec4f(srgb(display), 1.0);
}
