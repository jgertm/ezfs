//! Draws the world with wgpu. Knows nothing about the simulation; the
//! caller describes each frame with a `View`.
//!
//! A frame is a short list of passes (`gpu::PASSES`). The scene is drawn
//! in linear light and physical units into a floating-point target, and a
//! last pass applies the tone curve and writes the surface. See
//! `shaders/common.wgsl` for the units and `shaders/tonemap.wgsl` for the
//! curve.
//!
//! Positions and directions are in earth-centred (ECEF) axes. Positions
//! are absolute and in f64; everything sent to the GPU is relative to the
//! camera. The aircraft is a `model::Model`, in its own frame: x right, y
//! up, z back, from an origin the model chooses.

pub mod ui;
pub mod clouds;
pub mod combat;
pub mod glare;
pub mod bridges;
mod aside;
mod cull;
mod thin;
mod scopes;
mod gpu;
pub mod landmark;
pub mod memory;
pub mod metering;
pub mod pavement;
pub mod scale;
pub mod shader;
pub mod shadow;
pub mod sky_view;
mod slots;
pub mod terrain;
mod terrain_order;
mod buildings_order;
pub mod water;
pub mod waves;

use std::collections::HashMap;

use glam::{DVec2, DVec3, Mat3, Mat4, Quat, Vec3};

pub use thin::FAR_CROWN;
pub use gpu::ACQUIRE;
pub use gpu::{DAY_ELEVATION, Daylight, Failure, FailureKind, FrameTime, Late, NO_WEBGPU, NativeTarget, OFFSCREEN_FORMAT, PaintShown, PreparedLandmark, PreparedTile, Renderer, SHAPE_ERROR, SceneSamples, Tuning, account, scaled, tile_bytes, webgpu};
#[cfg(feature = "naga")]
pub use gpu::{Variant, prepare, prepare_variant, variants};

/// The WGSL files, `shaders/<name>.wgsl`. `common` and `atmosphere` are
/// prepended to every shader but `tonemap`, which stands alone, and
/// `lut` to those that fill a table. `noise` is the `noise` crate in
/// WGSL, for the draws that list it. All of them go through
/// `shader::preprocess`.
pub const SHADERS: [&str; 40] = [
    "common",
    "clouds",
    "cloud_weather",
    "cloud_march",
    "cloud_resolve",
    "composite",
    "atmosphere",
    "lut",
    "noise",
    "transmittance",
    "multiple_scattering",
    "irradiance",
    "waves",
    "water",
    "water_sky",
    "water_pass",
    "hybrid",
    "water_reflectance",
    "sky_view",
    "aerial_perspective",
    "sun_shadow",
    "aircraft_shadow",
    "rotor_decal",
    "world",
    "traffic",
    "roads",
    "terrain",
    "pavement",
    "aircraft",
    "targets",
    "effects",
    "materials",
    "parts",
    "landmark",
    "landmark_shadow",
    "lights",
    "glare",
    "stars",
    "meter",
    "tonemap",
];

/// WGSL sources by name: each of `SHADERS`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shaders {
    sources: HashMap<String, String>,
    /// What the build prepared of them, for a page built without naga:
    /// `shader::Prepared`.
    prepared: shader::Prepared,
}

impl Shaders {
    /// Gives the shaders what the build prepared of them.
    pub fn prepare(&mut self, prepared: shader::Prepared) {
        self.prepared = prepared;
    }

    /// What the build prepared of a draw's shader.
    pub fn prepared(&self, draw: &str, counted: bool) -> Result<&shader::PreparedShader, String> {
        self.prepared.get(draw, counted).ok_or_else(|| format!("{draw}: the build prepared nothing of this shader"))
    }

    pub fn insert(&mut self, name: &str, source: String) {
        self.sources.insert(name.to_string(), source);
    }

    pub fn get(&self, name: &str) -> Result<&str, String> {
        self.sources.get(name).map(String::as_str).ok_or_else(|| format!("no shader {name}"))
    }
}

/// How many wavelengths the atmosphere's light is carried at.
pub const SPECTRUM: usize = 16;

