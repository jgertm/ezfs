// Shared by the shaders that draw the scene: the per-frame uniform, the
// sky model, the lighting, and how a fragment's colour and depth are
// written.
//
// Vectors are in earth-centred (ECEF) axes, relative to the camera,
// unless a name says otherwise.
//
// Light is in photometric units. Colours are linear, with the Rec. 709
// (sRGB) primaries, scaled so that their luminance
// Y = 0.2126 R + 0.7152 G + 0.0722 B is in cd/m² for light leaving a
// surface or the sky (luminance) and in lux for light arriving on a
// surface (illuminance). A surface's colour is its reflectance, 0 to 1.
// Nothing here is encoded for a display: tonemap.wgsl does that.
//
// The colours of daylight are points on the CIE daylight locus (CIE
// 15:2004, section 3.1) by correlated colour temperature, converted to
// Rec. 709 at luminance 1.
//
// Lines starting with # choose between variants of the shader; see
// render/src/shader.rs.

struct Box {
    center: vec4f,
    half: vec4f,
}

struct Frame {
    view_proj: mat4x4f,
    // The aircraft model's axes to camera-relative world, and back.
    model: mat4x4f,
    inv_model: mat4x4f,
    // Camera basis, scaled so that forward + ndc.x * right + ndc.y * up is
    // the view ray through a pixel.
    cam_right: vec4f,
    cam_up: vec4f,
    cam_forward: vec4f,
    sun_dir: vec4f,
    // xyz: which way is up at the camera. w: camera height above the
    // ground, m.
    up: vec4f,
    // The ground as a sphere under the camera. x: distance from its centre
    // to the camera, y: squared distance from the camera to the horizon,
    // z: squared sine of the horizon's dip below level.
    sphere: vec4f,
    // Fixed east and north axes that ground patterns are laid out along.
    ground_east: vec4f,
    ground_north: vec4f,
    // The camera's position along those axes, m. xy: from the pattern
    // origin, zw: the same wrapped to keep precision for fine detail.
    ground_camera: vec4f,
    // The runway, in pattern coordinates. xy: unit vector across it,
    // zw: along it.
    runway_axes: vec4f,
    // x: half width, y: half length, m.
    runway_size: vec4f,
    // x: what luminance in cd/m² is multiplied by before it is stored:
    // the camera's exposure, `render::exposure`.
    exposure: vec4f,
    // x: number of boxes.
    counts: vec4u,
    // The aircraft's shape in its model's axes, for its shadow.
    boxes: array<Box, 24>,
}

@group(0) @binding(0) var<uniform> frame: Frame;

const PI = 3.14159265;

// Sunlight on a surface square to it, lx, on a clear day with the sun 45°
// up, which is where scene.rs puts it. The IES clear-sky model gives
// 127.5 klx * exp(-0.21 m) at relative air mass m = 1 / sin(45°), which
// is 95 klx (IES Lighting Handbook, 9th ed., 2000, chapter 8, "Daylight
// availability"). Its colour is daylight of 5500 K, CIE illuminant D55.
// A stand-in until the atmosphere is modelled.
const SUN_ILLUMINANCE = 95000.0 * vec3f(1.1038, 0.9871, 0.8235);

// The sun's angular radius, rad: its nominal radius of 695,700 km (IAU
// 2015 Resolution B3) seen from one astronomical unit, 149,597,870.7 km
// (IAU 2012 Resolution B2).
const SUN_RADIUS = 0.0046505;

// The luminance of the sun's disc, cd/m²: its illuminance over the solid
// angle it fills, about 1.4e9. Even across the disc; the real one is
// darker at the limb.
const SUN_LUMINANCE = SUN_ILLUMINANCE / (PI * SUN_RADIUS * SUN_RADIUS);

// The clear sky straight up and at the horizon, cd/m². The horizon is
// two and a half times as bright as the zenith, which is about what the
// CIE standard clear sky (ISO 15469:2004, type 12) has around the
// horizon for a sun this high, and the level is set so that the sky
// lights level ground with SKY_ILLUMINANCE below. The zenith has the
// colour of sunlight scattered once by air alone: the spectrum of a
// 5,778 K black body times wavelength to the power -4, which has the CIE
// 1931 chromaticity (0.2365, 0.2365). The horizon is daylight of 10,000 K.
const SKY_ZENITH = 3400.0 * vec3f(0.5933, 0.9991, 2.2074);
const SKY_HORIZON = 8500.0 * vec3f(0.8242, 1.0116, 1.4031);

