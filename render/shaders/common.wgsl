// Shared by every shader but the tone curve's: the per-frame uniform,
// the lighting, and how a fragment's colour and depth are written.
// atmosphere.wgsl follows it; the sun, the moon and the sky's light come
// from there.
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
// Lines starting with # choose between variants of the shader; see
// render/src/shader.rs.

struct Frame {
    view_proj: mat4x4f,
    // The aircraft model's axes to camera-relative world.
    model: mat4x4f,
    // Camera-relative world to the aircraft's shadow map: x and y across
    // it from -1 to 1, depth from 0 towards the sun to 1 away from it.
    light_view_proj: mat4x4f,
    // Camera basis, scaled so that forward + ndc.x * right + ndc.y * up is
    // the view ray through a pixel.
    cam_right: vec4f,
    cam_up: vec4f,
    cam_forward: vec4f,
    // Unit vectors towards the sun and the moon; w: their angular radii.
    sun_dir: vec4f,
    moon_dir: vec4f,
    // Their illuminance outside the atmosphere, lx; for the moon, w is
    // the luminance its disc has per unit of the Lommel-Seeliger law
    // (`moon_disc`).
    sun_light: vec4f,
    moon_light: vec4f,
    // xyz: which way is up at the camera. w: camera height above the
    // ground, m.
    up: vec4f,
    // The ground as a sphere under the camera. x: distance from its centre
    // to the camera, y: squared distance from the camera to the horizon,
    // z: squared sine of the horizon's dip below level.
    sphere: vec4f,
    // The atmosphere's sphere, fitted to the ellipsoid at the camera. x:
    // the radius of sea level, z: the camera's distance from the centre.
    planet: vec4f,
    // Level axes at the camera for the sky-view table: x towards the
    // sun's azimuth, y a quarter turn anticlockwise from it seen from
    // above.
    sky_x: vec4f,
    sky_y: vec4f,
    // x: the distance the haze volume reaches, m; y: its reciprocal.
    aerial: vec4f,
    // x, y: the target's size in pixels; z: the solid angle of a pixel at
    // the centre, sr.
    viewport: vec4f,
    // The light of the night sky from beyond the air, cd/m²: airglow and
    // the faint stars.
    night: vec4f,
    // From the mean equator and equinox of J2000.0 to ECEF: columns.
    celestial: mat3x3f,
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
    // The heightfield the terrain's shadows are marched over: its origin
    // relative to the camera, and its level axes there; up's w is the
    // radius of the earth's curvature there.
    field_origin: vec4f,
    field_east: vec4f,
    field_north: vec4f,
    field_up: vec4f,
}

@group(0) @binding(0) var<uniform> frame: Frame;
// The heights the terrain's shadows are marched over, and the result:
// sun_shadow.wgsl. Then the aircraft's shadow map: aircraft_shadow.wgsl.
@group(0) @binding(9) var heightfield: texture_2d<f32>;
@group(0) @binding(10) var sun_shadow: texture_2d<f32>;
@group(0) @binding(11) var shadow_sampler: sampler_comparison;
@group(0) @binding(12) var aircraft_shadow_map: texture_depth_2d;

// The heightfield's levels: HEIGHTFIELD_SIZE heights square, this many
// metres apart. Mirrored in render/src/lib.rs.
const HEIGHTFIELD_SIZE = 256.0;
const HEIGHTFIELD_SPACING = array<f32, 2>(60.0, 480.0);

// Where a camera-relative point is in a level of the sun-shadow table,
// and whether it is inside the level at all.
fn sun_shadow_uv(plane: vec2f, level: u32) -> vec3f {
    let uv = plane / (HEIGHTFIELD_SPACING[level] * HEIGHTFIELD_SIZE) + 0.5;
    let inside = max(abs(uv.x - 0.5), abs(uv.y - 0.5));
    let half = 0.5 / HEIGHTFIELD_SIZE;
    let c = clamp(uv, vec2f(half), vec2f(1.0 - half));
    return vec3f(c.x, (c.y + f32(level)) * 0.5, inside);
}

// How much of the sun the terrain leaves a point `above` metres above
// the ground under it: 1 in the sun, 0 in the shadow of a hill. Points
// outside the heightfield are taken to be in the sun.
fn terrain_shadow(p: vec3f, above: f32) -> f32 {
    let rel = p - frame.field_origin.xyz;
    let plane = vec2f(dot(rel, frame.field_east.xyz), dot(rel, frame.field_north.xyz));
    let near = sun_shadow_uv(plane, 0u);
    let far = sun_shadow_uv(plane, 1u);
    let c_near = textureSampleLevel(sun_shadow, lut_sampler, near.xy, 0.0).r;
    let c_far = textureSampleLevel(sun_shadow, lut_sampler, far.xy, 0.0).r;
    // The fine level where there is one, fading into the coarse one at
    // its edge; the coarse one fading out at its own.
    let fine = 1.0 - smoothstep(0.42, 0.48, near.z);
    let coarse = 1.0 - smoothstep(0.42, 0.48, far.z);
    let needed = mix(c_far, max(c_near, c_far), fine);
    let shade = smoothstep(-2.0, 2.0, needed - above);
    return 1.0 - shade * coarse;
}

