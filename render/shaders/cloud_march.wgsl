// The clouds, marched every frame at half the picture's size: for each
// texel, the light the clouds between the camera and whatever the scene
// drew there send towards it, and how much of what is behind they let
// through. The tone curve's pass lays them over the scene
// (composite.wgsl).
//
// The march is bounded: at most CLOUD_STEPS samples along a ray, only
// where it is within a layer, and at most CLOUD_LIGHT_STEPS towards the
// sun from each that holds cloud. Its steps are where they are for a
// ray from a camera, not jittered, so there is no noise to crawl and
// nothing carried from frame to frame to ghost: no temporal
// reprojection at all. They are long through clear air and short in
// cloud, both growing with the distance as a pixel's footprint does,
// and where a step is too long for the detail to show, the detail is
// faded out rather than sampled (`erode`), so that what a step misses
// is smooth. How many samples were taken is written beside the light,
// for the budget.
//
// The light (Hillaire, "Physically Based Sky, Atmosphere and Cloud
// Rendering in Frostbite", SIGGRAPH 2016 course notes, section 5):
//
// - The sun's and the moon's light at each sample is theirs through
//   the clear air to that height (`transmittance_to_light`), dimmed by
//   the cloud towards the sun, marched in steps that double.
// - Light scattered many times is the sum of Wrenninge, Kulla and
//   Lundqvist's octaves ("Oz: The Great and Volumetric", SIGGRAPH 2013
//   talk), each with half the extinction, half the scattering and half
//   the phase function's asymmetry of the one before.
// - The phase function is two Henyey-Greenstein lobes, strongly forward
//   and weakly back, as Hillaire's: the forward one makes the silver
//   lining of a cloud's thin edge in front of the sun.
// - The sky's light and the ground's bounce light each sample evenly,
//   less the deeper it is in the cloud below the layer's top.
// - Integration is Hillaire's energy-conserving form: the light a step
//   scatters, over its own extinction.
// - Aerial perspective: the haze between the camera and the cloud, at
//   the cloud's distance weighted by what it hides, from the haze volume.

const CLOUD_STEPS = 128u;
const CLOUD_LIGHT_STEPS = 6u;
// The short step, m: inside a cloud, half a percent of the distance,
// and no shorter than 6 m, close to the camera; through clear air,
// CLOUD_COARSE times as long. After CLOUD_FINE_EMPTY short steps that
// find no cloud the march takes long ones again.
const CLOUD_SHORTEST = 6.0;
const CLOUD_FINE = 0.005;
const CLOUD_COARSE = 6.0;
const CLOUD_FINE_EMPTY = 3u;
// How many times the part of a short step before the first sample in a
// cloud is halved to find the cloud's surface.
const CLOUD_SURFACE_HALVINGS = 3u;

@group(1) @binding(0) var scene_distance: texture_2d<f32>;

// What a texel holds, as `pack` packs it into the target's four words:
// the light added, times the exposure, and the transmittance; log2 of
// the distance marched to, m, and the samples along the ray and towards
// the light.
struct Out {
    light: vec4f,
    depth: vec4f,
}

fn pack(out: Out) -> vec4u {
    return vec4u(
        pack2x16float(out.light.rg),
        pack2x16float(out.light.ba),
        pack2x16float(out.depth.rg),
        pack2x16float(out.depth.ba),
    );
}

// Henyey and Greenstein's phase function, per steradian.
fn hg(g: f32, nu: f32) -> f32 {
    let d = max(1.0 + g * g - 2.0 * g * nu, 1e-4);
    return (1.0 - g * g) / (4.0 * PI * d * sqrt(d));
}

fn cloud_phase(nu: f32, scale: f32) -> f32 {
    return mix(hg(-0.3 * scale, nu), hg(0.8 * scale, nu), 0.75);
}

// The height above mean sea level `t` m along a ray from the camera at
// cosine `mu` from the zenith, without the cancellation of r² - R².
fn ray_height(t: f32, mu: f32) -> f32 {
    let r = camera_radius();
    let q = 2.0 * r * mu * t + t * t;
    return frame.planet.w + q / (sqrt(max(r * r + q, 0.0)) + r);
}

