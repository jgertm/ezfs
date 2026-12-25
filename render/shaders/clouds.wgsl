// The clouds: where their water is, and what they do to the light
// below and around them. Every draw but the tone curve's has this; the
// passes that draw them are cloud_weather.wgsl, which draws the weather
// map, cloud_march.wgsl, which marches them, and cloud_resolve.wgsl,
// which keeps them from frame to frame.
//
// The field is the `clouds` crate's (clouds/src/field.rs) function for
// function, from the same setup, which render/src/clouds.rs packs into
// `Clouds`; `//clouds:wgsl_test` holds the two together. It reads the
// noise textures the build makes (`clouds::tables`): the shapes, 128
// texels to a side, red Perlin-Worley and three Worley sums; the
// detail, 32, three Worley sums; and the weather map this frame's
// cloud_weather.wgsl drew. The crate's field is the shapes alone; the
// detail's erosion of the edges is the march's (`cloud_eroded`).
//
// Heights are above mean sea level; positions relative to the camera,
// in ECEF axes.

// One layer: `clouds::field::LayerSetup`. The marine layer uses the
// same, for its shapes.
struct CloudLayer {
    // x, y: base and top, m above mean sea level; z: cover, 0 to 1;
    // w: kind, `clouds::field::kind_index`.
    heights: vec4f,
    // The size of a texel of the shapes for the columns and for the
    // billows, of the detail, m; the size of a cell of the map, m.
    scales: vec4f,
    // x: the layer's optical depth straight through, were it all cloud;
    // y, z: the two epochs' weights of the columns; w: how far the
    // billows push the surface, of the depth.
    optics: vec4f,
    // Where the camera is in the shapes for each epoch's columns, texels
    // from 0 to 128; w of the first: how much the detail erodes.
    column0: vec4f,
    column1: vec4f,
    // Where the camera is in the shapes for each epoch's billows, and
    // in its detail, texels.
    billow0: vec4f,
    billow1: vec4f,
    detail0: vec4f,
    detail1: vec4f,
    // How far each epoch's wind has carried the shapes and the map,
    // ECEF axes, m (`field::Carry`).
    carry0: vec4f,
    carry1: vec4f,
    map_carry0: vec4f,
    map_carry1: vec4f,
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
    // x: how many layers; y: 1 if there is a marine layer; z: the
    // frame's number since the clouds began to be kept, for the march's
    // place in its block of CLOUD_BLOCK by CLOUD_BLOCK pixels and within that pixel; w: 1 if
    // the frame before's clouds can be reprojected, 2 if they are to be
    // kept as they are, 3 if neither the camera nor they have moved.
    count: vec4u,
    // The marine layer: x, its inversion, m above mean sea level; y,
    // its deck's base over the open sea; z, how far the base rises for
    // each km the air has come over land, m; w: 1 if any layer
    // may rain (`rain::may`).
    marine: vec4f,
    // x: how much of the sun reaches the aircraft through the clouds,
    // which the CPU marches once a frame (`clouds::report`); y: the
    // billows' mean, z the shapes' red's, w the detail's
    // (`field::ShapeStats`).
    aircraft: vec4f,
    // Up at the camera, and w one over its distance from the earth's
    // centre, per m; east there times the tangent of its latitude over
    // that distance (`field::Carry`).
    earth: vec4f,
    spin: vec4f,
    // The horizontal wind direction used by cirrus (east in calm air).
    cirrus_along: vec4f,
    // The weather map's grid (`field::WeatherGrid`): its origin from the
    // camera, and its axes; w of the first, the size of a texel, m; of
    // the second, texels along a side.
    grid_origin: vec4f,
    grid_east: vec4f,
    grid_north: vec4f,
    // The value of the shapes' red below which k/32 of it lies, k from
    // 0 to 32, four to a vector (`field::ShapeStats::quantiles`).
    quantiles: array<vec4f, 9>,
    // The camera's axes in the frame before, as `frame.cam_right`, `up`
    // and `forward` are; w of the last, that frame's exposure.
    previous_right: vec4f,
    previous_up: vec4f,
    previous_forward: vec4f,
    // How far the camera has moved since the frame before, less how far
    // the wind has carried the clouds, ECEF axes, m: what a place in the
    // clouds now is from the camera then, less what it is from the
    // camera now.
    moved: vec4f,
    layers: array<CloudLayer, 4>,
    marine_layer: CloudLayer,
}

