// Lights that are points: an airport's, an obstacle's, a bridge's, the
// aircraft's own. Each is a few pixels' blur of the illuminance it
// sends to the eye, as a star is (stars.wgsl), larger where the light
// itself is larger than that, with the glare an eye sees about a bright
// light. The page works out each light's intensity towards the camera
// (the `lights` crate); here it is dimmed by the haze, and the control's
// mode is chosen by the light around it.
//
// A light is a point at the place it stands, brought towards the camera
// by a little so that the ground it stands on, drawn at a coarse level
// of detail, does not hide it. In the one scene pass its quad is tested
// against the scene's depth and does not write it. In the hybrid scene
// the whole quad is shown or hidden by what is at the light's own place
// (`hidden`): the glare about a light that is seen is in the eye, and
// the ground beside it, nearer than the light, does not hide it. Tested
// pixel by pixel with one sample, the veils of a final's runway lights
// lost three fifths of what the meter reads of them where the eye looks,
// and two fifths with four samples, which cover a pixel's edge in part
// (kpao-final-night, 2026-12-01).

struct LampIn {
    // From the camera, m.
    @location(0) offset: vec3f,
    // The radius of what shines, m.
    @location(1) radius: f32,
    // What it sends towards the camera, cd, by day, in twilight and at
    // night: the control picks one.
    @location(2) day: vec3f,
    @location(3) twilight: vec3f,
    @location(4) night: vec3f,
    // The illuminance on a vertical surface facing the northern sky at
    // which the control goes from day to twilight and from twilight to
    // night, lx.
    @location(5) switches: vec2f,
    // The share of its light that counts for its glare, by day, in
    // twilight and at night (`lights::Fixture::glare`).
    @location(6) glare: vec3f,
    // What it sends on average over its flashes, cd, by day, in twilight
    // and at night: what the meter counts of it (`lights::Fixture::mean`,
    // `fs_out_light`). A steady light's is what it sends.
    @location(7) mean: vec3f,
}

struct VsOut {
    @builtin(position) clip: vec4f,
    // Where in the quad, in pixels from its centre; for the splat, in
    // texels of the glare's first level (`GLARE_SPLAT`), the light's
    // place there.
    @location(0) offset: vec2f,
    // The luminance at the blur's centre, cd/m², and the blur's standard
    // deviation, pixels.
    @location(1) peak: vec3f,
    @location(2) sigma: f32,
    // The illuminance at the eye, lx, for the glare.
    @location(3) illuminance: vec3f,
    // The angle of a pixel, degrees, and how far the quad reaches,
    // pixels; the share of the light that counts for its glare.
    @location(4) pixel_degrees: f32,
    @location(5) reach: f32,
    @location(6) glare: f32,
    // Its mean illuminance at the eye, lx, for the meter.
    @location(7) mean: f32,
    // For the splat: the pixel the light is at, and log2 of how far in
    // front of the camera it is, brought towards it, m.
    // In the scene, the pixel the light is at and log2 of how far it is,
    // brought towards the camera, m.
    @location(8) @interpolate(flat) seen_at: vec3f,
    // Over 0 where the light's quad draws all its glare (`whole` in `vs`):
    // the most that the kernel may be there, for the
    // glare to be no brighter than LAMP_BRIGHTEST.
    @location(9) @interpolate(flat) whole: f32,
    // The light's depth, brought towards the camera, reversed: what
    // hides it in the hybrid scene (`hidden`).
    @location(10) @interpolate(flat) depth: f32,
}

#if GLARE_SPLAT
// The scene's distance, resolved (`distance_out`, common.wgsl): what
// hides a light from the splat, as the scene's depth hides its quad.
@group(1) @binding(4) var scene_distance: texture_2d<f32>;
#else
// In the hybrid scene, where the lights are drawn after the rest with
// one sample a pixel (`render::gpu`, "scene lights"): its thin pass's
// distance, resolved, log2 of m times how much of the pixel is covered
// in red and that cover in alpha. What it covers in front of a light
// hides that much of it; the solid surfaces hide it by their depth. A
// texel of nothing in the one scene pass, where the depth does it all.
@group(1) @binding(0) var thin_distance: texture_2d<f32>;
// The hybrid scene's solid surfaces' depth, which its lights' pass reads
// and does not write; a texel of the farthest in the one scene pass.
@group(1) @binding(1) var solid_depth: texture_depth_2d;
#endif

// The least blur, pixels: a star's (stars.wgsl).
const LAMP_SIGMA = 0.7;