// Where along a ray from the camera at cosine `mu` the air is below
// `h` m above sea level: from x to y, empty if y < x.
fn below(h: f32, mu: f32) -> vec2f {
    let r = camera_radius();
    let c = (frame.planet.w - h) * (2.0 * ground_radius() + h + frame.planet.w);
    let b = r * mu;
    let disc = b * b - c;
    if disc < 0.0 {
        return vec2f(1.0, -1.0);
    }
    // The two roots of t² + 2 b t + c, without cancellation.
    let q = -(b + select(-1.0, 1.0, b >= 0.0) * sqrt(disc));
    let t0 = q;
    let t1 = c / select(q, -1e-30, q == 0.0);
    return vec2f(min(t0, t1), max(t0, t1));
}

// A span of the ray, for the march.
struct Span {
    a: f32,
    b: f32,
}

// The spans of the ray within [low, high] m above sea level, up to
// `limit` m: up to two.
fn spans(low: f32, high: f32, mu: f32, limit: f32) -> array<Span, 2> {
    var out = array<Span, 2>(Span(1.0, 0.0), Span(1.0, 0.0));
    let under_top = below(high, mu);
    let a = max(under_top.x, 0.0);
    let b = min(under_top.y, limit);
    if b <= a {
        return out;
    }
    let under_base = below(low, mu);
    if under_base.y <= under_base.x || under_base.y <= a || under_base.x >= b {
        out[0] = Span(a, b);
        return out;
    }
    out[0] = Span(a, max(min(under_base.x, b), a));
    out[1] = Span(min(max(under_base.y, a), b), b);
    return out;
}

// The optical depth from `p` towards a light along `dir`, in steps
// that double from `first` m, with the layers' cover at `p`.
fn optical_depth_towards(p: vec3f, dir: vec3f, first: f32) -> f32 {
    let covers = cloud_covers(p);
    var tau = 0.0;
    var t = 0.0;
    var step = first;
    for (var k = 0u; k < CLOUD_LIGHT_STEPS; k++) {
        let s = p + dir * (t + 0.5 * step);
        let z = cloud_height_of(s);
        tau += cloud_extinction_in(s, z, covers) * step;
        t += step;
        step *= 2.0;
    }
    return tau;
}