/// What the atmosphere is made of, as `sky::atmosphere::Medium` works
/// it out for the weather: coefficients per metre at a density of 1, at
/// each of `SPECTRUM` wavelengths.
#[derive(Clone, Debug, PartialEq)]
pub struct Atmosphere {
    pub rayleigh_scattering: [f32; SPECTRUM],
    pub mie_scattering: [f32; SPECTRUM],
    pub mie_extinction: [f32; SPECTRUM],
    pub mie_g: f32,
    pub ozone_absorption: [f32; SPECTRUM],
    /// What light at each wavelength contributes to each channel of
    /// linear sRGB, per unit of the sun's light outside the atmosphere
    /// there, over the sun's own illuminance in that channel: each row
    /// adds up to 1.
    pub to_rgb: [[f32; SPECTRUM]; 3],
    /// The top, m above sea level.
    pub top: f32,
    /// The reflectance of the ground, for light it sends back up into
    /// the air and onto things above it.
    pub ground_albedo: f32,
    /// Densities of air, aerosol and ozone at heights evenly from sea
    /// level to `top`: `ATMOSPHERE_SAMPLES` of them.
    pub density: Vec<Vec3>,
}

/// How many heights `Atmosphere::density` has.
pub const ATMOSPHERE_SAMPLES: usize = 64;

/// A star: its direction in the mean equator and equinox of J2000.0 and
/// its illuminance outside the atmosphere, lx.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Star {
    pub direction: Vec3,
    pub illuminance: Vec3,
}

/// A light drawn as a point (shaders/lights.wgsl): where it is from the
/// camera, m, how large what shines is, and what it sends towards the
/// camera, cd, as linear sRGB, in each mode its control may put it in,
/// with the illuminance, lx, at which the control goes from day to
/// twilight and from twilight to night. The `lights` crate works these
/// out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    pub offset: Vec3,
    pub radius: f32,
    /// The share of its light that counts for its glare in each mode,
    /// day, twilight and night: a flash is drawn brighter than the light
    /// that scatters in the eye.
    pub glare: [f32; 3],
    /// What it sends on average over its flashes, cd, in each mode: what
    /// the meter counts of it (`fs_out_light`).
    pub mean: [f32; 3],
    pub day: Vec3,
    pub twilight: Vec3,
    pub night: Vec3,
    pub switch: [f32; 2],
}

/// A light that lights what it shines on: the aircraft's landing and
/// taxi lights (`spot_light` in common.wgsl). At most two are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Where it is from the camera, m, and its axis, a unit vector.
    pub offset: Vec3,
    pub axis: Vec3,
    /// Its intensity along its axis, cd, as linear sRGB, and the angle
    /// off its axis at which it falls to half, degrees.
    pub peak: Vec3,
    pub half: f32,
    /// Whether it can light any of the ground drawn this frame, its
    /// smoothest surface included (`GROUND_ROUGHNESS`): the terrain and
    /// the pavement shade it only where it can (`spot_ground`,
    /// common.wgsl). By day its reach is a few tens of metres, and from
    /// a few hundred metres up no ground is within it.
    pub ground: bool,
}

/// The least roughness of anything the terrain and the pavement shade
/// with an aircraft's lights: a road's asphalt (materials.wgsl,
/// `MATERIAL_ROAD`); concrete, gravel, ballast and the land are rougher.
pub const GROUND_ROUGHNESS: f32 = 0.85;

/// The luminance weights of linear sRGB (IEC 61966-2-1).
pub const LUMINANCE: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

/// The glow field (`Renderer::set_glow_field`): how many cells square
/// its finest level is, and how wide a cell, m. 128 km across: the
/// light of a city beyond is left out of the sky's glow.
pub const GLOW_FIELD_SIZE: usize = 128;
pub const GLOW_FIELD_CELL: f64 = 1000.0;

/// How many heights square each level of a `Heightfield` is.
pub const HEIGHTFIELD_SIZE: usize = 256;

/// The distance between heights in each level, m: a fine level around
/// the camera, 15 km across, and a coarse one 123 km across. Mirrored in
/// shaders/common.wgsl.
pub const HEIGHTFIELD_SPACING: [f64; 2] = [60.0, 480.0];

/// The terrain around the camera as heights on a grid, which its shadows
/// are worked out from (shaders/sun_shadow.wgsl).
///
/// Each level is `HEIGHTFIELD_SIZE` by `HEIGHTFIELD_SIZE` heights above
/// the ellipsoid, m, on a plane tangent to the ellipsoid at `origin`,
/// centred there and laid out along `east` and `north`; the earth curves
/// away from the plane by the square of the distance over twice
/// `radius`. `heights` holds level 0 then level 1, each row by row from
/// the south, each row from the west.
#[derive(Clone, Debug, PartialEq)]
pub struct Heightfield {
    pub origin: DVec3,
    pub east: DVec3,
    pub north: DVec3,
    pub up: DVec3,
    pub radius: f64,
    pub heights: Vec<f32>,
    /// How far the wind has blown over water to reach each point of the
    /// coarse level, m: `HEIGHTFIELD_SIZE` squared, in the same order.
    /// What the waves' age is worked out from (render/src/waves.rs).
    pub fetch: Vec<f32>,
    /// Where the marine layer reaches over the coarse level, in the same
    /// order: `Renderer::set_marine`. Empty where there is none.
    pub marine: Vec<[f32; 3]>,
}

