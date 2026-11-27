// The clouds: where their water is, and what they do to the light
// below and around them. Every draw but the tone curve's has this; the
// march that draws them is cloud_march.wgsl.
//
// `cloud_extinction` is the field of the `clouds` crate
// (clouds/src/field.rs) function for function, from the same setup,
// which render/src/clouds.rs packs into `Clouds`; `//clouds:wgsl_test`
// holds the two together. Its shapes come from the table of noise
// that cloud_noise.wgsl makes once, `cloud_noise`, a period of the
// crate's periodic fractal 128 texels to a side, wrapping around; its
// map of cover is `noise` at each sample.
//
// Heights are above mean sea level; positions relative to the camera,
// in ECEF axes.

// One layer: `clouds::field::LayerSetup`. The marine layer uses the
// same, for its shapes.
struct CloudLayer {
    // x, y: base and top, m above mean sea level; z: cover, 0 to 1;
    // w: kind, `clouds::field::kind_index`.
    heights: vec4f,
    // The size of a texel of the shapes and of the detail, m, the size
    // of a cell of the map, m, and how much the detail erodes.
    scales: vec4f,
    // x: the layer's optical depth straight through, were it all cloud;
    // y, z: the two epochs' weights of the shapes; w: unused.
    optics: vec4f,
    // Where the camera is in the table of shapes and of detail for each
    // epoch, texels from 0 to 128.
    base0: vec4f,
    base1: vec4f,
    detail0: vec4f,
    detail1: vec4f,
    // The map's two epochs: their weights, then their keys.
    map_weights: vec4f,
    map_keys: vec4u,
    // The camera's place on each epoch's lattice of the map.
    map_cell0: vec4i,
    map_frac0: vec4f,
    map_cell1: vec4i,
    map_frac1: vec4f,
}

struct Clouds {
    // x: how many layers; y: 1 if there is a marine layer.
    count: vec4u,
    // The marine layer: x, its inversion, m above mean sea level; y,
    // its deck's base over the open sea; z, how far the base rises for
    // each km the air has come over land, m; w: unused.
    marine: vec4f,
    // x: how much of the sun reaches the aircraft through the clouds,
    // which the CPU marches once a frame (`clouds::report`); the rest
    // unused.
    aircraft: vec4f,
    layers: array<CloudLayer, 4>,
    marine_layer: CloudLayer,
}

@group(0) @binding(22) var<uniform> clouds: Clouds;
// A period of the shapes' fractal: red the base, green the detail.
@group(0) @binding(23) var cloud_noise: texture_3d<f32>;
// The marine layer's reach over the coarse level of the heightfield:
// the height the sea would have to rise to, the ground, both m above
// mean sea level, and how far the air has come, km
// (`clouds::marine::build`).
@group(0) @binding(24) var marine_map: texture_2d<f32>;
@group(0) @binding(25) var cloud_sampler: sampler;

// Mirrored from clouds/src: field.rs and marine.rs.
const CLOUD_PERIOD = 128.0;
const CLOUD_SHAPE_STRETCH = 2.6;
const CLOUD_MAP_SPREAD = 1.5;
const CLOUD_MAP_STRETCH = 2.6;
const CUMULUS_TOWER = 2.0;
const CUMULUS_ROUNDING = 0.12;
const CUMULUS_BILLOWS = 0.35;
const CUMULUS_BASE_SOFTNESS = 0.02;
const MARINE_LUMPS = 40.0;
const MARINE_SOFT_TOP = 30.0;
const MARINE_UNREACHED = 1.0e4;
// optics.rs.
const CLOUD_WATER_GRADIENT = 1e-6;
const CLOUD_MAX_WATER = 1e-3;
const CLOUD_EXTINCTION_PER_WATER = 150.0; // 1.5 / (1000 kg/m³ × 10 µm)
const CIRRUS_EXTINCTION = 0.75 / 1800.0;
const KIND_CUMULUS = 0.0;
const KIND_STRATOCUMULUS = 1.0;
const KIND_CIRRUS = 3.0;