// How much of a light along `tau` of cloud reaches a point, scattered
// many times: the octaves.
fn many_times(tau: f32, nu: f32) -> f32 {
    var sum = 0.0;
    var a = 1.0;
    var b = 1.0;
    var c = 1.0;
    for (var i = 0u; i < 3u; i++) {
        sum += a * exp(-b * tau) * cloud_phase(nu, c);
        a *= 0.5;
        b *= 0.5;
        c *= 0.5;
    }
    return sum;
}

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4u {
    let full = textureDimensions(scene_distance);
    let pixel = vec2i(at.xy * 2.0);
    // The nearest of the scene's four pixels under this texel, in front
    // of the camera: the march stops at it, and the composite matches by
    // it.
    var nearest = 1e30;
    for (var k = 0; k < 4; k++) {
        let q = min(pixel + vec2i(k & 1, k >> 1), vec2i(full) - 1);
        nearest = min(nearest, exp2(textureLoad(scene_distance, q, 0).r));
    }
    var out = Out(vec4f(0.0, 0.0, 0.0, 1.0), vec4f(log2(nearest), 0.0, 0.0, 1.0));
    if !cloud_any() {
        return pack(out);
    }
#if COUNT
    return pack(out);
#else
    let ndc = vec2f(at.x * 2.0 / frame.viewport.x * 2.0 - 1.0, 1.0 - at.y * 2.0 / frame.viewport.y * 2.0);
    let dir = normalize(frame.cam_forward.xyz + ndc.x * frame.cam_right.xyz + ndc.y * frame.cam_up.xyz);
    let mu = dot(dir, frame.up.xyz);
    // The scene's distance is along the camera's axis; the march's along
    // the ray.
    // Nor beyond the sea-level sphere: a ray below the horizon that the
    // terrain drawn does not stop, beyond the tiles, meets the earth
    // there, and would otherwise march on through it into the clouds
    // on the far side.
    var limit = min(nearest / max(dot(dir, frame.cam_forward.xyz), 1e-3), frame.aerial.x);
    let earth = to_ground(camera_radius(), mu, ground_radius());
    if earth >= 0.0 {
        limit = min(limit, earth);
    }

    // The spans within the layers, nearest first.
    var list: array<Span, 10>;
    var n = 0u;
    for (var i = 0u; i < clouds.count.x; i++) {
        let s = spans(clouds.layers[i].heights.x, clouds.layers[i].heights.y, mu, limit);
        for (var j = 0u; j < 2u; j++) {
            if s[j].b > s[j].a {
                list[n] = s[j];
                n++;
            }
        }
    }
    if clouds.count.y > 0u {
        let s = spans(-1000.0, clouds.marine.x, mu, limit);
        for (var j = 0u; j < 2u; j++) {
            if s[j].b > s[j].a {
                list[n] = s[j];
                n++;
            }
        }
    }
    // Sorted, and merged where they overlap.
    for (var i = 1u; i < n; i++) {
        var j = i;
        while j > 0u && list[j - 1u].a > list[j].a {
            let swap = list[j];
            list[j] = list[j - 1u];
            list[j - 1u] = swap;
            j--;
        }
    }
    var merged = 0u;
    for (var i = 0u; i < n; i++) {
        if merged > 0u && list[i].a <= list[merged - 1u].b {
            list[merged - 1u].b = max(list[merged - 1u].b, list[i].b);
        } else {
            list[merged] = list[i];
            merged++;
        }
    }
    if merged == 0u {
        return pack(out);
    }

    let sun = frame.sun_dir.xyz;
    let moon = frame.moon_dir.xyz;
    let nu_sun = dot(dir, sun);
    let nu_moon = dot(dir, moon);
    var light = vec3f(0.0);
    var through = 1.0;
    var weighted = 0.0;
    var steps = 0.0;
    var light_steps = 0.0;
    var budget = CLOUD_STEPS;
    for (var i = 0u; i < merged && budget > 0u && through > 0.0; i++) {
        let b = list[i].b;
        var t = list[i].a;
        // Long steps through clear air, short ones in cloud: a sample
        // that finds cloud after a long step is not taken, and the step
        // is made again in short ones, so that the surface of a cloud
        // is found to a short step and not sliced at a long one. Both
        // grow with the distance, as a pixel's footprint does.
        var fine = false;
        var empty = 0u;
        var previous = 0.0;
        // Where the last sample that found no cloud was.
        var clear = list[i].a;
        loop {
            if t >= b || budget == 0u {
                break;
            }
            let short = max(CLOUD_SHORTEST, CLOUD_FINE * t);
            let dt = min(select(CLOUD_COARSE * short, short, fine), b - t);
            let tm = t + 0.5 * dt;
            let p = dir * tm;
            let z = ray_height(tm, mu);
            // The detail, 10 to 40 m, is not let erode where a step is
            // much longer than it.
            let erode = 1.0 - smoothstep(30.0, 150.0, dt);
            // A cloud's edge no sharper than the texel's footprint, two
            // pixels of the picture, against the shapes' finest cells, two
            // texels: so that a small cloud far off fades as it shrinks
            // below a pixel rather than twinkling.
            let footprint = 2.0 * tm * sqrt(frame.viewport.z);
            let soft = max(1.0, footprint / 100.0);
            let sigma = cloud_extinction_soft(p, z, erode, soft);
            steps += 1.0;
            budget -= 1u;
            if sigma <= 1e-7 {
                clear = tm;
                t += dt;
                empty += 1u;
                previous = 0.0;
                if fine && empty >= CLOUD_FINE_EMPTY {
                    fine = false;
                }
                continue;
            }
            if !fine {
                // Cloud somewhere since the last sample, which was clear:
                // from there again, in short steps. Not from this long
                // step's start, half a long step after that sample: the
                // cloud may begin before it.
                fine = true;
                previous = 0.0;
                empty = 0u;
                t = clear;
                continue;
            }
            empty = 0u;
            let up = normalize(p + frame.up.xyz * camera_radius());
            let mu_s = dot(up, sun);
            let mu_m = dot(up, moon);
            let sunlight = frame.sun_light.xyz * transmittance_to_light(z, mu_s, frame.sun_dir.w);
            let moonlight = frame.moon_light.xyz * transmittance_to_light(z, mu_m, frame.moon_dir.w);
            var tau = 0.0;
            if max(sunlight.g, moonlight.g * 1e4) > 1e-3 {
                tau = optical_depth_towards(p, select(moon, sun, sunlight.g > 1e-3), 15.0);
                light_steps += f32(CLOUD_LIGHT_STEPS);
            }
            // The light from everywhere else, taken as even: from above,
            // the sky's and the sun's as the cloud above the sample lets
            // them through diffusely (`cloud_light`), which inside a thick
            // cloud is most of its light; from below, the ground's, lit by
            // the same and by what direct sun reaches it.
            let open = cloud_light(p, z, max(mu_s, 0.0), true);
            let open_m = cloud_light(p, z, max(mu_m, 0.0), true);
            let sky = frame.sun_light.xyz * sky_irradiance(z, mu_s) + frame.moon_light.xyz * sky_irradiance(z, mu_m) + PI * frame.night.xyz;
            let down = sky * open.sky + sunlight * max(mu_s, 0.0) * open.diffused + moonlight * max(mu_m, 0.0) * open_m.diffused;
            let ground = ground_albedo() * (down + sunlight * max(mu_s, 0.0) * open.direct + moonlight * max(mu_m, 0.0) * open_m.direct) / PI;
            // From below: what the cloud under the sample sends back up of
            // all the light that reaches it, and through it the ground's.
            let reflect = cloud_reflectance(cloud_below(p, z));
            let upwelling = (down + sunlight * max(mu_s, 0.0) * open.direct + moonlight * max(mu_m, 0.0) * open_m.direct) * reflect / PI
                + ground * (1.0 - reflect);
            let ambient = 0.5 * down / PI + 0.5 * upwelling;
            let scattered = sunlight * many_times(tau, nu_sun) + moonlight * many_times(tau, nu_moon) + ambient;
            // Coming into cloud, where its surface is, found to an eighth
            // of the step by halving the part before the sample three
            // times; the extinction rises from nothing there to the
            // sample's and is the sample's beyond. Further in, the
            // extinction is taken as a straight line from the sample
            // before. Either way a cloud's surface that falls between two
            // samples is where it is, not at one of them: no terraces.
            var depth = 0.5 * (sigma + previous) * dt;
            if previous <= 0.0 {
                var lo = t;
                var hi = tm;
                for (var b = 0u; b < CLOUD_SURFACE_HALVINGS; b++) {
                    let mid = 0.5 * (lo + hi);
                    if cloud_extinction_soft(dir * mid, ray_height(mid, mu), erode, soft) > 1e-7 {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                steps += f32(CLOUD_SURFACE_HALVINGS);
                let surface = 0.5 * (lo + hi);
                depth = sigma * (0.5 * (tm - surface) + (t + dt - tm));
            }
            let step = exp(-depth);
            previous = sigma;
            // Hillaire's integral over the step: what it scatters reaches
            // the start of the step through as much of it as it crosses.
            light += through * scattered * (1.0 - step);
            weighted += tm * through * (1.0 - step);
            through *= step;
            t += dt;
            if through <= 0.003 {
                // As good as opaque: nothing behind shows.
                through = 0.0;
                break;
            }
        }
    }
    // The haze in front of the clouds, at their distance weighted by
    // what they hide.
    let hidden = 1.0 - through;
    if hidden > 0.0 {
        let h = haze(at.xy * 2.0, dir, weighted / hidden);
        light = light * h.transmittance + h.added * hidden;
    }
    out.light = vec4f(light * frame.exposure.x, through);
    out.depth = vec4f(log2(nearest), steps, light_steps, 1.0);
    return pack(out);
#endif
}