impl Heightfield {
    /// Where on the ellipsoid, near enough, the height at column `i`
    /// and row `j` of `level` is: ECEF, m.
    pub fn position(origin: DVec3, east: DVec3, north: DVec3, up: DVec3, radius: f64, level: usize, i: usize, j: usize) -> DVec3 {
        let spacing = HEIGHTFIELD_SPACING[level];
        let half = HEIGHTFIELD_SIZE as f64 / 2.0;
        let x = (i as f64 + 0.5 - half) * spacing;
        let y = (j as f64 + 0.5 - half) * spacing;
        origin + east * x + north * y - up * ((x * x + y * y) / (2.0 * radius))
    }
}

/// The sun or the moon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Unit vector towards its centre, ECEF.
    pub direction: Vec3,
    /// Its angular radius, rad.
    pub radius: f32,
    /// Its illuminance outside the atmosphere on a surface square to it,
    /// lx, as linear sRGB.
    pub illuminance: Vec3,
}

/// A terrain tile's mesh: `terrain::VERTICES` vertices in the order
/// `terrain` describes, relative to `origin`.
pub struct TileMesh {
    pub origin: DVec3,
    pub vertices: Vec<terrain::TerrainVertex>,
}

/// A terrain tile to draw this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileDraw {
    /// The key the tile's mesh was uploaded under.
    pub key: u64,
    /// How to draw each quadrant: south-west, south-east, north-west,
    /// north-east. One of `terrain::STRIDES`, or 0 to leave it out.
    pub strides: [usize; 4],
    /// The roads drawn on it; none where there are none.
    pub roads: Option<RoadsDraw>,
    /// The colour of its land: its own tile of the land's, or one of a
    /// tile above it; none until one has come.
    pub land: Option<LandDraw>,
}

/// A tile of the land's colour to draw a terrain tile with
/// (`Renderer::upload_land`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandDraw {
    /// The key it was uploaded under.
    pub key: u64,
    /// Where a point of the terrain tile is in the land's tile, both
    /// counted 0 to 256 east and north: the scale, then the offset east
    /// and north.
    pub place: [f32; 3],
}

/// A tile of roads to draw on a terrain tile: its own, or one of a
/// tile above it while its own is on its way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadsDraw {
    /// The key the table was uploaded under: `Renderer::upload_roads`.
    pub key: u64,
    /// Where a point of the terrain tile is in the roads' tile, both
    /// counted 0 to 256 east and north: scale east and north, then
    /// offset east and north.
    pub place: [f32; 4],
    /// The length of a unit of the roads' tile, m: east at its
    /// southern edge, east at its northern edge, and north.
    pub metres: [f32; 3],
}

/// What a style of road is painted with, as roads.wgsl reads it:
/// `road::rules::Paint`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoadStyle {
    /// Half a line's width, a broken line's stripe and cycle, and from
    /// the middle of a double line to the middle of each of its two, m.
    pub line: [f32; 4],
    /// Whether there is a centre line, edge lines, lane lines, and
    /// whether the lines are rails: 0 or 1 each.
    pub kind: [f32; 4],
}

/// The most styles of road: `RoadStyles` in roads.wgsl.
pub const ROAD_STYLES: usize = 8;

