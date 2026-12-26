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
    // the centre, sr; w: the factor the page takes the picture's height
    // by for the buildings' tiles (`set_buildings_detail`).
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
    // the camera's exposure, `render::exposure`; z: the local solar
    // hour at the camera (`sky::day::solar_hour`).
    exposure: vec4f,
    // The heightfield the terrain's shadows are marched over: its origin
    // relative to the camera, and its level axes there; up's w is the
    // radius of the earth's curvature there.
    field_origin: vec4f,
    field_east: vec4f,
    field_north: vec4f,
    field_up: vec4f,
    // The plane the glow field in use was made on, as the heightfield's:
    // `render::GlowPlane`.
    glow_origin: vec4f,
    glow_east: vec4f,
    glow_north: vec4f,
    // The camera's place on the noise lattice in cells of 4096 m
    // (`noise::Point`, worked out in f64): the cell's whole numbers, and
    // the fraction of the way through it. A fragment's place is
    // `noise_at3(noise_cell.xyz, noise_frac.xyz, position / 4096)`, the
    // same from any camera (README, "Randomness").
    noise_cell: vec4i,
    noise_frac: vec4f,
    // The aircraft's landing and taxi lights, which light what is in
    // front of them (`spot_light`): where each is from the camera, and
    // w its peak's luminance-weighted intensity, cd; its axis, and w the
    // angle off it at which it falls to half, degrees; its peak as
    // linear sRGB, cd, and w how far it can light anything the picture
    // shows, squared, m² (`render::spot_reach_squared`).
    spot_at: array<vec4f, 2>,
    spot_axis: array<vec4f, 2>,
    spot_peak: array<vec4f, 2>,
    // Whether each can light any ground drawn this frame, 1 or 0
    // (`render::Spot::ground`): what the terrain and the pavement shade
    // with it (`spot_ground`).
    spot_ground: vec4f,
    // The white of a city's light, linear sRGB of luminance 1: what the
    // glow field's lumens are (`city_glow`).
    city_light: vec4f,
    // The lights' glare (render/src/glare.rs): what the sum pass
    // multiplies each level of the pyramid by, and what the levels draw
    // of a light of 1 lx at radii of half a pixel from 0, for each
    // light's own quad to leave out (`glare_far`, lights.wgsl).
    glare_weights: array<vec4f, 2>,
    glare_near: array<vec4f, 6>,
    // x: the bits of `render::Tuning` (`tuned`); y: whether a rotor's
    // disc is drawn (meter.wgsl); z: the roads' far field's start in
    // tenths of a sample a pixel (`render::Tuning::roads_far`, roads.wgsl's
    // `ROADS_NEARER`); w free for more.
    tuning: vec4u,
    // The plane of the aircraft's rotors, facing away from the sun: a
    // point p with dot(p, xyz) > w is beyond it, where their cover falls
    // (`aircraft_shadow`); w far negative for no rotors.
    rotor_plane: vec4f,
    // The rectangle of the picture the rotors' discs fall in, pixels:
    // min x, min y, max x, max y (`render::gpu::disc_rect`).
    disc_rect: vec4f,
    // One rotor angle for each kind of turbine, then the upwind unit
    // vector in east and north in the last two places (`turbine_angles`).
    turbine: array<vec4f, 5>,
    // The floodlit aprons in the heightfield's table (`flood_light`).
    aprons: array<Apron, APRONS>,
}

// An airport's apron and its masts of floodlights
// (`render::floodlight::Uniform`). corner: xyz a corner of the
// field on the ground, from the camera, w how much of its light is
// drawn, 0 for none. across, along, up: xyz a metre that way as a share of
// the field's size, and of the lamps' height; w the red, green and blue
// of the lamps' white.
struct Apron {
    corner: vec4f,
    across: vec4f,
    along: vec4f,
    up: vec4f,
}

const APRONS = 2u;

// The aircraft's rotors, its propellers: `Rotor`, `rotor_cover`. A
// uniform of their own, read by index by the aircraft's shaders alone.
struct Rotors {
    rotors: array<Rotor, MAX_ROTORS>,
}

@group(0) @binding(26) var<uniform> rotors: Rotors;

// A rotor of the aircraft as it turns this frame (`model::Rotor`,
// `render::gpu::RotorUniform`). Its blades are drawn as what an eye or a
// camera sees of them over the frame's exposure, which ends now: each
// point of their plane covered for the share of the exposure a blade is
// over it (`rotor_cover`).
struct Rotor {
    // xyz: the middle of the plane of rotation, on the axis. w: how many
    // blades; 0 for no rotor.
    hub: vec4f,
    // xyz: the axis, about which it turns right-handed. w: the blades'
    // root, m from the axis.
    axis: vec4f,
    // xyz: square to the axis, where the angles of `bands` are measured
    // from as it is now. w: the blades' tip, m.
    first: vec4f,
    // xyz: axis x first. w: the angle it turns through in the exposure,
    // rad.
    second: vec4f,
    // x: how much of its blades the disc draws, against their own
    // triangles: 0 at rest, 1 once the blur is wider than a pixel or two
    // at the tip (`render::gpu::rotor_handover`). y: the size of a texel
    // of the aircraft's shadow map, m, which its shadow is softened by.
    // w: how far the blades rise along the axis for each m from it: the
    // cone that a helicopter's lift bends them to.
    turn: vec4f,
    // x: how dense the even disc under the blades' streaks is, in terms
    // of the blades' mean cover (`View::aircraft_afterimage`).
    afterimage: vec4f,
    // From the root to the tip, each at its middle: the angle a blade
    // covers seen along the axis, rad; where the first blade's middle
    // is, rad; how far its surface rises along the axis per metre across
    // it the way it turns; and how far its middle is from the plane
    // along the axis, m (`model::Band`).
    bands: array<vec4f, ROTOR_BANDS>,
}

const MAX_ROTORS = 2u;
const ROTOR_BANDS = 24u;

@group(0) @binding(0) var<uniform> frame: Frame;
// The heights the terrain's shadows are marched over, and the result:
// sun_shadow.wgsl. Then the aircraft's shadow map: aircraft_shadow.wgsl.
@group(0) @binding(9) var heightfield: texture_2d<f32>;
// The light the land sends up around the glow field's origin, lm/m²:
// its levels one above the other, each half as many cells a side as
// the one before, in the heightfield's table below its heights
// (`Renderer::set_glow_field`).
const GLOW_FIELD_SIZE = 128u;
const GLOW_FIELD_CELL = 1000.0;

// The glow field at a level, its cells 2^level times the finest's, at a
// point of its plane, m: nothing outside it, fading out over its last
// tenth.
fn glow_field_level(plane: vec2f, level: u32) -> f32 {
    let side = GLOW_FIELD_SIZE >> level;
    let row = 2u * GLOW_FIELD_SIZE - 2u * side;
    let at = plane / (GLOW_FIELD_CELL * f32(1u << level)) + 0.5 * f32(side);
    let c = clamp(at, vec2f(0.5), vec2f(f32(side) - 0.5));
    let uv = vec2f(c.x, c.y + f32(row) + 2.0 * HEIGHTFIELD_SIZE) / vec2f(HEIGHTFIELD_SIZE, HEIGHTFIELD_ROWS);
    let v = textureSampleLevel(heightfield, lut_sampler, uv, 0.0).r;
    let edge = max(abs(at.x / f32(side) - 0.5), abs(at.y / f32(side) - 0.5)) * 2.0;
    return v * (1.0 - smoothstep(0.9, 1.0, edge));
}