// How much of the sun the aircraft leaves a point: its shadow map, with
// four taps for a soft edge.
fn aircraft_shadow(p: vec3f) -> f32 {
    let light = frame.light_view_proj * vec4f(p, 1.0);
    let uv = vec2f(light.x * 0.5 + 0.5, 0.5 - light.y * 0.5);
    if any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) {
        return 1.0;
    }
    let depth = clamp(light.z, 0.0, 1.0) - 0.0005;
    let texel = 1.0 / vec2f(textureDimensions(aircraft_shadow_map));
    var lit = 0.0;
    for (var i = 0; i < 4; i++) {
        let o = vec2f(f32(i & 1) - 0.5, f32(i >> 1) - 0.5) * texel;
        lit += textureSampleCompareLevel(aircraft_shadow_map, shadow_sampler, uv + o, depth);
    }
    return lit * 0.25;
}

const PI = 3.14159265;

// The reflectance of the ground seen from above, for lighting things
// from below: the atmosphere's (atmosphere.misc.z), which the haze and
// the sky below the horizon use too.
fn ground_albedo() -> f32 {
    return atmosphere.misc.z;
}

// The light at a point: what arrives there from the sun and the moon
// through the air, on a surface square to each, lx; what the sky sheds
// on level ground, lx; and the luminance of level ground lit by all of
// it, cd/m², for light from below.
struct Lighting {
    sun: vec3f,
    moon: vec3f,
    sky: vec3f,
    ground: vec3f,
}

// The light at a point `height` metres above sea level whose zenith is
// `up`.
fn lighting(height: f32, up: vec3f) -> Lighting {
    let mu_s = dot(up, frame.sun_dir.xyz);
    let mu_m = dot(up, frame.moon_dir.xyz);
    let sun = frame.sun_light.xyz * transmittance_to_light(height, mu_s, frame.sun_dir.w);
    let moon = frame.moon_light.xyz * transmittance_to_light(height, mu_m, frame.moon_dir.w);
    let sky = frame.sun_light.xyz * sky_irradiance(height, mu_s) + frame.moon_light.xyz * sky_irradiance(height, mu_m)
        + PI * frame.night.xyz;
    return lighting_of(sun, moon, sky, up);
}

// The light at a point from its parts, where `lighting` has worked them
// out elsewhere: the ground's light follows from them.
fn lighting_of(sun: vec3f, moon: vec3f, sky: vec3f, up: vec3f) -> Lighting {
    let mu_s = dot(up, frame.sun_dir.xyz);
    let mu_m = dot(up, frame.moon_dir.xyz);
    let ground = ground_albedo() / PI * (sun * max(mu_s, 0.0) + moon * max(mu_m, 0.0) + sky);
    return Lighting(sun, moon, sky, ground);
}

// Illuminance from everywhere but the sun and the moon on a surface
// facing `normal`, lx: the sky from above, the ground's bounce from
// below, each taken as even. `up` is the vertical where the surface is.
fn ambient(light: Lighting, normal: vec3f, up: vec3f) -> vec3f {
    return mix(PI * light.ground, light.sky, dot(normal, up) * 0.5 + 0.5);
}

// What a mirror facing along `dir` would show: the sky above the
// horizon, as the camera sees it, and the ground below it.
fn surroundings(light: Lighting, dir: vec3f, up: vec3f) -> vec3f {
    return mix(light.ground, sky_luminance(dir), smoothstep(-0.05, 0.05, dot(dir, up)));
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

// The light a surface reflects to the eye from one light square to
// `illuminance` lx, `dir` towards it: Lambert diffuse plus
// Cook-Torrance specular with the GGX distribution, the
// height-correlated Smith visibility term and Schlick's Fresnel term, as
// in Lagarde and de Rousiers, "Moving Frostbite to Physically Based
// Rendering", SIGGRAPH 2014 course notes, section 3.1.
fn direct(f0: vec3f, diffuse: vec3f, a2: f32, normal: vec3f, to_eye: vec3f, dir: vec3f, illuminance: vec3f) -> vec3f {
    let half_way = normalize(dir + to_eye);
    let n_l = max(dot(normal, dir), 0.0);
    let n_v = max(dot(normal, to_eye), 1e-4);
    let n_h = max(dot(normal, half_way), 0.0);
    let v_h = max(dot(to_eye, half_way), 0.0);
    let d = n_h * n_h * (a2 - 1.0) + 1.0;
    let distribution = a2 / (PI * d * d);
    let visibility = 0.5
        / (n_l * sqrt(n_v * n_v * (1.0 - a2) + a2) + n_v * sqrt(n_l * n_l * (1.0 - a2) + a2) + 1e-5);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - v_h, 5.0);
    return (diffuse / PI * (1.0 - fresnel) + distribution * visibility * fresnel) * illuminance * n_l;
}

