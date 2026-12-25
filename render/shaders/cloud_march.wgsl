// The clouds, marched at an eighth of the picture's size in each
// direction: each frame, for each block of CLOUD_BLOCK by CLOUD_BLOCK
// pixels, one ray, through the pixel of the block whose turn it is in
// the order of a Bayer matrix, so that over CLOUD_TURNS frames every
// pixel has its own ray (Schneider and Vos, "The Real-time Volumetric Cloudscapes of
// Horizon Zero Dawn", SIGGRAPH 2015). cloud_resolve.wgsl keeps the rays
// of the frames before, moved to where the camera now sees them.
//
// For each ray: the light the clouds between the camera and whatever
// the scene drew at its pixel send towards it, how much of what is
// behind they let through, and how far away they are.
//
// The march is bounded: at most CLOUD_STEPS samples along a ray, only
// where it is within a layer, and towards the light from each that
// holds cloud a short cone and one long sample. Its steps are long
// through clear air and short in cloud, both growing with the distance
// as a pixel's footprint does; coming into a cloud its surface is found
// by halving, and the steps go on from there; what is finer than a
// step or a pixel is read from the noise's coarser levels. How many
// samples were taken is written beside the light, for the budget.
//
// The light:
//
// - The sun's and the moon's light at each sample is theirs through the
//   clear air to that height (`transmittance_to_light`), dimmed by the
//   cloud towards them: a cone of samples, each wider and coarser than
//   the one before, and one long sample far along it for the shadow of
//   clouds farther off (Schneider, GPU Pro 7, chapter 4.4, 2016).
// - Light scattered many times is the sum of Wrenninge, Kulla and
//   Lundqvist's octaves ("Oz: The Great and Volumetric", SIGGRAPH 2013
//   talk), each with half the extinction, half the scattering and half
//   the phase function's asymmetry of the one before (Hillaire,
//   "Physically Based Sky, Atmosphere and Cloud Rendering in
//   Frostbite", SIGGRAPH 2016 course notes, section 5).
// - The phase function is two Henyey-Greenstein lobes, strongly forward
//   and weakly back: the forward one makes the silver lining of a
//   cloud's thin edge in front of the sun.
// - Beer-Powder (Schneider and Vos 2015): light reaches a sample deep in
//   a cloud more surely than one at its edge, which has less cloud
//   around it to scatter light into the eye's direction; seen with the
//   sun behind the eye, a cloud's edges and the creases between its
//   billows are darker. The powder is the density the sample sits in,
//   `1 - exp(-2 σ POWDER_DEPTH)`, and is let go of as the eye turns
//   towards the sun.
// - The sky's light and the ground's bounce light each sample evenly,
//   less the deeper it is in the cloud below the layer's top.
// - At night the city's lights light each sample from below, less the
//   deeper it is in the cloud above the layer's base (`city_lit`).
// - Integration is Hillaire's energy-conserving form: the light a step
//   scatters, over its own extinction.
// - Aerial perspective: the haze between the camera and the cloud, at
//   the cloud's distance weighted by what it hides, from the haze volume.

const CLOUD_STEPS = 128u;
// Samples towards the light from a sample in cloud: the cone's, then
// the long one.
const CLOUD_CONE_STEPS = 4u;
const CLOUD_LIGHT_STEPS = 5u;
// Use the shorter direct-light cone for isolated high scattered cirrus.
const CIRRUS_SHORT_CONE = true;
// The cone's first step, m, each after it twice as long; the long
// sample is LONG_LIGHT m on, and stands for LONG_LIGHT_SPAN m of cloud.
const CLOUD_CONE_FIRST = 16.0;
const LONG_LIGHT = 1500.0;
const LONG_LIGHT_SPAN = 1000.0;
// The short step, m: inside a cloud, half a percent of the distance,
// and no shorter than 6 m, close to the camera; through clear air,
// CLOUD_COARSE times as long. After CLOUD_FINE_EMPTY short steps that
// find no cloud the march takes long ones again.
const CLOUD_SHORTEST = 6.0;
const CLOUD_FINE = 0.005;
const CLOUD_COARSE = 6.0;
const CLOUD_FINE_EMPTY = 3u;
// Cover the whole first coarse step when a span begins at the eye.
// Skipping a random part of it can skip most of the visible cloud.
const CLOUD_NEAR_EYE = CLOUD_COARSE * CLOUD_SHORTEST;
// How near a column of cloud a sample must be for the march to take
// shorter steps through clear air, in its strength: a column at -CLOUD_NEAR is that far
// short of the threshold at which it has cloud (`cloud_layer_near`).
const CLOUD_NEAR = 0.15;
// How many short steps a step through clear air near a cloud is.
const CLOUD_NEAR_STEP = 4.0;
// How little of what is behind a ray must still show for the samples
// beyond to have the cheaper march towards the light.
const CLOUD_FEW_LIGHT = 0.7;
// How much longer a short step is where nothing behind shows than where
// all of it does.
const CLOUD_HIDDEN_STEP = 2.0;
// With fewer samples left than this, a short step is as many times longer as
// they are fewer: a ray low through the thin base of a sheet that covers the
// sky reaches the thick of it, and does not end where the sky still shows.
const CLOUD_FEW_LEFT = 64.0;
// How many times the part of the ray before the first sample in a
// cloud is halved to find the cloud's surface.
const CLOUD_SURFACE_HALVINGS = 3u;
// The brute-force march, the truth the march is held to (`cloud-truth`):
// steps of this many m everywhere, every sample at full detail, and as
// many as it takes.
const CLOUD_TRUTH_STEP = 8.0;
const CLOUD_TRUTH_STEPS = 16384u;
// How deep a sample's powder reaches, m.
const POWDER_DEPTH = 40.0;