// The light the land sends up under a point `height` metres above the
// ground, `p` from the camera, lm/m², as it lights the point: the mean
// over the ground within about the height, which is how far light from
// below that reaches a point at that height has come from (a level
// ground of even exitance lights a point above it from a disc whose
// radius is about its height). The level of the field whose cells are
// four times the height across: what a point sees below it reaches
// well beyond the half-power radius, and a coarser level keeps the glow
// over a bay between two shores from going dark at once.
fn city_glow(p: vec3f, height: f32) -> f32 {
    let rel = p - frame.glow_origin.xyz;
    let plane = vec2f(dot(rel, frame.glow_east.xyz), dot(rel, frame.glow_north.xyz));
    let level = clamp(log2(max(4.0 * height, 1.0) / GLOW_FIELD_CELL), 0.0, 7.0);
    let low = u32(floor(level));
    return mix(glow_field_level(plane, low), glow_field_level(plane, min(low + 1u, 7u)), fract(level));
}

// How far the city's lights are on, 0 to 1, by the light at the camera:
// on below the photocells' switch on a surface facing the northern sky
// (`lights::fixture::ROADWAY_SWITCH`), coming on over a factor of four
// in light, as photocells set to different levels do.
fn city_night() -> f32 {
    let height = max(frame.planet.w, 0.0);
    let mu_s = dot(frame.up.xyz, frame.sun_dir.xyz);
    let sky = frame.sun_light.xyz * sky_irradiance(height, mu_s);
    let north = 0.5 * dot(sky, vec3f(0.2126, 0.7152, 0.0722));
    return 1.0 - smoothstep(0.5 * 16.1459, 2.0 * 16.1459, north);
}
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
// The maps' depths as they are, texel by texel (`cascade_blockers`).
@group(0) @binding(21) var depth_sampler: sampler;

struct Cascade {
    // From a point relative to the camera to the map: x and y from -1
    // to 1 across it, depth from 0 towards the sun to 1 away from it.
    light: mat4x4f,
    // x: the size of a texel, m; y: a texel's share of the map, one over
    // its size; z: the cascade searched for how soft the shadows in this
    // one are (`render::shadow::Lit::searched`).
    texel: vec4f,
}

// The squares along each side of a cascade's map that say how high the
// casters about them reach: `render::shadow::TOPS`.
const TOPS = 32u;
// How far off a point's own texel its slope is taken, texels along each
// axis: 3.5 (`cascade_texels`), a texel out along its normal, and to spare.
const SLOPE_REACH = 8.0;

struct Cascades {
    cascades: array<Cascade, CASCADES>,
    // What a point's place along the first cascade's axes (`along` in
    // `landmark_shadow`) is multiplied by for its height above the camera, m.
    // The height is worked out where it is used and not kept: a value more
    // through `penumbra_lit` is a register more in every draw with shadows.
    up: vec4f,
    // How high the casters about each square of each cascade's map reach,
    // m above the camera (`render::shadow::Lit::tops`), four to a vector.
    tops: array<vec4f, CASCADES * TOPS * TOPS / 4u>,
}

// A part of a landmark whose thickness comes to less than this share of
// a pixel, or of a texel of a shadow map, is not drawn, and fades out
// from twice that (parts.wgsl). `landmark::index::GONE`: the generator
// leaves a part out of a level of detail on the strength of it.
const GONE = 0.0625;

// How much of the buildings' own light at night goes out of their lit
// windows rather than off the ground, at a distance from the camera, m
// (README, "Buildings"): all of it within 8 km, none beyond 12 km, a
// choice: as far as buildings are drawn as blocks of their own (levels
// 12 and finer, `building::lod`), so that a skyline across a bay is lit.
// The ground leaves out what the windows send (roads.wgsl), so that
// neither counts it twice: near, a city's light is its windows; far, as
// many points as before.
const BUILDINGS_NEAR = 8000.0;
fn buildings_near(distance: f32) -> f32 {
    return 1.0 - smoothstep(BUILDINGS_NEAR, 1.5 * BUILDINGS_NEAR, distance);
}

// Where low buildings fade into the ground, by the size of a pixel at
// their level of detail, m: landmark.wgsl, `vs`.
const LOW_GONE = vec2f(12.8, 25.6);
fn low_gone(pixel: f32) -> f32 {
    return smoothstep(LOW_GONE.x, LOW_GONE.y, pixel / frame.viewport.w);
}

// The same of the homes' light. The ground has it where the houses have
// faded (`low_gone`). It also has it where a pixel is more than HOMES_NEAR
// metres across, a choice: a house's wall is then one or two pixels high,
// and the pixels it covers change as the camera moves, and with them its
// light, by up to half from frame to frame. The ground's points keep
// theirs. But low over a town the houses hide the ground and its points.
// So the second is only where the sine of the camera's elevation, as seen
// from there, is more than HOMES_STEEP.
const HOMES_NEAR = vec2f(2.0, 4.0);
const HOMES_STEEP = vec2f(0.1, 0.2);
fn homes_near(distance: f32) -> f32 {
    let pixel = distance * sqrt(frame.viewport.z);
    let steep = smoothstep(HOMES_STEEP.x, HOMES_STEEP.y, (camera_radius() - ground_radius()) / max(distance, 1.0));
    let over = max(steep * smoothstep(HOMES_NEAR.x, HOMES_NEAR.y, pixel), low_gone(pixel));
    return min(buildings_near(distance), 1.0 - over);
}

// A lit window's white, 3,000 K (Kim et al.'s Planckian locus, as the
// street lights' is), linear sRGB of luminance 1.
const BUILDING_WARM = vec3f(1.7667, 0.8454, 0.2726);

// Mirrored in render/src/shadow.rs. The maps' size is the frame's: a
// texel's share of a map is each cascade's `texel.y`.
const CASCADES = 5u;

// The heightfield's levels: HEIGHTFIELD_SIZE heights square, this many
// metres apart. Mirrored in render/src/lib.rs.
const HEIGHTFIELD_SIZE = 256.0;
// The rows of the heightfield's table: its two levels, the glow field's
// 2 GLOW_FIELD_SIZE - 1 below them, and from APRON_ROW the four parts of
// each floodlit apron, each APRON_ALONG rows (`render::gpu`,
// `HEIGHTFIELD_TABLE_TEXELS`).
const APRON_ROW = 2.0 * HEIGHTFIELD_SIZE + 2.0 * f32(GLOW_FIELD_SIZE) - 1.0;
const APRON_ALONG = 512.0;
const HEIGHTFIELD_ROWS = APRON_ROW + 4.0 * f32(APRONS) * APRON_ALONG;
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

// How high a camera-relative point is above the ground under it, m, as
// the heightfield has the ground there (the sun-shadow table's third
// channel, `sun_shadow.wgsl`): what `terrain_shadow` asks of a thing
// that stands on the ground away from the camera, a landmark or a
// building, whose height above the ground under the camera is not its
// own where the ground rises or falls between them. Where the table has
// no ground, `terrain_shadow` takes the point to be in the sun.
fn above_ground(p: vec3f) -> f32 {
    let rel = p - frame.field_origin.xyz;
    let plane = vec2f(dot(rel, frame.field_east.xyz), dot(rel, frame.field_north.xyz));
    let near = sun_shadow_uv(plane, 0u);
    let far = sun_shadow_uv(plane, 1u);
    let g_near = textureSampleLevel(sun_shadow, lut_sampler, near.xy, 0.0).b;
    let g_far = textureSampleLevel(sun_shadow, lut_sampler, far.xy, 0.0).b;
    let fine = 1.0 - smoothstep(0.42, 0.48, near.z);
    let ground = mix(g_far, g_near, fine);
    // On the curved earth, as the table's points are (`sun_shadow.wgsl`).
    let height = dot(rel, frame.field_up.xyz) + dot(plane, plane) / (2.0 * frame.field_up.w) - frame.field_origin.w;
    return height - ground;
}