/// Everything that changes from frame to frame.
#[derive(Clone, Debug)]
pub struct View {
    pub camera_pos: DVec3,
    pub camera_rot: Quat,
    /// Vertical field of view, rad.
    pub fov_y: f32,
    /// Where the origin of the aircraft's model is, and how its axes lie.
    pub aircraft_pos: DVec3,
    pub aircraft_rot: Quat,
    /// Where each node of the model is: its own axes to the model's, as
    /// `model::pose` gives them.
    pub aircraft_nodes: Vec<Mat4>,
    /// How far each node of the model turns about its own axis in the
    /// frame's exposure, which ends at the pose of `aircraft_nodes`, rad
    /// (none past the end of the list): a rotor's blades are drawn as
    /// their average over it (`model::rotors`). The exposure is the
    /// display's frame time, or a still's shutter.
    pub aircraft_sweep: Vec<f32>,
    /// Whether the aircraft is drawn at all. If not it casts no shadow
    /// either: the picture is of the world without it.
    pub aircraft_drawn: bool,
    pub sun: Light,
    pub moon: Light,
    /// The luminance of the moon's disc per unit of the Lommel-Seeliger
    /// law, cd/m² per lx of `moon.illuminance`: the law integrated over
    /// the disc gives the moon's illuminance.
    pub moon_disc: f32,
    /// The night sky's own luminance from beyond the air, cd/m².
    pub night: Vec3,
    /// The wind over the water, m/s, the way it blows: north and east
    /// parts, the same everywhere in each place's own axes, as
    /// `sim::atmosphere::Weather` has it.
    pub wind: glam::DVec2,
    /// The time, UTC, s since 1970 as POSIX counts them: what the waves
    /// move by.
    pub utc: f64,
    /// From the mean equator and equinox of J2000.0, which the stars are
    /// given in, to ECEF.
    pub celestial: Mat3,
    /// The camera's exposure setting as an exposure value at ISO 100: see
    /// `exposure`.
    pub ev100: f32,
    pub ground: Ground,
    /// The terrain tiles to draw.
    pub terrain: Vec<TileDraw>,
    /// The landmarks to draw: the keys their meshes were uploaded under.
    pub landmarks: Vec<u64>,
    /// The landmarks whose shadows are cast, in sight or not: those that
    /// can shade a cascade (`shadow`), every level of them in `cascaded`.
    pub casters: Vec<u64>,
    /// For each cascade of the shadow maps, the landmarks that cast into
    /// it, each at the level the cascade's texel asks for (or the one
    /// nearest it that has arrived): no finer than in sight, and coarser
    /// where a texel is wider than a pixel at it (app/src/landmarks.rs).
    pub cascaded: [Vec<u64>; shadow::CASCADES],
    /// The tiles of bridges to draw: the keys they were uploaded under
    /// (`bridges`).
    pub bridges: Vec<u64>,
    /// The chunks of airports' pavement to draw (`pavement`).
    pub pavement: Vec<pavement::Draw>,
    /// The tiles of bridges out of sight that can shade one of the
    /// cascades.
    pub bridge_casters: Vec<u64>,
    /// For each cascade of the shadow maps, the tiles of `bridges` and
    /// `bridge_casters` that cast into it: a tile of buildings at the
    /// level the cascade's texel asks for, where it has arrived
    /// (app/src/buildings.rs).
    pub bridge_cascaded: [Vec<u64>; shadow::CASCADES],
    /// The clouds as the camera sees them now, none for none.
    pub clouds: Option<::clouds::field::Setup>,
    /// How much of the sun's light the clouds let through to the
    /// aircraft: 1 without clouds.
    pub aircraft_cloud_light: f32,
    /// The lights drawn as points.
    pub lamps: Vec<Lamp>,
    /// The lights that light what they shine on.
    pub spots: Vec<Spot>,
    /// The white of a city's light, linear sRGB of luminance 1: what the
    /// glow field holds lumens of (`Renderer::set_glow_field`).
    pub city_light: Vec3,
    /// Whether the picture is still and complete: nothing moves, and
    /// the clouds' turns may be marched back to back, several a frame,
    /// to settle sooner (`Renderer::render`).
    pub clouds_back_to_back: bool,
    /// Whether the picture is a still (`still`): its clouds settle to
    /// eight of each pixel's own rays, marched back to back; a page
    /// flown, or timed, to two, in frames of its own
    /// (`Renderer::clouds_settled`).
    pub clouds_still: bool,
    /// What Air Combat adds; none in free flight, where nothing of it is
    /// made.
    pub fight: Option<combat::Fight>,
}

/// The earth around the camera, as a sphere fitted to it there, and the
/// patterns drawn on the ground.
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    /// Which way is up at the camera.
    pub up: Vec3,
    /// Camera height above the ground, m.
    pub height: f64,
    /// Camera height above sea level, m.
    pub altitude: f64,
    /// Radius of the sphere, m.
    pub radius: f64,
    /// Fixed, level axes that ground patterns are laid out along, and the
    /// camera's position along them (east, north) from their origin, m.
    pub east: Vec3,
    pub north: Vec3,
    pub camera: DVec2,
}