@group(0) @binding(22) var<uniform> clouds: Clouds;
// The marine layer's reach over the coarse level of the heightfield:
// the height the sea would have to rise to, the ground, both m above
// mean sea level, and how far the air has come, km
// (`clouds::marine::build`).
@group(0) @binding(24) var marine_map: texture_2d<f32>;
// Wraps around, for the noise.
@group(0) @binding(25) var cloud_sampler: sampler;
// The noise and the weather map, which only the passes that draw the
// clouds have: in their second group.
@group(1) @binding(8) var cloud_low: texture_3d<f32>;
@group(1) @binding(9) var cloud_high: texture_3d<f32>;
@group(1) @binding(10) var cloud_weather_map: texture_2d<f32>;

// Mirrored from clouds/src: field.rs, tables.rs and marine.rs.
const CLOUD_LOW = 128.0;
const CLOUD_HIGH = 32.0;
const CLOUD_MAP_SPREAD = 0.6;
const CLOUD_MAP_STRETCH = 2.6;
const CLOUD_TOP_SHARE = 0.01;
const CLOUD_LEAST_RISE = 0.2;
const CUMULUS_CROWN = 0.65;
const CUMULUS_ROUNDING = 0.08;
const CLOUD_EDGE = 0.03;
const CUMULUS_BULGES = 0.15;
const CUMULUS_BASE_SOFTNESS = 0.02;
const MARINE_LUMPS = 40.0;
// rain.rs: the depths of cloud from which some and all rain, and the
// measured clouds' bases, km; the extinction of rain of 1 mm/h, per m.
const RAIN_SOME = 1.5;
const RAIN_ALL = 3.0;
const RAIN_BASE = 0.5;
const RAIN_EXTINCTION = 2.995732273553991 / 11600.0;
// The rain's map (rain_map.wgsl): how many directions and distances each
// third of it has, and the farthest, m. The distances go as the square of the row.
const RAIN_MAP = vec2f(192.0, 48.0);
const RAIN_FARTHEST = 40000.0;
const MARINE_SOFT_TOP = 30.0;
// optics.rs.
const CLOUD_WATER_GRADIENT = 1e-6;
const CLOUD_MAX_WATER = 1e-3;
const CLOUD_EXTINCTION_PER_WATER = 150.0; // 1.5 / (1000 kg/m³ × 10 µm)
const CIRRUS_EXTINCTION = 0.75 / 1800.0;
const KIND_CUMULUS = 0.0;
const KIND_STRATOCUMULUS = 1.0;
const KIND_STRATUS = 2.0;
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

// Where within its pixel the ray of a pixel's `turn`th turn goes, from
// its middle, of a pixel: the R2 sequence (Roberts, "The Unreasonable
// Effectiveness of Quasirandom Sequences", 2018), whose points cover the
// pixel evenly however many are taken. Not random: the same turn has
// the same place.
fn cloud_jitter(turn: u32) -> vec2f {
    return fract(vec2f(0.5) + f32(turn % 4096u) * vec2f(0.7548776662, 0.5698402910)) - 0.5;
}

// The march's block: one ray each frame for each block of this many
// pixels each way (`render::gpu::CLOUD_BLOCK`), a power of two.
const CLOUD_BLOCK = 8;
const CLOUD_TURNS = 64u;

