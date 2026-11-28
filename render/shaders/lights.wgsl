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
// of detail, does not hide it. Its quad is tested against the scene's
// depth and does not write it.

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
    // Where in the quad, in pixels from its centre.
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
}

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
// How faint the glare is drawn to: a share of the luminance of white
// under the light where the camera is (`camera_incident`), and the
// widest it is drawn, pixels. It fades out over the last quarter of its
// reach, which is where it is that faint, unless the light is so bright
// that the widest is reached. The exposure is never brighter than that
// white makes white (render/src/metering.rs, ISO 2720's floor), so the
// glare is drawn about as far as a hundredth of the picture's white, or
// farther.
// Not the exposure itself: the meter reads the glare, and a reach that
// followed the exposure the meter sets could chase it for ever.
const GLARE_FAINTEST = 0.01;
const GLARE_REACH = 160.0;

fn luminance_of(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

@vertex
fn vs(@builtin(vertex_index) index: u32, lamp: LampIn) -> VsOut {
    let nowhere = VsOut(vec4f(2.0, 2.0, 0.0, 1.0), vec2f(0.0), vec3f(0.0), 1.0, vec3f(0.0), 1.0, 1.0, 0.0, 0.0);
    let corners = array(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0), vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0));
    let distance = length(lamp.offset);
    if distance < 0.05 {
        return nowhere;
    }
    let dir = lamp.offset / distance;
    // Behind the earth's curve: hidden whatever terrain is drawn.
    let r = camera_radius();
    let mu = dot(dir, frame.up.xyz);
    let ground = to_ground(r, mu, ground_radius());
    if ground >= 0.0 && ground < distance - 50.0 {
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
    let through = haze(pixel, dir, distance).transmittance;
    let illuminance = intensity * through / (distance * distance);
    let mean_illuminance = mean * luminance_of(through) / (distance * distance);

    // A pixel's angle, rad, and the light's radius in pixels.
    let pixel_angle = sqrt(frame.viewport.z);
    let radius = lamp.radius / distance / pixel_angle;
    let sigma = sqrt(LAMP_SIGMA * LAMP_SIGMA + 0.25 * radius * radius);
    // A Gaussian blur gathers 2π σ² pixels' worth of its peak.
    let peak = illuminance / (2.0 * PI * sigma * sigma * frame.viewport.z);

    // How far the glare is drawn: to where it is GLARE_FAINTEST of white.
    let pixel_degrees = degrees(pixel_angle);
    let faintest = GLARE_FAINTEST * camera_incident() / PI;
    // Where 5 / θ², the term that rules beyond a degree, falls to it.
    let glare = sqrt(5.0 * GLARE_AGE * share * max(luminance_of(illuminance), mean_illuminance) / faintest) / pixel_degrees;
    let reach = clamp(max(3.0 * sigma, glare), 3.0 * sigma, max(GLARE_REACH, 3.0 * sigma));

    // Brought towards the camera: half a metre and a hundredth of the
    // distance, never more than half of it.
    let pulled = lamp.offset * (1.0 - min(0.5 + 0.01 * distance, 0.5 * distance) / distance);
    clip = frame.view_proj * vec4f(pulled, 1.0);
    let offset = corners[index] * reach;
    clip = vec4f(clip.xy + offset * 2.0 / frame.viewport.xy * clip.w, clip.zw);
    return VsOut(clip, offset, peak, sigma, illuminance, pixel_degrees, reach, share, mean_illuminance);
}

@fragment
fn fs(in: VsOut) -> FsOut {
    let r2 = dot(in.offset, in.offset);
    let blur = exp(-r2 / (2.0 * in.sigma * in.sigma));
    let core = in.peak * blur;
    let r = sqrt(r2);
    let spread = in.glare * veil(r * in.pixel_degrees) * (1.0 - smoothstep(0.75 * in.reach, in.reach, r));
    let glare = in.illuminance * spread;
    // The same of its mean, for the meter: the core's blur gathers
    // 2π σ² pixels' worth of its peak (`vs`); and its veil apart.
    let veil_mean = in.mean * spread;
    let mean = in.mean * blur / (2.0 * PI * in.sigma * in.sigma * frame.viewport.z) + veil_mean;
    return fs_out_light(core + glare, mean, veil_mean);
}