/// What scene luminance, cd/m², is multiplied by to give the value the
/// tone curve takes, for a camera set to the exposure value `ev100`.
///
/// This is the saturation-based speed of ISO 12232: a sensor at ISO 100
/// saturates at the luminance 1.2 * 2^EV100, which therefore maps to 1.
/// The 1.2 is 78 / (S q) with S = 100 and q = 0.65 for a typical lens.
/// Derived in Lagarde and de Rousiers, "Moving Frostbite to Physically
/// Based Rendering", SIGGRAPH 2014 course notes, in the section on the
/// physically based camera.
pub fn exposure(ev100: f32) -> f32 {
    1.0 / (1.2 * ev100.exp2())
}

/// The least illuminance at the eye at which a light is seen, lx, against
/// a background of `b` cd/m²: ICAO Doc 9328, paragraph 6.6.6, equation
/// (6), no less than 8 × 10⁻⁷ lx. The lights shader's `seen_threshold`
/// (shaders/lights.wgsl), which says more.
pub fn seen_threshold(b: f32) -> f32 {
    let l = b.max(1e-30).log10().clamp(-4.0, 5.0);
    10f32.powf(0.57 * l + 0.05 * l * l - 6.66).max(8e-7)
}

/// The background luminance the eye is adapted to at `exposure`, cd/m²:
/// a reflected-light meter's, calibration 12.5, at the exposure's EV100.
pub fn adapted(exposure: f32) -> f32 {
    0.125 / (1.2 * exposure)
}

/// How much of the picture's white, exposed, an aircraft's light may add
/// to a surface and still be left out: half a step of an 8-bit display.
pub const SPOT_UNSEEN: f32 = 1.0 / 512.0;

/// How far an aircraft's light of `peak` intensity, cd, can add anything
/// the picture shows to a matt white surface, squared, m², at the
/// exposure `exposure`: beyond it, even straight down its beam, it adds
/// less than `SPOT_UNSEEN` of white. A matt surface of reflectance up to 1
/// lit with E lux has a luminance of at most E / π, and E is at most the
/// peak over the distance squared: so the distance where peak / (π d²),
/// exposed, is `SPOT_UNSEEN`. By day, a few tens of metres; at night,
/// kilometres. Any other surface's reach is this times
/// `spot_response`'s bound for its roughness, over a matt one's.
pub fn spot_reach_squared(peak: Vec3, exposure: f32) -> f32 {
    peak.max_element() * exposure / (std::f32::consts::PI * SPOT_UNSEEN)
}

/// The most a surface of `roughness` sends towards any eye per lux of a
/// light, from any direction, cd/m² per lx, times π: what bounds a gloss
/// highlight of an aircraft's light, over a matt surface's 1. The surface
/// is `direct` in render/shaders/common.wgsl, Lambert plus GGX with the
/// height-correlated Smith term and Schlick's Fresnel (Lagarde and de
/// Rousiers, 2014), whatever its colour, metalness and reflectance at
/// normal incidence: its diffuse part is at most 1 / π; with α the
/// square of the roughness, its distribution at most 1 / (π α²), its
/// visibility times the cosine of the light at most 1 / (2α), its Fresnel
/// term at most 1. So 1 + 1 / (2α³). With the roughness held to at least
/// 0.045 as `spot_light` holds it, a mirror's is 6 × 10⁷: its reach is
/// thousands of times a matt surface's, and is all of the view.
pub fn spot_response(roughness: f32) -> f32 {
    let alpha = roughness.clamp(0.045, 1.0).powi(2);
    1.0 + 0.5 / (alpha * alpha * alpha)
}

/// What the light meter reads: see shaders/meter.wgsl.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metered {
    /// The picture's log-average luminance, log2 of cd/m².
    pub picture: f64,
    /// The illuminance where the camera is, log2 of lx.
    pub incident: f64,
    /// The log-average luminance of the brightest 2% of the meter's
    /// points, log2 of cd/m²: what the exposure keeps off white at
    /// night.
    pub highlight: f64,
    /// The luminance the lights add where the eye looks, the middle of
    /// the picture over the fovea's 2 degrees: the veils of the lights
    /// drawn as points at their mean over their flashes, and the ground
    /// the aircraft's own landing and taxi lights light, log2 of cd/m².
    pub lights: f64,
    /// The exposure the metered frame was drawn with, EV at ISO 100.
    /// A reading comes back frames after the frame it is of, and the
    /// frame drawn when one arrives is drawn before the exposure follows
    /// it, so this need not be the exposure of the moment. The meter's
    /// picture is read from exposed light (meter.wgsl), which holds less
    /// the further the exposure is from right, so a reading speaks only
    /// for its own exposure.
    pub ev100: f32,
    /// The sun's elevation over the horizontal at the camera in the
    /// metered frame, degrees.
    pub sun: f64,
    /// The number of the metered frame: `Renderer::frame` when it was
    /// drawn. A reading of a frame drawn before the picture last changed
    /// is of another picture.
    pub frame: u64,
}