// Which pixel of its block the frame's ray goes through: the one whose
// number in the Bayer matrix of the block's size is the frame's, modulo
// the turns: cloud_march.wgsl's rays, which cloud_resolve.wgsl keeps.
// The matrix nests 2 by 2's: the frame's number's lowest two bits place
// the ray in a half of the block each way, the next two in a quarter,
// and so on, each in the 2 by 2's order (0, 0), (1, 1), (1, 0), (0, 1):
// consecutive turns are far apart, and every pixel has its turn.
fn cloud_turn(frame_number: u32) -> vec2i {
    var m = frame_number % CLOUD_TURNS;
    var step = CLOUD_BLOCK / 2;
    var at = vec2i(0);
    while step > 0 {
        let d = m & 3u;
        at += step * vec2i(select(0, 1, d == 1u || d == 2u), select(0, 1, d == 1u || d == 3u));
        m = m >> 2u;
        step = step / 2;
    }
    return at;
}

fn cloud_any() -> bool {
    return clouds.count.x > 0u || clouds.count.y > 0u;
}

// The shapes' texture at `c`, texels, at level of detail `lod`,
// wrapping around: filtered as the crate's `tables::sample` mixes
// texels.
fn cloud_low_at(c: vec3f, lod: f32) -> vec4f {
    return textureSampleLevel(cloud_low, cloud_sampler, c / CLOUD_LOW, lod);
}

// The shapes' texture at `c` smoothly between its texels, as the
// crate's `tables::sample_smooth` has it: at each of the two levels the
// level of detail falls between, one linear read placed within the
// texel so that the filter's weights are the cubic's; the two mixed.
fn cloud_smooth_at(c: vec3f, lod: f32) -> vec4f {
    let level = floor(lod);
    let a = cloud_smooth_level(c, level);
    let f = lod - level;
    if f < 1e-3 {
        return a;
    }
    return mix(a, cloud_smooth_level(c, level + 1.0), f);
}

fn cloud_smooth_level(c: vec3f, level: f32) -> vec4f {
    let scale = exp2(level);
    let x = c / scale - 0.5;
    let i = floor(x);
    let t = x - i;
    return cloud_low_at((i + t * t * (3.0 - 2.0 * t) + 0.5) * scale, level);
}