// The glare about a light: the veiling luminance of the light scattered
// in the eye, by the general disability glare equation of CIE 146:2002
// ("CIE equations for disability glare"), for an observer of 25 with
// eyes of pigmentation 0.5:
//   L / E = 10 / θ³ + (5 / θ² + 0.1 p / θ)(1 + (A / 62.5)⁴) + 0.0025 p,
// cd/m² for E in lx at the eye and θ in degrees from the light, valid
// from 0.1 to 100 degrees. A display cannot be as bright as a light, so
// the eye looking at it does not make this glare itself; drawing it is
// what lets brightness read as brightness (Spencer, Shirley, Zimmerman
// and Greenberg, "Physically-based glare effects for digital images",
// SIGGRAPH 1995). Within GLARE_INNER degrees the core has it.
const GLARE_INNER = 0.1;
const GLARE_AGE = 1.0256; // 1 + (25 / 62.5)^4
const GLARE_PIGMENT = 0.5;

fn veil(theta: f32) -> f32 {
    let t = max(theta, GLARE_INNER);
    return 10.0 / (t * t * t) + (5.0 / (t * t) + 0.1 * GLARE_PIGMENT / t) * GLARE_AGE + 0.0025 * GLARE_PIGMENT;
}
// The glare is drawn in two parts (render/src/glare.rs): within
// GLARE_NEAR pixels of a light, by its own quad, the kernel less what the
// glare's pyramid draws there, faded out from GLARE_NEAR_FADE; beyond,
// by the pyramid, at a cost that does not grow with the number of
// lights. `glare::NEAR` and `glare::NEAR_FADE`.
const GLARE_NEAR = 10.0;
const GLARE_NEAR_FADE = 8.0;

// A light within this many metres of the eye draws all its glare with its own quad,
// as far as GLARE_REACH pixels, fading out over its last quarter, and is
// not splatted into the pyramid: a handful of quads, and the pyramid's
// passes are not run for them alone (`glare::EYE`). So does any light in a
// picture where few have glare to see (`glare::few`).
const GLARE_EYE = 20.0;
// The same for an aircraft's light: the chase camera is 10 m from a small
// aircraft and 50 m from an airliner. `glare::OWN`.
const GLARE_OWN = 80.0;
const GLARE_REACH = 160.0;
// Its quad reaches no farther than its glare can be seen: `glare::FAINTEST`,
// exposed.
const GLARE_FAINTEST = 1.0 / 2048.0;

// An aircraft's own light so near is a lamp of some pixels, a thousand times
// as bright as the picture's white: the tone curve makes a white disc of it,
// whatever its colour. Its core and its glare are each drawn no brighter than
// this, exposed, in the lamp's colour: a choice. The meter counts all of it.
const LAMP_BRIGHTEST = 2.0;
// The control's level of a light that is always on, which an aircraft's are
// (`Fixture::switch`, lights/src/fixture.rs), lx.
const ALWAYS_ON = 1e9;

// What the pyramid draws of a light of 1 lx `r` pixels from it, within
// GLARE_NEAR: the frame's table of it at radii of half a pixel.
fn glare_far(r: f32) -> f32 {
    let u = min(r * 2.0, 22.999);
    let i = u32(floor(u));
    let f = u - f32(i);
    let a = frame.glare_near[i / 4u][i % 4u];
    let b = frame.glare_near[(i + 1u) / 4u][(i + 1u) % 4u];
    return mix(a, b, f);
}

// The near part of the kernel at `r` pixels: `glare::near`.
fn glare_near(r: f32, pixel_degrees: f32) -> f32 {
    return max(veil(r * pixel_degrees) - glare_far(r), 0.0) * (1.0 - smoothstep(GLARE_NEAR_FADE, GLARE_NEAR, r));
}

// The splat into the first level of the glare's pyramid, which is half
// the picture's size: a quad of a texel each way about the light, each
// texel taking its share of it bilinearly. `glare::FIRST`.
const GLARE_FIRST = 2.0;
// The glare's levels are over a field half as wide and half as tall again
// as the picture, the picture in its middle: `GLARE_FIELD` in
// render/src/gpu.rs, whose sizes are the picture's times 3/4 at the
// first level, rounded down.
// What the splat is scaled by: glare.wgsl's GLARE_SPLAT_SCALE.
const GLARE_SPLAT_SCALE = 16.0;