// The height above sea level of a point relative to the camera, on the
// atmosphere's sphere, without the cancellation of r² - R².
fn cloud_height_of(p: vec3f) -> f32 {
    let r = camera_radius();
    let q = 2.0 * r * dot(p, frame.up.xyz) + dot(p, p);
    return frame.planet.w + q / (sqrt(max(r * r + q, 0.0)) + r);
}

// The lowest and highest heights any cloud is at, m above sea level.
fn cloud_extent() -> vec2f {
    var extent = vec2f(1e9, -1e9);
    for (var i = 0u; i < clouds.count.x; i++) {
        extent = vec2f(min(extent.x, clouds.layers[i].heights.x), max(extent.y, clouds.layers[i].heights.y));
    }
    if clouds.count.y > 0u {
        extent = vec2f(-1000.0, max(extent.y, clouds.marine.x));
    }
    return extent;
}

fn cloud_any() -> bool {
    return clouds.count.x > 0u || clouds.count.y > 0u;
}

// The table of shapes at `c`, texels, wrapping around: filtered as the
// crate's `field::sample` mixes texels.
fn cloud_table(c: vec3f) -> vec2f {
    return textureSampleLevel(cloud_noise, cloud_sampler, (c + 0.5) / CLOUD_PERIOD, 0.0).rg;
}

// The table's base smoothly between its texels, `field::smooth`: the
// tricubic B-spline over the 64 texels around `c`, from eight filtered
// reads placed between pairs of texels so that the filter's weights are
// the spline's (Sigg and Hadwiger, "Fast Third-Order Texture
// Filtering", GPU Gems 2, chapter 20, 2005). A linear filter has a
// crease at every texel, which a cloud's flank shows as a ridge of
// light; the spline has none.
fn cloud_smooth(c: vec3f) -> f32 {
    return cloud_smooth_both(c).r;
}