/// The work one pass of a frame asked of the GPU.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PassStats {
    /// The pass's name in `gpu::PASSES`.
    pub name: &'static str,
    pub draw_calls: u32,
    pub triangles: u64,
    /// Pixels of the pass's colour target, and samples in each.
    pub pixels: u64,
    pub samples: u32,
    /// Bytes of render target the pass writes if every sample of every
    /// target it has is written once: colour, depth, and the target the
    /// colour is resolved into.
    pub bytes_written: u64,
    /// The GPU time of the pass, ms, where it can be measured: WebGPU
    /// with the `timestamp-query` feature.
    ///
    /// It is the time of an earlier frame: the GPU answers a few frames
    /// after it is asked. Each measurement is reported once, in the
    /// frame it arrives in, and this is None in the frames between and
    /// wherever nothing is measured. Browsers round it: `gpu::Timing`
    /// says how.
    pub gpu_ms: Option<f64>,
}

/// One kind of thing a pass draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawStats {
    pub name: &'static str,
    /// The name of the pass it is drawn in.
    pub pass: &'static str,
    /// The size of its fragment shader.
    pub cost: shader::FragmentCost,
    /// How many times over its pass's target the draw's fragments were
    /// shaded: 0.4 if it shaded 40% of the samples once. Always known
    /// for a draw that fills its target. For the others it is counted
    /// when asked for (`Renderer::count_fragments`) and reported once,
    /// in the frame the count arrives in.
    pub coverage: Option<f64>,
    /// For the clouds' march: how many samples a pixel of its target
    /// took along its ray, and towards the light, on average. Counted
    /// with the coverage, and reported with it.
    pub march: Option<[f64; 2]>,
    /// What one of its fragments ran on average, operations as
    /// `FragmentCost` counts them, every trip of every loop counted:
    /// known for the draws of the counted pass, with their coverage.
    pub work: Option<f64>,
    /// The triangles it drew.
    pub triangles: u64,
}

/// How much work a frame asked of the GPU, and how much memory the
/// renderer holds there. These counts are the same on every machine, so
/// they can be budgeted where frame time cannot be measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// One entry per pass, in the order they ran. Empty when nothing was
    /// drawn.
    pub passes: Vec<PassStats>,
    /// One entry per kind of thing drawn, in the order they were.
    pub draws: Vec<DrawStats>,
    /// Terrain tiles with a mesh on the GPU, drawn or not.
    pub tiles_held: u32,
    /// Tiles of bridges, buildings and landmarks wanted but not on the
    /// GPU: the arenas that hold them are as large as the device allows
    /// (`bridges::Bridges::refused`). Each is a hole in the picture.
    pub tiles_refused: u32,
    /// Bytes of render targets: every sample of every target the passes
    /// draw into, except the surface, which the browser owns.
    pub target_bytes: u64,
    /// Bytes of vertex and of index buffers: the terrain tiles held, the
    /// landmarks held and the aircraft.
    pub vertex_bytes: u64,
    pub index_bytes: u64,
    /// Bytes of the tables of roads held.
    pub table_bytes: u64,
    /// Bytes of what this frame is drawn from: the render targets, the
    /// meshes and tables of the tiles, landmarks and bridges the view
    /// names, each once, the clouds' noise when it has clouds and the
    /// lights it draws as points. What a scene's record counts: unlike what
    /// is held, it is the same whatever the page showed before.
    pub drawn_bytes: u64,
    /// GPU time from the start of the first pass to the end of the last,
    /// ms, in a frame that reports pass times. Not their sum: on a GPU
    /// that defers a pass's work the passes' times overlap.
    pub gpu_frame_ms: Option<f64>,
    /// The light meter's reading of a recent frame, in the frame it
    /// arrived in: what an exposure is set from.
    pub metered: Option<Metered>,
    /// The pixels asked for with `Renderer::probe`, in the frame they
    /// arrive in: luminance, cd/m², as linear sRGB.
    pub probed: Option<Vec<Vec3>>,
    /// Whether the sky-view table was made this frame, or kept from the
    /// one before (`sky_view`).
    pub sky_view_made: bool,
    /// The light that has the glare's passes run this frame, if any:
    /// where it is from the eye, m, and how many times the faintest glare
    /// drawn its own is (`glare::drawn_ratio`).
    pub glare_light: Option<(Vec3, f64)>,
    /// What the renderer's own work in this frame took on the page's
    /// clock, ms, step by step, where it was given one
    /// (`Renderer::set_clock`).
    pub cpu_laps: Vec<(&'static str, f64)>,
}