// The least illuminance at the eye at which a light is seen, lx, against
// a background of luminance `b`, cd/m²: ICAO Doc 9328 (Manual of Runway
// Visual Range Observing and Reporting Practices, 3rd edition, 2005,
// amendment 3 of 2018), paragraph 6.6.6, equation (6),
//   log ET = 0.57 log B + 0.05 (log B)² - 6.66,
// taken as no less than 8 × 10⁻⁷ lx, "because the cockpit is never
// completely dark". The curve is fitted to the steps of table 6-4, from
// night (B up to 50 cd/m²) to sunlit fog (above 12,000): B is held to
// 10⁻⁴ to 10⁵ here, where the quadratic turns. Mirrored in
// `render::seen_threshold`.
fn seen_threshold(b: f32) -> f32 {
    let l = clamp(log2(max(b, 1e-30)) * 0.30103, -4.0, 5.0);
    return max(pow(10.0, 0.57 * l + 0.05 * l * l - 6.66), 8e-7);
}

// How much of a light the eye sees whose effective illuminance at the
// eye is `e`, lx: none below half the threshold, all from twice it, and
// between, in proportion to the logarithm. The fade is a rule: the
// threshold is where a light is seen with some certainty, not a sharp
// edge. The background is what the eye adapts to: the light meter's
// average luminance, which sets the exposure (`render::exposure`): with
// a meter's calibration of 12.5, B = 12.5 × 2^EV100 / 100.
fn seen_share(e: f32) -> f32 {
    let b = 0.125 / (1.2 * frame.exposure.x);
    return clamp(0.5 + 0.5 * log2(max(e, 1e-30) / seen_threshold(b)), 0.0, 1.0);
}

fn luminance_of(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

// `render::behind_the_curve`.
fn behind_the_curve(eye: f32, distance: f32, rise: f32, radius: f32) -> bool {
    if rise >= 0.0 {
        return false;
    }
    let lamp = eye + rise + 0.5 * (distance * distance - rise * rise) / radius;
    let floor = min(min(eye, lamp), 0.0) - 10.0;
    let above = eye - floor;
    let c = above * (2.0 * (radius + floor) + above);
    let b = (radius + eye) * rise / distance;
    let disc = b * b - c;
    return disc > 0.0 && c / (sqrt(disc) - b) < distance - 50.0;
}

@vertex
fn vs(@builtin(vertex_index) index: u32, lamp: LampIn) -> VsOut {
    let nowhere = VsOut(vec4f(2.0, 2.0, 0.0, 1.0), vec2f(0.0), vec3f(0.0), 1.0, vec3f(0.0), 1.0, 1.0, 0.0, 0.0, vec3f(0.0), 0.0, 0.0);
    let corners = array(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0), vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0));
    let distance = length(lamp.offset);
    if distance < 0.05 {
        return nowhere;
    }
    let dir = lamp.offset / distance;
    // Behind the earth's curve: hidden whatever terrain is drawn.
    let rise = dot(lamp.offset, frame.up.xyz);
    if behind_the_curve(frame.planet.w, distance, rise, ground_radius()) {
        return nowhere;
    }

    // The control's mode, from the light on the sky's side of the
    // light: half the sky's light on level ground for a vertical
    // surface, as for an even sky, which is what a photocell facing
    // north sees.
    let up = normalize(lamp.offset + frame.up.xyz * frame.sphere.x);
    let height = length(lamp.offset + frame.up.xyz * camera_radius()) - ground_radius();
    let light = lighting(max(height, 0.0), up);
    let ambient = 0.5 * luminance_of(light.sky);
    var intensity = lamp.night;
    var share = lamp.glare.z;
    var mean = lamp.mean.z;
    if ambient > lamp.switches.x {
        intensity = lamp.day;
        share = lamp.glare.x;
        mean = lamp.mean.x;
    } else if ambient > lamp.switches.y {
        intensity = lamp.twilight;
        share = lamp.glare.y;
        mean = lamp.mean.y;
    }
    // Between its flashes a light is still drawn, for its mean.
    if max(max(intensity.r, intensity.g), intensity.b) <= 0.0 && mean <= 0.0 {
        return nowhere;
    }

    var clip = frame.view_proj * vec4f(lamp.offset, 1.0);
    if clip.w <= 0.0 {
        return nowhere;
    }
    let ndc = clip.xy / clip.w;
    let pixel = (vec2f(ndc.x, -ndc.y) * 0.5 + 0.5) * frame.viewport.xy;
    let through = haze(dir, distance).transmittance;
    // What reaches the eye, as much of it as the eye sees: a flash by
    // its effective illuminance, what is drawn times its glare share
    // (`lights::Fixture::glare`). What the meter counts is all of it.
    let arrives = intensity * through / (distance * distance);
    let illuminance = arrives * seen_share(luminance_of(arrives) * share);
    let mean_illuminance = mean * luminance_of(through) / (distance * distance);

    // A pixel's angle, rad, and the light's radius in pixels.
    let pixel_angle = sqrt(frame.viewport.z);
    let radius = lamp.radius / distance / pixel_angle;
    let sigma = sqrt(LAMP_SIGMA * LAMP_SIGMA + 0.25 * radius * radius);
    // A Gaussian blur gathers 2π σ² pixels' worth of its peak.
    var peak = illuminance / (2.0 * PI * sigma * sigma * frame.viewport.z);

    // The quad reaches as far as the blur and the near part of the glare,
    // or all the glare of a light by the eye.
    let pixel_degrees = degrees(pixel_angle);
    // Beyond GLARE_NEAR, 0.7 degrees or more, the kernel is under 20 / θ².
    let brightest = max(max(illuminance.r, max(illuminance.g, illuminance.b)), mean_illuminance) * share * frame.exposure.x;
    let seen_to = clamp(sqrt(20.0 * brightest / GLARE_FAINTEST) / pixel_degrees, GLARE_NEAR, GLARE_REACH);
    // Or of any light, where so few have glare to see that the pyramid is not
    // run (`glare::few`).
    let always_on = lamp.switches.x >= ALWAYS_ON;
    let near = select(GLARE_EYE, GLARE_OWN, always_on);
    let whole = distance < near || (frame.glare_weights[0].x < 0.5 && seen_to > GLARE_NEAR);
    let reach = max(3.0 * sigma, select(GLARE_NEAR, seen_to, whole));
    var most = select(0.0, 1e9, whole);
    if whole && always_on {
        // Without a limit at GLARE_OWN, as beyond it.
        let limit = LAMP_BRIGHTEST * exp2(16.0 * smoothstep(0.8, 1.0, distance / near));
        most = limit / max(brightest, 1e-9);
        peak *= min(limit / max(max(peak.r, max(peak.g, peak.b)) * frame.exposure.x, 1e-9), 1.0);
    }
    // Brought towards the camera: half a metre and a hundredth of the
    // distance, never more than half of it.
    let pulled = lamp.offset * (1.0 - min(0.5 + 0.01 * distance, 0.5 * distance) / distance);
    clip = frame.view_proj * vec4f(pulled, 1.0);