// The sky in a direction, without the sun's disc.
fn sky_dome(dir: vec3f) -> vec3f {
    let height = clamp(dot(dir, frame.up.xyz), 0.0, 1.0);
    let toward_sun = max(dot(dir, frame.sun_dir.xyz), 0.0);
    // Brighter around the sun. Not counted in SKY_ILLUMINANCE.
    let glow = pow(toward_sun, 6.0) * 2500.0 + pow(toward_sun, 200.0) * 7000.0;
    return mix(SKY_HORIZON, SKY_ZENITH, sqrt(height)) + SUN_ILLUMINANCE / 95000.0 * glow;
}

fn sky(dir: vec3f) -> vec3f {
    let sun = frame.sun_dir.xyz;
    // The sine of the angle from the sun's centre, which keeps its
    // precision at small angles where the cosine does not.
    let off = length(cross(dir, sun));
    let disc = (1.0 - smoothstep(0.9 * SUN_RADIUS, 1.1 * SUN_RADIUS, off)) * step(0.0, dot(dir, sun));
    return sky_dome(dir) + SUN_LUMINANCE * disc;
}

// What `sky_dome`, without its glow, sheds on level ground, lx: the
// integral of mix(horizon, zenith, sqrt(h)) * h over the upper hemisphere,
// h being the cosine of the angle from the zenith. It comes to 13.9 klx;
// the IES clear-sky model (as above) gives 0.8 + 15.5 sqrt(sin(45°)) =
// 13.8 klx.
const SKY_ILLUMINANCE = 2.0 * PI * (0.1 * SKY_HORIZON + 0.4 * SKY_ZENITH);

// The reflectance of the ground seen from above: a stand-in for the
// terrain's own colour, for lighting things from below.
const GROUND_ALBEDO = vec3f(0.14, 0.17, 0.11);

// The luminance of that ground, lit by the sun and the sky.
fn ground_luminance(up: vec3f) -> vec3f {
    let sun = SUN_ILLUMINANCE * max(dot(frame.sun_dir.xyz, up), 0.0);
    return GROUND_ALBEDO * (sun + SKY_ILLUMINANCE) / PI;
}

// Illuminance from everywhere but the sun on a surface facing `normal`,
// lx: the sky from above, the ground's bounce from below. `up` is the
// vertical where the surface is.
fn ambient(normal: vec3f, up: vec3f) -> vec3f {
    return mix(PI * ground_luminance(up), SKY_ILLUMINANCE, dot(normal, up) * 0.5 + 0.5);
}

// What a mirror facing along `dir` would show: the sky above the
// horizon, the ground below it.
fn surroundings(dir: vec3f, up: vec3f) -> vec3f {
    return mix(ground_luminance(up), sky_dome(dir), smoothstep(-0.05, 0.05, dot(dir, up)));
}

// A surface as the metallic-roughness model of glTF 2.0 describes it.
struct Surface {
    // Reflectance, linear RGB.
    color: vec3f,
    metallic: f32,
    roughness: f32,
    // How much a non-metal reflects head on. glTF's materials have 0.04,
    // which is an index of refraction of 1.5.
    f0: f32,
}

// How much of its surroundings a surface mirrors, by the angle it is seen
// at and its roughness: the fit to the split-sum integral from Karis,
// "Physically Based Shading on Mobile", Unreal Engine blog, 2014.
fn mirrored(f0: vec3f, roughness: f32, n_v: f32) -> vec3f {
    let r = roughness * vec4f(-1.0, -0.0275, -0.572, 0.022) + vec4f(1.0, 0.0425, 1.04, -0.04);
    let a = min(r.x * r.x, exp2(-9.28 * n_v)) * r.x + r.y;
    let scale_bias = vec2f(-1.04, 1.04) * a + r.zw;
    return f0 * scale_bias.x + scale_bias.y;
}