/// The last stage the frame thread passed: a lap's name (`Laps::lap`),
/// or a native program's own (`stage`). A watchdog reads it when frames
/// stop (native/src/watchdog.rs).
static STAGE: std::sync::Mutex<&'static str> = std::sync::Mutex::new("start");

/// Notes that the frame thread has passed `name`.
pub fn stage(name: &'static str) {
    if let Ok(mut stage) = STAGE.lock() {
        *stage = name;
    }
}

/// The last stage the frame thread passed.
pub fn last_stage() -> &'static str {
    STAGE.lock().map_or("unknown", |stage| *stage)
}

/// Times a frame's work step by step on a clock, ms: each lap the time
/// since the one before. Nothing is timed without a clock.
pub struct Laps<'c> {
    clock: Option<&'c dyn Fn() -> f64>,
    last: f64,
    pub took: Vec<(&'static str, f64)>,
}

impl<'c> Laps<'c> {
    pub fn new(clock: Option<&'c dyn Fn() -> f64>) -> Laps<'c> {
        Laps { clock, last: clock.map_or(0.0, |c| c()), took: Vec::new() }
    }

    /// When the last lap ended, ms on the clock; 0 with no clock.
    pub fn at(&self) -> f64 {
        self.last
    }

    /// The time since the last lap, as `name`'s. The lap is also the
    /// frame's last stage (`stage`), with or without a clock.
    pub fn lap(&mut self, name: &'static str) {
        stage(name);
        if let Some(clock) = self.clock {
            let now = clock();
            self.took.push((name, now - self.last));
            self.last = now;
        }
    }
}

impl Stats {
    pub fn draw_calls(&self) -> u32 {
        self.passes.iter().map(|pass| pass.draw_calls).sum()
    }

    pub fn triangles(&self) -> u64 {
        self.passes.iter().map(|pass| pass.triangles).sum()
    }

    /// What the frame was drawn from, bytes: see `drawn_bytes`.
    pub fn drawn_bytes(&self) -> u64 {
        self.drawn_bytes
    }

    /// Everything the renderer holds on the GPU that is counted, bytes.
    pub fn memory_bytes(&self) -> u64 {
        self.target_bytes + self.vertex_bytes + self.index_bytes + self.table_bytes
    }