// The luminance a surface sends to the eye. `normal`, `to_eye` and `up`
// are unit vectors; `sunlit` is 1 in the sun and 0 in shadow.
//
// The sun and the moon are `direct` lights. The rest of the world is
// `ambient` on the diffuse part and a blurred reflection of
// `surroundings` on the specular part.
fn lit(surface: Surface, light: Lighting, normal: vec3f, to_eye: vec3f, up: vec3f, sunlit: f32) -> vec3f {
    // Metals reflect their colour and have no diffuse part.
    let f0 = mix(vec3f(surface.f0), surface.color, surface.metallic);
    let diffuse = surface.color * (1.0 - surface.metallic);
    // Kept away from zero, where the highlight is a single bright pixel.
    let roughness = clamp(surface.roughness, 0.045, 1.0);
    let a2 = pow(roughness, 4.0);
    let n_v = max(dot(normal, to_eye), 1e-4);
    let lights = direct(f0, diffuse, a2, normal, to_eye, frame.sun_dir.xyz, light.sun * sunlit)
        + direct(f0, diffuse, a2, normal, to_eye, frame.moon_dir.xyz, light.moon);

    // A fully rough surface mirrors its surroundings evenly blurred: the
    // luminance of a matt white surface facing the same way.
    let reflected = reflect(-to_eye, normal);
    let mirror = mix(surroundings(light, reflected, up), ambient(light, reflected, up) / PI, roughness);
    let indirect = diffuse / PI * ambient(light, normal, up) + mirror * mirrored(f0, roughness, n_v);
    return lights + indirect;
}

// A luminance as the scene's target stores it: multiplied by the
// camera's exposure, so that the values kept are near 1 whatever the
// light, then compressed as c / (1 + max(c)) so that what the four
// samples of a pixel average to is what they would after the tone curve
// (Karis, "Tone mapping", 2013,
// https://graphicrants.blogspot.com/2013/12/tone-mapping.html). Without
// it a pixel that the sun's or the moon's disc only touches is still far
// brighter than white, and the disc's edge is a block of white pixels.
// The tone curve undoes it (`decoded` in tonemap.wgsl), as does anything
// that reads the scene back.
//
// With COUNT the scene is not drawn but counted: every fragment writes 1,
// which is added up to tell how much of the picture each draw shades.
// See `Counting` in render/src/gpu.rs.
fn exposed(luminance: vec3f) -> vec4f {
#if COUNT
    return vec4f(1.0);
#else
    return vec4f(compressed(luminance), 1.0);
#endif
}

// A luminance exposed and compressed as `exposed` stores it. Things that
// cover only part of a pixel, the discs of the sun and the moon, are
// mixed with what is behind them in this form.
fn compressed(luminance: vec3f) -> vec3f {
    let c = max(luminance * frame.exposure.x, vec3f(0.0));
    return c / (1.0 + max(max(c.r, c.g), c.b));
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

// What a fragment at infinity writes: the sky and the stars.
fn fs_out_behind(luminance: vec3f) -> FsOut {
    return FsOut(exposed(luminance), BEHIND);
}

// The same for a colour already in the target's form, `compressed`.
fn fs_out_behind_stored(stored: vec3f) -> FsOut {
#if COUNT
    return FsOut(vec4f(1.0), BEHIND);
#else
    return FsOut(vec4f(stored, 1.0), BEHIND);
#endif
}
#else
struct FsOut {
    @location(0) color: vec4f,
}

fn fs_out(luminance: vec3f, distance: f32) -> FsOut {
    return FsOut(exposed(luminance));
}

const BEHIND = 0.0;

fn fs_out_behind(luminance: vec3f) -> FsOut {
    return FsOut(exposed(luminance));
}

fn fs_out_behind_stored(stored: vec3f) -> FsOut {
#if COUNT
    return FsOut(vec4f(1.0));
#else
    return FsOut(vec4f(stored, 1.0));
#endif
}
#endif