// The luminance a surface sends to the eye. `normal`, `to_eye` and `up`
// are unit vectors; `sunlit` is 1 in the sun and 0 in shadow.
//
// Sunlight is Lambert diffuse plus Cook-Torrance specular with the GGX
// distribution, the height-correlated Smith visibility term and Schlick's
// Fresnel term, as in Lagarde and de Rousiers, "Moving Frostbite to
// Physically Based Rendering", SIGGRAPH 2014 course notes, section 3.1.
// The rest of the world is `ambient` on the diffuse part and a blurred
// reflection of `surroundings` on the specular part.
fn lit(surface: Surface, normal: vec3f, to_eye: vec3f, up: vec3f, sunlit: f32) -> vec3f {
    let sun = frame.sun_dir.xyz;
    let half_way = normalize(sun + to_eye);
    let n_l = max(dot(normal, sun), 0.0);
    let n_v = max(dot(normal, to_eye), 1e-4);
    let n_h = max(dot(normal, half_way), 0.0);
    let v_h = max(dot(to_eye, half_way), 0.0);

    // Metals reflect their colour and have no diffuse part.
    let f0 = mix(vec3f(surface.f0), surface.color, surface.metallic);
    let diffuse = surface.color * (1.0 - surface.metallic);
    // Kept away from zero, where the highlight is a single bright pixel.
    let roughness = clamp(surface.roughness, 0.045, 1.0);
    let a2 = pow(roughness, 4.0);

    let d = n_h * n_h * (a2 - 1.0) + 1.0;
    let distribution = a2 / (PI * d * d);
    let visibility = 0.5
        / (n_l * sqrt(n_v * n_v * (1.0 - a2) + a2) + n_v * sqrt(n_l * n_l * (1.0 - a2) + a2) + 1e-5);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - v_h, 5.0);
    let direct = (diffuse / PI * (1.0 - fresnel) + distribution * visibility * fresnel)
        * SUN_ILLUMINANCE * n_l * sunlit;

    // A fully rough surface mirrors its surroundings evenly blurred: the
    // luminance of a matt white surface facing the same way.
    let reflected = reflect(-to_eye, normal);
    let mirror = mix(surroundings(reflected, up), ambient(reflected, up) / PI, roughness);
    let indirect = diffuse / PI * ambient(normal, up) + mirror * mirrored(f0, roughness, n_v);
    return direct + indirect;
}

// The largest value the scene's target is given. Its format, Rgba16Float,
// holds up to 65504; only the sun's disc comes near.
const BRIGHTEST = 60000.0;

// A luminance as the scene's target stores it: multiplied by the
// camera's exposure, so that the values kept are near 1 whatever the
// light and the 16-bit floats are used where they are finest.
//
// With COUNT the scene is not drawn but counted: every fragment writes 1,
// which is added up to tell how much of the picture each draw shades.
// See `Counting` in render/src/gpu.rs.
fn exposed(luminance: vec3f) -> vec4f {
#if COUNT
    return vec4f(1.0);
#else
    return vec4f(clamp(luminance * frame.exposure.x, vec3f(0.0), vec3f(BRIGHTEST)), 1.0);
#endif
}

// What a fragment of a surface writes: its colour, and on WebGL2 its
// depth. `distance` is how far it is in front of the camera, m.
//
// On WebGPU depth comes from the projection: the near plane is 1, and
// depth falls as near / distance towards 0 at infinity. In 32-bit floats,
// which are finest near 0, that tells centimetres apart at the horizon.
//
// WebGL2 has no such projection: its clip space runs from -1 to 1, and
// mapping onto that costs the precision near 0. There depth is written
// by hand, as the logarithm of the distance, which also holds from under
// a metre to the horizon but keeps the GPU from rejecting hidden
// fragments before it has shaded them.
#if LOG_DEPTH
// The distance that has depth 1, m. Nothing is drawn further away.
const FARTHEST = 2.0e6;

struct FsOut {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
}

fn fs_out(luminance: vec3f, distance: f32) -> FsOut {
    return FsOut(exposed(luminance), log2(max(distance, 0.0) + 1.0) / log2(FARTHEST + 1.0));
}

// The depth of what is behind everything else.
const BEHIND = 1.0;
#else
struct FsOut {
    @location(0) color: vec4f,
}

fn fs_out(luminance: vec3f, distance: f32) -> FsOut {
    return FsOut(exposed(luminance));
}

const BEHIND = 0.0;
#endif

// 1 where the aircraft blocks the sun from a ground point.
fn shadow(point: vec3f) -> f32 {
    let origin = (frame.inv_model * vec4f(point, 1.0)).xyz;
    let dir = (frame.inv_model * vec4f(frame.sun_dir.xyz, 0.0)).xyz;
    let inv = 1.0 / (dir + vec3f(1e-6));
    var hit = 0.0;
    for (var i = 0u; i < frame.counts.x; i++) {
        let center = frame.boxes[i].center.xyz;
        let half = frame.boxes[i].half.xyz;
        let a = (center - half - origin) * inv;
        let b = (center + half - origin) * inv;
        let near = max(max(min(a.x, b.x), min(a.y, b.y)), min(a.z, b.z));
        let far = min(min(max(a.x, b.x), max(a.y, b.y)), max(a.z, b.z));
        if far >= max(near, 0.0) {
            hit = 1.0;
        }
    }
    return hit;
}