// The shapes' texture at `c` between its texels by the tricubic
// B-spline over the 64 texels around: eight linear reads placed between
// pairs of texels so that the filter's weights are the spline's (Sigg
// and Hadwiger, "Fast Third-Order Texture Filtering", GPU Gems 2,
// chapter 20, 2005), at level `level`.
fn cloud_spline_at(c: vec3f, level: f32) -> vec4f {
    let scale = exp2(level);
    let x = c / scale - 0.5;
    let i = floor(x);
    let t = x - i;
    let t2 = t * t;
    let t3 = t2 * t;
    let w0 = (1.0 - t) * (1.0 - t) * (1.0 - t) / 6.0;
    let w1 = (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0;
    let w2 = (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0;
    let w3 = t3 / 6.0;
    let g0 = w0 + w1;
    let g1 = w2 + w3;
    let h0 = i - 1.0 + w1 / g0 + 0.5;
    let h1 = i + 1.0 + w3 / g1 + 0.5;
    var sum = vec4f(0.0);
    for (var k = 0u; k < 8u; k++) {
        let o = vec3<bool>((k & 1u) != 0u, (k & 2u) != 0u, (k & 4u) != 0u);
        let g = select(g0, g1, o);
        sum += g.x * g.y * g.z * cloud_low_at(select(h0, h1, o) * scale, level);
    }
    return sum;
}

// The detail's.
fn cloud_high_at(c: vec3f, lod: f32) -> vec4f {
    return textureSampleLevel(cloud_high, cloud_sampler, c / CLOUD_HIGH, lod);
}

// The weather map at `uv`, between its texels' middles.
fn cloud_weather_texels(uv: vec2f) -> vec4f {
    return textureSampleLevel(cloud_weather_map, cloud_sampler, uv, 0.0);
}

// The level of detail at which a texture of `texel` m texels is read
// by a sample that sees `footprint` m: the finest level whose texels
// are no smaller.
fn cloud_lod(footprint: f32, texel: f32) -> f32 {
    return max(log2(max(footprint, 1e-3) / texel), 0.0);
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

// How the camera's north, east and down turn going `p` from it, a
// rotation vector, rad (`field::Carry::turn`): the vertical tilts as
// the earth curves, and north turns about it going east.
fn cloud_bend(p: vec3f) -> vec3f {
    return cross(clouds.earth.xyz, p) * clouds.earth.w + clouds.earth.xyz * dot(clouds.spin.xyz, p);
}

// `p` less how much further the place's own wind has carried it than
// the camera's, for an epoch carried `carry` (`field::Carry::drifted`),
// with `turn` the place's `cloud_bend`: so that the field is the
// place's whoever looks.
fn cloud_drifted(p: vec3f, turn: vec3f, carry: vec3f) -> vec3f {
    return p - cross(turn, carry);
}

// Up at the place `p` from the camera (`field::Setup::up_at`).
fn cloud_up_at(p: vec3f) -> vec3f {
    let up = clouds.earth.xyz;
    return normalize(up + (p - up * dot(up, p)) * clouds.earth.w);
}

// The map of cover of a layer at `p`: two epochs of two octaves of
// value noise (`field::map_value`).
fn cloud_map(l: CloudLayer, p: vec3f) -> f32 {
    let t = cloud_bend(p);
    let a0 = noise_at3(l.map_cell0.xyz, l.map_frac0.xyz, cloud_drifted(p, t, l.map_carry0.xyz) / l.scales.w);
    let a1 = noise_at3(l.map_cell1.xyz, l.map_frac1.xyz, cloud_drifted(p, t, l.map_carry1.xyz) / l.scales.w);
    let m = vec2f(
        noise_fractal_value3(l.map_keys.x, a0.cell, a0.frac, 2u, 0.5),
        noise_fractal_value3(l.map_keys.y, a1.cell, a1.frac, 2u, 0.5),
    );
    return cloud_blend(l.map_weights.xy, m);
}

// How much of the sky each layer covers at `p`: the weather map there,
// faded to each layer's mean over its last twentieth and beyond it
// (`field::cover_at`).
fn cloud_weather(p: vec3f) -> vec4f {
    var means = vec4f(0.0);
    for (var i = 0u; i < clouds.count.x; i++) {
        means[i] = clouds.layers[i].heights.z;
    }
    let rel = p - clouds.grid_origin.xyz;
    let n = clouds.grid_east.w;
    let xy = vec2f(dot(rel, clouds.grid_east.xyz), dot(rel, clouds.grid_north.xyz)) / clouds.grid_origin.w + 0.5 * n;
    let inside = max(abs(xy.x / n - 0.5), abs(xy.y / n - 0.5));
    let reach = 1.0 - smoothstep(0.45, 0.495, inside);
    if reach <= 0.0 {
        return means;
    }
    let mapped = cloud_weather_texels(clamp(xy, vec2f(0.5), vec2f(n - 0.5)) / n);
    // An overcast or clear layer is its mean everywhere.
    let fixed = (means <= vec4f(0.0)) | (means >= vec4f(1.0));
    return select(means + (mapped - means) * reach, means, fixed);
}

// `field::threshold`: the shapes' red exceeds it over `cover` of the
// sky.
fn cloud_threshold(cover: f32) -> f32 {
    let x = clamp((1.0 - cover) * 32.0, 0.0, 32.0);
    let k = min(u32(floor(x)), 31u);
    let f = x - f32(k);
    let a = clouds.quantiles[k / 4u][k % 4u];
    let b = clouds.quantiles[(k + 1u) / 4u][(k + 1u) % 4u];
    return a * (1.0 - f) + b * f;
}

// `field::strength`.
fn cloud_strength(column: f32, cover: f32) -> f32 {
    let t = cloud_threshold(cover);
    let top = cloud_threshold(CLOUD_TOP_SHARE);
    let s = (column - t) / max(top - t, 1e-6);
    if cover >= 1.0 {
        return max(s, CLOUD_LEAST_RISE * CLOUD_LEAST_RISE);
    }
    return s;
}

// `field::billows`.
fn cloud_billows(gba: vec3f) -> f32 {
    return dot(gba, vec3f(0.625, 0.25, 0.125));
}

// `field::cumulus`: how much of its full extinction there is `y` of the
// way up a layer of cumulus, its edges as soft as `soft`.
fn cloud_cumulus(column: f32, billow: f32, y: f32, cover: f32, billows: f32, soft: vec2f) -> f32 {
    let lump = billow - clouds.aircraft.y;
    let s = cloud_strength(column, cover) + CUMULUS_BULGES * lump * smoothstep(0.0, 0.2, y);
    if s <= 0.0 {
        return 0.0;
    }
    let crown = pow(min(s, 1.0), CUMULUS_CROWN);
    let reach = crown - y + billows * crown * lump * smoothstep(0.0, 0.25, y);
    return smoothstep(0.0, max(CUMULUS_ROUNDING, soft.y), reach) * smoothstep(0.0, CUMULUS_BASE_SOFTNESS, y) * smoothstep(0.0, max(CLOUD_EDGE, soft.x), s);
}

// `field::sheet_edge`.
fn cloud_sheet_edge(kind: f32) -> f32 {
    if kind == KIND_STRATOCUMULUS {
        return 0.25;
    }
    return select(0.1, 0.4, kind == KIND_CIRRUS);
}

// `field::sheet`.
fn cloud_sheet(kind: f32, column: f32, billow: f32, y: f32, cover: f32, billows: f32) -> f32 {
    let s = select(cloud_strength(column, cover), 1.0, cover >= 1.0);
    if s <= 0.0 {
        return 0.0;
    }
    return smoothstep(0.0, cloud_sheet_edge(kind), s) * cloud_profile(kind, y + billows * (billow - clouds.aircraft.y));
}

// Nubis's erosion: the detail eating into the edges, in wisps near the
// base and billows higher up; the inside, where `d0` is 1, is left.
fn cloud_eroded(d0: f32, detail: f32, y: f32, erosion: f32) -> f32 {
    if erosion <= 0.0 {
        return d0;
    }
    let shaped = detail + (1.0 - 2.0 * detail) * smoothstep(0.15, 0.6, y);
    let e = shaped * erosion;
    return clamp((d0 - e) / (1.0 - e), 0.0, 1.0);
}

// How finely a sample sees the clouds' shapes (`cloud_layer_shape`):
// the eye's, the columns by the spline and the billows; the light's,
// the columns linearly, which it sees as soft as its samples are far
// apart, and the billows; the shadows', the columns alone, linearly.
const CLOUD_SEEN = 2u;
const CLOUD_LIT = 1u;
const CLOUD_SHADOW = 0u;

// How far the spline's columns are at most from the linear filter's,
// of the red: a little more than the 0.008 the texture has.
const CLOUD_SPLINE_MARGIN = 0.01;

// The columns' red at `p`, of two epochs mixed about the red's mean
// (`field::column_at`): by the spline where `fine`, which is what the
// eye sees; linearly for the light and the shadows.
fn cloud_column(l: CloudLayer, p: vec3f, fine: bool) -> f32 {
    let t = cloud_bend(p);
    let p0 = l.column0.xyz + cloud_drifted(p, t, l.carry0.xyz) / l.scales.x;
    let p1 = l.column1.xyz + cloud_drifted(p, t, l.carry1.xyz) / l.scales.x;
    var a = 0.0;
    var b = 0.0;
    if fine {
        a = cloud_spline_at(p0, 0.0).r;
        b = cloud_spline_at(p1, 0.0).r;
    } else {
        a = cloud_low_at(p0, 0.0).r;
        b = cloud_low_at(p1, 0.0).r;
    }
    return cloud_blend_about(l, vec2f(a, b), clouds.aircraft.z);
}

// Two epochs' values mixed about their mean (`field::blend_about`).
fn cloud_blend_about(l: CloudLayer, values: vec2f, mean: f32) -> f32 {
    let norm = max(length(l.optics.yz), 1e-6);
    return mean + dot(l.optics.yz, values - mean) / norm;
}

// The billows at `p` (`field::billow_at`).
fn cloud_billow_at(l: CloudLayer, p: vec3f, lod: f32) -> f32 {
    let t = cloud_bend(p);
    let a = cloud_billows(cloud_smooth_at(l.billow0.xyz + cloud_drifted(p, t, l.carry0.xyz) / l.scales.y, lod).gba);
    let b = cloud_billows(cloud_smooth_at(l.billow1.xyz + cloud_drifted(p, t, l.carry1.xyz) / l.scales.y, lod).gba);
    return cloud_blend_about(l, vec2f(a, b), clouds.aircraft.y);
}

// The detail at `p`.
fn cloud_detail_at(l: CloudLayer, p: vec3f, lod: f32) -> f32 {
    let t = cloud_bend(p);
    let a = cloud_billows(cloud_high_at(l.detail0.xyz + cloud_drifted(p, t, l.carry0.xyz) / l.scales.z, lod).rgb);
    let b = cloud_billows(cloud_high_at(l.detail1.xyz + cloud_drifted(p, t, l.carry1.xyz) / l.scales.z, lod).rgb);
    return cloud_blend_about(l, vec2f(a, b), clouds.aircraft.w);
}

// Density and conservative proximity of an ice filament
// (`field::cirrus_shape`). Two texture reads per epoch locate the seed
// clusters, with a finer read along their partially filled edges.
fn cloud_cirrus_shape(l: CloudLayer, below: vec3f, y: f32, cover: f32) -> vec3f {
    let turn = cloud_bend(below);
    let along = clouds.cirrus_along.xyz + cross(turn, clouds.cirrus_along.xyz);
    let across = cross(cloud_up_at(below), along);
    let fall = 1.0 - y;
    let trailing = below - fall * fall * (5800.0 * along + 240.0 * across);
    let t = cloud_bend(trailing);
    let c0 = l.column0.xyz + cloud_drifted(trailing, t, l.carry0.xyz) / l.scales.x;
    let c1 = l.column1.xyz + cloud_drifted(trailing, t, l.carry1.xyz) / l.scales.x;
    let tap = (650.0 / l.scales.x) * along;
    let mean = clouds.aircraft.z;
    let columns = 0.5 * vec2f(
        cloud_low_at(c0 - tap, 0.0).r + cloud_low_at(c0 + tap, 0.0).r,
        cloud_low_at(c1 - tap, 0.0).r + cloud_low_at(c1 + tap, 0.0).r,
    );
    let column = cloud_blend_about(l, columns, mean);
    let s = cloud_strength(mean + 1.42 * (column - mean), cover);
    let near = max(s, -1.0);
    let minimum_cut = 0.08 + 0.14 * fall;
    if s <= minimum_cut {
        return vec3f(0.0, y, near);
    }
    let profile = smoothstep(0.04, 0.64, y) * (1.0 - smoothstep(0.68, 0.98, y));
    if s >= minimum_cut + 0.42 + 0.52 {
        return vec3f(profile, y, near);
    }
    let curl = smoothstep(0.45, 1.11, s);
    let rib_offset = (fall * fall / l.scales.x) * (180.0 * along - 5900.0 * fall * fall * curl * across);
    let ribs = cloud_blend_about(l, vec2f(
        cloud_low_at(3.0 * c0 + rib_offset, 0.0).r,
        cloud_low_at(3.0 * c1 + rib_offset, 0.0).r,
    ), mean);
    let cut = minimum_cut + 0.42 * (1.0 - smoothstep(0.49, 0.83, ribs));
    let filament = smoothstep(cut, cut + 0.52, s);
    return vec3f(filament * profile, y, near);
}

// How much of a layer's full extinction there is where its column has
// `column` of the shapes' red: `cloud_cumulus` or `cloud_sheet`.
fn cloud_layer_density(l: CloudLayer, column: f32, billow: f32, y: f32, cover: f32, soft: vec2f) -> f32 {
    if l.heights.w == KIND_CUMULUS {
        return cloud_cumulus(column, billow, y, cover, l.optics.w, soft);
    }
    return cloud_sheet(l.heights.w, column, billow, y, cover, l.optics.w);
}

// How much of layer `i`'s full extinction there is at `p`, `z` m above
// mean sea level, where it covers `cover` of the sky, seen by a sample
// `footprint` m across, which reads the noise as finely as `read` m:
// the crate's field, without the erosion. x, and y the way up the
// layer. The column through the place is read at the layer's base
// straight below it, along the place's own up.
//
// The march towards the light reads the noise finely however wide its
// cone, and has the cone's width only in how soft the edges are: read
// at a coarse level, the noise's texels, a few hundred metres there,
// would draw their outline in the light on every cloud.
fn cloud_layer_shape(i: u32, p: vec3f, z: f32, cover: f32, footprint: f32, read: f32, seen: u32) -> vec2f {
    return cloud_layer_near(i, p, z, cover, footprint, read, seen).xy;
}

// The same, and z: how near a column of cloud is, the strength of the
// one there as the linear filter has it, at least -1; 1 within a sheet
// that covers the sky. The march takes short steps where it is near
// (cloud_march.wgsl).
fn cloud_layer_near(i: u32, p: vec3f, z: f32, cover: f32, footprint: f32, read: f32, seen: u32) -> vec3f {
    let l = clouds.layers[i];
    let y = (z - l.heights.x) / (l.heights.y - l.heights.x);
    if y < 0.0 || y > 1.0 || cover <= 0.0 {
        return vec3f(0.0, y, -1.0);
    }
    let below = p - cloud_up_at(p) * (z - l.heights.x);
    if l.heights.w == KIND_CIRRUS && cover < 1.0 {
        return cloud_cirrus_shape(l, below, y, cover);
    }
    // None for a sheet that covers the sky (`field::sheet`).
    let full_sheet = l.heights.w != KIND_CUMULUS && cover >= 1.0;
    var column = 0.0;
    var near = 1.0;
    if !full_sheet {
        // Linearly first: a column that does not clear the threshold by
        // more than the billows can push has no cloud, by either
        // filter, and neither the spline nor the billows are read.
        column = cloud_column(l, below, false);
        near = max(cloud_strength(column + CLOUD_SPLINE_MARGIN, cover), -1.0);
        if near <= -0.6 * CUMULUS_BULGES {
            return vec3f(0.0, y, near);
        }
    }
    var billow = clouds.aircraft.y;
    if seen != CLOUD_SHADOW {
        billow = cloud_billow_at(l, p, cloud_lod(read, l.scales.y));
    }
    // Edges as soft as the sample sees: across, a column's strength
    // rises by about one in the 16 texels from its edge to its middle;
    // up, of the depth.
    let soft = footprint * vec2f(1.0 / (16.0 * l.scales.x), 1.0 / (l.heights.y - l.heights.x));
    if seen == CLOUD_SEEN && !full_sheet {
        // The field rises with the column. Where the linear filter's
        // column, less and more what the spline can differ from it by,
        // gives the same, so does the spline's: inside a cloud, which is
        // most of the samples there, its sixteen reads are not wanted.
        let lower = cloud_layer_density(l, column - CLOUD_SPLINE_MARGIN, billow, y, cover, soft);
        let upper = cloud_layer_density(l, column + CLOUD_SPLINE_MARGIN, billow, y, cover, soft);
        if lower == upper {
            return vec3f(lower, y, near);
        }
        column = cloud_column(l, below, true);
        if cloud_strength(column, cover) <= -0.6 * CUMULUS_BULGES {
            return vec3f(0.0, y, near);
        }
    }
    return vec3f(cloud_layer_density(l, column, billow, y, cover, soft), y, near);
}

// `rain::of_depth`: how hard a cloud `depth` m deep rains, mm/h.
fn cloud_rain_of_depth(depth: f32) -> f32 {
    let km = depth / 1000.0;
    return clamp((km - RAIN_SOME) / (RAIN_ALL - RAIN_SOME), 0.0, 1.0) * (km + RAIN_BASE);
}

// The extinction coefficient of the rain at `p`, `z` m above mean sea
// level, per m: `rain::extinction` of `rain::rate`.
fn cloud_rain(p: vec3f, z: f32, covers: vec4f) -> f32 {
    var rate = 0.0;
    for (var i = 0u; i < clouds.count.x; i++) {
        let l = clouds.layers[i];
        let depth = l.heights.y - l.heights.x;
        let cumulus = l.heights.w == KIND_CUMULUS;
        if l.heights.w == KIND_CIRRUS || z >= l.heights.y || covers[i] <= 0.0 || depth <= 1000.0 * RAIN_SOME {
            continue;
        }
        var s = 1.0;
        if cumulus || covers[i] < 1.0 {
            s = cloud_strength(cloud_column(l, p - cloud_up_at(p) * (z - l.heights.x), false), covers[i]);
        }
        var deep = depth;
        var share = 1.0;
        if cumulus {
            deep *= pow(clamp(s, 0.0, 1.0), CUMULUS_CROWN);
        } else {
            share = smoothstep(0.0, cloud_sheet_edge(l.heights.w), s);
        }
        if z - l.heights.x < deep {
            rate += share * cloud_rain_of_depth(deep);
        }
    }
    return RAIN_EXTINCTION * pow(rate, 0.63);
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

// The marine layer at `p`, `z` m above mean sea level: x how much of
// its full extinction there is (`field::marine_extinction` over its
// water), y the way up its deck, z its extinction were it all cloud.
fn marine_shape(p: vec3f, z: f32, read: f32, seen: u32) -> vec3f {
    if z >= clouds.marine.x {
        return vec3f(0.0);
    }
    let at = marine_at(p);
    if at.w <= 0.0 || at.x >= clouds.marine.x {
        return vec3f(0.0);
    }
    let l = clouds.marine_layer;
    let red = cloud_column(l, p, seen == CLOUD_SEEN);
    let lumps = clamp((red - 0.5) * 2.5 + 0.5, 0.0, 1.0);
    let deck = marine_deck(at, lumps);
    if z <= deck.x || z >= deck.y {
        return vec3f(0.0);
    }
    let d = smoothstep(deck.y, deck.y - MARINE_SOFT_TOP, z) * at.w;
    return vec3f(d, (z - deck.x) / max(deck.y - deck.x, 1.0), cloud_water_extinction(KIND_STRATUS, z - deck.x));
}

// All the cloud at `p`, `z` m above mean sea level, per m, where the
// layers cover `covers` of the sky (`cloud_weather`), seen by a sample
// `footprint` m across reading the noise as finely as `read` m
// (`cloud_layer_shape`): the crate's `field::extinction`, the shapes
// without the detail. For the march towards the light, the shadows on
// the ground, and the test.
fn cloud_extinction_shape(p: vec3f, z: f32, covers: vec4f, footprint: f32, read: f32, seen: u32) -> f32 {
    var sigma = 0.0;
    for (var i = 0u; i < clouds.count.x; i++) {
        let l = clouds.layers[i];
        sigma += cloud_layer_shape(i, p, z, covers[i], footprint, read, seen).x * cloud_water_extinction(l.heights.w, z - l.heights.x);
    }
    if clouds.count.y > 0u {
        let m = marine_shape(p, z, read, seen);
        sigma += m.x * m.z;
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