@group(1) @binding(0) var scene_distance: texture_2d<f32>;

// What a texel of the march holds, as `pack` packs it into four words:
// the light added, times the exposure, and the transmittance; log2 of
// the clouds' distance, m, as much as they hide weighted, and of the
// scene's at the pixel marched; and the samples along the ray and
// towards the light, 12 bits each, with the rain's share of what the two
// hide in the last 8.
struct Out {
    light: vec4f,
    depth: vec2f,
    samples: vec2f,
    rain: f32,
}

fn pack(out: Out) -> vec4u {
    let light = min(out.light, vec4f(HELD_MOST));
    return vec4u(
        pack2x16float(light.rg),
        pack2x16float(light.ba),
        pack2x16float(out.depth),
        dot(min(vec2u(out.samples), vec2u(4095u)), vec2u(1u, 4096u)) | (u32(255.0 * out.rain + 0.5) << 24u),
    );
}

// The height above mean sea level `t` m along a ray from the camera at
// cosine `mu` from the zenith, without the cancellation of r² - R².
fn ray_height(t: f32, mu: f32) -> f32 {
    let r = camera_radius();
    let q = 2.0 * r * mu * t + t * t;
    return frame.planet.w + q / (sqrt(max(r * r + q, 0.0)) + r);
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

// All the cloud at `p`, as `cloud_extinction_shape`, and the detail's
// erosion at its edges where `erode` lets it (`cloud_eroded`): what the
// eye sees. The detail is read only at an edge, where the shapes give
// less than the full extinction and more than none.
// x the extinction; y how near the nearest column of cloud is
// (`cloud_layer_near`).
fn cloud_extinction_seen(p: vec3f, z: f32, covers: vec4f, footprint: f32, erode: f32) -> vec2f {
    var sigma = 0.0;
    var near = -1.0;
    for (var i = 0u; i < clouds.count.x; i++) {
        let l = clouds.layers[i];
        let shape = cloud_layer_near(i, p, z, covers[i], footprint, footprint, CLOUD_SEEN);
        near = max(near, shape.z);
        var d = shape.x;
        let erosion = l.column0.w * erode;
        if d > 0.0 && d < 1.0 && erosion > 0.0 {
            d = cloud_eroded(d, cloud_detail_at(l, p, cloud_lod(footprint, l.scales.z)), shape.y, erosion);
        }
        sigma += d * cloud_water_extinction(l.heights.w, z - l.heights.x);
    }
    if clouds.count.y > 0u {
        let m = marine_shape(p, z, footprint, CLOUD_SEEN);
        var d = m.x;
        // Within the marine layer's reach, near.
        near = max(near, select(-1.0, 1.0, m.z > 0.0 || d > 0.0));
        let l = clouds.marine_layer;
        let erosion = l.column0.w * erode;
        if d > 0.0 && d < 1.0 && erosion > 0.0 {
            d = cloud_eroded(d, cloud_detail_at(l, p, cloud_lod(footprint, l.scales.z)), m.y, erosion);
        }
        sigma += d * m.z;
    }
    return vec2f(sigma, near);
}


// The optical depth from `p` towards a light along `dir`: the cone's
// samples, each seeing the cloud's edges as softly as the cone is wide
// there and its noise finely (`cloud_layer_shape`), and the long one,
// with the layers' cover at `p`. `few`: the same 240 m of the cone in
// two samples, for a sample behind most of the cloud the eye sees,
// whose light is little of what reaches it (Schneider and Vos 2015).
fn optical_depth_towards(p: vec3f, dir: vec3f, covers: vec4f, few: bool) -> f32 {
    let side = normalize(cross(dir, select(vec3f(0.0, 0.0, 1.0), vec3f(1.0, 0.0, 0.0), abs(dir.z) > 0.9)));
    let other = cross(dir, side);
    // The cone: a fixed handful of places across it, each of the way out
    // to its edge, one for each sample.
    var cone = array<vec2f, 4>(vec2f(0.38, -0.52), vec2f(-0.61, 0.17), vec2f(0.12, 0.74), vec2f(0.69, 0.31));
    var tau = 0.0;
    var t = 0.0;
    var step = select(CLOUD_CONE_FIRST, 3.0 * CLOUD_CONE_FIRST, few);
    let grow = select(2.0, 4.0, few);
    let samples = select(CLOUD_CONE_STEPS, 2u, few);
    for (var k = 0u; k < samples; k++) {
        let along = t + 0.5 * step;
        // The cone opens to half the distance along it.
        let width = 0.5 * along;
        let s = p + dir * along + (side * cone[k].x + other * cone[k].y) * width;
        tau += cloud_extinction_shape(s, cloud_height_of(s), covers, max(step, width), 0.0, CLOUD_LIT) * step;
        t += step;
        step *= grow;
    }
    let far = p + dir * LONG_LIGHT;
    tau += cloud_extinction_shape(far, cloud_height_of(far), covers, LONG_LIGHT_SPAN, 0.0, CLOUD_SHADOW) * LONG_LIGHT_SPAN;
    return tau;
}

// How much of a light along `tau` of cloud reaches a point and is
// scattered towards the eye, many times: the octaves, with the powder.
fn many_times(tau: f32, nu: f32, powder: f32) -> f32 {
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
    // Beer-Powder: twice the powder's darkening, which keeps the light
    // of a sample deep in a cloud, let go of looking into the sun.
    return sum * mix(2.0 * powder, 1.0, 0.5 + 0.5 * nu);
}

// The light at a sample from all but the cloud towards the sun or the
// moon: the sun's and the moon's through the clear air, and the light
// from everywhere else, taken as even: from above, the sky's and the
// sun's as the cloud above the sample lets them through diffusely
// (`cloud_light`), which inside a thick cloud is most of its light;
// from below, the ground's, lit by the same and by what direct sun
// reaches it, what the cloud under the sample sends back up, and at
// night the city's lights.
struct Lit {
    sunlight: vec3f,
    moonlight: vec3f,
    ambient: vec3f,
    // Whether the light marched towards is the moon's, and whether any
    // is worth marching towards: 1 or 0.
    by_moon: f32,
    towards: f32,
    // Where it was worked out: the height, and how far along the ray.
    z: f32,
    t: f32,
}

// How much higher or lower, m, and how much farther along the ray, a
// sample may be for the light worked out at another (`Lit`) to serve.
const LIT_HEIGHT = 30.0;
const LIT_ALONG = 300.0;

// The city's light in the cloud, cd/m², as even from every side: the land's
// exitance M under the sample (`city_glow`), through the air below it as
// `skyglow` takes it, spread through a conservative layer lit from below.
// The two-stream fluxes there (Bohren 1987, clouds.wgsl), with
// a and b the scaled optical depths 3/4 (1 - g) τ of the cloud above and
// below the sample, are M (1 + a) / (1 + a + b) up and M a / (1 + a + b)
// down; their mean radiance is the two over 2π. `open` is the diffuse
// transmission of the cloud above, 1 / (1 + a), and `reflect` the
// reflectance of the cloud below, 1 - 1 / (1 + b).
// app/tests/sky.rs holds it to measurements of urban overcasts.
fn city_lit(q: vec3f, zq: f32, open: f32, reflect: f32) -> vec3f {
    let night = city_night();
    if night <= 0.0 {
        return vec3f(0.0);
    }
    let height = max(zq, 0.0);
    let air = transmittance_to_top(0.0, 1.0) / max(transmittance_to_top(height, 1.0), vec3f(1e-6));
    let above = 1.0 / open;
    let share = (above - 0.5) / (above + 1.0 / (1.0 - reflect) - 1.0);
    return frame.city_light.rgb * air * (city_glow(q, height) * night * share / PI);
}

fn cloud_lit(q: vec3f, zq: f32, t: f32, sun: vec3f, moon: vec3f) -> Lit {
    let up = normalize(q + frame.up.xyz * camera_radius());
    let mu_s = dot(up, sun);
    let mu_m = dot(up, moon);
    let sunlight = frame.sun_light.xyz * transmittance_to_light(zq, mu_s, frame.sun_dir.w);
    // The moon's light only where it is worth anything beside the sun's
    // that comes through the air: by night. The full moon is 1/400,000 of
    // the sun above the air (`frame.sun_light`, the same day and night).
    var moonlight = vec3f(0.0);
    if frame.moon_light.g > 1e-4 * sunlight.g {
        moonlight = frame.moon_light.xyz * transmittance_to_light(zq, mu_m, frame.moon_dir.w);
    }
    let by_moon = sunlight.g <= 1e-3;
    let towards = max(sunlight.g, moonlight.g * 1e4) > 1e-3;
    let open = cloud_light(q, zq, max(mu_s, 0.0), true);
    var sky = frame.sun_light.xyz * sky_irradiance(zq, mu_s) + PI * frame.night.xyz;
    var direct = sunlight * max(mu_s, 0.0) * open.direct;
    var diffused = sunlight * max(mu_s, 0.0) * open.diffused;
    if moonlight.g > 1e-4 * sunlight.g {
        let open_m = cloud_light(q, zq, max(mu_m, 0.0), true);
        sky += frame.moon_light.xyz * sky_irradiance(zq, mu_m);
        direct += moonlight * max(mu_m, 0.0) * open_m.direct;
        diffused += moonlight * max(mu_m, 0.0) * open_m.diffused;
    }
    let down = sky * open.sky + diffused;
    let ground = ground_albedo() * (down + direct) / PI;
    let reflect = cloud_reflectance(cloud_below(q, zq));
    let upwelling = (down + direct) * reflect / PI + ground * (1.0 - reflect);
    let ambient = 0.5 * down / PI + 0.5 * upwelling + city_lit(q, zq, open.sky, reflect);
    return Lit(sunlight, moonlight, ambient, select(0.0, 1.0, by_moon), select(0.0, 1.0, towards), zq, t);
}

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4u {
    let full = vec2i(textureDimensions(scene_distance));
    let pixel = min(vec2i(at.xy) * CLOUD_BLOCK + cloud_turn(clouds.count.z), full - 1);
    let own = textureLoad(scene_distance, pixel, 0).r;
    let nearest = exp2(own);
    var out = Out(vec4f(0.0, 0.0, 0.0, 1.0), vec2f(FARTHEST_LOG2, own), vec2f(0.0), 0.0);
    if !cloud_any() {
        return pack(out);
    }
#if COUNT
    return pack(out);
#else
    // Through a place within the pixel of its own for each of its turns,
    // which cloud_resolve.wgsl averages: an edge is then as smooth as
    // the share of the pixel it covers.
    let within = vec2f(pixel) + 0.5 + cloud_jitter(clouds.count.z / CLOUD_TURNS);
    let ndc = vec2f(within.x / f32(full.x) * 2.0 - 1.0, 1.0 - within.y / f32(full.y) * 2.0);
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
#if RAIN
#else
    if merged == 0u {
        return pack(out);
    }
#endif

    // Interleaved gradient noise of the pixel (Jimenez, "Next Generation
    // Post Processing in Call of Duty: Advanced Warfare", SIGGRAPH 2014),
    // moved on by the golden ratio each turn: a fixed sequence, the same
    // on every run, not randomness.
    let ign = fract(52.9829189 * fract(dot(vec2f(pixel), vec2f(0.06711056, 0.00583715))));
    let start_offset = fract(ign + f32((clouds.count.z / CLOUD_TURNS) % 4096u) * 0.6180339887);
    let sun = frame.sun_dir.xyz;
    let moon = frame.moon_dir.xyz;
    let nu_sun = dot(dir, sun);
    let nu_moon = dot(dir, moon);
    var light = vec3f(0.0);
    var through = 1.0;
    var weighted = 0.0;
    var steps = 0.0;
    var light_steps = 0.0;
    var budget = select(CLOUD_STEPS, CLOUD_STEPS / 2u, tuned(TUNED_CLOUD_HALF_STEPS));
    let truth = tuned(TUNED_CLOUD_TRUTH);
    let layer = clouds.layers[0].heights;
    let cirrus_few = CIRRUS_SHORT_CONE && !truth && clouds.count.x == 1u && clouds.count.y == 0u
        && layer.w == KIND_CIRRUS && layer.x >= 6000.0 && layer.z >= 0.375 && layer.z <= 0.5;
    let search = !truth;
    if truth {
        budget = CLOUD_TRUTH_STEPS;
    }
    var lit = Lit(vec3f(0.0), vec3f(0.0), vec3f(0.0), 0.0, 0.0, -1e9, -1e9);
    for (var i = 0u; i < merged && budget > 0u && through > 0.0; i++) {
        let a = list[i].a;
        let b = list[i].b;
        // Each span begins a share of its first long step in, which
        // differs from pixel to pixel and from turn to turn
        // (`start_offset`): the steps fall elsewhere each time, so that
        // what a step's place does to a thin edge is a different grain
        // each turn, which keeping the clouds averages away, and not a
        // contour that stays.
        let first = min(CLOUD_COARSE * max(CLOUD_SHORTEST, CLOUD_FINE * a), b - a);
        let near_eye = a < CLOUD_NEAR_EYE;
        var t = a + select(start_offset * first, 0.0, near_eye || truth);
        // Long steps through clear air, short ones in cloud: a sample
        // that finds cloud after a long step is not taken, and the step
        // is made again in short ones from the last sample that found
        // none, so that the surface of a cloud is found to a short step
        // and not sliced at a long one.
        var fine = truth || near_eye;
        var near = false;
        var empty = 0u;
        var previous = 0.0;
        // Where the last sample that found no cloud was.
        var clear = a;
        // Coming into cloud, where its surface is, found to an eighth of
        // a step by halving the ray between the sample and the last that
        // found no cloud three times, in `halving` 1 to
        // CLOUD_SURFACE_HALVINGS; then the first sample in the cloud is
        // taken a half step behind the surface, in the next. Every
        // sample is taken by the one call of the field below: the
        // shader is the field's size once and not three times.
        var halving = 0u;
        var lo = 0.0;
        var hi = 0.0;
        var surface = 0.0;
        var found = 0.0;
        var dt = 0.0;
        var tm = 0.0;
        var erode = 0.0;
        var footprint = 0.0;
        loop {
            var at_t = 0.0;
            if halving == 0u {
                if t >= b || budget == 0u {
                    break;
                }
                let short = max(CLOUD_SHORTEST, CLOUD_FINE * t);
                // In cloud, longer as less of what is behind still
                // shows: behind most of the cloud the eye sees, a step's
                // place matters little (Schneider and Vos 2015).
                let hidden_step = (1.0 + CLOUD_HIDDEN_STEP * (1.0 - through)) * max(CLOUD_FEW_LEFT / f32(budget), 1.0);
                dt = min(select(select(CLOUD_COARSE, CLOUD_NEAR_STEP, near) * short, short * hidden_step, fine), b - t);
                if truth {
                    dt = min(CLOUD_TRUTH_STEP, b - t);
                }
                tm = t + 0.5 * dt;
                // The detail, 3 to 30 m, eats in only where a step is
                // short enough to see it.
                erode = 1.0 - smoothstep(20.0, 120.0, dt);
                // What a sample sees no finer than: the pixel's
                // footprint, or the step, what lies between two samples
                // along the ray being no better seen than what lies
                // between two pixels.
                footprint = max(tm * sqrt(frame.viewport.z), dt);
                at_t = tm;
                budget -= 1u;
            } else if halving <= CLOUD_SURFACE_HALVINGS {
                at_t = 0.5 * (lo + hi);
            } else {
                at_t = surface + 0.5 * dt;
            }
            let p = dir * at_t;
            let z = ray_height(at_t, mu);
            let covers = cloud_weather(p);
            let seen = cloud_extinction_seen(p, z, covers, footprint, erode);
            let sigma = seen.x;
            steps += 1.0;
            if halving > 0u && halving <= CLOUD_SURFACE_HALVINGS {
                if sigma > 1e-7 {
                    hi = at_t;
                } else {
                    lo = at_t;
                }
                halving += 1u;
                if halving > CLOUD_SURFACE_HALVINGS {
                    surface = 0.5 * (lo + hi);
                    dt = min(dt, b - surface);
                }
                continue;
            }
            // The extinction the step is lit and dimmed by, where its
            // light is taken, and where the next step starts.
            var here = sigma;
            var depth = 0.0;
            var next = t + dt;
            if halving > CLOUD_SURFACE_HALVINGS {
                halving = 0u;
                if here <= 1e-7 {
                    // A sliver thinner than the step: the sample found it.
                    here = found;
                }
                depth = here * dt;
                next = surface + dt;
            } else {
                // Near a column of cloud, shorter steps through clear air
                // (`near`, for the next): a long step could cross the
                // thin edge of a cloud, its base seen edge on, between
                // two samples, and one row of pixels would find it and
                // the next not.
                near = seen.y > -CLOUD_NEAR;
                if sigma <= 1e-7 {
                    clear = tm;
                    t += dt;
                    empty += 1u;
                    previous = 0.0;
                    if fine && !truth && empty >= CLOUD_FINE_EMPTY && t >= CLOUD_NEAR_EYE {
                        fine = false;
                    }
                    continue;
                }
                if !fine {
                    // Cloud since the last sample, which was clear: from
                    // there again, in short steps.
                    fine = true;
                    previous = 0.0;
                    empty = 0u;
                    t = clear;
                    continue;
                }
                empty = 0u;
                if previous <= 0.0 && search && !(near_eye && t == a) {
                    // Into cloud: its surface first, between this sample
                    // and the last that found none.
                    halving = 1u;
                    lo = max(clear, t - dt);
                    hi = tm;
                    found = sigma;
                    continue;
                }
                // At the span's start there is no previous sample. Integrate
                // that interval from its midpoint, including a short ray
                // ending at geometry in the cloud.
                depth = select(sigma, 0.5 * (sigma + previous), previous > 0.0 && !truth) * dt;
            }
            let q = p;
            let zq = z;
            // The light at the sample that changes only with its height
            // and slowly with its place, worked out again only where the
            // sample is LIT_HEIGHT m higher or lower than where it was,
            // or LIT_ALONG m along the ray from it.
            if abs(zq - lit.z) > LIT_HEIGHT || abs(at_t - lit.t) > LIT_ALONG {
                lit = cloud_lit(q, zq, at_t, sun, moon);
            }
            // Towards the sun, or the moon when the sun is down.
            var tau = 0.0;
            if lit.towards > 0.0 {
                let few = through < CLOUD_FEW_LIGHT || cirrus_few;
                tau = optical_depth_towards(q, select(sun, moon, lit.by_moon > 0.0), covers, few);
                light_steps += select(f32(CLOUD_LIGHT_STEPS), 3.0, few);
            }
            let powder = 1.0 - exp(-2.0 * here * POWDER_DEPTH);
            var scattered = vec3f(0.0);
            if lit.by_moon > 0.0 {
                scattered = lit.moonlight * many_times(tau, nu_moon, powder);
            } else {
                scattered = lit.sunlight * many_times(tau, nu_sun, powder);
            }
            let ambient = lit.ambient;
            let step = exp(-depth);
            previous = here;
            // Hillaire's integral over the step: what it scatters reaches
            // the start of the step through as much of it as it crosses.
            light += through * (scattered + ambient) * (1.0 - step);
            weighted += at_t * through * (1.0 - step);
            through *= step;
            t = next;
            if through <= 0.03 {
                // As good as opaque: nothing behind shows.
                through = 0.0;
                break;
            }
        }
    }
#if RAIN
    // Found here, and not before the march, which would have to hold it: the
    // more a ray holds, the fewer the GPU marches at a time. In front of the
    // clouds from below them, and behind them from above.
    let rain = rain_along(dir, mu, limit);
    let before = frame.planet.w < rain_top();
    light = select(light + through * rain.light, rain.light + rain.through * light, before);
    weighted = select(weighted + through * rain.middle * (1.0 - rain.through), rain.middle * (1.0 - rain.through) + rain.through * weighted, before);
    let shown = select(through, 1.0, before);
    through *= rain.through;
    out.rain = select(1.0, clamp(shown * (1.0 - rain.through) / (1.0 - through), 0.0, 1.0), through < 0.9999);
#endif
    // The haze in front of the clouds, at their distance weighted by
    // what they hide.
    let hidden = 1.0 - through;
    var distance = FARTHEST_LOG2;
    if hidden > 0.0 {
        let h = haze(dir, weighted / hidden);
        light = light * h.transmittance + h.added * hidden;
        distance = log2(max(weighted / hidden, 1.0));
    }
    out.light = vec4f(light * frame.exposure.x, through);
    out.depth = vec2f(distance, own);
    out.samples = vec2f(steps, light_steps);
    return pack(out);
#endif
}