// Both channels of the table so.
fn cloud_smooth_both(c: vec3f) -> vec2f {
    let i = floor(c);
    let t = c - i;
    let t2 = t * t;
    let t3 = t2 * t;
    let w0 = (1.0 - t) * (1.0 - t) * (1.0 - t) / 6.0;
    let w1 = (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0;
    let w2 = (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0;
    let w3 = t3 / 6.0;
    let g0 = w0 + w1;
    let g1 = w2 + w3;
    // Where to read, between texels i - 1 and i, and i + 1 and i + 2.
    let h0 = i - 1.0 + w1 / g0;
    let h1 = i + 1.0 + w3 / g1;
    var sum = vec2f(0.0);
    for (var k = 0u; k < 8u; k++) {
        let o = vec3<bool>((k & 1u) != 0u, (k & 2u) != 0u, (k & 4u) != 0u);
        let at = select(h0, h1, o);
        let g = select(g0, g1, o);
        sum += g.x * g.y * g.z * cloud_table(at);
    }
    return sum;
}

// `field::blend`: two epochs' values of a field of mean a half.
fn cloud_blend(weights: vec2f, values: vec2f) -> f32 {
    let norm = max(length(weights), 1e-6);
    return 0.5 + dot(weights, values - 0.5) / norm;
}

// `field::profile`.
fn cloud_profile(kind: f32, y: f32) -> f32 {
    if kind == KIND_CUMULUS {
        return 1.0;
    }
    if kind == KIND_STRATOCUMULUS {
        return smoothstep(0.0, 0.12, y) * (1.0 - 0.3 * smoothstep(0.4, 1.0, y)) * (1.0 - smoothstep(0.8, 1.0, y));
    }
    return smoothstep(0.0, 0.1, y) * (1.0 - smoothstep(0.85, 1.0, y));
}

// `field::local_cover`.
fn cloud_local_cover(cover: f32, map: f32) -> f32 {
    let stretched = 0.5 + (map - 0.5) * CLOUD_MAP_STRETCH;
    return clamp(cover + (stretched - 0.5) * CLOUD_MAP_SPREAD * sqrt(cover * (1.0 - cover)), 0.0, 1.0);
}

// `optics::extinction`.
fn cloud_water_extinction(kind: f32, above: f32) -> f32 {
    if kind == KIND_CIRRUS {
        return CIRRUS_EXTINCTION;
    }
    return CLOUD_EXTINCTION_PER_WATER * min(CLOUD_WATER_GRADIENT * max(above, 0.0), CLOUD_MAX_WATER);
}

// The base and the detail of two epochs at `p`: `field::shapes`. With
// `detailed` false the detail is not read, and is a half.
fn cloud_shapes(l: CloudLayer, p: vec3f, detailed: bool) -> vec2f {
    let w = l.optics.yz;
    let b = vec2f(cloud_smooth(l.base0.xyz + p / l.scales.x), cloud_smooth(l.base1.xyz + p / l.scales.x));
    var d = 0.5;
    if detailed {
        let dv = vec2f(cloud_smooth_both(l.detail0.xyz + p / l.scales.y).g, cloud_smooth_both(l.detail1.xyz + p / l.scales.y).g);
        d = cloud_blend(w, dv);
    }
    return vec2f(cloud_blend(w, b), d);
}


// `field::billow`: the base's table at twice its scale, smoothly.
fn cloud_billow(l: CloudLayer, p: vec3f) -> f32 {
    let size = l.scales.x * 0.5;
    let b = vec2f(cloud_smooth(l.base0.xyz * 2.0 + p / size), cloud_smooth(l.base1.xyz * 2.0 + p / size));
    return cloud_blend(l.optics.yz, b);
}

// `field::strength`.
fn cloud_strength(column: f32, cover: f32) -> f32 {
    if cover >= 1.0 {
        return 1.0;
    }
    let s = 0.5 + (column - 0.5) * CLOUD_SHAPE_STRETCH;
    return (s - (1.0 - cover)) / max(cover, 1e-6);
}

// `field::cumulus`, its rounding `soft` times as soft.
fn cloud_cumulus(column: f32, billow: f32, detail: f32, y: f32, cover: f32, erosion: f32, soft: f32) -> f32 {
    let strength = cloud_strength(column, cover);
    if strength <= 0.0 {
        return 0.0;
    }
    let top = 1.0 - pow(1.0 - min(strength, 1.0), CUMULUS_TOWER);
    let reach = top - y + CUMULUS_BILLOWS * (billow - 0.5) * smoothstep(0.0, 0.1, y);
    let d0 = smoothstep(0.0, CUMULUS_ROUNDING * soft, reach) * smoothstep(0.0, CUMULUS_BASE_SOFTNESS, y);
    let e = detail * erosion;
    return clamp((d0 - e) / (1.0 - e), 0.0, 1.0);
}

// `field::sheet`, its edge `soft` times as soft.
fn cloud_sheet(kind: f32, column: f32, billow: f32, detail: f32, y: f32, cover: f32, erosion: f32, soft: f32) -> f32 {
    let strength = cloud_strength(column, cover);
    if strength <= 0.0 {
        return 0.0;
    }
    var shape = vec2f(0.1, 0.15);
    if kind == KIND_STRATOCUMULUS {
        shape = vec2f(0.25, 0.3);
    } else if kind == KIND_CIRRUS {
        shape = vec2f(0.4, 0.3);
    }
    let d0 = smoothstep(0.0, shape.x * soft, strength) * cloud_profile(kind, y + shape.y * (billow - 0.5));
    let e = detail * erosion;
    return clamp((d0 - e) / (1.0 - e), 0.0, 1.0);
}

// The map of cover of a layer at `p`.
fn cloud_map(l: CloudLayer, p: vec3f) -> f32 {
    let o = p / l.scales.z;
    let a0 = noise_at3(l.map_cell0.xyz, l.map_frac0.xyz, o);
    let a1 = noise_at3(l.map_cell1.xyz, l.map_frac1.xyz, o);
    let m = vec2f(
        noise_fractal_value3(l.map_keys.x, a0.cell, a0.frac, 2u, 0.5),
        noise_fractal_value3(l.map_keys.y, a1.cell, a1.frac, 2u, 0.5),
    );
    return cloud_blend(l.map_weights.xy, m);
}

// The extinction of layer `i` at `p`, `z` m above mean sea level, per
// m: `field::layer_extinction`. `erode` scales the detail's erosion: 1
// as the crate has it, less where a march's steps are too long for the
// detail to be seen, and with 0 the detail is not read.
fn cloud_layer_extinction(i: u32, p: vec3f, z: f32, erode: f32, soft: f32) -> f32 {
    let l = clouds.layers[i];
    let y = (z - l.heights.x) / (l.heights.y - l.heights.x);
    if y < 0.0 || y > 1.0 {
        return 0.0;
    }
    return cloud_layer_extinction_in(i, p, z, erode, soft, cloud_local_cover(l.heights.z, cloud_map(l, p)));
}

// The same where the layer covers `cover` of the sky: the map's work
// done once for the short march towards the light from a sample, over
// which the map, kilometres across, hardly changes.
//
// The column through the place is read at the layer's base straight
// below it, along the camera's up (`field::layer_extinction`).
fn cloud_layer_extinction_in(i: u32, p: vec3f, z: f32, erode: f32, soft: f32, cover: f32) -> f32 {
    let l = clouds.layers[i];
    let y = (z - l.heights.x) / (l.heights.y - l.heights.x);
    if y < 0.0 || y > 1.0 || cover <= 0.0 {
        return 0.0;
    }
    let below = p - frame.up.xyz * (z - l.heights.x);
    // Smoothly even for the light: a linear filter's creases in the
    // light the march finds show as lines on a cloud as plainly as in
    // its surface.
    let column = cloud_shapes(l, below, false).x;
    var detail = 0.5;
    if erode > 0.0 {
        detail = cloud_shapes_detail(l, p);
    }
    let billow = cloud_billow(l, p);
    var d = 0.0;
    if l.heights.w == KIND_CUMULUS {
        d = cloud_cumulus(column, billow, detail, y, cover, l.scales.w * erode, soft);
    } else {
        d = cloud_sheet(l.heights.w, column, billow, detail, y, cover, l.scales.w * erode, soft);
    }
    return d * cloud_water_extinction(l.heights.w, z - l.heights.x);
}

// The detail of two epochs at `p`.
fn cloud_shapes_detail(l: CloudLayer, p: vec3f) -> f32 {
    let dv = vec2f(cloud_smooth_both(l.detail0.xyz + p / l.scales.y).g, cloud_smooth_both(l.detail1.xyz + p / l.scales.y).g);
    return cloud_blend(l.optics.yz, dv);
}

// The marine map at `p`: spill, ground and distance (m), and how far
// within the map, 1 inside falling to 0 at its edge.
fn marine_at(p: vec3f) -> vec4f {
    let rel = p - frame.field_origin.xyz;
    let plane = vec2f(dot(rel, frame.field_east.xyz), dot(rel, frame.field_north.xyz));
    let uv = plane / (HEIGHTFIELD_SPACING[1] * HEIGHTFIELD_SIZE) + 0.5;
    let inside = max(abs(uv.x - 0.5), abs(uv.y - 0.5));
    let reach = 1.0 - smoothstep(0.44, 0.49, inside);
    let half = 0.5 / HEIGHTFIELD_SIZE;
    let m = textureSampleLevel(marine_map, lut_sampler, clamp(uv, vec2f(half), vec2f(1.0 - half)), 0.0).rgb;
    return vec4f(m.x, m.y, m.z * 1000.0, reach);
}

// The marine deck at a place, `field::marine_deck`: its base and top,
// or a base above its top where there is none.
fn marine_deck(at: vec4f, lumps: f32) -> vec2f {
    let inversion = clouds.marine.x;
    if at.x >= inversion || at.w <= 0.0 {
        return vec2f(1.0, 0.0);
    }
    let top = min(at.y + (inversion - at.x), inversion) - MARINE_LUMPS * lumps;
    let base = clouds.marine.y + clouds.marine.z * at.z / 1000.0;
    return vec2f(base, top);
}

// `field::marine_extinction`.
fn marine_extinction(p: vec3f, z: f32, erode: f32) -> f32 {
    if z >= clouds.marine.x {
        return 0.0;
    }
    let at = marine_at(p);
    if at.w <= 0.0 || at.x >= clouds.marine.x {
        return 0.0;
    }
    let l = clouds.marine_layer;
    let s = cloud_shapes(l, p, erode > 0.0);
    let lumps = clamp(0.5 + (s.x - 0.5) * CLOUD_SHAPE_STRETCH, 0.0, 1.0);
    let deck = marine_deck(at, lumps);
    if z <= deck.x || z >= deck.y {
        return 0.0;
    }
    let d = smoothstep(deck.y, deck.y - MARINE_SOFT_TOP, z) * (1.0 - l.scales.w * erode * s.y);
    return d * at.w * cloud_water_extinction(2.0, z - deck.x);
}

// What each layer covers of the sky at `p`, by the map.
fn cloud_covers(p: vec3f) -> vec4f {
    var covers = vec4f(0.0);
    for (var i = 0u; i < clouds.count.x; i++) {
        covers[i] = cloud_local_cover(clouds.layers[i].heights.z, cloud_map(clouds.layers[i], p));
    }
    return covers;
}

// How much softer a cloud's edges are to the march towards the light
// than to the eye: its few samples, each in cloud or out of it at a
// sharp edge, would light a cloud's flank in bands that follow its
// surface.
const CLOUD_LIGHT_SOFTNESS = 4.0;

// All the cloud at `p` where the layers cover `covers`, without the
// detail and with soft edges: for marching towards the light.
fn cloud_extinction_in(p: vec3f, z: f32, covers: vec4f) -> f32 {
    var sigma = 0.0;
    for (var i = 0u; i < clouds.count.x; i++) {
        sigma += cloud_layer_extinction_in(i, p, z, 0.0, CLOUD_LIGHT_SOFTNESS, covers[i]);
    }
    if clouds.count.y > 0u {
        sigma += marine_extinction(p, z, 0.0);
    }
    return sigma;
}

// All the cloud at `p`, `z` m above mean sea level, per m: the crate's
// `field::extinction`, with the detail's erosion scaled by `erode`.
fn cloud_extinction(p: vec3f, z: f32, erode: f32) -> f32 {
    return cloud_extinction_soft(p, z, erode, 1.0);
}

// The same with the layers' edges `soft` times as soft (`cloud_cumulus`,
// `cloud_sheet`).
fn cloud_extinction_soft(p: vec3f, z: f32, erode: f32, soft: f32) -> f32 {
    var sigma = 0.0;
    for (var i = 0u; i < clouds.count.x; i++) {
        sigma += cloud_layer_extinction(i, p, z, erode, soft);
    }
    if clouds.count.y > 0u {
        sigma += marine_extinction(p, z, erode);
    }
    return sigma;
}

// ---------------------------------------------------------------------
// The light under and around clouds, taken statistically: what the
// layers above a point do to the light reaching it on average, without
// the march. Each layer above lets through its clear share of the
// light, and of its cloudy share the direct light that its optical
// depth leaves and a diffuse share by the two-stream transmission of a
// conservative layer, 1 / (1 + 3/4 (1 - g) τ), for droplets' asymmetry
// g = 0.85 (Bohren, "Multiple scattering of light and some of its
// observable consequences", Am. J. Phys. 55, 524, 1987). The sunlight
// the layer takes out of the direct beam and lets through diffusely is
// added to the sky's light.

const CLOUD_G = 0.85;

// What layers above a point do to its light: x the direct light, y the
// sky's diffuse light, z the share of the direct light above that comes
// through diffusely, w the share of the sky covered.
struct CloudLight {
    direct: f32,
    sky: f32,
    diffused: f32,
    cover: f32,
}

fn cloud_pass_through(light: CloudLight, cover: f32, tau: f32, mu: f32) -> CloudLight {
    let direct = exp(-tau / max(mu, 0.05));
    let diffuse = 1.0 / (1.0 + 0.75 * (1.0 - CLOUD_G) * tau);
    let clear = 1.0 - cover;
    return CloudLight(
        light.direct * (clear + cover * direct),
        light.sky * (clear + cover * diffuse),
        light.diffused * (clear + cover * diffuse) + light.direct * cover * max(diffuse - direct, 0.0),
        1.0 - (1.0 - light.cover) * clear,
    );
}

// The light at `p`, `z` m above mean sea level, with a light `mu` above
// its horizon, under the layers and the marine deck there. With no
// cloud, exactly nothing changes.
fn cloud_light(p: vec3f, z: f32, mu: f32, with_marine: bool) -> CloudLight {
    var light = CloudLight(1.0, 1.0, 0.0, 0.0);
    // From the top down.
    for (var k = 0u; k < clouds.count.x; k++) {
        let l = clouds.layers[clouds.count.x - 1u - k];
        if z >= l.heights.y {
            continue;
        }
        let above = clamp((l.heights.y - z) / (l.heights.y - l.heights.x), 0.0, 1.0);
        light = cloud_pass_through(light, l.heights.z, l.optics.x * above, mu);
    }
    if with_marine && clouds.count.y > 0u && z < clouds.marine.x {
        let at = marine_at(p);
        let deck = marine_deck(at, 0.5);
        if deck.x < deck.y && z < deck.y {
            // The deck's optical depth above the point.
            let k = CLOUD_EXTINCTION_PER_WATER * CLOUD_WATER_GRADIENT * 0.5;
            let full = deck.y - deck.x;
            let below = clamp(z - deck.x, 0.0, full);
            light = cloud_pass_through(light, at.w, k * (full * full - below * below), mu);
        }
    }
    return light;
}

// The optical depth of the cloud below a point within its layers and
// the marine deck, taken statistically as `cloud_light` takes what is
// above: what reflects light back up into it.
fn cloud_below(p: vec3f, z: f32) -> f32 {
    var tau = 0.0;
    for (var i = 0u; i < clouds.count.x; i++) {
        let l = clouds.layers[i];
        if z > l.heights.x {
            let below = clamp((z - l.heights.x) / (l.heights.y - l.heights.x), 0.0, 1.0);
            tau += l.heights.z * l.optics.x * below;
        }
    }
    if clouds.count.y > 0u && z < clouds.marine.x {
        let deck = marine_deck(marine_at(p), 0.5);
        if deck.x < deck.y && z > deck.x {
            let k = CLOUD_EXTINCTION_PER_WATER * CLOUD_WATER_GRADIENT * 0.5;
            let below = min(z, deck.y) - deck.x;
            tau += k * below * below;
        }
    }
    return tau;
}

// The share of the light falling on a conservative layer of optical
// depth `tau` that it sends back: one less its two-stream transmission.
fn cloud_reflectance(tau: f32) -> f32 {
    return 1.0 - 1.0 / (1.0 + 0.75 * (1.0 - CLOUD_G) * tau);
}