// How much of the sun the terrain leaves a point `above` metres above
// the ground under it: 1 in the sun, 0 in the shadow of a hill. Points
// outside the heightfield are taken to be in the sun.
// What a page has switched off to find where a GPU's time goes
// (`render::Tuning`, its bits in the frame's `tuning.x`).
const TUNED_ROADS_OFF = 0u;
const TUNED_ROADS_FAR = 1u;
// The far field nowhere (`Tuning::near_roads`).
const TUNED_ROADS_NEAR = 2u;
const TUNED_NO_SHADOWS = 3u;
const TUNED_NO_AERIAL = 4u;
const TUNED_WATER_FLAT = 5u;
const TUNED_WAVES_OFF = 6u;
const TUNED_PAVEMENT_FLAT = 7u;
const TUNED_PAVEMENT_NO_PAINT = 8u;
const TUNED_NO_MOTTLE = 9u;
const TUNED_NO_SPOT = 10u;
const TUNED_NO_HILL_SHADOW = 11u;
const TUNED_NO_AIRCRAFT_SHADOW = 12u;
const TUNED_NO_LANDMARK_SHADOW = 13u;
const TUNED_NO_CLOUD_SHADOW = 14u;
const TUNED_ROADS_MATT = 15u;
// The water split further: two bits for the mirror's samples (8, 4 or
// 2), and three for how many of the waves' bands are read (all if
// none). What else of it is left out is left out of its shader
// (`render::gpu::WATER_VARIANTS`).
const TUNED_MIRROR_SAMPLES = 16u;
const TUNED_WAVE_BANDS = 21u;
// At night, what it adds, part by part (`render::Tuning`).
const TUNED_NO_LAND_POINTS = 18u;
const TUNED_NO_POOLS = 19u;
const TUNED_NO_WINDOWS = 20u;
// The clouds' march with half its samples a ray (`render::Tuning`).
const TUNED_CLOUD_HALF_STEPS = 24u;
// The clouds' resolve without what it kept (`render::Tuning`).
const TUNED_NO_CLOUD_HISTORY = 25u;
// The clouds marched by brute force: the truth.
const TUNED_CLOUD_TRUTH = 27u;
// Every house with all its detail (`Tuning::houses_full`).
const TUNED_HOUSES_FULL = 28u;
// The roads' vehicles left out (`Tuning::no_traffic`).
const TUNED_NO_TRAFFIC = 26u;
// Sky where the ground would be (`Tuning::sky_all_round`).
const TUNED_SKY_ALL_ROUND = 30u;

// Whether this is the day's variant of a scene's shader (`DAY`,
// `render::gpu::DAY_DRAWS`): drawn only when the sky everywhere in
// view is so bright that no window is lit (`windows_on`) and no light on
// a photocell's switch is on (the street lights, the land's points, a
// landmark's lamps), whose terms are then left out, being nothing.
#if DAY
const DAY_ONLY = true;
#else
const DAY_ONLY = false;
#endif

// Whether this is the night's variant (`NIGHT`,
// `render::gpu::NIGHT_DRAWS`): drawn only when the sun is below the
// horizon of everything in view (`render::gpu::sunless`). The sunlight
// and its shadows are then left out, being nothing, and every light on a
// photocell's switch is on.
#if NIGHT
const NIGHT_ONLY = true;
#else
const NIGHT_ONLY = false;
#endif

fn tuned(bit: u32) -> bool {
    return (frame.tuning.x & (1u << bit)) != 0u;
}

// A field of `width` bits of the tuning from `bit`.
fn tuned_field(bit: u32, width: u32) -> u32 {
    return (frame.tuning.x >> bit) & ((1u << width) - 1u);
}