    /// The GPU time of the frame, ms, in a frame that reports it: see
    /// `gpu_frame_ms`.
    pub fn gpu_ms(&self) -> Option<f64> {
        self.gpu_frame_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `direct` in common.wgsl, for the bound's test: the luminance per
    /// lux of a light from `l` seen from `v` on a surface of normal z.
    fn direct(f0: f32, diffuse: f32, roughness: f32, v: Vec3, l: Vec3) -> f32 {
        let a2 = roughness.clamp(0.045, 1.0).powi(4);
        let n = Vec3::Z;
        let h = (l + v).normalize();
        let (n_l, n_v, n_h, v_h) = (n.dot(l).max(0.0), n.dot(v).max(1e-4), n.dot(h).max(0.0), v.dot(h).max(0.0));
        let d = n_h * n_h * (a2 - 1.0) + 1.0;
        let distribution = a2 / (std::f32::consts::PI * d * d);
        let visibility = 0.5 / (n_l * (n_v * n_v * (1.0 - a2) + a2).sqrt() + n_v * (n_l * n_l * (1.0 - a2) + a2).sqrt() + 1e-5);
        let fresnel = f0 + (1.0 - f0) * (1.0 - v_h).powi(5);
        (diffuse / std::f32::consts::PI * (1.0 - fresnel) + distribution * visibility * fresnel) * n_l
    }

    /// No surface, from a mirror to a matt one, at any angles of light
    /// and eye, sends back more per lux than `spot_response` says: over a
    /// fine grid of directions, with the brightest reflectance there is.
    #[test]
    fn no_surface_outshines_its_bound() {
        for roughness in [0.045, 0.12, 0.3, 0.6, 0.85, 1.0f32] {
            let bound = spot_response(roughness) / std::f32::consts::PI;
            let mut most = 0.0f32;
            let dir = |theta: f32, phi: f32| Vec3::new(theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos());
            for i in 0..=90 {
                for j in 0..=90 {
                    for k in 0..=36 {
                        let v = dir(i as f32 / 90.0 * 1.5707, 0.0);
                        let l = dir(j as f32 / 90.0 * 1.5707, k as f32 / 36.0 * std::f32::consts::PI);
                        for (f0, diffuse) in [(1.0, 0.0), (0.04, 1.0), (0.5, 0.5)] {
                            most = most.max(direct(f0, diffuse, roughness, v, l));
                        }
                    }
                }
            }
            println!("roughness {roughness}: most {most:.4e} of a bound {bound:.4e}");
            assert!(most <= bound * 1.0001, "roughness {roughness}: {most} over {bound}");
        }
    }

    /// At an aircraft's light's reach, straight down its beam, a white
    /// matt surface facing it is `SPOT_UNSEEN` of white, exposed, and
    /// past it less; by day the reach is tens of metres, at night
    /// kilometres. A landing light of 400,000 cd, about a PAR-46's peak.
    #[test]
    fn a_light_reaches_as_far_as_it_shows() {
        let peak = Vec3::new(4.0e5, 4.0e5, 3.6e5);
        for ev100 in [15.0, 11.0, 4.0, -2.0f32] {
            let exposure = exposure(ev100);
            let reach = spot_reach_squared(peak, exposure).sqrt();
            let shown = |d: f32| peak.max_element() / (d * d) / std::f32::consts::PI * exposure;
            assert!((shown(reach) / SPOT_UNSEEN - 1.0).abs() < 1e-4, "EV {ev100}: {} at the reach", shown(reach));
            assert!(shown(1.01 * reach) < SPOT_UNSEEN);
            println!("EV {ev100}: reach {reach:.0} m");
        }
        let day = spot_reach_squared(peak, exposure(15.0)).sqrt();
        let night = spot_reach_squared(peak, exposure(-2.0)).sqrt();
        assert!(day < 100.0 && night > 3000.0, "{day} m by day, {night} m at night");
    }

    #[test]
    fn the_threshold_follows_icao_doc_9328() {
        // At night the floor; by day the curve, which crosses the steps
        // of table 6-4 (10⁻⁴ lx for 1,000 to 12,000 cd/m²) in the middle.
        assert_eq!(seen_threshold(0.01), 8e-7);
        let day = seen_threshold(3500.0);
        assert!((0.5e-4..2e-4).contains(&day), "{day}");
        // The meter's background is the luminance metered at EV100.
        let ev100 = 10.0f32;
        assert!((adapted(exposure(ev100)) - 12.5 * ev100.exp2() / 100.0).abs() < 1e-3);
    }

    /// A wind turbine's L-864, 2,000 cd effective at night (AC
    /// 150/5345-43J), is not seen from above Palo Alto at the Vasco Road
    /// farms, 57 km away, in clear air: below the threshold before any
    /// haze dims it.
    #[test]
    fn a_far_turbine_light_is_below_the_threshold() {
        let e = 2000.0 / (57_000.0f32 * 57_000.0);
        assert!(e < seen_threshold(0.001));
    }

    /// The sunny 16 rule: f/16 at 1/100 s and ISO 100 is EV 14.64, and a
    /// sensor there saturates at 78 / (100 * 0.65) * 16^2 * 100 cd/m^2.
    #[test]
    fn exposure_is_the_saturation_based_one() {
        let ev100 = (16.0f32 * 16.0 * 100.0).log2();
        let saturation = 78.0 / (100.0 * 0.65) * 16.0 * 16.0 * 100.0;
        assert!((exposure(ev100) * saturation - 1.0).abs() < 1e-5);
    }
}

/// Maximum building thickness in metres for the simplified house model. ESTIMATE.
/// Thickness is the smaller of the height and the square root of the footprint area (`building::tile`).
/// At small screen sizes, the renderer fades surface detail and aircraft light and shadow. It then uses mean face colours.
pub const HOUSE_THICKNESS: f32 = 8.0;

/// Reference house thickness in metres for the transition between detail levels (`house_detail` in landmark.wgsl).
/// Full detail starts at `HOUSE_DETAIL` pixels. A cell uses mean face colours at or below `HOUSE_CHEAP` pixels.
pub const HOUSE: f32 = 5.0;
pub const HOUSE_DETAIL: f32 = 6.0;
pub const HOUSE_CHEAP: f32 = 4.0;
