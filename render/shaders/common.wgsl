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
    // the radius of sea level, z: the camera's distance from the centre,
    // w: the camera's height above sea level, z - x without the rounding.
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
    // The camera's place on the noise lattice in cells of 4096 m
    // (`noise::Point`, worked out in f64): the cell's whole numbers, and
    // the fraction of the way through it. A fragment's place is
    // `noise_at3(noise_cell.xyz, noise_frac.xyz, position / 4096)`, the
    // same from any camera (README, "Randomness").
    noise_cell: vec4i,
    noise_frac: vec4f,
}

@group(0) @binding(0) var<uniform> frame: Frame;
// The heights the terrain's shadows are marched over, and the result:
// sun_shadow.wgsl. Then the aircraft's shadow map: aircraft_shadow.wgsl.
@group(0) @binding(9) var heightfield: texture_2d<f32>;
@group(0) @binding(10) var sun_shadow: texture_2d<f32>;
@group(0) @binding(11) var shadow_sampler: sampler_comparison;
@group(0) @binding(12) var aircraft_shadow_map: texture_depth_2d;
// The landmarks' shadow maps, cascades about the camera
// (render/src/shadow.rs): the depth of what is whole in each, and the
// share of the sunlight let through by the faint parts in front of it
// (landmark_shadow.wgsl).
@group(0) @binding(18) var<uniform> cascades: Cascades;
@group(0) @binding(19) var cascade_depth: texture_depth_2d_array;
@group(0) @binding(20) var cascade_cover: texture_2d_array<f32>;

struct Cascade {
    // From a point relative to the camera to the map: x and y from -1
    // to 1 across it, depth from 0 towards the sun to 1 away from it.
    light: mat4x4f,
    // x: the size of a texel, m.
    texel: vec4f,
}

struct Cascades {
    cascades: array<Cascade, CASCADES>,
}

// A part of a landmark whose thickness comes to less than this share of
// a pixel, or of a texel of a shadow map, is not drawn, and fades out
// from twice that (parts.wgsl). `landmark::index::GONE`: the generator
// leaves a part out of a level of detail on the strength of it.
const GONE = 0.0625;

// Mirrored in render/src/shadow.rs.
const CASCADES = 5u;
const CASCADE_SIZE = 2048.0;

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

// How much of the sun the landmarks leave a point `p`, relative to the
// camera, on a surface facing `normal`, from the finest cascade that
// holds it, blended into the next over the outer part of each and out
// to nothing over the outer part of the last. `own` is, for a part of a
// landmark, how far it reaches either way across the sunlight, so that
// the share of the light it lets through itself where it is faint in a
// map is not taken from it; 0 for anything else. A surface that is in
// the maps itself, a landmark's, is looked up `offset` texels out along
// its normal as far as it slopes from the sunlight, so as not to shadow
// itself (Holbert, "Normal Offset Shadows", 2011); the terrain and the
// aircraft, which are not in them, are looked up where they are.
fn landmark_shadow(p: vec3f, normal: vec3f, own: f32, offset: f32) -> f32 {
    let n_l = dot(normal, frame.sun_dir.xyz);
    let slope = sqrt(max(1.0 - n_l * n_l, 0.0));
    for (var k = 0u; k < CASCADES; k++) {
        let at = cascade_at(k, p + normal * (offset * slope * cascades.cascades[k].texel.x));
        let edge = max(abs(at.x), abs(at.y));
        if edge < 1.0 - 2.0 / CASCADE_SIZE && at.z > 0.0 && at.z < 1.0 {
            let lit = cascade_lit(k, at, own);
            let blend = smoothstep(0.8, 0.95, edge);
            if blend <= 0.0 {
                return lit;
            }
            if k + 1u == CASCADES {
                return mix(lit, 1.0, blend);
            }
            let next = cascade_at(k + 1u, p + normal * (offset * slope * cascades.cascades[k + 1u].texel.x));
            return mix(lit, cascade_lit(k + 1u, next, own), blend);
        }
    }
    return 1.0;
}

fn cascade_at(k: u32, p: vec3f) -> vec3f {
    return (cascades.cascades[k].light * vec4f(p, 1.0)).xyz;
}