#if GLARE_SPLAT
    if whole {
        return nowhere;
    }
    // A texel each way of the first level about the light, whose place
    // there the fragments are weighed by. The level is over a field
    // wider than the picture (`GLARE_FIELD`), so that a light outside it
    // veils it too: the picture in its middle, at GLARE_FIRST pixels a
    // texel.
    let seen_at = vec3f(pixel, log2(max(clip.w, 1e-3)));
    let field = floor(frame.viewport.xy * 3.0 / 4.0);
    let at = pixel / GLARE_FIRST + 0.5 * (field - frame.viewport.xy / GLARE_FIRST);
    let corner = at + corners[index];
    clip = vec4f(corner.x / field.x * 2.0 - 1.0, 1.0 - corner.y / field.y * 2.0, 0.0, 1.0);
    return VsOut(clip, at, peak, sigma, illuminance, pixel_degrees, reach, share, mean_illuminance, seen_at, 0.0, 0.0);
#else
    let offset = corners[index] * reach;
    let depth = clip.z / clip.w;
    clip = vec4f(clip.xy + offset * 2.0 / frame.viewport.xy * clip.w, clip.zw);
    // Where it is, and log2 of how far in front of the camera, brought
    // towards it, as the splat has it: for what hides it.
    let seen = vec3f(pixel, log2(max(clip.w, 1e-3)));
    return VsOut(clip, offset, peak, sigma, illuminance, pixel_degrees, reach, share, mean_illuminance, seen, most, depth);
#endif
}