fn terrain_shadow(p: vec3f, above: f32) -> f32 {
    if NIGHT_ONLY || tuned(TUNED_NO_SHADOWS) || tuned(TUNED_NO_HILL_SHADOW) {
        return 1.0;
    }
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

// The same for a point `p` on something that stands on the ground, at
// its own height (`above_ground`): both from the same reads.
fn terrain_shadow_at(p: vec3f) -> f32 {
    if NIGHT_ONLY || tuned(TUNED_NO_SHADOWS) || tuned(TUNED_NO_HILL_SHADOW) {
        return 1.0;
    }
    let rel = p - frame.field_origin.xyz;
    let plane = vec2f(dot(rel, frame.field_east.xyz), dot(rel, frame.field_north.xyz));
    let near = sun_shadow_uv(plane, 0u);
    let far = sun_shadow_uv(plane, 1u);
    let in_near = textureSampleLevel(sun_shadow, lut_sampler, near.xy, 0.0).rgb;
    let in_far = textureSampleLevel(sun_shadow, lut_sampler, far.xy, 0.0).rgb;
    let fine = 1.0 - smoothstep(0.42, 0.48, near.z);
    let coarse = 1.0 - smoothstep(0.42, 0.48, far.z);
    let height = dot(rel, frame.field_up.xyz) + dot(plane, plane) / (2.0 * frame.field_up.w) - frame.field_origin.w;
    let above = height - mix(in_far.b, in_near.b, fine);
    let needed = mix(in_far.r, max(in_near.r, in_far.r), fine);
    return 1.0 - smoothstep(-2.0, 2.0, needed - above) * coarse;
}

// Sample the aircraft shadow map at four points for a soft edge.
// The map excludes rotor blades. Aircraft surfaces use `rotor_through`. The ground receives the rotor decal after the solid pass.
fn aircraft_shadow(p: vec3f) -> f32 {
    if NIGHT_ONLY || tuned(TUNED_NO_SHADOWS) || tuned(TUNED_NO_AIRCRAFT_SHADOW) {
        return 1.0;
    }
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

// The share of the sun the rotors' blades let reach a point, as they are
// over the exposure: drawn from the sun over the aircraft's shadow map's
// square, in the landmarks' cover past their cascades' layers
// (aircraft_shadow.wgsl, `ROTOR`); 1 for a point not beyond the rotors'
// plane from the sun, since the map holds no depth. The pass draws only
// the corner of that layer with the aircraft shadow map's texels
// (render/src/gpu.rs, `ROTOR_SHADOW_SIZE`): it softens the blades by one
// of them.
fn rotor_through(p: vec3f) -> f32 {
    if NIGHT_ONLY || tuned(TUNED_NO_SHADOWS) || tuned(TUNED_NO_AIRCRAFT_SHADOW) || dot(p, frame.rotor_plane.xyz) <= frame.rotor_plane.w {
        return 1.0;
    }
    let light = frame.light_view_proj * vec4f(p, 1.0);
    let uv = vec2f(light.x * 0.5 + 0.5, 0.5 - light.y * 0.5);
    if any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) {
        return 1.0;
    }
    let corner = vec2f(textureDimensions(aircraft_shadow_map)) / vec2f(textureDimensions(cascade_cover).xy);
    return textureSampleLevel(cascade_cover, lut_sampler, uv * corner, CASCADES, 0.0).r;
}

// The blades of rotor `n` at a radius, between the bands either side.
// The bands are read from the uniform buffer where they are: indexed in
// a copy of the rotor, they went through scratch memory, and the discs'
// pass took 1 ms on the Steam Deck in place of a few hundredths.
fn rotor_band(n: u32, r: f32) -> vec4f {
    let root = rotors.rotors[n].axis.w;
    let tip = rotors.rotors[n].first.w;
    let u = clamp((r - root) / (tip - root) * f32(ROTOR_BANDS) - 0.5, 0.0, f32(ROTOR_BANDS - 1u));
    let i = u32(u);
    return mix(rotors.rotors[n].bands[i], rotors.rotors[n].bands[min(i + 1u, ROTOR_BANDS - 1u)], u - f32(i));
}

// Of a comb of blades, each `width` wide every `spacing`, the first from
// 0: how much of the angle from 0 to `y` (0 or more) they cover,
// integrated once more from 0 to `y`. Its second difference over a step
// is the blades' cover averaged with a triangle of that half-width.
fn blades_twice(y: f32, width: f32, spacing: f32) -> f32 {
    let k = floor(y / spacing);
    let v = y - k * spacing;
    let whole = width * spacing * k * (k - 1.0) / 2.0 + k * (width * spacing - width * width / 2.0);
    let part = k * width * v + select(width * v - width * width / 2.0, v * v / 2.0, v < width);
    return whole + part;
}

// The share of a triangle of half-width `h` about 0, from -h to `s`.
fn triangle_below(s: f32, h: f32) -> f32 {
    let u = clamp(s / h, -1.0, 1.0);
    return select(1.0 - 0.5 * (1.0 - u) * (1.0 - u), 0.5 * (1.0 + u) * (1.0 + u), u < 0.0);
}

// How much of a point of rotor `n`'s plane its blades cover, as the eye
// takes in a frame: at `r` from the axis and `theta` from `first`, seen
// along a line that runs `across` the way the blades turn per unit along
// the axis, the point spreading over `blur` of angle itself (a pixel, or
// a shadow map's texel).
//
// A blade at a radius is a flat plate across the plane, as the bands
// give it: seen along the axis it covers `width`, and seen along the
// line its two edges, at different heights along the axis, part or
// close by `slope` times `across`; its middle shifts by its offset from
// the plane times `across`. A frame is exposed for its time, in which
// the blades turn through `rotor.second.w`, S, and the display then
// holds it for as long: what the eye takes in of it is the blades'
// place averaged over the two, a triangle of half-width S about where
// they were a frame ago (the one box convolved with the other). The
// average of N blades under it is the comb of their plates convolved
// with the triangle: in closed form, the second difference of the comb
// integrated twice (`blades_twice`), or, the triangle narrower than half
// a spacing, the triangle's share over the plates within its reach,
// which keeps its precision as the triangle shrinks to the point's own
// blur at rest. At rest it is the blade drawn sharp, its edge spread over
// the pixel; from about one spacing a frame up it is the disc, N width /
// 2 pi, its ripple under a few percent of that, which does not crawl.
fn rotor_cover(n: u32, r: f32, theta: f32, across: f32, blur: f32) -> f32 {
    let rotor = rotors.rotors[n];
    let band = rotor_band(n, r);
    let spacing = 6.2831853 / max(rotor.hub.w, 1.0);
    let width = min(band.x * abs(1.0 - band.z * across), spacing);
    let sweep = rotor.second.w;
    let h = max(sweep + blur, 1e-5);
    // From the first blade's middle as it was a frame ago, as seen.
    let x = theta - band.y + band.w * across / r + sweep;
    if h < 0.5 * spacing {
        let y = x - spacing * round(x / spacing);
        var cover = 0.0;
        for (var k = -1; k <= 1; k++) {
            let m = y - f32(k) * spacing;
            cover += triangle_below(m + 0.5 * width, h) - triangle_below(m - 0.5 * width, h);
        }
        return clamp(cover, 0.0, 1.0);
    }
    // The comb's own start, kept far enough from 0 that the triangle's
    // reach does not go below it.
    let c = x + 0.5 * width;
    let y = c - spacing * floor(c / spacing) + spacing * ceil(h / spacing);
    let second = blades_twice(y + h, width, spacing) - 2.0 * blades_twice(y, width, spacing) + blades_twice(y - h, width, spacing);
    return clamp(second / (h * h), 0.0, 1.0);
}

// How much the even disc that stays in the eye covers at a radius of rotor
// `n` (`Rotor::afterimage`): the same at every angle and in every frame.
fn rotor_afterimage(n: u32, r: f32, across: f32) -> f32 {
    let rotor = rotors.rotors[n];
    if rotor.afterimage.x <= 0.0 {
        return 0.0;
    }
    let band = rotor_band(n, r);
    let mean = min(band.x * abs(1.0 - band.z * across) * rotor.hub.w / 6.2831853, 1.0);
    return min(rotor.afterimage.x * mean, 0.5);
}

// How far in front of a point at `at` in cascade `n` anything can be, m, at
// most, that cascade `s` is searched for. `along` is the point's place along
// the first cascade's axes and `plane` the receiver's slope, from which
// `texels_ahead` measures (`landmark_shadow`).
fn cascade_front(n: u32, s: u32, at: vec2f, along: vec3f, plane: vec2f) -> f32 {
    let square = vec2u(clamp((at * 0.5 + 0.5) * f32(TOPS), vec2f(0.0), vec2f(f32(TOPS) - 1.0)));
    let i = (n * TOPS + square.y) * TOPS + square.x;
    let above = cascades.tops[i / 4u][i % 4u] - dot(along, cascades.up.xyz);
    let sin_e = dot(frame.sun_dir.xyz, frame.up.xyz);
    return select(above / sin_e + SLOPE_REACH * cascades.cascades[s].texel.x * (abs(plane.x) + abs(plane.y)), 1e9, sin_e < 1e-3);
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
    return landmark_shadow_of(p, normal, own, offset, true);
}

// The same, with the shadows' edges as soft as the sun makes them
// (`penumbra_lit`), or only as soft as the maps' own (`cascade_lit`), for
// what is too small in the picture to show an edge.
fn landmark_shadow_of(p: vec3f, normal: vec3f, own: f32, offset: f32, penumbra: bool) -> f32 {
    if NIGHT_ONLY || tuned(TUNED_NO_SHADOWS) || tuned(TUNED_NO_LANDMARK_SHADOW) {
        return 1.0;
    }
    let n_l = dot(normal, frame.sun_dir.xyz);
    // A surface in the maps itself is lit with this same normal: turned from
    // the sun, it takes no sunlight, whatever is in front of it. The others
    // light more than one surface by it, such as a shore and its water.
    if offset > 0.0 && n_l <= 0.0 {
        return 0.0;
    }
    let slope = sqrt(max(1.0 - n_l * n_l, 0.0));
    // Which cascade holds it, and where it is in it, the cascade chosen
    // first and its map read after, once or twice. The cascades share
    // their axes and scale them by their reach alone
    // (`render::shadow::cascades`), so the point's place in each is its
    // place along the first's axes, scaled by the first's texel over its
    // own, plus its own offset: one product a fragment, not one a
    // cascade tried.
    let along = (cascades.cascades[0].light * vec4f(p, 0.0)).xyz;
    let out = (cascades.cascades[0].light * vec4f(normal, 0.0)).xyz * (offset * slope);
    let finest = cascades.cascades[0].texel.x;
    var k = CASCADES;
    var at = vec3f(0.0);
    var edge = 0.0;
    // From the coarsest to the finest, every one tried and the finest
    // that holds it kept: no fragment leaves the loop before another,
    // which on the M1 cost more than the products: with a `break` the
    // lookup took 19 ms more of 256 at user-2, 27 of 487 at user-4.
    for (var m = 0u; m < CASCADES; m++) {
        let n = CASCADES - 1u - m;
        let texel = cascades.cascades[n].texel.x;
        let here = (along + out * texel) * (finest / texel) + cascades.cascades[n].light[3].xyz;
        let e = max(abs(here.x), abs(here.y));
        let holds = e < 1.0 - 2.0 * cascades.cascades[n].texel.y && here.z > 0.0 && here.z < 1.0;
        k = select(k, n, holds);
        at = select(at, here, holds);
        edge = select(edge, e, holds);
    }
    if k == CASCADES {
        return 1.0;
    }
    // The receiver's plane across the sunlight, for a surface that is
    // in the maps itself: its depth per metre along the maps' x and y.
    let n = (cascades.cascades[0].light * vec4f(normal, 0.0)).xyz;
    let plane = select(vec2f(0.0), clamp(vec2f(n.x, -n.y) / max(-2.0 * n.z, 0.2 * length(n.xy)), vec2f(-5.0), vec2f(5.0)), offset > 0.0);
    // Blended into the next over the outer part of the map, and out to
    // nothing past the last: the two in one loop, one lookup's code.
    let blend = smoothstep(0.8, 0.95, edge);
    var lit = 0.0;
    for (var j = 0u; j < 2u; j++) {
        let weight = select(1.0 - blend, blend, j == 1u);
        if weight <= 0.0 {
            continue;
        }
        var here = 1.0;
        if k + j < CASCADES {
            if penumbra {
                here = penumbra_lit(k + j, along, out, own, plane);
            } else {
                here = cascade_lit(k + j, cascade_place(k + j, along, out), own);
            }
        }
        lit += weight * here;
    }
    return lit;
}

// Where a point is in cascade `n`: `along` is its place along the first
// cascade's axes and `out` its normal offset there per texel
// (`landmark_shadow`).
fn cascade_place(n: u32, along: vec3f, out: vec3f) -> vec3f {
    let texel = cascades.cascades[n].texel.x;
    return (along + out * texel) * (cascades.cascades[0].texel.x / texel) + cascades.cascades[n].light[3].xyz;
}

// How much of the sun's disc a point sees past the landmarks, from
// cascade `k`, the finest that holds it. Seen from a point, a thing a
// distance d towards the sun hides the part of the disc that a disc of
// radius d tan(r) about the point's place in the map, r the sun's
// angular radius, covers of the thing's shadow (Fernando, "Percentage-
// Closer Soft Shadows", 2005). The things in front of the point are
// looked for in the map whose six texels square about it hold the
// widest penumbra that what is there can throw (`Cascade::texel`): their mean
// distance gives the disc, which is averaged over the finest map in
// which it is no more than 2.5 texels across its radius. Without
// anything far enough in front for a penumbra wider than a texel, the
// map's own soft edge (`cascade_lit`). `plane` is the receiver's slope
// in the maps, per metre (`landmark_shadow`).
fn penumbra_lit(k: u32, along: vec3f, out: vec3f, own: f32, plane: vec2f) -> f32 {
    let at = cascade_place(k, along, out);
    let tan_r = tan(frame.sun_dir.w);
    let s = u32(cascades.cascades[k].texel.z);
    // Only what is far enough in front to blur the edge by more than
    // half a texel of the map the point is in.
    let near = vec4f(0.5 * cascades.cascades[k].texel.x / tan_r);
    // And only where a caster is high enough to be that far in front: where
    // none is, the search would find nothing. Back at once, and not with an
    // empty result: that was a register more in every draw with shadows.
    if cascade_front(k, s, at.xy, along, plane) < near.x {
        return cascade_lit(k, at, own);
    }
    let searched = cascade_search(s, cascade_place(s, along, out), plane, near);
    let count = searched.x;
    let radius = searched.y / max(count, 1.0) * tan_r;
    var c = k;
    while c + 1u < CASCADES && radius > 2.5 * cascades.cascades[c].texel.x {
        c += 1u;
    }
    let r = radius / cascades.cascades[c].texel.x;
    // The map's own soft edge, where nothing is far enough in front, and
    // as the disc grows past a texel of the map the point is in.
    let alone = radius <= cascades.cascades[k].texel.x;
    let soft = select(0.0, 1.0 - smoothstep(1.0, 1.5, r), c == k);
    var old = 0.0;
    if alone || soft > 0.0 {
        old = cascade_lit(k, at, own);
    }
    if alone {
        return old;
    }
    // Into the next map as the disc grows past two texels, so that
    // nothing changes at once where it does: the two in one loop.
    let next = select(0.0, smoothstep(2.0, 2.5, r), c + 1u < CASCADES);
    var lit = 0.0;
    for (var j = 0u; j < 2u; j++) {
        let weight = select(1.0 - next, next, j == 1u);
        if weight <= 0.0 {
            continue;
        }
        let n = c + j;
        let place = cascade_place(n, along, out);
        lit += weight * disc_lit(n, place, plane, radius / cascades.cascades[n].texel.x) * cascade_through(n, place, own);
    }
    return mix(lit, old, soft);
}

// A gather's corner, texels from the corner below and left of the texel
// whose centre is nearest a point from below and left (`cascade_ahead`):
// nine gathers, the six texels square about the point. Then the x and
// the y of the centres of the four texels each reads from that corner,
// in the order it returns them.
const GATHER_CORNERS = array<vec2f, 9>(
    vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(3.0, -1.0),
    vec2f(-1.0, 1.0), vec2f(1.0, 1.0), vec2f(3.0, 1.0),
    vec2f(-1.0, 3.0), vec2f(1.0, 3.0), vec2f(3.0, 3.0),
);
const GATHER_X = array<vec4f, 9>(
    vec4f(-1.5, -0.5, -0.5, -1.5), vec4f(0.5, 1.5, 1.5, 0.5), vec4f(2.5, 3.5, 3.5, 2.5),
    vec4f(-1.5, -0.5, -0.5, -1.5), vec4f(0.5, 1.5, 1.5, 0.5), vec4f(2.5, 3.5, 3.5, 2.5),
    vec4f(-1.5, -0.5, -0.5, -1.5), vec4f(0.5, 1.5, 1.5, 0.5), vec4f(2.5, 3.5, 3.5, 2.5),
);
const GATHER_Y = array<vec4f, 9>(
    vec4f(-0.5, -0.5, -1.5, -1.5), vec4f(-0.5, -0.5, -1.5, -1.5), vec4f(-0.5, -0.5, -1.5, -1.5),
    vec4f(1.5, 1.5, 0.5, 0.5), vec4f(1.5, 1.5, 0.5, 0.5), vec4f(1.5, 1.5, 0.5, 0.5),
    vec4f(3.5, 3.5, 2.5, 2.5), vec4f(3.5, 3.5, 2.5, 2.5), vec4f(3.5, 3.5, 2.5, 2.5),
);

// The texels about a point in a cascade (`cascade_texels`), from which
// `texels_ahead` reads how far in front of the point their things are.
// Each distance is used where it is read and not kept: the 36 of the
// texels held through `penumbra_lit` held every fragment of a draw
// that takes the shadows to their registers (deck/flights/README.md,
// "Read the shader registers"). The disc reads them again.
struct Texels {
    // The corner below and left of the texel whose centre is nearest the
    // point from below and left, texels; and the same less the point.
    corner: vec2f,
    base: vec2f,
    // The point's depth in the map and a unit of the map's depth, m.
    z: f32,
    metres: f32,
    // The receiver's slope, m per texel, and whether it is level.
    slope: vec2f,
    level: bool,
}

// The texels about a point at `at` in cascade `n`: six square about it,
// whose centres reach at least two texels from the point each way.
// `plane` is the receiver's slope (`landmark_shadow`): where it is not
// level, its depth at each texel.
fn cascade_texels(n: u32, at: vec3f, plane: vec2f) -> Texels {
    let size = 1.0 / cascades.cascades[n].texel.y;
    let t = vec2f(at.x * 0.5 + 0.5, 0.5 - at.y * 0.5) * size;
    let m = floor(t - 0.5);
    let metres = cascades.cascades[n].texel.x * size;
    return Texels(m, m - t, at.z * metres, metres, plane * cascades.cascades[n].texel.x, all(plane == vec2f(0.0)));
}

// How far in front of the point what cascade `n` holds is in the four
// texels of gather `i` about it (`cascade_texels`), m: positive in front.
fn texels_ahead(texels: Texels, n: u32, i: u32) -> vec4f {
    let depth = textureGather(cascade_depth, depth_sampler, (texels.corner + GATHER_CORNERS[i]) * cascades.cascades[n].texel.y, n);
    var ahead = texels.z - depth * texels.metres;
    if !texels.level {
        ahead += texels.slope.x * (texels.base.x + GATHER_X[i]) + texels.slope.y * (texels.base.y + GATHER_Y[i]);
    }
    return ahead;
}

// The things in front of a point at `at` in cascade `n`, in the texels
// about it, that are at least `near` in front: how many, and the sum of
// how far, m.
fn cascade_search(n: u32, at: vec3f, plane: vec2f, near: vec4f) -> vec2f {
    let texels = cascade_texels(n, at, plane);
    var found = vec4f(0.0);
    var sum = vec4f(0.0);
    for (var i = 0u; i < 9u; i++) {
        let ahead = texels_ahead(texels, n, i);
        let counts = step(near, ahead);
        found += counts;
        sum = fma(ahead, counts, sum);
    }
    return vec2f(dot(found, vec4f(1.0)), dot(sum, vec4f(1.0)));
}

// How much of the sun's disc a point at `at` in cascade `n` sees, the
// disc `r` texels across its radius where the things in front are: the
// texels about it (`cascade_texels`), each weighed by how much of it the
// disc covers, with half a texel's soft edge.
fn disc_lit(n: u32, at: vec3f, plane: vec2f, r: f32) -> f32 {
    let texels = cascade_texels(n, at, plane);
    let radius = clamp(r, 0.5, 2.5) + 0.5;
    var lit = vec4f(0.0);
    var total = vec4f(0.0);
    for (var i = 0u; i < 9u; i++) {
        let x = texels.base.x + GATHER_X[i];
        let y = texels.base.y + GATHER_Y[i];
        let w = saturate(radius - sqrt(x * x + y * y));
        lit = fma(w, step(texels_ahead(texels, n, i), vec4f(0.0)), lit);
        total += w;
    }
    return dot(lit, vec4f(1.0)) / dot(total, vec4f(1.0));
}

// How much of the sun a point at `at` in cascade `k` sees: compared
// depths a texel apart, each between four texels, weighed 1, 2, 1 each
// way, times the share the faint parts let through. That weighs the
// texels of a square four wide, which four taps do as well as nine
// (Castano, "Shadow Mapping Summary, Part 1", 2013): along one way, with
// the point a fraction f past a texel's centre, the four weigh 1 - f,
// 2 - f, 1 + f and f, and a tap between two of them takes them both.
fn cascade_lit(k: u32, at: vec3f, own: f32) -> f32 {
    let texel = cascades.cascades[k].texel.y;
    let t = vec2f(at.x * 0.5 + 0.5, 0.5 - at.y * 0.5) / texel - 0.5;
    let f = fract(t);
    let centre = floor(t) + 0.5;
    let low = 3.0 - 2.0 * f;
    let high = 1.0 + 2.0 * f;
    let before = (centre - 1.0 + (2.0 - f) / low) * texel;
    let after = (centre + 1.0 + f / high) * texel;
    var lit = 0.0;
    for (var i = 0u; i < 4u; i++) {
        let second = vec2<bool>((i & 1u) == 1u, (i & 2u) == 2u);
        let weight = select(low, high, second);
        lit += weight.x * weight.y * textureSampleCompareLevel(cascade_depth, shadow_sampler, select(before, after, second), k, at.z);
    }
    return lit / 16.0 * cascade_through(k, at, own);
}

// The share of the sunlight the faint parts in front of a point at `at`
// in cascade `k` let through to it.
fn cascade_through(k: u32, at: vec3f, own: f32) -> f32 {
    let uv = vec2f(at.x * 0.5 + 0.5, 0.5 - at.y * 0.5);
    let through = textureSampleLevel(cascade_cover, lut_sampler, uv, k, 0.0).r;
    // What the point's own part lets through, if it is faint here: as
    // landmark_shadow.wgsl drew it, `coverage` in parts.wgsl.
    var mine = 1.0;
    let whole = cascades.cascades[k].texel.x;
    if own > 0.0 && 2.0 * own < whole {
        mine = 1.0 - smoothstep(GONE, 2.0 * GONE, 2.0 * own / whole) * 2.0 * own / whole;
    }
    return min(through / max(mine, 1e-3), 1.0);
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
    if NIGHT_ONLY || tuned(TUNED_NO_SHADOWS) || tuned(TUNED_NO_CLOUD_SHADOW) {
        return 1.0;
    }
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

// The illuminance where the camera is, lx, on a level surface facing
// up: the sun, the moon and the sky through the air and the clouds, not counting hills
// that shade the camera, and at night the land's lights from below, as
// they light a level surface facing down (an eye over a city is lit by
// them). What an incident-light meter held up in the open reads: the
// meter's (meter.wgsl), and the measure of how faint a light's glare is
// drawn to (lights.wgsl). It follows from the scene alone, not from the
// exposure.
fn camera_incident() -> f32 {
    let up = frame.up.xyz;
    let height = camera_radius() - ground_radius();
    let light = lighting(height, up);
    // The sun as far as the clouds let it through to the aircraft, where
    // the camera is (`clouds.aircraft`, 1 without clouds).
    let e = light.sun * clouds.aircraft.x * max(dot(up, frame.sun_dir.xyz), 0.0) + light.moon * max(dot(up, frame.moon_dir.xyz), 0.0)
        + light.sky;
    let below = city_glow(vec3f(0.0), max(height, 0.0)) * city_night()
        * dot(transmittance_to_top(0.0, 1.0) / max(transmittance_to_top(max(height, 0.0), 1.0), vec3f(1e-6)), vec3f(0.2126, 0.7152, 0.0722));
    return dot(e, vec3f(0.2126, 0.7152, 0.0722)) + below;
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
    var lights = vec3f(0.0);
    if !NIGHT_ONLY {
        lights = direct(f0, diffuse, a2, normal, to_eye, frame.sun_dir.xyz, light.sun * sunlit);
    }
    lights += direct(f0, diffuse, a2, normal, to_eye, frame.moon_dir.xyz, light.moon);

    // A fully rough surface mirrors its surroundings evenly blurred: the
    // luminance of a matt white surface facing the same way.
    let reflected = reflect(-to_eye, normal);
    let mirror = mix(surroundings(light, reflected, up), ambient(light, reflected, up) / PI, roughness);
    let indirect = diffuse / PI * ambient(light, normal, up) + mirror * mirrored(f0, roughness, n_v);
    return lights + indirect;
}

// The illuminance from the aircraft's landing and taxi lights on a
// surface at `position` facing `normal`, and the direction it comes
// from, as `direct` takes them, for each of the two. A beam is a
// Gaussian about its axis, half its peak at the angle in spot_axis.w.
struct Spot {
    dir: vec3f,
    illuminance: vec3f,
}

fn spot(n: u32, position: vec3f, normal: vec3f) -> Spot {
    let away = position - frame.spot_at[n].xyz;
    let d2 = max(dot(away, away), 0.01);
    let dir = -away * inverseSqrt(d2);
    let off = degrees(acos(clamp(dot(-dir, frame.spot_axis[n].xyz), -1.0, 1.0)));
    let half = max(frame.spot_axis[n].w, 0.1);
    let i = frame.spot_peak[n].rgb * exp(-0.693147 * (off / half) * (off / half));
    return Spot(dir, i / d2);
}

// One part of a floodlit apron's field at a place in it, 0 to 1 across
// and along, lx.
fn apron_part(n: u32, part: u32, at: vec2f) -> f32 {
    let c = clamp(at * vec2f(HEIGHTFIELD_SIZE, APRON_ALONG), vec2f(0.5), vec2f(HEIGHTFIELD_SIZE, APRON_ALONG) - 0.5);
    let row = APRON_ROW + f32(4u * n + part) * APRON_ALONG;
    return textureSampleLevel(heightfield, lut_sampler, vec2f(c.x / HEIGHTFIELD_SIZE, (row + c.y) / HEIGHTFIELD_ROWS), 0.0).r;
}

// The light an apron's floodlights give the ground at a point from the
// camera, lx, in their colour: nothing outside its field, where the
// field itself has faded to nothing. For where a photocell has the lamps
// on (`ROADWAY_SWITCH`).
fn flood_ground(position: vec3f) -> vec3f {
    return flood_ground_over(position, vec3f(0.0), vec3f(0.0));
}

// The same over a pixel, whose sides on the ground are `dx` and `dy`:
// where the longer is long against the pools below the masts, as on an
// apron far ahead, the mean of FLOOD_TAPS along it, so that the pools do
// not flicker as the pixel moves over them.
const FLOOD_FINE = 12.0;
const FLOOD_TAPS = 4u;
fn flood_ground_over(position: vec3f, dx: vec3f, dy: vec3f) -> vec3f {
    let long = select(dy, dx, dot(dx, dx) > dot(dy, dy));
    let taps = select(1u, FLOOD_TAPS, dot(long, long) > FLOOD_FINE * FLOOD_FINE);
    var sum = vec3f(0.0);
    for (var n = 0u; n < APRONS; n++) {
        let apron = frame.aprons[n];
        let rel = position - apron.corner.xyz;
        let at = vec2f(dot(rel, apron.across.xyz), dot(rel, apron.along.xyz));
        if apron.corner.w > 0.0 && all(at > vec2f(0.0)) && all(at < vec2f(1.0)) {
            let slide = vec2f(dot(long, apron.across.xyz), dot(long, apron.along.xyz));
            var level = 0.0;
            for (var k = 0u; k < taps; k++) {
                level += apron_part(n, 0u, at + slide * ((f32(k) + 0.5) / f32(taps) - 0.5));
            }
            sum += level / f32(taps) * apron.corner.w * vec3f(apron.across.w, apron.along.w, apron.up.w);
        }
    }
    return sum;
}

// How much of the ground's light an apron sends back up, from which the
// underside of what stands on it is lit: concrete's.
const APRON_ALBEDO = 0.3;

// The same for a surface of any slope that stands on an apron. The light
// is the ground's below it, so nothing hides it, and it goes out towards
// the height of the lamps, which send none above them.
fn flood_light(position: vec3f, normal: vec3f) -> vec3f {
    var sum = vec3f(0.0);
    for (var n = 0u; n < APRONS; n++) {
        let apron = frame.aprons[n];
        let rel = position - apron.corner.xyz;
        let at = vec2f(dot(rel, apron.across.xyz), dot(rel, apron.along.xyz));
        let height = dot(rel, apron.up.xyz);
        if apron.corner.w > 0.0 && all(at > vec2f(0.0)) && all(at < vec2f(1.0)) && height < 1.0 {
            let level = dot(normal, normalize(apron.up.xyz));
            let across = dot(normal, normalize(apron.across.xyz));
            let along = dot(normal, normalize(apron.along.xyz));
            let ground = apron_part(n, 0u, at);
            // From every side alike a wall gets a π-th of what comes level.
            let side = across * apron_part(n, 1u, at) + along * apron_part(n, 2u, at)
                + sqrt(max(1.0 - level * level, 0.0)) / PI * apron_part(n, 3u, at);
            // The heads are aimed at the apron: a wing is lit, a roof little.
            let down = ground * level * (1.0 - select(0.0, smoothstep(0.2, 0.5, height), level > 0.0));
            let light = max(down + side, 0.0) + ground * APRON_ALBEDO * 0.5 * (1.0 - level);
            sum += light * (1.0 - smoothstep(0.4, 1.0, height)) * apron.corner.w * vec3f(apron.across.w, apron.along.w, apron.up.w);
        }
    }
    return sum;
}

// What a surface sends to the eye from the aircraft's landing and taxi
// lights, cd/m², as `lit` adds the sun's.
fn spot_light(surface: Surface, normal: vec3f, to_eye: vec3f, position: vec3f) -> vec3f {
    return spot_light_of(surface, normal, to_eye, position, vec2f(frame.spot_at[0].w, frame.spot_at[1].w));
}

// The same for the ground, the terrain and the pavement: only the
// lights that can reach any of it this frame (`frame.spot_ground`).
fn spot_ground(surface: Surface, normal: vec3f, to_eye: vec3f, position: vec3f) -> vec3f {
    return spot_light_of(surface, normal, to_eye, position, vec2f(frame.spot_at[0].w, frame.spot_at[1].w) * frame.spot_ground.xy);
}

// `spot_light` with each light's intensity as `on` has it: 0 for one
// left out.
#if SPOT_ONCE
// Two surfaces at one place, the land and a road on it, each lit as
// `spot_ground` lights it, with each light's beam (`spot`) worked out
// once for both, not once for each: on a road pixel the terrain's
// fragment lit both (`render::Tuning::spot_once`). The same tests, the
// same sums, in the same order: the same light.
struct SpotTwice {
    a: vec3f,
    b: vec3f,
}

fn spot_ground_twice(a: Surface, b: Surface, normal: vec3f, to_eye: vec3f, position: vec3f) -> SpotTwice {
    let on = vec2f(frame.spot_at[0].w, frame.spot_at[1].w) * frame.spot_ground.xy;
    var out = SpotTwice(vec3f(0.0), vec3f(0.0));
    if on.x + on.y <= 0.0 || tuned(TUNED_NO_SPOT) {
        return out;
    }
    let roughness_a = clamp(a.roughness, 0.045, 1.0);
    let alpha_a = roughness_a * roughness_a;
    let response_a = 1.0 + 0.5 / (alpha_a * alpha_a * alpha_a);
    let roughness_b = clamp(b.roughness, 0.045, 1.0);
    let alpha_b = roughness_b * roughness_b;
    let response_b = 1.0 + 0.5 / (alpha_b * alpha_b * alpha_b);
    let away0 = position - frame.spot_at[0].xyz;
    let away1 = position - frame.spot_at[1].xyz;
    let near_a = vec2<bool>(on.x > 0.0 && dot(away0, away0) <= frame.spot_peak[0].w * response_a, on.y > 0.0 && dot(away1, away1) <= frame.spot_peak[1].w * response_a);
    let near_b = vec2<bool>(on.x > 0.0 && dot(away0, away0) <= frame.spot_peak[0].w * response_b, on.y > 0.0 && dot(away1, away1) <= frame.spot_peak[1].w * response_b);
    if !any(near_a) && !any(near_b) {
        return out;
    }
    let f0_a = mix(vec3f(a.f0), a.color, a.metallic);
    let diffuse_a = a.color * (1.0 - a.metallic);
    let a2_a = alpha_a * alpha_a;
    let f0_b = mix(vec3f(b.f0), b.color, b.metallic);
    let diffuse_b = b.color * (1.0 - b.metallic);
    let a2_b = alpha_b * alpha_b;
    for (var n = 0u; n < 2u; n++) {
        if !near_a[n] && !near_b[n] {
            continue;
        }
        let s = spot(n, position, normal);
        let peak = frame.spot_peak[n].rgb;
        let brightest = max(s.illuminance.r, max(s.illuminance.g, s.illuminance.b));
        let floor = max(peak.r, max(peak.g, peak.b));
        let lit_a = near_a[n] && !(brightest * (frame.spot_peak[n].w * response_a) < floor);
        let lit_b = near_b[n] && !(brightest * (frame.spot_peak[n].w * response_b) < floor);
        if !lit_a && !lit_b {
            continue;
        }
        // `direct` for each, what depends on the light's direction alone
        // worked out once.
        let half_way = normalize(s.dir + to_eye);
        let n_l = max(dot(normal, s.dir), 0.0);
        let n_v = max(dot(normal, to_eye), 1e-4);
        let n_h = max(dot(normal, half_way), 0.0);
        let v_h = max(dot(to_eye, half_way), 0.0);
        let schlick = pow(1.0 - v_h, 5.0);
        if lit_a {
            let d = n_h * n_h * (a2_a - 1.0) + 1.0;
            let distribution = a2_a / (PI * d * d);
            let visibility = 0.5
                / (n_l * sqrt(n_v * n_v * (1.0 - a2_a) + a2_a) + n_v * sqrt(n_l * n_l * (1.0 - a2_a) + a2_a) + 1e-5);
            let fresnel = f0_a + (1.0 - f0_a) * schlick;
            out.a += (diffuse_a / PI * (1.0 - fresnel) + distribution * visibility * fresnel) * s.illuminance * n_l;
        }
        if lit_b {
            let d = n_h * n_h * (a2_b - 1.0) + 1.0;
            let distribution = a2_b / (PI * d * d);
            let visibility = 0.5
                / (n_l * sqrt(n_v * n_v * (1.0 - a2_b) + a2_b) + n_v * sqrt(n_l * n_l * (1.0 - a2_b) + a2_b) + 1e-5);
            let fresnel = f0_b + (1.0 - f0_b) * schlick;
            out.b += (diffuse_b / PI * (1.0 - fresnel) + distribution * visibility * fresnel) * s.illuminance * n_l;
        }
    }
    return out;
}
#endif

fn spot_light_of(surface: Surface, normal: vec3f, to_eye: vec3f, position: vec3f, on: vec2f) -> vec3f {
    if on.x + on.y <= 0.0 || tuned(TUNED_NO_SPOT) {
        return vec3f(0.0);
    }
    // Past its reach a light adds nothing the picture shows to this
    // surface, even straight down its beam and in a highlight: a matt
    // one's (`render::spot_reach_squared`, in the w of its peak), times
    // the most this roughness sends back over a matt surface
    // (`render::spot_response`). By day, all but a few tens of metres of
    // rough ground; a mirror's is the whole view. Tested for both
    // first, before anything else is worked out.
    let roughness = clamp(surface.roughness, 0.045, 1.0);
    let alpha = roughness * roughness;
    let response = 1.0 + 0.5 / (alpha * alpha * alpha);
    let away0 = position - frame.spot_at[0].xyz;
    let away1 = position - frame.spot_at[1].xyz;
    let near = vec2<bool>(on.x > 0.0 && dot(away0, away0) <= frame.spot_peak[0].w * response, on.y > 0.0 && dot(away1, away1) <= frame.spot_peak[1].w * response);
    if !any(near) {
        return vec3f(0.0);
    }
    let f0 = mix(vec3f(surface.f0), surface.color, surface.metallic);
    let diffuse = surface.color * (1.0 - surface.metallic);
    let a2 = alpha * alpha;
    var out = vec3f(0.0);
    for (var n = 0u; n < 2u; n++) {
        if !near[n] {
            continue;
        }
        let reach2 = frame.spot_peak[n].w * response;
        // Nor off its beam where that leaves it under the same floor,
        // the peak over the reach squared.
        let s = spot(n, position, normal);
        let peak = frame.spot_peak[n].rgb;
        if max(s.illuminance.r, max(s.illuminance.g, s.illuminance.b)) * reach2 < max(peak.r, max(peak.g, peak.b)) {
            continue;
        }
        out += direct(f0, diffuse, a2, normal, to_eye, s.dir, s.illuminance);
    }
    return out;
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

// What a fragment of a surface writes: its colour, and in a second
// target its distance in front of the camera for the clouds
// (cloud_march.wgsl), log2 of `distance`, m, which is how far it is
// along the camera's axis; and the luminance it shows of the world,
// exposed, for the meter (meter.wgsl), which the lights drawn as points
// do not write and the aircraft's own lights' share is left out of. Depth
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

// The most that exposed light is kept as in 16-bit floats, which end at
// 65,504. After a jump of the clock from night to day, the first frames have
// the night's exposure, and light beyond this would stay in what is kept.
const HELD_MOST = 60000.0;

// The second target: log2 of the distance; `metered` luminance
// exposed, held to what 16-bit floats hold; the share of that which the
// eye adapts to where it looks and the night's cap on the brightest
// leaves out, the aircraft's own lights' `own` (and the lights' veils,
// `fs_out_light`); and 1, above which the lights drawn as points add
// their cores.
fn distance_out(distance: f32, metered: vec3f, own: vec3f) -> vec4f {
    return vec4f(log2(max(distance, 1e-3)), metered_out(metered), metered_out(own), 1.0);
}

fn metered_out(luminance: vec3f) -> f32 {
    return min(dot(max(luminance, vec3f(0.0)) * frame.exposure.x, vec3f(0.2126, 0.7152, 0.0722)), HELD_MOST);
}

fn fs_out(luminance: vec3f, distance: f32) -> FsOut {
    return FsOut(exposed(luminance), distance_out(distance, luminance, vec3f(0.0)));
}

// The same for a surface whose `luminance` has `own` of the aircraft's
// own landing and taxi lights in it (`spot_light`), and `unmeant` of
// the land's points less their mean (terrain.wgsl). The meter is given
// the land at its mean, as a meter's cell sees it, not where its sparse
// points happen to fall on its grid; and the own lights' share apart:
// the eye adapts to the runway they light, but the pool, grazing the
// runway, would otherwise set the night's cap on the brightest by how
// the aircraft sits on its gear (meter.wgsl).
fn fs_out_own(luminance: vec3f, own: vec3f, unmeant: vec3f, distance: f32) -> FsOut {
    return FsOut(exposed(luminance), distance_out(distance, luminance - unmeant, own));
}

// The depth of what is behind everything else.
const BEHIND = 0.0;

// What a fragment at infinity writes: the sky and the stars.
fn fs_out_behind(luminance: vec3f) -> FsOut {
    return FsOut(exposed(luminance), vec4f(FARTHEST_LOG2, metered_out(luminance), 0.0, 1.0));
}

// What a light drawn as a point writes: its luminance, which the
// pipeline adds to what is there (`render::gpu`, `SCREEN`); and, to the
// light the meter reads, which the pipeline adds there (the distance it
// leaves alone), its `mean` over its flashes, core and veil, and apart
// its `veil` alone. The eye adapts to the veil where it looks, the
// aircraft's own lights' too (meter.wgsl); at the mean, so that a flash
// sets the exposure by how much it shows and how often, not by where in
// its flash the frame fell. Not its core, a few pixels wide, which the
// meter's sparse points would count as if it filled the field around
// them; nor, for the night's cap on the brightest, its glare, which
// falls off so steeply that the few points of the meter's grid in it
// would set the cap by where, to the pixel, the light is.
fn fs_out_light(luminance: vec3f, mean: f32, veil: f32) -> FsOut {
    let all = metered_out(vec3f(mean));
    let apart = metered_out(vec3f(veil));
    // The core in alpha, above the 1 every surface writes there.
    return FsOut(exposed(luminance), vec4f(0.0, all, apart, max(all - apart, 0.0)));
}

// The same for a colour already in the target's form, `compressed`.
fn fs_out_behind_stored(stored: vec3f) -> FsOut {
#if COUNT
    return FsOut(counted(), vec4f(FARTHEST_LOG2, 0.0, 0.0, 1.0));
#else
    let m = min(max(max(stored.r, stored.g), stored.b), 1.0 - 1.0 / 1024.0);
    return FsOut(vec4f(stored, 1.0), vec4f(FARTHEST_LOG2, metered_out(stored / (1.0 - m) / frame.exposure.x), 0.0, 1.0));
#endif
}

// How many of the windows that are lit at night are lit, 0 to 1, where
// the sky sheds `sky` lx on level ground. People light a room by what
// daylight it has left, not by the street lights' photocells: half have
// done so at some 70 lx on the desk and nearly all at 10 (Hunt 1980,
// "Predicting artificial lighting use", Lighting Research and
// Technology 12(1), 7-14). A living room has 1.5% of the light outdoors
// (BS 8206-2:2008), so by 670 lx outdoors nearly all would be lit. Only
// about then does a lit window begin to show beside its wall: from there
// until twilight is over the windows come on one after another, a
// choice. The first of them: `render::WINDOWS_FIRST`.
const WINDOWS_FIRST = 500.0;
const WINDOWS_ALL = 16.0;
fn windows_on(sky: f32) -> f32 {
    // The night's shaders draw where the sky sheds less than that.
    if NIGHT_ONLY {
        return 1.0;
    }
    return 1.0 - smoothstep(log2(WINDOWS_ALL), log2(WINDOWS_FIRST), log2(max(sky, 1e-3)));
}

// The share of the evening's lit windows of homes that stay lit
// overnight, a choice. The land's light is scaled to what VIIRS sees
// (`paver::land`), which passes at about 01:30 local time: so it is the
// homes' light at this share, and the evening's is that over it.
const OVERNIGHT = 0.18;

// Relative household occupancy through the local night: by the sun's
// clock at the camera, 0 midway between sunset and sunrise, so that
// homes keep their hours wherever they are. The hours are a choice.
fn residential_occupancy() -> f32 {
    let hour = frame.exposure.z;
    let sleeping = smoothstep(22.0, 26.0, select(hour, hour + 24.0, hour < 12.0));
    let waking = smoothstep(4.5, 8.0, hour);
    return mix(1.0, OVERNIGHT, sleeping * (1.0 - waking));
}