// How much of the sun a point at `at` in cascade `k` sees: nine
// compared taps of the depth a texel apart, each between four texels,
// which weigh the texels of a square four wide as 1, 3, 3, 1 each way;
// times the share the faint parts let through.
fn cascade_lit(k: u32, at: vec3f, own: f32) -> f32 {
    let uv = vec2f(at.x * 0.5 + 0.5, 0.5 - at.y * 0.5);
    let texel = 1.0 / CASCADE_SIZE;
    var lit = 0.0;
    for (var i = 0; i < 9; i++) {
        let o = vec2f(f32(i % 3) - 1.0, f32(i / 3) - 1.0) * texel;
        let w = (2.0 - abs(f32(i % 3) - 1.0)) * (2.0 - abs(f32(i / 3) - 1.0));
        lit += w * textureSampleCompareLevel(cascade_depth, shadow_sampler, uv + o, k, at.z);
    }
    lit /= 16.0;
    let through = textureSampleLevel(cascade_cover, lut_sampler, uv, k, 0.0).r;
    // What the point's own part lets through, if it is faint here: as
    // landmark_shadow.wgsl drew it, `coverage` in parts.wgsl.
    var mine = 1.0;
    let whole = cascades.cascades[k].texel.x;
    if own > 0.0 && 2.0 * own < whole {
        mine = 1.0 - smoothstep(GONE, 2.0 * GONE, 2.0 * own / whole) * 2.0 * own / whole;
    }
    return lit * min(through / max(mine, 1e-3), 1.0);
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
// `up`, where the camera is.
fn lighting(height: f32, up: vec3f) -> Lighting {
    return lighting_at(vec3f(0.0), height, up);
}

// The light at a point `p` from the camera, `height` metres above sea
// level, whose zenith is `up`. Under clouds the sky's light is what the
// layers above let through, with the sunlight they spread
// (`cloud_light` in clouds.wgsl); the sun's own light is not dimmed
// here, but by the cloud's shadow where the surface is shaded
// (`cloud_shadow`), which knows where the clouds are.
fn lighting_at(p: vec3f, height: f32, up: vec3f) -> Lighting {
    let mu_s = dot(up, frame.sun_dir.xyz);
    let mu_m = dot(up, frame.moon_dir.xyz);
    let sun = frame.sun_light.xyz * transmittance_to_light(height, mu_s, frame.sun_dir.w);
    let moon = frame.moon_light.xyz * transmittance_to_light(height, mu_m, frame.moon_dir.w);
    var sky = frame.sun_light.xyz * sky_irradiance(height, mu_s) + frame.moon_light.xyz * sky_irradiance(height, mu_m)
        + PI * frame.night.xyz;
    if cloud_any() {
        let c = cloud_light(p, height, max(mu_s, 0.0), true);
        let m = cloud_light(p, height, max(mu_m, 0.0), true);
        sky = sky * c.sky + sun * max(mu_s, 0.0) * c.diffused + moon * max(mu_m, 0.0) * m.diffused;
    }
    return lighting_of(sun, moon, sky, up);
}

// How much of the sun's light the clouds leave a point on the ground or
// near it, `p` from the camera: the sun-shadow table's second channel,
// marched from the heightfield's ground towards the sun every frame
// (sun_shadow.wgsl), and beyond the table what the layers let through
// on average. 1 without clouds.
fn cloud_shadow(p: vec3f, height: f32) -> f32 {
    if !cloud_any() {
        return 1.0;
    }
    let rel = p - frame.field_origin.xyz;
    let plane = vec2f(dot(rel, frame.field_east.xyz), dot(rel, frame.field_north.xyz));
    let near = sun_shadow_uv(plane, 0u);
    let far = sun_shadow_uv(plane, 1u);
    let c_near = textureSampleLevel(sun_shadow, lut_sampler, near.xy, 0.0).g;
    let c_far = textureSampleLevel(sun_shadow, lut_sampler, far.xy, 0.0).g;
    let fine = 1.0 - smoothstep(0.42, 0.48, near.z);
    let coarse = 1.0 - smoothstep(0.42, 0.48, far.z);
    let up = normalize(p + frame.up.xyz * frame.sphere.x);
    let mean = cloud_light(p, height, max(dot(up, frame.sun_dir.xyz), 0.0), true).direct;
    return mix(mean, mix(c_far, c_near, fine), coarse);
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
// Under clouds the sky is their base, as bright as the light they let
// through over π, as much as they cover it above the camera.
fn surroundings(light: Lighting, dir: vec3f, up: vec3f) -> vec3f {
    var sky = sky_luminance(dir);
    if cloud_any() {
        let cover = cloud_light(vec3f(0.0), frame.planet.w, max(dot(up, frame.sun_dir.xyz), 0.0), true).cover;
        sky = mix(sky, light.sky / PI, cover);
    }
    return mix(light.ground, sky, smoothstep(-0.05, 0.05, dot(dir, up)));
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
// which is added up to tell how much of the picture each draw shades,
// and beside it what it ran in its loops, in units of 1,024 operations:
// `count_work`, which the renderer adds to at the head of every loop's
// body (`shader::instrument`). See `Counting` in
// render/src/gpu.rs.
#if COUNT
var<private> count_work: f32;

fn counted() -> vec4f {
    let work = count_work / 1024.0;
    return vec4f(1.0, work, 1.0, work);
}
#endif

fn exposed(luminance: vec3f) -> vec4f {
#if COUNT
    return counted();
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

// What a fragment of a surface writes: its colour, and its distance
// in front of the camera for the clouds (cloud_march.wgsl): log2 of
// `distance`, m, which is how far it is along the camera's axis. Depth
// comes from the projection: the near plane is 1, and depth falls as
// near / distance towards 0 at infinity. In 32-bit floats, which are
// finest near 0, that tells centimetres apart at the horizon.
struct FsOut {
    @location(0) color: vec4f,
    @location(1) distance: vec4f,
}

// log2 of the distance written for what is at infinity: 10^9 m, beyond
// any cloud.
const FARTHEST_LOG2 = 30.0;

fn distance_out(distance: f32) -> vec4f {
    return vec4f(log2(max(distance, 1e-3)), 0.0, 0.0, 1.0);
}

fn fs_out(luminance: vec3f, distance: f32) -> FsOut {
    return FsOut(exposed(luminance), distance_out(distance));
}

// The depth of what is behind everything else.
const BEHIND = 0.0;

// What a fragment at infinity writes: the sky and the stars.
fn fs_out_behind(luminance: vec3f) -> FsOut {
    return FsOut(exposed(luminance), vec4f(FARTHEST_LOG2, 0.0, 0.0, 1.0));
}

// The same for a colour already in the target's form, `compressed`.
fn fs_out_behind_stored(stored: vec3f) -> FsOut {
#if COUNT
    return FsOut(counted(), vec4f(FARTHEST_LOG2, 0.0, 0.0, 1.0));
#else
    return FsOut(vec4f(stored, 1.0), vec4f(FARTHEST_LOG2, 0.0, 0.0, 1.0));
#endif
}