#if GLARE_SPLAT
// A texel of the glare's first level takes the light's illuminance times
// its share for the glare, exposed, by how near its centre is to the
// light, (1 - |dx|)(1 - |dy|) texels: a bilinear splat, all of it among
// the four texels about the light. Its mean over its flashes, for the
// meter, in alpha. Not where the scene is nearer than the light.
@fragment
fn fs(in: VsOut) -> @location(0) vec4f {
    let d = abs(in.clip.xy - in.offset);
    let share = max(1.0 - d.x, 0.0) * max(1.0 - d.y, 0.0);
    // Outside the picture nothing is known of what is in front of it.
    // Inside, the farthest of the 3 by 3 pixels about it: the distance is
    // resolved, its samples' mean, and a light at the edge of what holds
    // it is seen in some of its samples, as its core is.
    let inside = all(in.seen_at.xy >= vec2f(0.0)) && all(in.seen_at.xy < frame.viewport.xy);
    var scene = 1e9;
    if inside {
        scene = -1e9;
        let last = vec2i(frame.viewport.xy) - 1;
        for (var j = -1; j <= 1; j++) {
            for (var i = -1; i <= 1; i++) {
                let p = clamp(vec2i(in.seen_at.xy) + vec2i(i, j), vec2i(0), last);
                scene = max(scene, textureLoad(scene_distance, p, 0).r);
            }
        }
    }
    // Hidden, it adds nothing: zero, not `discard`, which on a tiled GPU
    // holds back the whole draw's blending behind each fragment's test.
    if share <= 0.0 || in.seen_at.z > scene + 0.002 {
        return vec4f(0.0);
    }
    // In 16-bit floats, which add: the illuminance at the eye, lx, not
    // exposed, times GLARE_SPLAT_SCALE, which the sum takes back with the
    // exposure (glare.wgsl). What falls below the floats' range is then
    // lost whatever the exposure: lost from exposed light, scaled by
    // 1/1024, a final's runway and city lights fell out of the meter's
    // reading as the exposure went down, which raised it again, and
    // kpao-short-final-night's exposure went round six values for good
    // (2026-12-01). A light splatted is 20 m or more from the eye
    // (`GLARE_EYE`): 200,000 cd there is 500 lx, 8,000 here, which
    // several such may add to; the least held as a normal float is
    // 4e-6 lx, a fiftieth of a 200 cd runway edge light's at 1 km.
    let held = 60000.0;
    let light = min(in.illuminance * in.glare * GLARE_SPLAT_SCALE, vec3f(held));
    let mean = min(in.mean * in.glare * GLARE_SPLAT_SCALE, held);
    return vec4f(light, mean) * share;
}
#else
// How much of a light at pixel `at`, of depth `depth`, is hidden in the
// hybrid scene: by the solid surfaces where they are nearer than it at
// every one of the 3 by 3 pixels about it (the farthest of them, as the
// splat reads the scene's distance: a light at the edge of what holds
// it is seen), and by as much of its pixel as the thin pass covers in
// front of it. Outside the picture nothing is known: none. In the one
// scene pass the depth read is of the farthest and the thin pass's of
// nothing, and its depth test hides it.
fn hidden(at: vec3f, depth: f32) -> f32 {
    let size = vec2i(textureDimensions(solid_depth));
    if any(at.xy < vec2f(0.0)) || any(at.xy >= vec2f(size)) {
        return 0.0;
    }
    let p = vec2i(at.xy);
    var farthest = 1.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            farthest = min(farthest, textureLoad(solid_depth, clamp(p + vec2i(i, j), vec2i(0), size - 1), 0));
        }
    }
    // Reversed depth: nearer is greater.
    if depth < farthest {
        return 1.0;
    }
    let thin = textureLoad(thin_distance, clamp(p, vec2i(0), vec2i(textureDimensions(thin_distance)) - 1), 0);
    return select(0.0, clamp(thin.a, 0.0, 1.0), thin.a > 0.0 && thin.r / thin.a < at.z);
}

@fragment
fn fs(in: VsOut) -> FsOut {
    let r2 = dot(in.offset, in.offset);
    let blur = exp(-r2 / (2.0 * in.sigma * in.sigma));
    let core = in.peak * blur;
    let r = sqrt(r2);
    // The near part of the glare (`glare_near`); the far part is the
    // pyramid's, which the tone curve adds (composite.wgsl).
    let all = veil(r * in.pixel_degrees) * (1.0 - smoothstep(0.75 * in.reach, in.reach, r));
    let own = in.whole > 0.0;
    let spread = in.glare * select(glare_near(r, in.pixel_degrees), all, own);
    let glare = in.illuminance * select(spread, min(spread, in.glare * in.whole), own);
    // The same of its mean, for the meter: the core's blur gathers
    // 2π σ² pixels' worth of its peak (`vs`); and its veil apart.
    let veil_mean = in.mean * spread;
    let mean = in.mean * blur / (2.0 * PI * in.sigma * in.sigma * frame.viewport.z) + veil_mean;
    let kept = 1.0 - hidden(in.seen_at, in.depth);
    return fs_out_light((core + glare) * kept, mean * kept, veil_mean * kept);
}
#endif
