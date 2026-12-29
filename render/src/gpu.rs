//! The wgpu side: device, render targets, pipelines and the per-frame
//! draw.
//!
//! A frame is the passes of `PASSES`, in order, each drawing into the
//! targets of `TARGETS` that it names. To add a pass, add its targets and
//! its draws to those two lists and a function that issues the draws.
//!
//! Two things are measured besides, both read back from the GPU some
//! frames after they were asked for, without waiting: how long each pass
//! took (`Timing`), where the browser has timestamp queries, and how
//! much of the picture each draw shaded (`Counting`), when asked.

use bytemuck::{Pod, Zeroable};
use glam::{DVec2, Mat4, Vec3};

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::bridges::Section;
use crate::floodlight;
use crate::queue::Queue;
use crate::buildings_order::{Order, Time, Way};
use crate::shader::{FragmentCost, preprocess};
#[cfg(feature = "naga")]
use crate::shader::{fragment_cost, instrument};
use crate::shadow;
use crate::slots::Slots;
use crate::terrain::{self, STRIDES, TerrainVertex};
use crate::{
    Lamp, Metered, ATMOSPHERE_SAMPLES, Atmosphere, SPECTRUM, DrawStats, HEIGHTFIELD_SIZE, Heightfield, PassStats, Shaders, Star, Stats,
    TileMesh, View,
};

/// The CPU lap of a frame on a surface that waits for its texture: in
/// a native program with the display's FIFO, until the display frees
/// one. The fidelity's CPU time omits it (`Stats::cpu_laps`).
pub const ACQUIRE: &str = "render: acquire";

/// The least wait for the surface's texture, ms, that a refresh of the
/// display ended (`Renderer::refreshed`): a surface with a texture free
/// gives it in well under a millisecond.
const REFRESH_WAIT: f64 = 1.0;

/// How many nodes and materials a model may have. They size the arrays of
/// `Aircraft` in aircraft.wgsl.
const MAX_NODES: usize = 64;
const MAX_MATERIALS: usize = 32;
/// How many rotors of a model are drawn as discs, and the bands each is
/// described in: `MAX_ROTORS` and `ROTOR_BANDS` in common.wgsl.
const MAX_ROTORS: usize = 2;
const SAMPLES: u32 = 4;

/// The samples a pixel of the scene's targets has now: `SAMPLES`, or
/// what `Tuning::samples` says, to find what multisampling costs a GPU.
/// Held here rather than passed, as the targets' table is static.
static SCENE_SAMPLES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(SAMPLES);

/// The clouds' march's block: one ray each frame for each block of this
/// many pixels each way, each pixel's own every `CLOUD_BLOCK²` frames.
/// `CLOUD_BLOCK` in clouds.wgsl.
pub const CLOUD_BLOCK: u32 = 8;
/// The scene's multisampled targets narrowed, to find whether their
/// bytes a sample cost a tiled GPU (`Tuning::narrow`): bit 0 the colour
/// (and what it resolves into) to 8 bits a channel, bit 1 the
/// distance to two 16-bit floats, bit 2 the depth to 16 bits. The
/// colour as stored is compressed to 0 to 1 (`exposed`, common.wgsl), so
/// 8 bits a channel only bands it.
static SCENE_NARROW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Whether the scene's distance target is left out of its pass, bit 3 of
/// `SCENE_NARROW`: to time a pass of one colour target. What reads the
/// distance then reads what was last there.
fn left_out(target: Target) -> bool {
    target == Target::SceneDistance && SCENE_NARROW.load(std::sync::atomic::Ordering::Relaxed) & 8 != 0
}

/// A target's format: its own, or narrowed (`SCENE_NARROW`).
fn format_of(desc: &TargetDesc) -> wgpu::TextureFormat {
    Scene::now().format(desc)
}

/// Hybrid sampling uses one sample per pixel for solid surfaces.
/// It draws thin geometry and edges over them with four samples per pixel. This is the default.
static SCENE_HYBRID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

fn hybrid() -> bool {
    SCENE_HYBRID.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the open water's sea state is worked out in a pass of its own
/// before it is shaded (`Draw::SeaState`, `SEA_SHADE`): in the hybrid
/// scene, always.
fn sea_split() -> bool {
    hybrid()
}

/// Whether the hybrid scene's solid surfaces are shaded after its thin
/// pass, under a depth laid first (`Tuning::depth_first`): the solid
/// pass's depth and what will be written where it is not shaded in a
/// pass of their own, "scene under", then the thin pass primed from that
/// depth, then the solid pass, which leaves out the pixels the thin pass
/// covers whole with their four neighbours (`Draw::ThinMask`).
static SCENE_DEPTH_FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn depth_first() -> bool {
    hybrid() && SCENE_DEPTH_FIRST.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether what the depth-first scene draws with is made: where it is
/// drawn so, and where any frame may be (`Tuning::depth_timed`).
static SCENE_DEPTH_MADE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn depth_made() -> bool {
    hybrid() && SCENE_DEPTH_MADE.load(std::sync::atomic::Ordering::Relaxed)
}

/// What of the scene's targets a tuning chooses, as a value: what the
/// statics above hold once it is set (`set_scene`), for working out
/// what a tuning would make without making it (`account`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scene {
    samples: u32,
    narrow: u32,
    hybrid: bool,
    depth_made: bool,
    cascade: u32,
}

impl Scene {
    fn of(tuning: Tuning) -> Scene {
        Scene { samples: tuning.samples, narrow: tuning.narrow, hybrid: tuning.hybrid, depth_made: tuning.hybrid && tuning.depth_made(), cascade: tuning.cascade_size }
    }

    fn now() -> Scene {
        use std::sync::atomic::Ordering::Relaxed;
        Scene {
            samples: SCENE_SAMPLES.load(Relaxed),
            narrow: SCENE_NARROW.load(Relaxed),
            hybrid: hybrid(),
            depth_made: depth_made(),
            cascade: SCENE_CASCADE.load(Relaxed),
        }
    }

    /// A target's format in this scene: its own, or narrowed.
    fn format(&self, desc: &TargetDesc) -> wgpu::TextureFormat {
        match desc.target {
            Target::SceneColor | Target::Scene if self.narrow & 1 != 0 => wgpu::TextureFormat::Rgba8Unorm,
            Target::SceneDistance | Target::SceneDistanceResolved if self.narrow & 2 != 0 => wgpu::TextureFormat::Rg16Float,
            Target::SceneDepth if self.narrow & 4 != 0 => wgpu::TextureFormat::Depth16Unorm,
            _ => desc.format,
        }
    }

    fn samples(&self, desc: &TargetDesc) -> u32 {
        if desc.samples > 1 { self.samples } else { 1 }
    }

    /// A target's size as made for a picture `width` by `height`: a
    /// texel where this scene, or a sky without clouds, does not draw
    /// into it.
    fn size(&self, desc: &TargetDesc, width: u32, height: u32, clouded: bool) -> (u32, u32) {
        let unused = (!clouded && CLOUD_TARGETS.contains(&desc.target))
            || (!self.hybrid && HYBRID_TARGETS.contains(&desc.target))
            || (!self.depth_made && DEPTH_FIRST_TARGETS.contains(&desc.target))
            || (!self.hybrid && SEA_TARGETS.contains(&desc.target));
        if unused {
            (1, 1)
        } else if matches!(desc.target, Target::Cascades | Target::CascadeCover) {
            (self.cascade, self.cascade)
        } else {
            target_size(desc.target, width, height)
        }
    }
}

/// The samples of the scene, as a page or a budget chooses them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneSamples {
    /// One a pixel for the solid surfaces, four for what is thin: the
    /// default (`Tuning::hybrid`).
    Hybrid,
    /// Four for everything (`samples=4`).
    Four,
    /// One for everything (`samples=1`).
    One,
}

impl SceneSamples {
    /// `tuning` with these samples.
    pub fn tuning(self, tuning: Tuning) -> Tuning {
        match self {
            SceneSamples::Hybrid => Tuning { samples: SAMPLES, hybrid: true, ..tuning },
            SceneSamples::Four => Tuning { samples: 4, hybrid: false, ..tuning },
            SceneSamples::One => Tuning { samples: 1, hybrid: false, ..tuning },
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SceneSamples::Hybrid => "hybrid",
            SceneSamples::Four => "4",
            SceneSamples::One => "1",
        }
    }
}

/// The group a target's bytes are summed in (`memory::Group`).
fn target_group(target: Target) -> crate::memory::Group {
    use crate::memory::Group;
    match target {
        Target::SunShadow | Target::AircraftShadow | Target::Cascades | Target::CascadeCover => Group::Shadows,
        _ if CLOUD_TARGETS.contains(&target) => Group::Clouds,
        _ if target_desc(target).is_some_and(|desc| desc.size.is_none()) => Group::Picture,
        _ => Group::Tables,
    }
}

/// Every texture the renderer makes at its start and as its picture is
/// sized, for a canvas `canvas` drawn at `scale` with `tuning`, the sky
/// `clouded` or not: the picture's targets (`TARGETS` the canvas's size),
/// the tables, the shadows, the clouds' noise, the water's sky, the
/// waves' tiles and the land's atlas, and the canvas the browser
/// presents. The picture's and the tables' are made from the same table
/// and functions as the renderer's (`create_targets`). Left out, each
/// under a mebibyte: the stand-ins of a texel, the meter's, a tile's
/// surface before any has come, the billboards' art (its size is its
/// file's), the HUD's thumbnails.
pub fn account(canvas: (u32, u32), scale: f32, tuning: Tuning, clouded: bool) -> Vec<crate::memory::Item> {
    use crate::memory::{Group, Item, texture_bytes};
    let scene = Scene::of(tuning);
    let picture = scaled(canvas, scale.clamp(crate::scale::STEP, 1.0));
    let mut items: Vec<Item> = TARGETS
        .iter()
        .map(|desc| {
            let (width, height) = match desc.size {
                Some(_) => scene.size(desc, 1, 1, true),
                None => scene.size(desc, picture.0, picture.1, clouded),
            };
            let (format, samples) = (scene.format(desc), scene.samples(desc));
            let size = (width, height, desc.layers);
            Item { name: desc.label, group: target_group(desc.target), format, size, samples, levels: 1, bytes: texture_bytes(format, size, samples, 1, false), target: true }
        })
        .collect();
    let mut add = |name, group, format, size, levels, volume| items.push(Item { name, group, format, size, samples: 1, levels, bytes: texture_bytes(format, size, 1, levels, volume), target: false });
    add("cloud shapes", Group::Tables, CLOUD_NOISE_FORMAT, (CLOUD_LOW, CLOUD_LOW, CLOUD_LOW), mip_levels(CLOUD_LOW), true);
    add("cloud detail", Group::Tables, CLOUD_NOISE_FORMAT, (CLOUD_HIGH, CLOUD_HIGH, CLOUD_HIGH), mip_levels(CLOUD_HIGH), true);
    add("water sky, by the light's angle", Group::Tables, TABLE_FORMAT, (WATER_SKY_AZIMUTHS, WATER_SKY_ZENITHS, WATER_SKY_LIGHTS * WATER_SKY_HEIGHTS), 1, true);
    add("wave tiles", Group::Tables, WAVE_TILES_FORMAT, (WAVE_TILE_SIDE, WAVE_TILE_SIDE, WAVE_TILE_LAYERS + LAND_LAYERS), 1, false);
    // The canvas: what the browser presents, a texture a frame in
    // flight and one shown. Metal's layer keeps three
    // (`CAMetalLayer.maximumDrawableCount`, 3 by default: Apple's
    // documentation); a browser may keep fewer.
    add("canvas", Group::Canvas, wgpu::TextureFormat::Bgra8Unorm, (canvas.0.max(1), canvas.1.max(1), CANVAS_TEXTURES), 1, false);
    items
}

/// The canvas's textures the browser keeps, as `account` counts them.
const CANVAS_TEXTURES: u32 = 3;

/// Sets what of the scene's targets a tuning chooses: their samples,
/// formats and which are made.
fn set_scene(tuning: Tuning) {
    SCENE_CASCADE.store(tuning.cascade_size, std::sync::atomic::Ordering::Relaxed);
    SCENE_SAMPLES.store(tuning.samples, std::sync::atomic::Ordering::Relaxed);
    SCENE_NARROW.store(tuning.narrow, std::sync::atomic::Ordering::Relaxed);
    SCENE_HYBRID.store(tuning.hybrid, std::sync::atomic::Ordering::Relaxed);
    SCENE_DEPTH_FIRST.store(tuning.depth_first, std::sync::atomic::Ordering::Relaxed);
    SCENE_DEPTH_MADE.store(tuning.depth_made(), std::sync::atomic::Ordering::Relaxed);
}

/// The shadow maps' size now (`Tuning::cascade_size`).
static SCENE_CASCADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(shadow::CASCADE_SIZE);

/// The targets only the depth-first hybrid scene draws into, a texel each
/// otherwise.
const DEPTH_FIRST_TARGETS: [Target; 2] = [Target::SolidUnder, Target::SceneSolidMasked];

/// The targets only the split sea draws into, a texel each otherwise.
const SEA_TARGETS: [Target; 2] = [Target::SeaSlopes, Target::SeaFoam];

/// The draws `Tuning::live_probe` may hold one more value through, by
/// its bits.
const PROBED: [Draw; 4] = [Draw::Terrain, Draw::Shore, Draw::OpenWater, Draw::SeaState];

/// The draws whose shaders are made without the counter that naga adds
/// to each loop to end it if nothing else does
/// (`wgpu::ShaderRuntimeChecks::force_loop_bounding`). A counter is
/// two values held from the start of its function through every loop
/// about its own; the vehicles' nested loops in the ground's shaders
/// held fourteen. On the Steam Deck's GPU these draws then need fewer
/// registers and run more fragments at once; other draws there need
/// more, as the compiler unrolls their loops (deck/flights/README.md,
/// "Read the shader registers"). A browser makes its own modules: the
/// list is for a native device.
const UNBOUNDED_LOOPS: [Draw; 6] = [Draw::Terrain, Draw::Shore, Draw::Clouds, Draw::RainClouds, Draw::RainMap, Draw::Meter];

/// The most vectors of four numbers that a draw passes from its corners to its
/// fragments, the interpolated and the flat ones packed apart. With more, the
/// Steam Deck's driver does not drop the triangles that nobody sees before it
/// works out their corners (Mesa, `radv_consider_culling` in src/amd/vulkan).
/// The value is measured with the driver's shader statistics: a vertex shader
/// with 8 `Combined outputs` has the memory for it (`LDS size`), one with 9 has not.
#[cfg(test)]
const CULLED_VECTORS: usize = 8;

/// The targets only the hybrid scene draws into, a texel each otherwise.
const HYBRID_TARGETS: [Target; 6] = [Target::EdgeJumps, Target::SceneSolid, Target::SceneSolidDepth, Target::SceneThin, Target::SceneDistanceThin, Target::RotorDisc];

/// A target's samples: one, or the scene's now.
fn samples_of(desc: &TargetDesc) -> u32 {
    Scene::now().samples(desc)
}
/// The scene's colour: linear light times the camera's exposure, which
/// has no upper bound. See `exposed` in common.wgsl.
const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The camera is never treated as closer to the ground than this, m.
pub(crate) const MIN_HEIGHT: f64 = 0.1;
/// Ground pattern coordinates wrap at this distance, m, so that fine
/// detail keeps its precision far from the origin. The pattern jumps
/// when the camera crosses a multiple of it.
const PATTERN_PERIOD: f64 = 65_536.0;
/// Nothing closer to the camera than this is drawn, m. There is no far
/// limit. The door of a small aircraft is 0.25 m from the pilot's eye, and
/// in the corner of a wide picture that is half as far along the axis.
/// The depths are floats, so a nearer plane costs no precision
/// (assets/aircraft/cockpit_view_test.py holds the cockpits to this).
const NEAR: f32 = 0.05;

/// The scene's depth is reversed, from the projection (`perspective`): 1
/// at the near plane, falling to 0 at infinity. What its target is
/// cleared to, the farthest there is.
const FARTHEST: f32 = 0.0;
/// The test that passes what is closer than what is there.
const CLOSER: wgpu::CompareFunction = wgpu::CompareFunction::Greater;
/// The test that the farthest depth passes only where nothing has been
/// drawn.
const UNTOUCHED: wgpu::CompareFunction = wgpu::CompareFunction::GreaterEqual;

/// The names that are defined when the shaders are preprocessed
/// (`shader::preprocess`):
///
/// - `COUNT`: every fragment of the scene writes 1 instead of its colour,
///   and what it ran in its loops, for counting how much is shaded and
///   what that took (`Counting`).
///
/// and for the pavement's draw alone:
///
/// - `PAINT_COVER`: an airport's pavement is drawn black and its paint
///   as how much of each pixel it covers, for tests that hold that to
///   the geometry (`Renderer::show_paint_cover`, pavement.wgsl); with
///   `PAINT_BLACK` too, the paint black as well.
fn defines(counting: bool) -> Vec<&'static str> {
    counting.then_some("COUNT").into_iter().collect()
}

/// The name a draw's shader is prepared under: its own, or with the
/// paint drawn as its cover, the pavement's variant's.
fn prepared_name(draw: Draw, defines: &[&str]) -> String {
    let name = variant_name(draw, defines);
    match Daylight::ALL.into_iter().find(|light| light.define().is_some_and(|define| defines.contains(&define))) {
        Some(light) => format!("{name} {}", light.name()),
        None => name,
    }
}

/// Which variants of the scene's shaders draw a picture, by its light
/// (`Renderer::light`): the day's, without what is on below a photocell's
/// switch; the night's, without the sun; or between them the full ones.
/// And deep in the night, the night's, with one sample a pixel for what is
/// thin as well, in the pass of the solid surfaces, "scene dark": no pass
/// has four samples then, and the edges' pass smooths the edges of all it
/// draws. The targets and the pipelines of both are made, so that the light
/// alone changes between them, from one frame to the next
/// (`Renderer::set_light`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Daylight {
    Day,
    #[default]
    Dusk,
    Night,
    Dark,
}

impl Daylight {
    const ALL: [Daylight; 4] = [Daylight::Day, Daylight::Dusk, Daylight::Night, Daylight::Dark];

    pub fn name(self) -> &'static str {
        match self {
            Daylight::Day => "day",
            Daylight::Dusk => "dusk",
            Daylight::Night => "night",
            Daylight::Dark => "dark",
        }
    }

    /// What its variants are compiled with (common.wgsl). The dark's
    /// shaders are the night's (`shaders`).
    fn define(self) -> Option<&'static str> {
        match self {
            Daylight::Day => Some("DAY"),
            Daylight::Dusk | Daylight::Dark => None,
            Daylight::Night => Some("NIGHT"),
        }
    }

    /// The draws whose pipelines have a variant for it.
    fn draws(self) -> &'static [Draw] {
        match self {
            Daylight::Day => &DAY_DRAWS,
            Daylight::Dusk => &[],
            Daylight::Night => &NIGHT_DRAWS,
            Daylight::Dark => &DARK_DRAWS,
        }
    }

    /// The light whose variant of `draw` draws in this one: itself, or
    /// the full shader's where it has none.
    fn variant(self, draw: Draw) -> Daylight {
        match self {
            _ if self.draws().contains(&draw) => self,
            Daylight::Dark => Daylight::Night.variant(draw),
            _ => Daylight::Dusk,
        }
    }

    /// The light whose shader `draw` has in it: in the dark, the night's.
    fn shaders(self, draw: Draw) -> Daylight {
        if self == Daylight::Dark { Daylight::Night.variant(draw) } else { self.variant(draw) }
    }

    /// The lights that may follow it: day and night only through dusk,
    /// and the dark only through night.
    fn next(self) -> &'static [Daylight] {
        match self {
            Daylight::Dusk => &[Daylight::Day, Daylight::Night],
            Daylight::Night => &[Daylight::Dusk, Daylight::Dark],
            Daylight::Day => &[Daylight::Dusk],
            Daylight::Dark => &[Daylight::Night],
        }
    }

    /// The light to make the shaders of first, at a start with the sun at
    /// `elevation`, rad: the picture's own, unless the sun is within a
    /// degree of a bound or the camera is above 3,000 m.
    pub fn at_start(elevation: f64) -> Daylight {
        const RADIUS: f64 = 6_371_000.0;
        let degree = 1f64.to_radians();
        if elevation >= DAY_ELEVATION + degree {
            Daylight::Day
        } else if crate::dark::begins(elevation + degree, 3000.0, RADIUS) {
            Daylight::Dark
        } else if sunless(elevation + degree, 3000.0, RADIUS) {
            Daylight::Night
        } else {
            Daylight::Dusk
        }
    }
}

/// The draws with a variant for any light: a `Renderer` holds the others'
/// once. Those that wait for a fight are made with it
/// (`Renderer::prepare_fight`).
fn varied() -> impl Iterator<Item = Draw> {
    DRAWS.into_iter().filter(|&draw| !waits(draw) && Daylight::ALL.iter().any(|light| light.draws().contains(&draw)))
}

/// Those that the scene draws now, or may at any frame (`made_now`).
fn drawn_varied() -> impl Iterator<Item = Draw> {
    varied().filter(|draw| PASSES.iter().any(|pass| made_now(pass) && pass.draws.contains(draw)))
}

/// The variants of `draw` for other lights than `light`, but the one that
/// draws in it.
fn variants_beside(draw: Draw, light: Daylight) -> impl Iterator<Item = (Draw, Daylight)> {
    Daylight::ALL.into_iter().filter(move |&other| other.variant(draw) == other && other != light.variant(draw)).map(move |other| (draw, other))
}

/// The draws whose shaders have a day's variant (`DAY`, common.wgsl's
/// `DAY_ONLY`): the windows and what is on below a photocell's switch left out
/// (`Renderer::day`). The landmarks' and the bridges' are not among
/// them: on the user's Mac their day variants drew downtown 1.9 ms
/// slower, not faster.
const DAY_DRAWS: [Draw; 10] =
    [Draw::Terrain, Draw::Shore, Draw::Pavement, Draw::PavementClear, Draw::PavementSharp, Draw::Buildings, Draw::BuildingsOpaque, Draw::BuildingsCheap, Draw::BuildingsLarge, Draw::BuildingsSolid];

/// The draws whose shaders have a night's variant (`NIGHT`,
/// common.wgsl's `NIGHT_ONLY`): what the sun lights left out.
pub const NIGHT_DRAWS: [Draw; 15] = [
    Draw::Terrain,
    Draw::Shore,
    Draw::Pavement,
    Draw::Buildings,
    Draw::BuildingsOpaque,
    Draw::BuildingsCheap,
    Draw::BuildingsLarge,
    Draw::BuildingsSolid,
    Draw::Landmark,
    Draw::LandmarkLarge,
    Draw::Placed,
    Draw::Plants,
    Draw::PlantsFar,
    Draw::PlantsLarge,
    Draw::Bridges,
];

/// The draws that the dark draws into the solid surfaces' pass, with one
/// sample a pixel ("scene dark"), which the thin pass draws in any other
/// light: pipelines of their own for it.
const DARK_DRAWS: [Draw; 11] = [
    Draw::BuildingsOpaque,
    Draw::Buildings,
    Draw::BuildingsCheap,
    Draw::Aircraft,
    Draw::Targets,
    Draw::Landmark,
    Draw::Plants,
    Draw::PlantsFar,
    Draw::Placed,
    Draw::Bridges,
    Draw::Blades,
];

/// The least elevation of the sun, rad, at which the day's shaders draw
/// (`Renderer::day`): 3 degrees beyond the arc to the horizon, where a
/// clear sky sheds at least 900 lx on level ground everywhere in view
/// (`sky::day::least_sky_light`), more than `WINDOWS_FIRST`.
pub const DAY_ELEVATION: f64 = 3.0 * std::f64::consts::PI / 180.0;

/// The sky's light on level ground, lx, below which the first windows
/// are lit (`windows_on`, common.wgsl): the brightest that any light the
/// day's shaders leave out comes on at. The photocells' switches are at
/// 64.6 lx and less (`lights::fixture::ROADWAY_SWITCH`).
pub const WINDOWS_FIRST: f64 = 500.0;

/// The sun's elevation at the camera, rad.
fn sun_elevation(view: &View) -> f64 {
    (view.sun.direction.normalize().dot(view.ground.up) as f64).clamp(-1.0, 1.0).asin()
}

/// The sun's depression at which civil twilight ends, rad (U.S. Naval
/// Observatory, "Rise, Set, and Twilight Definitions").
const CIVIL: f64 = 6.0 * std::f64::consts::PI / 180.0;

/// How far beyond where the buildings have one sample (`FAR_PIXEL`) they
/// are averaged whole, over that: chosen.
const CALM_WHOLE: f32 = 1.5;

/// How much the far buildings are averaged with their neighbours
/// (hybrid.wgsl, `calmed`), with the sun at `elevation`, rad: whole by day, and none
/// from the end of civil twilight, when they show as lights, which are
/// points.
fn far_calm(elevation: f64) -> f64 {
    let t = (1.0 + elevation / CIVIL).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Above every surface the sun could light, m: Mount Everest is 8,849 m.
const HIGHEST_GROUND: f64 = 9000.0;

/// More than the sun's angular radius, rad, at any time of the year:
/// 0.271 degrees at perihelion.
const SUN_RADIUS_MOST: f64 = 0.28 * std::f64::consts::PI / 180.0;

/// Whether the sun, at `elevation`, rad, from the camera at `altitude`,
/// m, above a planet of `radius`, m, is below the horizon of everything
/// the camera could see, so that its light is exactly 0 there
/// (atmosphere.wgsl, `above_horizon`) and no shadow can be. A point at
/// height h has the sun in sight down to the arc to its own horizon,
/// acos(r / (r + h)), and the sun's radius below level. It is in view of
/// the camera no further round the planet than the two arcs together,
/// and the sun is at most that much higher there.
pub fn sunless(elevation: f64, altitude: f64, radius: f64) -> bool {
    let arc = |height: f64| (radius / (radius + height.max(0.0))).acos();
    elevation < -(arc(altitude) + 2.0 * arc(HIGHEST_GROUND.max(altitude)) + SUN_RADIUS_MOST)
}

fn variant_name(draw: Draw, defines: &[&str]) -> String {
    // Each variant's defines, in one order, after the draw's name.
    let variants: Vec<&str> = ["PAINT_COVER", "PAINT_BLACK", "SAMPLE_MASK", "EDGES_OFF", "WET_ALPHA", "LIVE_PROBE", "DISC_LAYER", "SELF_ROTOR_SHADOW", "SEA_SHADE", "SPOT_ONCE", "ROADS_NEARER", "ROADS_SKIP", "HAZE_TRUTH", "TERRAIN_FLAT"]
        .into_iter()
        .chain(WATER_VARIANTS)
        .filter(|variant| defines.contains(variant))
        .collect();
    std::iter::once(draw.name()).chain(variants).collect::<Vec<_>>().join(" ")
}

/// The water's shader with a part of it left out, to time what that part
/// costs (`Tuning::water_variant`): left out of the shader, not skipped
/// as it runs, since what a shader costs a GPU is as much the registers
/// its longest path holds every fragment to as what a fragment does.
/// `water=flat` and `waves=off` are switched as the shader runs, as the
/// survey's steps, which are too short for a shader made again.
pub static WATER_VARIANTS: [&str; 22] = ["MIRROR_ONE", "MIRROR_EVEN", "FOAM_OFF", "WATER_NO_CLOUDS", "WAVES_ONE_CORNER", "WAVES_NO_READS", "MIRROR_UNSHADOWED", "WATER_NO_GLITTER", "WATER_NO_BODY", "FOAM_UNREAD", "FOAM_FIXED", "FOAM_UNLIT", "FOAM_LINEAR", "WATER_FIXED_FETCH", "WATER_FIXED_REFLECTANCE", "WATER_NO_SEEN", "WATER_NO_SHADOWS", "WATER_NO_TERRAIN_SHADOW", "WATER_NO_AIRCRAFT_SHADOW", "WATER_NO_LANDMARK_SHADOW", "WATER_NO_CLOUD_SHADOW", "WATER_COUNTS"];

/// How the paint is drawn: as itself, or as its cover for a test
/// (`Renderer::show_paint_cover`), or black beside that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintShown {
    Lit,
    Cover,
    Black,
}

/// What a page may switch off to find where a GPU's time goes, on a
/// machine of its own (app/src/start.rs: `a2c`, `roads`, `terrain`,
/// `shadows`, `aerial`, `pavement`, `landmarks`, `decks`, `lights`).
/// The shaders' are bits in the frame's `tuning.x` (`tuned`,
/// common.wgsl), so that no shader is built again for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tuning {
    /// The buildings' cover as samples (`Draw::Buildings`): off, they
    /// are drawn solid, a building thinner than a pixel or fading
    /// whole.
    pub coverage: bool,
    /// Samples a pixel of the scene has: 4, as drawn; 1 to find what
    /// multisampling costs a GPU (WebGPU allows no other count). At 1 the buildings are drawn solid, as
    /// with `coverage` off: there are no samples to cover.
    pub samples: u32,
    /// The clouds' march with half its samples a ray (`CLOUD_STEPS` in
    /// cloud_march.wgsl); without the resolve; without the weather map made again. To split what the
    /// clouds cost a GPU.
    pub cloud_half_steps: bool,
    /// The clouds' resolve without what it kept from the frames before
    /// (each frame's rays a block apart, spread): one turn's rays alone,
    /// what the truth in motion is drawn with.
    pub no_cloud_history: bool,
    /// The clouds marched by brute force, in fine steps everywhere at
    /// full detail: the truth the march is held to.
    pub cloud_truth: bool,
    /// The haze in front of the land marched at each fragment, not read
    /// from the table (`HAZE_TRUTH`): the truth the table is held to.
    pub haze_truth: bool,
    pub no_cloud_resolve: bool,
    pub no_cloud_weather: bool,
    /// The scene's multisampled targets narrowed (`SCENE_NARROW`), to
    /// find what their bytes cost: not for the picture.
    pub narrow: u32,
    /// The scene drawn as two passes, the solid surfaces with one sample
    /// a pixel and what is thin with four (`SCENE_HYBRID`): the default.
    /// Off, the whole scene has `samples` (`samples=4` or `samples=1`).
    pub hybrid: bool,
    /// In the hybrid scene, the solid surfaces' edges left as drawn with
    /// one sample (`Draw::Edges`): to see and time what that pass does.
    pub no_edges: bool,
    /// In the hybrid scene, the buildings drawn in its solid pass with
    /// one sample a pixel (`Draw::BuildingsSolid`), not its thin pass.
    pub solid_buildings: bool,
    /// Every house with all its detail at any size, none drawn cheaply
    /// (`Draw::BuildingsCheap`, `crate::HOUSE_CHEAP`): to time what the
    /// band saves (`buildings=full`).
    pub houses_full: bool,
    /// In the hybrid scene, the depth of the solid surfaces laid down
    /// first, the thin pass drawn over it, and then the solid surfaces
    /// shaded only where what is thin does not cover the pixel and its
    /// four neighbours whole (`buildings=depthfirst`, `depth_first`): a
    /// timing switch, the picture the same.
    pub depth_first: bool,
    /// Each frame drawn that way or the default one by which the GPU's
    /// times say is faster there (`buildings=timed`, `buildings_order`).
    /// Only a GPU that the rule is for keeps it (`Renderer::tuning`).
    pub depth_timed: bool,
    /// In the hybrid scene, how many pixels across a building must be to
    /// be drawn with one sample in the solid pass (`Draw::BuildingsLarge`),
    /// 0 for `LARGE_PIXELS` (`buildings=onesample:N`): a timing switch,
    /// the picture not the same.
    pub large_pixels: u32,
    /// The most that each arena of the bridges and buildings may hold, MiB,
    /// 0 for what the device allows: read at the start, for a test of a
    /// city that has no room (`buildings=room:N`).
    pub city_room: u32,
    /// In the hybrid scene, the far buildings drawn in its thin pass with
    /// four samples, as the scene with four samples draws them, not in its
    /// solid pass with one (`FAR_PIXEL`, `buildings=farthin`): to test
    /// the rest of the hybrid scene against four samples.
    pub far_thin: bool,
    /// The specks among the far buildings of the solid pass not averaged
    /// with their neighbours by day (`far_calm`, `buildings=crawl`): to see and time
    /// what that does.
    pub far_crawl: bool,
    /// One of the tables made every frame left out, to time it: the sky
    /// view, the aerial perspective, the hills' shadows.
    pub no_sky_view: bool,
    pub no_aerial_table: bool,
    pub no_sun_shadow: bool,
    /// The terrain's depth drawn first (`Draw::TerrainDepth`), or never;
    /// None is where it saves time (`terrain_order::depth_first`).
    pub prepass: Option<bool>,
    /// No roads on the terrain and the pavement at all; or only their far
    /// field, no fragment looking at the segments of its cell.
    pub roads_off: bool,
    pub far_roads: bool,
    /// The roads' far field nearer the camera: in tenths of a sample of
    /// the roads' table a pixel, where it has the pixel whole, from half
    /// that on; 0 for the shaders' own, 28, from 14 (`ROADS_NEARER`,
    /// roads.wgsl; `roadsfar=2`): a timing switch, the picture not the
    /// same.
    pub roads_far: u32,
    /// The segments' walk not made where the roads' far field holds no
    /// road in the pixel's finest cell or the eight about it
    /// (`ROADS_SKIP`, `road_paved_near` in roads.wgsl; `roads=skipempty`):
    /// a timing switch.
    pub roads_skip: bool,
    /// The terrain shaded a flat colour, its haze still on it
    /// (`TERRAIN_FLAT`, left out of the shader, not skipped as it runs:
    /// as a test it held five of the light's values through the
    /// vehicles' loops); or only its water, without its waves and what
    /// they mirror.
    pub terrain_flat: bool,
    pub water_flat: bool,
    /// No shadow looked up anywhere in the scene: the hills', the
    /// aircraft's, the landmarks', the clouds'.
    pub no_shadows: bool,
    /// No aerial perspective looked up.
    pub no_aerial: bool,
    /// Draws left out of the scene pass: the airports' pavement, the
    /// landmarks, the decks of the bridges, the lights and their glare.
    pub no_pavement: bool,
    pub no_landmarks: bool,
    pub no_decks: bool,
    pub no_lights: bool,
    /// The water's waves not read from their tiles: its statistics only.
    pub no_waves: bool,
    /// The pavement shaded a flat lit colour, with no surface, paint,
    /// shadows or lights; or its paint left out.
    pub pavement_flat: bool,
    pub pavement_no_paint: bool,
    /// The ground's mottling not worked out (its three octaves of hashed
    /// noise), and the aircraft's own lights not shone on anything.
    pub no_mottle: bool,
    pub no_spot: bool,
    /// The aircraft's lights on the land and on a road over it worked out
    /// together in the terrain's and the shore's fragment, each beam
    /// once, not once for each (`SPOT_ONCE`, `spot_ground_twice` in
    /// common.wgsl; `spot=once`): a timing switch, the light the same.
    pub spot_once: bool,
    /// Each of the shadows looked up left out alone: the hills', the
    /// aircraft's, the landmarks' cascades, the clouds'; and the roads
    /// found but shaded as the ground is, in their colour, without their
    /// material or their own lighting.
    pub no_hill_shadow: bool,
    pub no_aircraft_shadow: bool,
    pub no_landmark_shadow: bool,
    pub no_cloud_shadow: bool,
    pub roads_matt: bool,
    /// The water split further: the mirror's samples of the sky (8, 4,
    /// 2 or 1), its sky a constant in place of the table's, no
    /// whitecaps, no clouds in the mirror, and the waves' bands read
    /// cut to the first `wave_bands` (0 for all, up to 7).
    pub mirror_samples: u32,
    pub mirror_even: bool,
    pub no_foam: bool,
    pub water_no_clouds: bool,
    /// The water's mirror without its facets' shadowing, without the
    /// sun's and the moon's glitter, without the light from below: to
    /// time each.
    pub mirror_unshadowed: bool,
    pub water_no_glitter: bool,
    pub water_no_body: bool,
    /// The foam worked out without the waves' elevations read.
    pub foam_unread: bool,
    /// Open water drawn as what its waves cost it, counted
    /// (`WATER_COUNTS`), for a probe to read.
    pub water_counts: bool,
    pub water_counts_second: bool,
    /// Each of the shadows on open water left out: to time it.
    pub water_no_terrain_shadow: bool,
    pub water_no_aircraft_shadow: bool,
    pub water_no_landmark_shadow: bool,
    pub water_no_cloud_shadow: bool,
    /// The water's fetch a constant, its reflectance's table a guess, its
    /// slopes not moved to the ones seen, its own shadows left out: to
    /// time each.
    pub water_fixed_fetch: bool,
    pub water_fixed_reflectance: bool,
    pub water_no_seen: bool,
    pub water_no_shadows: bool,
    /// One more value kept alive through a fragment, which costs nothing
    /// unless it is at the GPU's limit of registers (`LIVE_PROBE`): to
    /// find which are. Which, by bit (`PROBED`): the land's, the shore's,
    /// the open water's shading and the sea's state.
    pub live_probe: u32,
    /// The foam's share a constant, and its light: to time each.
    pub foam_fixed: bool,
    pub foam_unlit: bool,
    pub foam_linear: bool,
    pub wave_bands: u32,
    /// The waves' regions read at their nearest corner alone, not
    /// blended (1; 8 as drawn); and their tiles not read: to time each.
    pub wave_corners: u32,
    pub wave_reads_off: bool,
    /// At night, each part of what the night adds to the ground and the
    /// buildings left out alone: the land's light gathered into points
    /// (drawn at its mean instead), the street lights' pools (the road
    /// segments not walked for them), the buildings' lit windows.
    pub no_land_points: bool,
    pub no_pools: bool,
    pub no_windows: bool,
    /// The roads' vehicles left out (`roads=no-traffic`): what they cost.
    pub no_traffic: bool,
    /// Sky below the horizon too, without a horizon (`terrain=sky`): what
    /// an aircraft is looked at against. For a picture with no terrain.
    pub sky_all_round: bool,
    /// The roads' far field nowhere, the segments walked at every
    /// distance (`roads=near`, `TUNED_ROADS_NEAR`): to measure the far
    /// field's light against the lanes' over the same ground.
    pub near_roads: bool,
    /// The picture as the scene's exposed light, an eighth of it, in
    /// sRGB, with no tone curve and no night vision (`tone=linear`,
    /// tonemap.wgsl): to measure light from a picture.
    pub linear_picture: bool,
    /// A part of the vehicles' work left out, to time it
    /// (`traffic=...`; `TRAFFIC_*` and `frame.tuning.w` in roads.wgsl):
    /// 0 for none.
    pub traffic_part: u32,
    /// Which light's variants the scene's shaders are: set by the renderer
    /// itself each frame (`Renderer::light`), whatever a page sets.
    pub light: Daylight,
    /// The day's and the night's variants never drawn with: to compare
    /// them with the full shaders in a test (`day=off`).
    pub no_day: bool,
    /// The dark never drawn with (`Daylight::Dark`): what is thin with
    /// four samples at any hour, to compare them (`dark=hybrid`).
    pub no_dark: bool,
    /// The variants for other lights asked for only when the
    /// page asks (`make_spare`), not at the start: a picture then waits
    /// for them, as it does on a host that makes them slowly
    /// (`spare=late`).
    pub spare_late: bool,
    /// More draws left out, to split a frame's time: the terrain, the
    /// buildings (still loaded), the shadow maps' casters, the glare's
    /// passes after the splat, the tables made every frame (the sky's,
    /// the haze's, the weather map, the hills' shadows) and the meter.
    pub no_terrain: bool,
    pub no_buildings: bool,
    pub no_casters: bool,
    /// The rotors' discs and their shadow not drawn, only their blades'
    /// own triangles at rest: to time what the discs cost.
    pub no_rotor_discs: bool,
    /// The rotors' shadow not drawn, their discs still: to time it.
    pub rotor_shadow_off: bool,
    pub no_glare: bool,
    pub no_tables: bool,
    pub no_meter: bool,
    /// The most samples the terrain's surface (its normals and water)
    /// is read with across a pixel seen edge-on: 1, 2, 4, 8 or 16.
    pub anisotropy: u16,
    /// The landmarks' shadow maps, texels square: `shadow::CASCADE_SIZE`,
    /// or 1024 or 512 on a device with little memory
    /// (`memory::Plan::cascades`). Chosen at the start, as the maps are
    /// made: a tuning set later keeps the start's.
    pub cascade_size: u32,
}

impl Default for Tuning {
    fn default() -> Tuning {
        Tuning {
            coverage: true,
            samples: SAMPLES,
            cloud_half_steps: false,
            no_cloud_history: false,
            cloud_truth: false,
            haze_truth: false,

            no_cloud_resolve: false,
            no_cloud_weather: false,
            narrow: 0,
            prepass: None,
            hybrid: true,
            no_edges: false,
            solid_buildings: false,
            houses_full: false,
            depth_first: false,
            depth_timed: false,
            large_pixels: 0,
            city_room: 0,
            far_thin: false,
            far_crawl: false,
            no_sky_view: false,
            no_aerial_table: false,
            no_sun_shadow: false,
            roads_off: false,
            far_roads: false,
            roads_far: 0,
            roads_skip: false,
            terrain_flat: false,
            water_flat: false,
            no_shadows: false,
            no_aerial: false,
            no_pavement: false,
            no_landmarks: false,
            no_decks: false,
            no_lights: false,
            no_waves: false,
            pavement_flat: false,
            pavement_no_paint: false,
            no_mottle: false,
            no_spot: false,
            spot_once: false,
            no_hill_shadow: false,
            no_aircraft_shadow: false,
            no_landmark_shadow: false,
            no_cloud_shadow: false,
            roads_matt: false,
            mirror_samples: 8,
            cascade_size: shadow::CASCADE_SIZE,
            mirror_even: false,
            no_foam: false,
            water_no_clouds: false,
            mirror_unshadowed: false,
            water_no_glitter: false,
            water_no_body: false,
            foam_unread: false,
            water_counts: false,
            water_counts_second: false,
            water_no_terrain_shadow: false,
            water_no_aircraft_shadow: false,
            water_no_landmark_shadow: false,
            water_no_cloud_shadow: false,
            water_fixed_fetch: false,
            water_fixed_reflectance: false,
            water_no_seen: false,
            water_no_shadows: false,
            live_probe: 0,
            foam_fixed: false,
            foam_unlit: false,
            foam_linear: false,
            wave_bands: 0,
            wave_corners: 8,
            wave_reads_off: false,
            no_land_points: false,
            no_pools: false,
            no_windows: false,
            no_traffic: false,
            sky_all_round: false,
            near_roads: false,
            linear_picture: false,
            traffic_part: 0,
            light: Daylight::Dusk,
            no_day: false,
            no_dark: false,
            spare_late: false,
            no_terrain: false,
            no_buildings: false,
            no_casters: false,
            no_rotor_discs: false,
            rotor_shadow_off: false,
            no_glare: false,
            no_tables: false,
            no_meter: false,
            anisotropy: 16,
        }
    }
}

impl Tuning {
    /// What of it an adapter draws: the buildings' order timed only on
    /// a GPU that `buildings_order` is for, `timed` whether it times its
    /// passes.
    fn on(self, adapter: &wgpu::AdapterInfo, timed: bool) -> Tuning {
        Tuning { depth_timed: self.depth_timed && crate::buildings_order::may_time(adapter.vendor, timed), ..self }
    }

    /// It with a light that it may draw with: the dark is the hybrid
    /// scene's alone.
    fn lit(self) -> Tuning {
        let dark = self.light == Daylight::Dark && self.hybrid && !self.no_dark;
        Tuning { light: if self.light == Daylight::Dark && !dark { Daylight::Night } else { self.light }, ..self }
    }

    /// Whether what the depth-first scene draws with is made.
    fn depth_made(&self) -> bool {
        self.depth_first || self.depth_timed
    }

    /// Its scene's samples.
    pub fn scene_samples(&self) -> SceneSamples {
        match (self.hybrid, self.samples) {
            (true, _) => SceneSamples::Hybrid,
            (false, 1) => SceneSamples::One,
            (false, _) => SceneSamples::Four,
        }
    }

    /// The water's shader's variant (`WATER_VARIANTS`), if any: the first
    /// of its parts left out.
    fn water_variant(&self) -> Option<&'static str> {
        [
            (self.mirror_samples == 1, "MIRROR_ONE"),
            (self.mirror_even, "MIRROR_EVEN"),
            (self.no_foam, "FOAM_OFF"),
            (self.water_no_clouds, "WATER_NO_CLOUDS"),
            (self.mirror_unshadowed, "MIRROR_UNSHADOWED"),
            (self.water_no_glitter, "WATER_NO_GLITTER"),
            (self.water_no_body, "WATER_NO_BODY"),
            (self.foam_unread, "FOAM_UNREAD"),
            (self.water_counts, "WATER_COUNTS"),
            (self.water_no_terrain_shadow, "WATER_NO_TERRAIN_SHADOW"),
            (self.water_no_aircraft_shadow, "WATER_NO_AIRCRAFT_SHADOW"),
            (self.water_no_landmark_shadow, "WATER_NO_LANDMARK_SHADOW"),
            (self.water_no_cloud_shadow, "WATER_NO_CLOUD_SHADOW"),
            (self.water_fixed_fetch, "WATER_FIXED_FETCH"),
            (self.water_fixed_reflectance, "WATER_FIXED_REFLECTANCE"),
            (self.water_no_seen, "WATER_NO_SEEN"),
            (self.water_no_shadows, "WATER_NO_SHADOWS"),
            (self.foam_fixed, "FOAM_FIXED"),
            (self.foam_unlit, "FOAM_UNLIT"),
            (self.foam_linear, "FOAM_LINEAR"),
            (self.wave_corners == 1, "WAVES_ONE_CORNER"),
            (self.wave_reads_off, "WAVES_NO_READS"),
        ]
        .into_iter()
        .find_map(|(on, name)| on.then_some(name))
    }

    /// The shaders' bits: `TUNED_*` in common.wgsl.
    fn bits(&self) -> u32 {
        [self.roads_off, self.far_roads, self.near_roads, self.no_shadows, self.no_aerial, self.water_flat, self.no_waves, self.pavement_flat, self.pavement_no_paint, self.no_mottle, self.no_spot, self.no_hill_shadow, self.no_aircraft_shadow, self.no_landmark_shadow, self.no_cloud_shadow, self.roads_matt]
            .iter()
            .enumerate()
            .map(|(n, &on)| u32::from(on) << n)
            .sum::<u32>()
            | (8 / self.mirror_samples.clamp(2, 8)).trailing_zeros() << 16
            | self.wave_bands.min(7) << 21
            | [self.no_land_points, self.no_pools, self.no_windows].iter().enumerate().map(|(n, &on)| u32::from(on) << (18 + n)).sum::<u32>()
            | u32::from(self.cloud_half_steps) << 24
            | u32::from(self.water_counts_second) << 29
            | u32::from(self.no_cloud_history) << 25
            | u32::from(self.cloud_truth) << 27
            | u32::from(self.houses_full) << 28
            | u32::from(self.no_traffic) << 26
            | u32::from(self.sky_all_round) << 30
    }

    /// Whether `draw` is left out.
    fn leaves_out(&self, draw: Draw) -> bool {
        match draw {
            Draw::Pavement | Draw::PavementClear | Draw::PavementSharp | Draw::PavementDepth => self.no_pavement,
            Draw::Landmark | Draw::Placed | Draw::Plants | Draw::PlantsFar => self.no_landmarks,
            Draw::LandmarkLarge | Draw::BodiesUnder | Draw::PlantsLarge | Draw::PlantsUnder => self.no_landmarks || !self.hybrid,
            Draw::Bridges => self.no_decks,
            Draw::Lights | Draw::GlareSplat => self.no_lights,
            Draw::Terrain | Draw::OpenWater | Draw::Shore => self.no_terrain,
            Draw::SeaState => self.no_terrain,
            Draw::TerrainDepth => self.no_terrain,
            Draw::Buildings | Draw::BuildingsOpaque | Draw::BuildingsCheap => self.no_buildings || (self.hybrid && self.solid_buildings),
            Draw::BuildingsLarge | Draw::LargeUnder => self.no_buildings || !self.hybrid || self.solid_buildings,
            Draw::PavementUnder | Draw::PavementUnflag => self.no_pavement,
            Draw::LandUnder | Draw::OpenUnder | Draw::ShoreUnder => self.no_terrain,
            Draw::BuildingsSolid | Draw::SolidUnder => self.no_buildings || !self.hybrid,
            Draw::LandmarkWholeShadow | Draw::LandmarkShadow | Draw::TreesShadow | Draw::BuildingsFrontShadow | Draw::BuildingsShadow | Draw::BridgesShadow | Draw::LandmarkFaint | Draw::AircraftShadow => self.no_casters,
            Draw::RotorShadow | Draw::RotorDecal => self.no_casters || self.no_rotor_discs || self.rotor_shadow_off,
            Draw::Rotor => self.no_rotor_discs,
            Draw::Glare1 | Draw::Glare2 | Draw::Glare3 | Draw::Glare4 | Draw::Glare5 | Draw::Glare6 | Draw::GlareSum => self.no_glare,
            Draw::SkyView => self.no_tables || self.no_sky_view,
            Draw::Aerial => self.no_tables || self.no_aerial_table,
            Draw::SunShadow => self.no_tables || self.no_sun_shadow,
            Draw::CloudWeather => self.no_tables || self.no_cloud_weather,
            Draw::CloudResolve | Draw::RainResolve => self.no_cloud_resolve,
            Draw::MeterCells | Draw::Meter => self.no_meter,
            _ => false,
        }
    }
}

impl PaintShown {
    fn defines(self) -> &'static [&'static str] {
        match self {
            PaintShown::Lit => &[],
            PaintShown::Cover => &["PAINT_COVER"],
            PaintShown::Black => &["PAINT_COVER", "PAINT_BLACK"],
        }
    }
}

/// Something a pass draws into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Target {
    /// The atmosphere's tables: see atmosphere.wgsl.
    Transmittance,
    MultipleScattering,
    Irradiance,
    /// The partial sums the multiple scattering and the irradiance tables
    /// are summed from, a slice of their directions each
    /// (`Renderer::precompute_bands`): the light and the share scattered
    /// for the first, the irradiance for the second.
    MultipleScatteringLight,
    MultipleScatteringShare,
    IrradianceSlices,
    /// The sky seen from the water, and the share of it the sea
    /// reflects: see water.wgsl.
    WaterSky,
    WaterReflectance,
    SkyView,
    /// The haze volume: the light added and, beside it, the light let
    /// through. Copied together from the two its pass makes at once,
    /// each half of it, from one march (aerial_perspective.wgsl).
    Aerial,
    AerialAdded,
    AerialThrough,
    /// The terrain's heights around the camera, uploaded; what they hide
    /// of the sun; and the aircraft's shadow map.
    Heightfield,
    SunShadow,
    AircraftShadow,
    /// The landmarks' shadow maps, a layer for each cascade
    /// (`shadow`): the depth of what is drawn whole, and the share of
    /// the sunlight the faint parts in front of it let through.
    Cascades,
    CascadeCover,
    /// The scene's colour and depth, multisampled.
    SceneColor,
    SceneDepth,
    /// The scene's colour with its samples averaged.
    Scene,
    /// How far in front of the camera what the scene drew is, log2 of
    /// m: its samples, and averaged.
    SceneDistance,
    SceneDistanceResolved,
    /// The hybrid scene's (`Tuning::hybrid`): the solid surfaces' depth,
    /// one sample a pixel; and what is thin, its samples averaged, its
    /// colour and distance, to be laid over the solid ones.
    SceneSolid,
    SceneSolidDepth,
    SceneThin,
    SceneDistanceThin,
    /// The depth-first hybrid scene's (`depth_first`): for each pixel
    /// whose solid surface is the terrain's, the open water's or the
    /// shore's, what the solid pass writes there that its edges' pass
    /// reads: log2 of the distance in `.r` (`distance_out`), the water's
    /// share in `.g` (`WET_ALPHA`), and 1 in `.b`, 0 elsewhere
    /// (`Draw::LandUnder` and the rest); and the solid pass's own depth,
    /// in which the pixels left out are nearest of all (`Draw::ThinMask`).
    SolidUnder,
    SceneSolidMasked,
    /// Whether there is an edge between each pixel of the solid surfaces
    /// and the one to its right and below, and whether a far building's is
    /// there, as bits, for the edges' pass (`Draw::EdgeJumps`).
    EdgeJumps,
    /// The hybrid scene's rotors' discs, one sample a pixel: their light,
    /// exposed and compressed as the scene's is (`compressed`), by their
    /// cover, and their cover; laid over the
    /// scene with its clouds, lights and glare (composite.wgsl).
    RotorDisc,
    /// The open water's sea state, worked out before it is shaded
    /// (`sea_split`): its drawn slope and the drawn waves' slope
    /// variances, and the whitecaps' share (water_pass.wgsl, `fs_sea`).
    SeaSlopes,
    SeaFoam,
    /// The weather map: how much of the sky each cloud layer covers
    /// around the camera (cloud_weather.wgsl).
    CloudWeather,
    /// The rain at each place about the camera, and between the camera and
    /// it (rain_map.wgsl).
    RainCells,
    RainMap,
    /// The coarse level's maps, uploaded with the heightfield: where the
    /// marine layer reaches, and how far the wind has blown over water.
    Coarse,
    /// The clouds marched this frame, a ray for each block of
    /// `CLOUD_BLOCK` by `CLOUD_BLOCK` pixels: their light and transmittance, their distance and the
    /// scene's, and the samples taken, packed (cloud_march.wgsl).
    CloudMarch,
    /// The clouds at the picture's size, kept from frame to frame
    /// (cloud_resolve.wgsl), and the frame before's, copied.
    Clouds,
    CloudHistory,
    /// The scene's log-average luminance, in one pixel.
    Meter,
    /// What the meter reads, a texel a cell of its grid (meter.wgsl,
    /// `CELLS`): the cell's mean luminance, what its highlights are the
    /// brightest of, and its middle's; and in a row below them, the
    /// lights' veil where the eye looks.
    MeterCells,
    /// The lights' glare (`glare`): the splat and the levels of its
    /// pyramid, the first half the picture's size, each half the one
    /// before; and their sum, half the picture's size.
    Glare0,
    Glare1,
    Glare2,
    Glare3,
    Glare4,
    Glare5,
    Glare6,
    GlareSum,
    /// The canvas. The browser owns it, so it is not among `TARGETS`.
    Surface,
}

/// A render target the renderer owns.
struct TargetDesc {
    target: Target,
    label: &'static str,
    format: wgpu::TextureFormat,
    samples: u32,
    /// Width and height, pixels; None for the surface's, divided by
    /// `divisor`.
    size: Option<(u32, u32)>,
    /// Layers: 1 for a plain texture, more for an array of them that
    /// passes draw into a layer at a time.
    layers: u32,
    /// Divides the surface's size, for a target the size of the
    /// surface: 2 for one at half the picture's size; after it is
    /// multiplied by `multiplier`, for one that reaches beyond the
    /// picture (`GLARE_FIELD`).
    divisor: u32,
    multiplier: u32,
    /// Whether a later pass reads it as a texture.
    read: bool,
}

/// The clouds' format: four pairs of 16-bit floats.
const CLOUDS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Uint;

/// The tables' format: their values span many orders of magnitude, and
/// they are filtered when read.
const TABLE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The sizes of the atmosphere's tables, texels. Mirrored in
/// atmosphere.wgsl.
/// The tables of the atmosphere's light at its sixteen wavelengths are
/// several tiles side by side (atmosphere.wgsl): the transmittance two,
/// its colour and the columns it is through; the multiple scattering
/// four, of four wavelengths each; the irradiance five, four of them
/// and its colour.
const TRANSMITTANCE_SIZE: (u32, u32) = (2 * 256, 64);
const MULTIPLE_SCATTERING_SIZE: (u32, u32) = (4 * 64, 32);
const IRRADIANCE_SIZE: (u32, u32) = (5 * 64, 16);
const SKY_VIEW_SIZE: (u32, u32) = (192, 108);
/// The water's tables. Mirrored in water.wgsl: the sky from the water
/// is 32 tiles of 32 azimuths by 64 zenith angles across, one for each
/// angle of the light, in 6 rows, one for each height of the water.
const WATER_SKY_SIZE: (u32, u32) = (WATER_SKY_AZIMUTHS * WATER_SKY_LIGHTS, WATER_SKY_ZENITHS * WATER_SKY_HEIGHTS);
/// The water's sky table's tiles: azimuths and zeniths in each, lights
/// and heights of tiles (water.wgsl, `WATER_SKY_*`).
const WATER_SKY_AZIMUTHS: u32 = 32;
const WATER_SKY_ZENITHS: u32 = 64;
const WATER_SKY_LIGHTS: u32 = 32;
const WATER_SKY_HEIGHTS: u32 = 6;
const WATER_REFLECTANCE_SIZE: (u32, u32) = (64, 32);
/// The haze volume: this many slices of this many by this many rays,
/// side by side in one row.
const AERIAL_SIZE: u32 = 32;
const AERIAL_ATLAS: (u32, u32) = (2 * AERIAL_SIZE * AERIAL_SIZE, AERIAL_SIZE);

const fn table(target: Target, label: &'static str, size: (u32, u32)) -> TargetDesc {
    TargetDesc {
        target,
        label,
        format: TABLE_FORMAT,
        samples: 1,
        size: Some(size),
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    }
}

/// Divide the directions for multiple scattering and irradiance into eight slices (see `SLICES` in both shaders).
/// Each pixel takes at most 160 steps per scattering slice or 256 per irradiance slice.
const MULTIPLE_SCATTERING_SLICES: u32 = 8;
const IRRADIANCE_SLICES: u32 = 8;

/// A table's partial sums, its slices one under another, in 32-bit
/// floats, summed where they are read in the order they were made.
const fn slices(target: Target, label: &'static str, size: (u32, u32), slices: u32) -> TargetDesc {
    TargetDesc {
        target,
        label,
        format: wgpu::TextureFormat::Rgba32Float,
        samples: 1,
        size: Some((size.0, size.1 * slices)),
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    }
}

/// The two levels of the heightfield, one above the other.
const HEIGHTFIELD_TEXELS: (u32, u32) = (HEIGHTFIELD_SIZE as u32, 2 * HEIGHTFIELD_SIZE as u32);

/// The glow field: its levels one above the other, each half the last's
/// size, `GLOW_FIELD_SIZE` + half that + ... + 1 rows, from the left.
/// It is kept in the heightfield's table below the heights, the same
/// 16-bit floats on the same plane, so that it takes no binding of its
/// own: the meter's pipeline is at WebGPU's default sixteen textures
/// with it as it is.
const GLOW_FIELD_TEXELS: (u32, u32) = (crate::GLOW_FIELD_SIZE as u32, 2 * crate::GLOW_FIELD_SIZE as u32 - 1);
const _: () = assert!(GLOW_FIELD_TEXELS.0 <= HEIGHTFIELD_TEXELS.0, "the glow field fits the heightfield's width");

/// The heightfield's table: its two levels, and the glow field below
/// them; then the floodlit aprons (`floodlight`), the parts of each one
/// above the other (common.wgsl's `HEIGHTFIELD_ROWS`).
const HEIGHTFIELD_TABLE_TEXELS: (u32, u32) = (HEIGHTFIELD_TEXELS.0, APRON_ROW + (floodlight::KEPT * floodlight::PARTS * floodlight::ALONG) as u32);
const APRON_ROW: u32 = HEIGHTFIELD_TEXELS.1 + GLOW_FIELD_TEXELS.1;
const _: () = assert!(floodlight::ACROSS as u32 == HEIGHTFIELD_TEXELS.0, "an apron's field is as wide as the heightfield");

/// The aircraft's shadow map, texels square.
const AIRCRAFT_SHADOW_SIZE: u32 = 512;

/// The rotors' shadow, texels square: the aircraft shadow map's, in a
/// corner of a layer of the landmarks' cover (`rotor_through`,
/// common.wgsl, which reads the share by the two maps' sizes).
/// The smallest maps (`memory::cascades_within`) are as large.
const ROTOR_SHADOW_SIZE: u32 = AIRCRAFT_SHADOW_SIZE;

/// The landmarks' shadow maps' depth: 16 bits across a cube 50 m deep
/// in the finest cascade and 48 km in the coarsest, 0.8 mm and 0.7 m,
/// a thirtieth of a texel of each.
const CASCADE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth16Unorm;
/// The share of the sunlight let through, which is blended by
/// multiplying, in bytes: the faintest shadow kept is a 255th.
const CASCADE_COVER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
const CASCADE_TEXELS: (u32, u32) = (shadow::CASCADE_SIZE, shadow::CASCADE_SIZE);

/// The clouds' noise textures (`clouds::tables`), texels to a side: the
/// shapes and the detail, each with its mipmaps down to one texel.
const CLOUD_LOW: u32 = clouds::tables::LOW;
const CLOUD_HIGH: u32 = clouds::tables::HIGH;
const CLOUD_NOISE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The waves' tiles (`waves::tiles`): layers of signed bytes.
const WAVE_TILES_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Snorm;
const WAVE_TILE_LAYERS: u32 = (crate::waves::BANDS * crate::waves::tiles::LAYERS) as u32;
const WAVE_TILE_SIDE: u32 = crate::waves::tiles::SIDE as u32;

/// The weather map, texels to a side (`clouds::field::WeatherGrid`).
const CLOUD_WEATHER_SIZE: u32 = clouds::field::WEATHER_SIZE;
/// As `RAIN_MAP` in clouds.wgsl, and that three times.
const RAIN_CELLS_SIZE: (u32, u32) = (192, 48);
const RAIN_MAP_SIZE: (u32, u32) = (RAIN_CELLS_SIZE.0, 3 * RAIN_CELLS_SIZE.1);

/// The levels of a texture of `size` texels to a side down to one.
const fn mip_levels(size: u32) -> u32 {
    32 - size.leading_zeros()
}

const TARGETS: [TargetDesc; 49] = [
    table(Target::Transmittance, "transmittance", TRANSMITTANCE_SIZE),
    table(Target::MultipleScattering, "multiple scattering", MULTIPLE_SCATTERING_SIZE),
    table(Target::Irradiance, "irradiance", IRRADIANCE_SIZE),
    slices(Target::MultipleScatteringLight, "multiple scattering light, by slice", MULTIPLE_SCATTERING_SIZE, MULTIPLE_SCATTERING_SLICES),
    slices(Target::MultipleScatteringShare, "multiple scattering share, by slice", MULTIPLE_SCATTERING_SIZE, MULTIPLE_SCATTERING_SLICES),
    slices(Target::IrradianceSlices, "irradiance, by slice", IRRADIANCE_SIZE, IRRADIANCE_SLICES),
    table(Target::WaterSky, "water sky", WATER_SKY_SIZE),
    table(Target::WaterReflectance, "water reflectance", WATER_REFLECTANCE_SIZE),
    table(Target::SkyView, "sky view", SKY_VIEW_SIZE),
    table(Target::Aerial, "aerial perspective", AERIAL_ATLAS),
    table(Target::AerialAdded, "aerial perspective added", (AERIAL_ATLAS.0 / 2, AERIAL_ATLAS.1)),
    table(Target::AerialThrough, "aerial perspective let through", (AERIAL_ATLAS.0 / 2, AERIAL_ATLAS.1)),
    // Heights relative to the origin's, in 16-bit floats, which every
    // GPU filters: to a metre within 2 km of it, to 4 m at 8 km.
    TargetDesc {
        target: Target::Heightfield,
        label: "heightfield",
        format: wgpu::TextureFormat::R16Float,
        samples: 1,
        size: Some(HEIGHTFIELD_TABLE_TEXELS),
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    table(Target::SunShadow, "sun shadow", HEIGHTFIELD_TEXELS),
    TargetDesc {
        target: Target::AircraftShadow,
        label: "aircraft shadow",
        format: DEPTH_FORMAT,
        samples: 1,
        size: Some((AIRCRAFT_SHADOW_SIZE, AIRCRAFT_SHADOW_SIZE)),
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::Cascades,
        label: "cascades",
        format: CASCADE_FORMAT,
        samples: 1,
        size: Some(CASCADE_TEXELS),
        layers: shadow::CASCADES as u32,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::CascadeCover,
        label: "cascade cover",
        format: CASCADE_COVER_FORMAT,
        samples: 1,
        size: Some(CASCADE_TEXELS),
        layers: shadow::CASCADES as u32 + 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::SceneColor,
        label: "scene colour",
        format: HDR_FORMAT,
        samples: SAMPLES,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: false,
    },
    TargetDesc {
        target: Target::SceneDepth,
        label: "scene depth",
        format: DEPTH_FORMAT,
        samples: SAMPLES,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: false,
    },
    TargetDesc {
        target: Target::SceneSolid,
        label: "scene solid",
        format: HDR_FORMAT,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::SceneSolidDepth,
        label: "scene solid depth",
        format: DEPTH_FORMAT,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::SolidUnder,
        label: "solid under",
        format: HDR_FORMAT,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::EdgeJumps,
        label: "edge jumps",
        format: wgpu::TextureFormat::R8Unorm,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::SceneSolidMasked,
        label: "scene solid masked",
        format: DEPTH_FORMAT,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: false,
    },
    TargetDesc {
        target: Target::SceneThin,
        label: "scene thin",
        format: HDR_FORMAT,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::SeaSlopes,
        label: "sea slopes",
        format: wgpu::TextureFormat::Rgba16Float,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::SeaFoam,
        label: "sea foam",
        format: wgpu::TextureFormat::R16Float,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::RotorDisc,
        label: "rotor disc",
        // A byte a channel, in the scene's compressed form: what it holds
        // is dark and faint.
        format: wgpu::TextureFormat::Rgba8Unorm,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::SceneDistanceThin,
        label: "scene distance thin",
        format: wgpu::TextureFormat::Rgba16Float,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::Scene,
        label: "scene",
        format: HDR_FORMAT,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    // log2 of metres in 16-bit floats: to 0.07% of the distance; and the
    // luminance the meter reads, exposed, and the aircraft's own lights'
    // share of it (`distance_out`, common.wgsl).
    TargetDesc {
        target: Target::SceneDistance,
        label: "scene distance",
        format: wgpu::TextureFormat::Rgba16Float,
        samples: SAMPLES,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: false,
    },
    TargetDesc {
        target: Target::SceneDistanceResolved,
        label: "scene distance resolved",
        format: wgpu::TextureFormat::Rgba16Float,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    // Each layer's cover, 0 to 1, in 16-bit floats: to a thousandth.
    table(Target::CloudWeather, "cloud weather", (CLOUD_WEATHER_SIZE, CLOUD_WEATHER_SIZE)),
    // The rain about the camera (rain_map.wgsl).
    table(Target::RainCells, "rain cells", RAIN_CELLS_SIZE),
    table(Target::RainMap, "rain map", RAIN_MAP_SIZE),
    // The marine layer's reach and the fetch, over the coarse level:
    // `Renderer::set_coarse`. In 16-bit floats: heights to a metre or
    // two, kilometres to a metre at one and to 2 km at the 2,000 the
    // fetch is counted to.
    table(Target::Coarse, "coarse level", (HEIGHTFIELD_SIZE as u32, HEIGHTFIELD_SIZE as u32)),
    // The clouds' light, transmittance, their distance and the scene's,
    // and the samples taken, packed into whole
    // numbers (cloud_march.wgsl, cloud_resolve.wgsl): one texture to
    // read, where two would take a stage past WebGPU's default of 16.
    TargetDesc {
        target: Target::CloudMarch,
        label: "cloud march",
        format: CLOUDS_FORMAT,
        samples: 1,
        size: None,
        layers: 1,
        divisor: CLOUD_BLOCK,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::Clouds,
        label: "clouds",
        format: CLOUDS_FORMAT,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::CloudHistory,
        label: "cloud history",
        format: CLOUDS_FORMAT,
        samples: 1,
        size: None,
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    // Bytes. Chosen when WebGL2, since removed, had to read it back too;
    // a float format would now do, and would change the exposure's last
    // bits.
    TargetDesc {
        target: Target::Meter,
        label: "meter",
        format: wgpu::TextureFormat::Rgba8Unorm,
        samples: 1,
        size: Some((2, 1)),
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    TargetDesc {
        target: Target::MeterCells,
        label: "meter cells",
        format: wgpu::TextureFormat::Rg32Float,
        samples: 1,
        size: Some((METER_GRID.0, METER_GRID.1 + 1)),
        layers: 1,
        divisor: 1,
        multiplier: 1,
        read: true,
    },
    // The glare's light, exposed, and its mean for the meter, in 16-bit
    // floats (lights.wgsl, `GLARE_SPLAT`; glare.wgsl).
    glare_target(Target::Glare0, "glare 0", 2),
    glare_target(Target::Glare1, "glare 1", 4),
    glare_target(Target::Glare2, "glare 2", 8),
    glare_target(Target::Glare3, "glare 3", 16),
    glare_target(Target::Glare4, "glare 4", 32),
    glare_target(Target::Glare5, "glare 5", 64),
    glare_target(Target::Glare6, "glare 6", 128),
    // The sum over the picture alone, 16-bit, held to what that holds.
    TargetDesc { target: Target::GlareSum, label: "glare sum", format: wgpu::TextureFormat::Rgba16Float, samples: 1, size: None, layers: 1, divisor: 2, multiplier: 1, read: true },
];

/// The meter's grid of cells across the picture: `COLUMNS` and `ROWS`
/// in meter.wgsl.
const METER_GRID: (u32, u32) = (48, 27);

/// How much wider and taller than the picture the field the glare is
/// drawn over is, as a fraction: a quarter of the picture beyond each
/// edge, so that a light outside the picture veils it as one inside
/// does, as far as the glare reaches (`glare::REACH`, 160 pixels of the
/// 320 a quarter of 1280 is, and of 180 of 720). glare.wgsl and
/// lights.wgsl's `GLARE_FIELD`.
pub(crate) const GLARE_FIELD: (u32, u32) = (3, 2);

/// A level of the glare's pyramid, or their sum: the glare's field
/// (`GLARE_FIELD`) over `divisor`.
const fn glare_target(target: Target, label: &'static str, divisor: u32) -> TargetDesc {
    // The splat in 16-bit floats, which blend everywhere, scaled to keep
    // in them (lights.wgsl). The levels average it over ever more texels,
    // 4096 of the splat's at the sixth: in 16-bit floats a faint light's
    // share falls below what they hold, and the wide veil of the many
    // with it. They are 32-bit, drawn whole and unblended.
    let format = if divisor == 2 { wgpu::TextureFormat::Rgba16Float } else { wgpu::TextureFormat::Rgba32Float };
    TargetDesc { target, label, format, samples: 1, size: None, layers: 1, divisor: divisor * GLARE_FIELD.1, multiplier: GLARE_FIELD.0, read: true }
}

/// The levels of the glare's pyramid, first to last.
const GLARE_LEVELS: [Target; crate::glare::LEVELS] =
    [Target::Glare0, Target::Glare1, Target::Glare2, Target::Glare3, Target::Glare4, Target::Glare5, Target::Glare6];

fn target_desc(target: Target) -> Option<&'static TargetDesc> {
    TARGETS.iter().find(|desc| desc.target == target)
}

/// A target's format and sample count. The surface's format is the
/// browser's choice.
fn target_format(target: Target, surface: wgpu::TextureFormat) -> (wgpu::TextureFormat, u32) {
    target_desc(target).map_or((surface, 1), |desc| (format_of(desc), samples_of(desc)))
}

/// A target's size, pixels, when the surface is `width` by `height`.
fn target_size(target: Target, width: u32, height: u32) -> (u32, u32) {
    let (divisor, multiplier) = target_desc(target).map_or((1, 1), |desc| (desc.divisor, desc.multiplier));
    // The march has a ray for every block, the last partly off the
    // picture too, so that every pixel has rays of its own.
    let part = |n: u32| if target == Target::CloudMarch { (n * multiplier).div_ceil(divisor) } else { n * multiplier / divisor };
    target_desc(target).and_then(|desc| desc.size).unwrap_or((part(width).max(1), part(height).max(1)))
}

/// The bytes one sample of a format takes.
fn texel_bytes(format: wgpu::TextureFormat) -> u64 {
    let texel = format.block_copy_size(Some(wgpu::TextureAspect::DepthOnly));
    texel.or(format.block_copy_size(None)).unwrap_or(0) as u64
}

/// One kind of thing a pass draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Draw {
    /// The atmosphere's tables, each one triangle over its target.
    Transmittance,
    MultipleScattering,
    Irradiance,
    /// Their slices: `MULTIPLE_SCATTERING_SLICES`.
    MultipleScatteringSlices,
    IrradianceSlices,
    WaterSky,
    WaterReflectance,
    SkyView,
    Aerial,
    /// What the terrain hides of the sun, and the aircraft from the sun:
    /// its triangles but its rotors' blades, then the share of the light
    /// its rotors let through, as their discs (aircraft_shadow.wgsl).
    SunShadow,
    AircraftShadow,
    RotorShadow,
    /// The landmarks from the sun, into a cascade of their shadow maps:
    /// the parts drawn whole, then the faint ones (landmark_shadow.wgsl).
    /// First those that the map has whole wherever the sun is, without a
    /// `discard` (`Casting::whole`).
    LandmarkWholeShadow,
    LandmarkShadow,
    /// The trees of those, which need no fragment shader.
    TreesShadow,
    LandmarkFaint,
    /// The ordinary buildings that no part of is thinner than a texel, from
    /// the sun, all in one draw a cascade (`bridges`): as `TreesShadow`,
    /// without a `discard`. Before them those of the finest cascades that are
    /// all in front of the cube, by their faces towards the sun alone
    /// (`covers::Open`).
    BuildingsFrontShadow,
    BuildingsShadow,
    /// The map's bridges and the other buildings from the sun, all in one
    /// draw a cascade (`bridges`).
    BridgesShadow,
    Terrain,
    /// An airport's pavement where it covers whole pixels, its depth
    /// alone, before the terrain: what it hides of the terrain is not
    /// shaded (`pavement`, `DEPTH_ONLY`).
    PavementDepth,
    /// The terrain's triangles that are water all over, with the water's
    /// shader alone (water_pass.wgsl); and those of the shore, part land
    /// and part water, with the terrain's with the water's in it
    /// (terrain.wgsl, `SHORE`). `Terrain` draws the land.
    OpenWater,
    Shore,
    /// The open water's sea state, before the solid pass shades it
    /// (`sea_split`): its waves and whitecaps (water_pass.wgsl,
    /// `fs_sea`).
    SeaState,
    /// The hybrid scene's (`Tuning::hybrid`): its multisampled depth made
    /// the solid surfaces', and what is thin laid over them.
    DepthPrime,
    Compose,
    /// The solid surfaces' edges where their distance jumps, each pixel
    /// mixed with its neighbour across by how much of it the edge leaves
    /// that side (hybrid.wgsl, `EDGES`).
    Edges,
    /// The terrain's depth alone, before it is shaded, in the frames where
    /// that saves time (`terrain_order::depth_first`): then only the
    /// terrain, the open water and the shore in sight are shaded.
    TerrainDepth,
    /// An airport's pavement and paint, over the terrain: `pavement`.
    Pavement,
    /// The same without a landmark's shadow, where none can lie
    /// (`shadow::Shadows::None`). Drawn by `Pavement`, square by square in
    /// its order: the pass has it for its pipeline.
    PavementClear,
    /// The same without the search for how soft a landmark's shadow is, where
    /// it would find nothing (`shadow::Shadows::Sharp`). Drawn as `PavementClear`.
    PavementSharp,
    /// The aircraft. Its rotors' blades are among its triangles, drawn by
    /// it at rest, left out once they are drawn as their disc, and drawn
    /// apart in the hand-over between (`Blades`).
    Aircraft,
    /// The rotors' blades, at rest and in the hand-over to their disc, as
    /// much of them as they keep blended over what is behind, before the
    /// disc (aircraft.wgsl, `BLADES`).
    Blades,
    /// Air Combat's targets, and its tracers, flashes, fire and smoke
    /// (`crate::combat`, `OF_COMBAT`).
    Targets,
    Effects,
    /// The rotors as the disc their blades blur into turning, over all
    /// else, its cover blended (aircraft.wgsl, `ROTOR`).
    Rotor,
    /// The rotors' shadow laid over what is drawn solid, multiplied in
    /// (rotor_decal.wgsl).
    RotorDecal,
    /// The sky, where nothing else was drawn.
    Sky,
    /// Landmarks, blended over what is behind them: `landmark`.
    Landmark,
    /// Of those, in the hybrid scene, an airport's bodies that are large on
    /// screen (`BODY_PIXELS`): in its solid pass, with one sample, first, so
    /// that the ground they hide is not shaded. Its level faces take the
    /// water's side of the edges' pass (hybrid.wgsl), which smooths where a
    /// roof meets a wall or the ground.
    LandmarkLarge,
    /// The placed landmarks with nothing of their own to draw them by
    /// (`Landmark::batched`), blended as `Landmark` is: one draw for each
    /// prototype, from the landmarks' arena (`Renderer::placed`).
    Placed,
    /// Of those, the trees and the low plants: prototypes whose every face
    /// is a leaf (`PLANTS`), which are most of the triangles of a view over
    /// a town. The same shading, by a shader with nothing in it of panes,
    /// lamps or patterns (landmark.wgsl, `PLANTS`).
    Plants,
    /// Of those, the ones a few pixels wide (`FAR_PLANT`): lit at their
    /// corners, since most of their triangles cover a pixel or two.
    PlantsFar,
    /// Of those, in the hybrid scene, the ones large on screen
    /// (`PLANT_PIXELS`): in its solid pass, with one sample, first, so that
    /// the ground they hide is not shaded. The edges' pass smooths their
    /// outlines, which are distance jumps.
    PlantsLarge,
    /// The ordinary buildings, the tiles of the bridges' arena that are
    /// buildings, before the terrain: what is under them is not shaded.
    /// What a part covers of a pixel, where it is widened or fading, is
    /// which of the pixel's samples it covers (alpha to coverage), not a
    /// blend over what is behind, which is not drawn yet.
    Buildings,
    /// The tiles of buildings that cover all of every pixel they are
    /// drawn over this frame, none of them fading or thinner than a
    /// pixel (`Renderer::opaque_buildings`): the same, drawn first, with
    /// no samples to cover and so nothing to keep a tiled GPU from
    /// leaving what they hide unshaded.
    BuildingsOpaque,
    /// The houses small enough on screen to need no more than their
    /// faces' mean colours, lit (landmark.wgsl, `CHEAP`): cells of houses
    /// alone (`crate::bridges::CELL_GROUPS`) where even their nearest is
    /// `crate::HOUSE_CHEAP` pixels or fewer.
    BuildingsCheap,
    /// Of those, in the hybrid scene, the ones large on screen, at least
    /// `LARGE_PIXELS` across wherever they are drawn: in its solid pass,
    /// with one sample, first, so that the ground they hide is not shaded
    /// (`Renderer::opaque_buildings`). Its edges against what is behind
    /// are distance jumps, which the edge pass smooths; only buildings
    /// small on screen, which would flicker at one sample, stay in the
    /// thin pass with four.
    BuildingsLarge,
    /// Buildings in the hybrid scene's solid pass, with one sample a
    /// pixel, laid over the ground by their cover: the cells beyond
    /// `FAR_PIXEL`, or every building (`Tuning::solid_buildings`).
    BuildingsSolid,
    /// The map's bridges, all in one draw: `bridges`.
    Bridges,
    /// The depth-first hybrid scene's "scene under" pass (`depth_first`):
    /// the solid pass's depth, from the large and the far buildings', the
    /// pavement's where it covers whole pixels, the land's, the open water's and
    /// the shore's triangles, as that pass draws them; with, where the
    /// solid surface is the terrain's, what the solid pass writes there
    /// that its edges' pass reads (`Target::SolidUnder`); and that taken
    /// back where the pavement is drawn over it, blended.
    LargeUnder,
    /// The depth of an airport's large bodies there (`Draw::LandmarkLarge`).
    BodiesUnder,
    /// The large plants' (`Draw::PlantsLarge`).
    PlantsUnder,
    /// The far buildings' depth in the "scene under" pass, where they
    /// cover enough of a pixel to be drawn (`Draw::BuildingsSolid`).
    SolidUnder,
    PavementUnder,
    LandUnder,
    OpenUnder,
    ShoreUnder,
    PavementUnflag,
    /// The first draw of the depth-first solid pass: where the thin pass
    /// covers a pixel and its four neighbours whole, and its solid
    /// surface is the terrain's, the solid pass's depth made nearest of
    /// all, so that nothing of that pass shades it, and what the edges'
    /// pass reads written as the terrain would have (hybrid.wgsl, `MASK`).
    ThinMask,
    /// Where the solid surfaces' edges are, for the edges' pass to read
    /// (`Target::EdgeJumps`; hybrid.wgsl, `JUMPS`).
    EdgeJumps,
    /// Lights drawn as points: `lights`.
    Lights,
    Stars,
    /// The scene's average luminance.
    Meter,
    /// What the meter reads of each cell of its grid.
    MeterCells,
    /// The scene, through the tone curve.
    Tonemap,
    /// The drops of rain over the finished picture (`crate::rain`).
    Rain,
    /// The clouds with the rain below them, in place of `Clouds`.
    RainClouds,
    /// The clouds with rain, kept from frame to frame, in place of
    /// `CloudResolve`.
    RainResolve,
    /// The rain at each place about the camera, and between the camera and
    /// it.
    RainCells,
    RainMap,
    /// The weather map.
    CloudWeather,
    /// The clouds, marched.
    Clouds,
    /// The clouds, kept from frame to frame.
    CloudResolve,
    /// The lights' glare (`glare`): each light's splat into the first
    /// level of its pyramid, each halving, and the sum of the levels.
    GlareSplat,
    Glare1,
    Glare2,
    Glare3,
    Glare4,
    Glare5,
    Glare6,
    GlareSum,
}

/// The draws of Air Combat alone: free flight draws none of them.
const OF_COMBAT: [Draw; 2] = [Draw::Targets, Draw::Effects];

/// The draws of a sky that can rain alone.
const OF_RAIN: [Draw; 5] = [Draw::RainCells, Draw::RainMap, Draw::RainClouds, Draw::RainResolve, Draw::Rain];

/// Whether `draw`'s pipeline is made when a view first wants it, not at the
/// start: Air Combat's and the rain's in a page, which makes them aside while
/// the frames go on. A native program makes a pipeline there and then, and the
/// frame waits, so it makes all of them at the start.
fn waits(draw: Draw) -> bool {
    cfg!(target_arch = "wasm32") && (OF_COMBAT.contains(&draw) || OF_RAIN.contains(&draw))
}

const DRAWS: [Draw; 82] = [
    Draw::Transmittance,
    Draw::MultipleScatteringSlices,
    Draw::MultipleScattering,
    Draw::IrradianceSlices,
    Draw::Irradiance,
    Draw::WaterSky,
    Draw::WaterReflectance,
    Draw::SkyView,
    Draw::Aerial,
    Draw::SunShadow,
    Draw::AircraftShadow,
    Draw::RotorShadow,
    Draw::LandmarkWholeShadow,
    Draw::LandmarkShadow,
    Draw::TreesShadow,
    Draw::LandmarkFaint,
    Draw::BuildingsFrontShadow,
    Draw::BuildingsShadow,
    Draw::BridgesShadow,
    Draw::PavementDepth,
    Draw::Terrain,
    Draw::OpenWater,
    Draw::Shore,
    Draw::SeaState,
    Draw::TerrainDepth,
    Draw::DepthPrime,
    Draw::Compose,
    Draw::Edges,
    Draw::Pavement,
    Draw::PavementClear,
    Draw::PavementSharp,
    Draw::Aircraft,
    Draw::Blades,
    Draw::Targets,
    Draw::Effects,
    Draw::Rotor,
    Draw::RotorDecal,
    Draw::Sky,
    Draw::Landmark,
    Draw::LandmarkLarge,
    Draw::Plants,
    Draw::PlantsFar,
    Draw::PlantsLarge,
    Draw::Placed,
    Draw::Buildings,
    Draw::BuildingsOpaque,
    Draw::BuildingsCheap,
    Draw::BuildingsLarge,
    Draw::BuildingsSolid,
    Draw::Bridges,
    Draw::Lights,
    Draw::Stars,
    Draw::MeterCells,
    Draw::Meter,
    Draw::Tonemap,
    Draw::Rain,
    Draw::RainCells,
    Draw::RainMap,
    Draw::RainClouds,
    Draw::RainResolve,
    Draw::CloudWeather,
    Draw::Clouds,
    Draw::CloudResolve,
    Draw::GlareSplat,
    Draw::Glare1,
    Draw::Glare2,
    Draw::Glare3,
    Draw::Glare4,
    Draw::Glare5,
    Draw::Glare6,
    Draw::GlareSum,
    Draw::LargeUnder,
    Draw::BodiesUnder,
    Draw::PlantsUnder,
    Draw::SolidUnder,
    Draw::PavementUnder,
    Draw::LandUnder,
    Draw::OpenUnder,
    Draw::ShoreUnder,
    Draw::PavementUnflag,
    Draw::ThinMask,
    Draw::EdgeJumps,
];

impl Draw {
    /// The level of the glare's pyramid a halving makes.
    fn glare_level(self) -> Option<usize> {
        [Draw::Glare1, Draw::Glare2, Draw::Glare3, Draw::Glare4, Draw::Glare5, Draw::Glare6].iter().position(|&d| d == self).map(|n| n + 1)
    }

    fn name(self) -> &'static str {
        match self {
            Draw::Transmittance => "transmittance",
            Draw::MultipleScattering => "multiple scattering",
            Draw::MultipleScatteringSlices => "multiple scattering slices",
            Draw::IrradianceSlices => "irradiance slices",
            Draw::Irradiance => "irradiance",
            Draw::WaterSky => "water sky",
            Draw::WaterReflectance => "water reflectance",
            Draw::SkyView => "sky view",
            Draw::Aerial => "aerial perspective",
            Draw::SunShadow => "sun shadow",
            Draw::AircraftShadow => "aircraft shadow",
            Draw::RotorShadow => "rotor shadow",
            Draw::LandmarkWholeShadow => "landmark shadow, whole parts",
            Draw::LandmarkShadow => "landmark shadow",
            Draw::TreesShadow => "trees shadow",
            Draw::LandmarkFaint => "landmark shadow, faint parts",
            Draw::BuildingsFrontShadow => "buildings shadow, in front",
            Draw::BuildingsShadow => "buildings shadow",
            Draw::BridgesShadow => "bridges shadow",
            Draw::Terrain => "terrain",
            Draw::OpenWater => "open water",
            Draw::Shore => "shore",
            Draw::TerrainDepth => "terrain depth",
            Draw::SeaState => "sea state",
            Draw::DepthPrime => "depth prime",
            Draw::Compose => "compose",
            Draw::Edges => "edges",
            Draw::Pavement => "pavement",
            Draw::PavementClear => "pavement clear",
            Draw::PavementSharp => "pavement sharp",
            Draw::PavementDepth => "pavement depth",
            Draw::Aircraft => "aircraft",
            Draw::Blades => "blades",
            Draw::Targets => "targets",
            Draw::Effects => "effects",
            Draw::Rotor => "rotor",
            Draw::RotorDecal => "rotor decal",
            Draw::Sky => "sky",
            Draw::Landmark => "landmark",
            Draw::LandmarkLarge => "landmark large",
            Draw::Placed => "placed landmarks",
            Draw::Plants => "plants",
            Draw::PlantsFar => "plants far",
            Draw::PlantsLarge => "plants large",
            Draw::Buildings => "buildings",
            Draw::BuildingsOpaque => "buildings opaque",
            Draw::BuildingsCheap => "buildings cheap",
            Draw::BuildingsLarge => "buildings large",
            Draw::BuildingsSolid => "buildings solid",
            Draw::Bridges => "bridges",
            Draw::Lights => "lights",
            Draw::Stars => "stars",
            Draw::Meter => "meter",
            Draw::MeterCells => "meter cells",
            Draw::Tonemap => "tonemap",
            Draw::Rain => "rain",
            Draw::RainCells => "rain cells",
            Draw::RainMap => "rain map",
            Draw::RainClouds => "clouds and rain",
            Draw::RainResolve => "cloud and rain resolve",
            Draw::CloudWeather => "cloud weather",
            Draw::Clouds => "clouds",
            Draw::CloudResolve => "cloud resolve",
            Draw::GlareSplat => "glare splat",
            Draw::Glare1 => "glare 1",
            Draw::Glare2 => "glare 2",
            Draw::Glare3 => "glare 3",
            Draw::Glare4 => "glare 4",
            Draw::Glare5 => "glare 5",
            Draw::Glare6 => "glare 6",
            Draw::GlareSum => "glare sum",
            Draw::LargeUnder => "buildings large under",
            Draw::BodiesUnder => "landmark large under",
            Draw::PlantsUnder => "plants large under",
            Draw::SolidUnder => "buildings solid under",
            Draw::PavementUnder => "pavement depth under",
            Draw::LandUnder => "terrain under",
            Draw::OpenUnder => "open water under",
            Draw::ShoreUnder => "shore under",
            Draw::PavementUnflag => "pavement under",
            Draw::ThinMask => "thin mask",
            Draw::EdgeJumps => "edge jumps",
        }
    }

    /// The WGSL files its shader is put together from, in order.
    fn sources(self) -> &'static [&'static str] {
        // Everything lit has the clouds, which have the noise.
        match self {
            Draw::Transmittance => &["common", "atmosphere", "noise", "clouds", "lut", "transmittance"],
            Draw::MultipleScattering | Draw::MultipleScatteringSlices => &["common", "atmosphere", "noise", "clouds", "lut", "multiple_scattering"],
            Draw::Irradiance | Draw::IrradianceSlices => &["common", "atmosphere", "noise", "clouds", "lut", "irradiance"],
            Draw::WaterSky => &["common", "atmosphere", "noise", "clouds", "waves", "water", "lut", "water_sky"],
            Draw::WaterReflectance => &["common", "atmosphere", "noise", "clouds", "waves", "water", "lut", "water_reflectance"],
            Draw::SkyView => &["common", "atmosphere", "noise", "clouds", "lut", "sky_view"],
            Draw::Aerial => &["common", "atmosphere", "noise", "clouds", "lut", "aerial_perspective"],
            Draw::SunShadow => &["common", "atmosphere", "noise", "clouds", "lut", "sun_shadow"],
            Draw::AircraftShadow | Draw::RotorShadow => &["common", "atmosphere", "noise", "clouds", "aircraft_shadow"],
            Draw::RotorDecal => &["common", "atmosphere", "noise", "clouds", "rotor_decal"],
            Draw::LandmarkWholeShadow | Draw::LandmarkShadow | Draw::TreesShadow | Draw::LandmarkFaint | Draw::BuildingsFrontShadow | Draw::BuildingsShadow | Draw::BridgesShadow => {
                &["common", "atmosphere", "noise", "clouds", "materials", "parts", "landmark_shadow"]
            }
            // The waves' declarations for their tiles, where the land's
            // colour is too.
            Draw::Terrain => &["common", "atmosphere", "noise", "clouds", "waves", "materials", "traffic", "roads", "terrain"],
            Draw::OpenWater => &["common", "atmosphere", "noise", "clouds", "waves", "water", "materials", "traffic", "roads", "terrain", "water_pass"],
            Draw::Shore => &["common", "atmosphere", "noise", "clouds", "waves", "water", "materials", "traffic", "roads", "terrain"],
            Draw::TerrainDepth => &["common", "atmosphere", "noise", "clouds", "waves", "materials", "traffic", "roads", "terrain"],
            Draw::SeaState => &["common", "atmosphere", "noise", "clouds", "waves", "water", "materials", "traffic", "roads", "terrain", "water_pass"],
            Draw::DepthPrime | Draw::Compose | Draw::Edges | Draw::ThinMask | Draw::EdgeJumps => &["hybrid"],
            Draw::LandUnder | Draw::OpenUnder | Draw::ShoreUnder => &["common", "atmosphere", "noise", "clouds", "waves", "materials", "traffic", "roads", "terrain"],
            Draw::Pavement | Draw::PavementClear | Draw::PavementSharp | Draw::PavementDepth | Draw::PavementUnder | Draw::PavementUnflag => &["common", "atmosphere", "noise", "clouds", "materials", "traffic", "roads", "pavement"],
            Draw::Aircraft | Draw::Blades | Draw::Rotor => &["common", "atmosphere", "noise", "clouds", "aircraft"],
            Draw::Targets => &["common", "atmosphere", "noise", "clouds", "targets"],
            Draw::Effects => &["common", "atmosphere", "noise", "clouds", "effects"],
            Draw::Sky => &["common", "atmosphere", "noise", "clouds", "world"],
            Draw::Landmark | Draw::LandmarkLarge | Draw::Placed | Draw::Plants | Draw::PlantsFar | Draw::PlantsLarge | Draw::PlantsUnder | Draw::Buildings | Draw::BuildingsOpaque | Draw::BuildingsCheap | Draw::BuildingsLarge | Draw::BuildingsSolid | Draw::Bridges | Draw::LargeUnder | Draw::BodiesUnder | Draw::SolidUnder => &["common", "atmosphere", "noise", "clouds", "materials", "parts", "landmark"],
            Draw::Lights => &["common", "atmosphere", "noise", "clouds", "lights"],
            Draw::Stars => &["common", "atmosphere", "noise", "clouds", "stars"],
            Draw::Meter | Draw::MeterCells => &["common", "atmosphere", "noise", "clouds", "composite", "lut", "meter"],
            Draw::Tonemap => &["composite", "tonemap"],
            Draw::Rain => &["composite", "tonemap", "rain"],
            Draw::CloudWeather => &["common", "atmosphere", "noise", "clouds", "lut", "cloud_weather"],
            Draw::RainCells | Draw::RainMap => &["common", "atmosphere", "noise", "clouds", "lut", "rain_along", "cloud_march", "rain_map"],
            Draw::RainClouds => &["common", "atmosphere", "noise", "clouds", "lut", "rain_along", "cloud_march"],
            Draw::RainResolve => &["common", "atmosphere", "noise", "clouds", "lut", "rain_along", "cloud_resolve"],
            Draw::Clouds => &["common", "atmosphere", "noise", "clouds", "lut", "cloud_march"],
            Draw::CloudResolve => &["common", "atmosphere", "noise", "clouds", "lut", "cloud_resolve"],
            Draw::GlareSplat => &["common", "atmosphere", "noise", "clouds", "lights"],
            Draw::GlareSum => &["common", "atmosphere", "noise", "clouds", "glare"],
            Draw::Glare1 | Draw::Glare2 | Draw::Glare3 | Draw::Glare4 | Draw::Glare5 | Draw::Glare6 => &["glare"],
        }
    }

    /// Whether the draw shades every pixel of its target exactly once
    /// whatever the scene: a triangle over the whole of it that nothing
    /// can hide.
    fn fills_its_target(self) -> bool {
        !matches!(
            self,
            Draw::Terrain
                | Draw::PavementDepth
                | Draw::OpenWater
                | Draw::Shore
                | Draw::TerrainDepth
                | Draw::SeaState
                | Draw::Pavement
                | Draw::PavementClear
                | Draw::PavementSharp
                | Draw::Aircraft
                | Draw::Blades
                | Draw::Targets
                | Draw::Effects
                | Draw::Rain
                | Draw::Rotor
                | Draw::RotorDecal
                | Draw::Sky
                | Draw::Landmark
                | Draw::LandmarkLarge
                | Draw::Placed
                | Draw::Plants
                | Draw::PlantsFar
                | Draw::PlantsLarge
                | Draw::Buildings
                | Draw::BuildingsCheap
                | Draw::BuildingsOpaque
                | Draw::BuildingsLarge
                | Draw::BuildingsSolid
                | Draw::Bridges
                | Draw::Lights
                | Draw::GlareSplat
                | Draw::Stars
                | Draw::AircraftShadow
                | Draw::RotorShadow
                | Draw::LandmarkWholeShadow
                | Draw::LandmarkShadow
                | Draw::TreesShadow
                | Draw::LandmarkFaint
                | Draw::BuildingsFrontShadow
                | Draw::BuildingsShadow
                | Draw::BridgesShadow
                | Draw::LargeUnder
                | Draw::BodiesUnder
                | Draw::PlantsUnder
                | Draw::SolidUnder
                | Draw::PavementUnder
                | Draw::LandUnder
                | Draw::OpenUnder
                | Draw::ShoreUnder
                | Draw::PavementUnflag
                | Draw::ThinMask
        )
    }

    /// Its fragment shader's entry point: the open water's is in a
    /// module with the terrain's.
    fn fragment_entry(self) -> &'static str {
        match self {
            Draw::OpenWater => "fs_water",
            Draw::TerrainDepth => "fs_depth",
            Draw::SeaState => "fs_sea",
            Draw::Rain => "fs_rain",
            Draw::RainCells => "fs_cells",
            Draw::RainMap => "fs_map",
            Draw::LargeUnder | Draw::BodiesUnder | Draw::PlantsUnder | Draw::SolidUnder | Draw::LandUnder | Draw::OpenUnder | Draw::ShoreUnder | Draw::PavementUnflag => "fs_under",
            _ => "fs",
        }
    }

    /// Its vertex shader's entry point.
    fn vertex_entry(self) -> &'static str {
        match self {
            Draw::TerrainDepth => "vs_depth",
            Draw::SeaState => "vs_sea",
            Draw::LandUnder | Draw::OpenUnder | Draw::ShoreUnder => "vs_under",
            Draw::ThinMask => "vs_mask",
            Draw::Rain => "vs_rain",
            _ => "vs",
        }
    }

    /// The names defined for its shader besides those of every draw
    /// (`defines`).
    fn own_defines(self) -> &'static [&'static str] {
        match self {
            Draw::Landmark => &["PLACED", "DECK_PAINT", "BILLBOARD_ART"],
            // A body has neither painted decks nor billboards.
            Draw::LandmarkLarge => &["PLACED", "DRY"],
            Draw::Placed => &["BATCH", "PLACED"],
            Draw::Plants => &["BATCH", "PLACED", "PLANTS"],
            Draw::PlantsFar => &["BATCH", "PLACED", "PLANTS", "FAR"],
            Draw::PlantsLarge => &["BATCH", "PLACED", "PLANTS", "DRY"],
            Draw::LandmarkWholeShadow => &["BATCH", "PLACED", "DEPTH_ALONE"],
            Draw::LandmarkShadow => &["BATCH", "PLACED"],
            Draw::TreesShadow => &["BATCH", "PLACED", "DEPTH_ALONE", "WHOLE_TREES"],
            Draw::LandmarkFaint => &["BATCH", "FADED", "PLACED", "DECK_PAINT"],
            // The bridges are landmarks drawn many at once.
            Draw::Bridges => &["BATCH", "DECK_PAINT"],
            Draw::BuildingsFrontShadow | Draw::BuildingsShadow => &["BATCH", "DEPTH_ALONE"],
            Draw::BridgesShadow => &["BATCH"],
            // The buildings share the bridges' tables, not their materials
            // (`BUILDING`): neither's shader has the other's branches in it,
            // which cost the Deck's GPU registers, and so threads, at every
            // pixel, whether or not a pixel takes them.
            Draw::Buildings => &["BATCH", "BUILDING", "COVERAGE"],
            Draw::BuildingsCheap => &["BATCH", "BUILDING", "COVERAGE", "CHEAP"],
            Draw::BuildingsOpaque => &["BATCH", "BUILDING"],
            Draw::BuildingsSolid => &["BATCH", "BUILDING", "SOLID"],
            // In the solid pass, whose colour's alpha is the water's share
            // for the edges' pass (hybrid.wgsl): none.
            Draw::BuildingsLarge => &["BATCH", "BUILDING", "DRY"],
            Draw::Shore => &["SHORE"],
            Draw::DepthPrime => &["PRIME"],
            Draw::Edges => &["EDGES"],
            Draw::Compose => &["COMPOSE"],
            Draw::GlareSplat => &["GLARE_SPLAT"],
            Draw::GlareSum => &["GLARE_SUM"],
            Draw::Glare1 => &["GLARE_FIRST"],
            Draw::MultipleScatteringSlices | Draw::IrradianceSlices => &["SLICES"],
            Draw::MeterCells => &["CELLS"],
            // The same source as the pavement's depth in the solid pass:
            // the same depth, to the bit.
            Draw::PavementDepth | Draw::PavementUnder => &["DEPTH_ONLY"],
            Draw::PavementUnflag => &["UNDER"],
            Draw::PavementClear => &["CLEAR"],
            Draw::PavementSharp => &["SHARP"],
            Draw::LargeUnder => &["BATCH", "BUILDING", "DRY", "UNDER"],
            Draw::BodiesUnder => &["PLACED", "DRY", "UNDER"],
            Draw::PlantsUnder => &["BATCH", "PLACED", "PLANTS", "DRY", "UNDER"],
            Draw::SolidUnder => &["BATCH", "BUILDING", "SOLID", "UNDER"],
            Draw::LandUnder => &["UNDER"],
            Draw::OpenUnder => &["UNDER", "UNDER_OPEN"],
            Draw::ShoreUnder => &["UNDER", "UNDER_SHORE"],
            Draw::ThinMask => &["MASK"],
            Draw::EdgeJumps => &["EDGES", "JUMPS"],
            Draw::Blades => &["BLADES"],
            Draw::RotorShadow => &["ROTOR"],
            Draw::Rotor => &["ROTOR"],
            Draw::RainClouds | Draw::RainCells | Draw::RainMap | Draw::RainResolve => &["RAIN"],
            _ => &[],
        }
    }

    /// The tables it may read. The frame's bind group has them all; a
    /// draw that fills one is given a stand-in for it and for those
    /// made after it.
    fn stage(self) -> Stage {
        match self {
            Draw::Transmittance => Stage::Transmittance,
            Draw::MultipleScattering | Draw::MultipleScatteringSlices => Stage::MultipleScattering,
            Draw::Irradiance | Draw::IrradianceSlices => Stage::Irradiance,
            Draw::WaterSky => Stage::WaterSky,
            Draw::WaterReflectance => Stage::WaterReflectance,
            Draw::SkyView => Stage::SkyView,
            Draw::Aerial => Stage::Aerial,
            Draw::SunShadow => Stage::SunShadow,
            Draw::AircraftShadow | Draw::RotorShadow => Stage::AircraftShadow,
            Draw::LandmarkWholeShadow | Draw::LandmarkShadow | Draw::TreesShadow | Draw::LandmarkFaint | Draw::BuildingsFrontShadow | Draw::BuildingsShadow | Draw::BridgesShadow => Stage::Cascades,
            _ => Stage::Scene,
        }
    }
}

/// How far the tables are made, for the draw that is to read them: each
/// stage reads those of the stages before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Transmittance,
    MultipleScattering,
    Irradiance,
    WaterSky,
    WaterReflectance,
    SkyView,
    Aerial,
    SunShadow,
    AircraftShadow,
    Cascades,
    Scene,
}

const STAGES: [Stage; 11] = [
    Stage::Transmittance,
    Stage::MultipleScattering,
    Stage::Irradiance,
    Stage::WaterSky,
    Stage::WaterReflectance,
    Stage::SkyView,
    Stage::Aerial,
    Stage::SunShadow,
    Stage::AircraftShadow,
    Stage::Cascades,
    Stage::Scene,
];

/// When a pass runs.
#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    /// Every frame.
    Always,
    /// Once, when the renderer starts and when its shaders change: what
    /// it draws depends on nothing else.
    Once,
}

/// A render pass: what it draws, in order, and into what.
struct Pass {
    name: &'static str,
    colors: &'static [Target],
    /// Where each colour's samples are averaged into, for colours with
    /// several, in order: none, or one for each colour.
    resolve: &'static [Target],
    depth: Option<Target>,
    draws: &'static [Draw],
    when: When,
    /// The layer of its targets it draws into, for targets that have
    /// several.
    layer: Option<u32>,
}

/// Whether a pass's depth is the scene's, reversed (`FARTHEST`), or a
/// shadow map's: 0 nearest the sun to 1 farthest, kept for later passes
/// to read.
fn is_shadow_map(pass: &Pass) -> bool {
    matches!(pass.depth, Some(Target::AircraftShadow | Target::Cascades))
}

const fn table_pass(name: &'static str, colors: &'static [Target], draws: &'static [Draw], when: When) -> Pass {
    Pass {
        name,
        colors,
        resolve: &[],
        depth: None,
        draws,
        when,
        layer: None,
    }
}

/// A cascade of the landmarks' shadow maps.
const fn cascade_pass(name: &'static str, layer: u32) -> Pass {
    Pass {
        name,
        colors: &[Target::CascadeCover],
        resolve: &[],
        depth: Some(Target::Cascades),
        // The faint parts after every whole one, whose depth they are
        // tested against.
        draws: &[Draw::BuildingsFrontShadow, Draw::BuildingsShadow, Draw::LandmarkWholeShadow, Draw::LandmarkShadow, Draw::TreesShadow, Draw::BridgesShadow, Draw::LandmarkFaint],
        when: When::Always,
        layer: Some(layer),
    }
}

/// The names of the cascades' passes: `perf::SHADOW_CASCADE` and the
/// cascade's number.
const CASCADE_PASSES: [&str; shadow::CASCADES] = ["shadow cascade 0", "shadow cascade 1", "shadow cascade 2", "shadow cascade 3", "shadow cascade 4"];

/// The frame. Post effects are passes to come.
const PASSES: [Pass; 46] = [
    // The atmosphere's own tables, which depend on nothing but what it
    // is made of.
    table_pass("transmittance", &[Target::Transmittance], &[Draw::Transmittance], When::Once),
    // Each in slices of its directions, then summed: `MULTIPLE_SCATTERING_SLICES`.
    table_pass("multiple scattering slices", &[Target::MultipleScatteringLight, Target::MultipleScatteringShare], &[Draw::MultipleScatteringSlices], When::Once),
    table_pass("multiple scattering", &[Target::MultipleScattering], &[Draw::MultipleScattering], When::Once),
    table_pass("irradiance slices", &[Target::IrradianceSlices], &[Draw::IrradianceSlices], When::Once),
    table_pass("irradiance", &[Target::Irradiance], &[Draw::Irradiance], When::Once),
    // The water's, which depend on that and on nothing else.
    table_pass("water sky", &[Target::WaterSky], &[Draw::WaterSky], When::Once),
    table_pass("water reflectance", &[Target::WaterReflectance], &[Draw::WaterReflectance], When::Once),
    // The sky and the haze, from where the camera is.
    table_pass("sky view", &[Target::SkyView], &[Draw::SkyView], When::Always),
    table_pass(
        "aerial perspective",
        &[Target::AerialAdded, Target::AerialThrough],
        &[Draw::Aerial],
        When::Always,
    ),
    // The weather map, which the clouds' shadows and the clouds read.
    table_pass("cloud weather", &[Target::CloudWeather], &[Draw::CloudWeather], When::Always),
    // The rain below them, for the clouds with rain.
    table_pass("rain cells", &[Target::RainCells], &[Draw::RainCells], When::Always),
    table_pass("rain map", &[Target::RainMap], &[Draw::RainMap], When::Always),
    // The shadows of the hills, the clouds and the aircraft.
    table_pass("sun shadow", &[Target::SunShadow], &[Draw::SunShadow], When::Always),
    Pass {
        name: "aircraft shadow",
        resolve: &[],
        colors: &[],
        depth: Some(Target::AircraftShadow),
        draws: &[Draw::AircraftShadow],
        when: When::Always,
        layer: None,
    },
    // The share of the sunlight the rotors let through, over the same
    // square, in the layer of the landmarks' cover past their cascades':
    // a texture of its own would be the terrain's seventeenth, past
    // WebGPU's sixteen.
    Pass {
        name: "rotor shadow",
        colors: &[Target::CascadeCover],
        resolve: &[],
        depth: None,
        draws: &[Draw::RotorShadow],
        when: When::Always,
        layer: Some(shadow::CASCADES as u32),
    },
    // The landmarks', a cascade at a time.
    cascade_pass(CASCADE_PASSES[0], 0),
    cascade_pass(CASCADE_PASSES[1], 1),
    cascade_pass(CASCADE_PASSES[2], 2),
    cascade_pass(CASCADE_PASSES[3], 3),
    cascade_pass(CASCADE_PASSES[4], 4),
    // The world in linear light. Opaque surfaces first, then the sky, so
    // that hidden fragments are rejected by depth before they are shaded;
    // then the landmarks, whose thin parts are blended with whatever is
    // behind them, the sky included; the lights that are points over
    // all of it; the stars last, where nothing is.
    Pass {
        name: "scene",
        colors: &[Target::SceneColor, Target::SceneDistance],
        resolve: &[Target::Scene, Target::SceneDistanceResolved],
        depth: Some(Target::SceneDepth),
        draws: &[Draw::BuildingsOpaque, Draw::Buildings, Draw::BuildingsCheap, Draw::PavementDepth, Draw::TerrainDepth, Draw::Terrain, Draw::OpenWater, Draw::Shore, Draw::Pavement, Draw::Aircraft, Draw::Targets, Draw::Sky, Draw::Landmark, Draw::Plants, Draw::PlantsFar, Draw::Placed, Draw::Bridges, Draw::Lights, Draw::Stars, Draw::Effects, Draw::Blades, Draw::Rotor],
        when: When::Always,
        layer: None,
    },
    // The rotors' shadow over all the scene pass drew, which is what has
    // its distance written: the aircraft too, which then does not shade
    // its own (`SELF_ROTOR_SHADOW`).
    Pass {
        name: "rotor decal, one pass",
        colors: &[Target::Scene],
        resolve: &[],
        depth: None,
        draws: &[Draw::RotorDecal],
        when: When::Always,
        layer: None,
    },
    // The hybrid scene (`Tuning::hybrid`), in place of the one above: the
    // solid surfaces with one sample a pixel, and their depth kept; what
    // is thin with four, over a depth primed with the solid surfaces',
    // its samples averaged with their coverage; and that laid over the
    // solid surfaces, colour and distance alike.
    // The open water's sea state (`sea_split`), for the solid
    // pass to shade: its waves and whitecaps where it is nearest. Into
    // the solid pass's depth, which that pass clears again. Not the
    // land's depth first, to hide what it hides of the sea: on the M1
    // Pro that was as fast or 0.4 ms slower (2026-12-01).
    Pass {
        name: "sea state",
        colors: &[Target::SeaSlopes, Target::SeaFoam],
        resolve: &[],
        depth: Some(Target::SceneSolidDepth),
        draws: &[Draw::SeaState],
        when: When::Always,
        layer: None,
    },
    // The depth-first hybrid scene's (`depth_first`): the solid pass's
    // depth alone, which the thin pass is primed from and the lights and
    // the rotors' discs read, and what its edges' pass reads of the
    // terrain where the solid pass will leave it out.
    Pass {
        name: "scene under",
        colors: &[Target::SolidUnder],
        resolve: &[],
        depth: Some(Target::SceneSolidDepth),
        draws: &[Draw::LargeUnder, Draw::BodiesUnder, Draw::PlantsUnder, Draw::SolidUnder, Draw::PavementUnder, Draw::LandUnder, Draw::OpenUnder, Draw::ShoreUnder, Draw::PavementUnflag],
        when: When::Always,
        layer: None,
    },
    // The far buildings are laid over what is behind them by their
    // cover (`Draw::BuildingsSolid`), so the sky is drawn before them:
    // against the sky they would be laid over the cleared target.
    Pass {
        name: "scene solid",
        colors: &[Target::SceneSolid, Target::SceneDistanceResolved],
        resolve: &[],
        depth: Some(Target::SceneSolidDepth),
        draws: &[Draw::BuildingsLarge, Draw::LandmarkLarge, Draw::PlantsLarge, Draw::PavementDepth, Draw::TerrainDepth, Draw::Terrain, Draw::OpenWater, Draw::Shore, Draw::Pavement, Draw::PavementClear, Draw::PavementSharp, Draw::Sky, Draw::BuildingsSolid, Draw::Stars],
        when: When::Always,
        layer: None,
    },
    Pass {
        name: "scene thin",
        colors: &[Target::SceneColor, Target::SceneDistance],
        resolve: &[Target::SceneThin, Target::SceneDistanceThin],
        depth: Some(Target::SceneDepth),
        draws: &[Draw::DepthPrime, Draw::BuildingsOpaque, Draw::Buildings, Draw::BuildingsCheap, Draw::Aircraft, Draw::Targets, Draw::Landmark, Draw::Plants, Draw::PlantsFar, Draw::Placed, Draw::Bridges, Draw::Blades],
        when: When::Always,
        layer: None,
    },
    // The depth-first hybrid scene's solid pass, after the thin one: the
    // same draws, into a depth of its own, which the thin pass's cover
    // makes nearest of all first where it hides the pixel whole
    // (`Draw::ThinMask`).
    Pass {
        name: "scene solid",
        colors: &[Target::SceneSolid, Target::SceneDistanceResolved],
        resolve: &[],
        depth: Some(Target::SceneSolidMasked),
        draws: &[Draw::ThinMask, Draw::BuildingsLarge, Draw::LandmarkLarge, Draw::PlantsLarge, Draw::PavementDepth, Draw::TerrainDepth, Draw::Terrain, Draw::OpenWater, Draw::Shore, Draw::Pavement, Draw::PavementClear, Draw::PavementSharp, Draw::Sky, Draw::BuildingsSolid, Draw::Stars],
        when: When::Always,
        layer: None,
    },
    // The hybrid scene in the dark (`Daylight::Dark`), in place of its solid pass,
    // its thin one and the composition: all of it with one sample a pixel.
    // What covers its pixels whole first, the buildings and the aircraft
    // before the ground, which is then not shaded behind them; what is
    // blended by its cover after the ground and the sky it is laid over.
    // The edges' pass then smooths the edges of all of it.
    Pass {
        name: "scene dark",
        colors: &[Target::SceneSolid, Target::SceneDistanceResolved],
        resolve: &[],
        depth: Some(Target::SceneSolidDepth),
        draws: &[Draw::BuildingsLarge, Draw::BuildingsOpaque, Draw::Aircraft, Draw::Targets, Draw::LandmarkLarge, Draw::PlantsLarge, Draw::PavementDepth, Draw::TerrainDepth, Draw::Terrain, Draw::OpenWater, Draw::Shore, Draw::Pavement, Draw::Sky, Draw::BuildingsSolid, Draw::Buildings, Draw::BuildingsCheap, Draw::Landmark, Draw::Plants, Draw::PlantsFar, Draw::Placed, Draw::Bridges, Draw::Blades, Draw::Stars],
        when: When::Always,
        layer: None,
    },
    // Where the solid surfaces' edges are, once for each pixel: their pass
    // reads it for every step of every run it follows.
    Pass {
        name: "scene jumps",
        colors: &[Target::EdgeJumps],
        resolve: &[],
        depth: None,
        draws: &[Draw::EdgeJumps],
        when: When::Always,
        layer: None,
    },
    Pass {
        name: "scene edges",
        colors: &[Target::Scene],
        resolve: &[],
        depth: None,
        // And the rotors' shadow over what is drawn solid, multiplied
        // into it in place, before what is thin is laid over it: the
        // aircraft shades its own (`rotor_through`).
        draws: &[Draw::Edges, Draw::RotorDecal],
        when: When::Always,
        layer: None,
    },
    Pass {
        name: "scene compose",
        colors: &[Target::Scene, Target::SceneDistanceResolved],
        resolve: &[],
        depth: None,
        draws: &[Draw::Compose],
        when: When::Always,
        layer: None,
    },
    // The lights drawn as points, over what is composed, with one sample
    // a pixel: their light screened over it and what the meter reads of
    // them added, as the one scene pass draws them (the four-sample
    // thin pass could not: its alpha is how much of a pixel it covers,
    // which the composition lays over the solid surfaces by). Hidden by
    // the solid surfaces' depth, and by what the thin pass covers in
    // front of them (lights.wgsl).
    Pass {
        name: "scene lights",
        colors: &[Target::Scene, Target::SceneDistanceResolved],
        resolve: &[],
        depth: Some(Target::SceneSolidDepth),
        draws: &[Draw::Lights],
        when: When::Always,
        layer: None,
    },
    // The rotors' discs, with one sample a pixel, into a target of their
    // own: laid over the scene after its clouds, its lights and their
    // glare (composite.wgsl), which are behind them. Hidden by the solid
    // surfaces' depth, and by what the thin pass covers in front of them,
    // as the lights are. Not drawn when no disc is (`disc_drawn`).
    Pass {
        name: "rotor disc",
        colors: &[Target::RotorDisc],
        resolve: &[],
        // No depth attachment: loading the whole of it cost the M1 Pro
        // more than the discs; each fragment reads the solid depth at its
        // own pixel instead (aircraft.wgsl, `DISC_LAYER`).
        depth: None,
        // And before them Air Combat's tracers, flashes, fire and smoke,
        // which the clouds behind them would otherwise be laid over.
        draws: &[Draw::Effects, Draw::Rotor],
        when: When::Always,
        layer: None,
    },
    // The lights' glare beyond their own quads (`glare`): each light not
    // hidden splatted into the first level of a pyramid, the pyramid
    // halved, and the levels summed, at a cost that does not grow with
    // how many lights there are.
    table_pass("glare splat", &[Target::Glare0], &[Draw::GlareSplat], When::Always),
    table_pass("glare 1", &[Target::Glare1], &[Draw::Glare1], When::Always),
    table_pass("glare 2", &[Target::Glare2], &[Draw::Glare2], When::Always),
    table_pass("glare 3", &[Target::Glare3], &[Draw::Glare3], When::Always),
    table_pass("glare 4", &[Target::Glare4], &[Draw::Glare4], When::Always),
    table_pass("glare 5", &[Target::Glare5], &[Draw::Glare5], When::Always),
    table_pass("glare 6", &[Target::Glare6], &[Draw::Glare6], When::Always),
    table_pass("glare sum", &[Target::GlareSum], &[Draw::GlareSum], When::Always),
    // The clouds in front of what the scene drew: a ray for each block
    // of `CLOUD_BLOCK` by `CLOUD_BLOCK` pixels, then every pixel, from the frames before where
    // it was not its turn; then kept for the next frame (`render`).
    table_pass("clouds", &[Target::CloudMarch], &[Draw::Clouds, Draw::RainClouds], When::Always),
    table_pass("cloud resolve", &[Target::Clouds], &[Draw::CloudResolve, Draw::RainResolve], When::Always),
    // How much light falls where the camera is, for the exposure of the
    // frames to come.
    table_pass("meter cells", &[Target::MeterCells], &[Draw::MeterCells], When::Always),
    table_pass("meter", &[Target::Meter], &[Draw::Meter], When::Always),
    // The scene as the display shows it.
    Pass {
        name: "tonemap",
        colors: &[Target::Surface],
        resolve: &[],
        depth: None,
        draws: &[Draw::Tonemap, Draw::Rain],
        when: When::Always,
        layer: None,
    },
];

/// The passes of every frame, in order, in the dark (`Daylight::Dark`) or not.
fn frame_passes(dark: bool) -> impl Iterator<Item = &'static Pass> {
    PASSES.iter().filter(move |pass| pass.when == When::Always && drawn_now(pass, dark))
}

/// Every draw of the scene as it may be drawn now (`made_now`), once, in
/// the order a frame draws them: the tables first, then the shadows,
/// the scene, and what is laid over it; but for those that wait to be
/// wanted (`waits`).
/// The order the start asks for their pipelines in.
fn frame_order() -> Vec<Draw> {
    let mut order: Vec<Draw> = Vec::new();
    for pass in PASSES.iter().filter(|pass| made_now(pass)) {
        for &draw in pass.draws {
            if !order.contains(&draw) && !waits(draw) {
                order.push(draw);
            }
        }
    }
    order
}

/// How often the start says how its pipelines are coming, ms.
const HEARTBEAT_MS: f64 = 5000.0;

/// Whether a pass is drawn as the scene is drawn now: the one scene pass,
/// or the hybrid's (`Tuning::hybrid`), in the dark or not.
fn drawn_now(pass: &Pass, dark: bool) -> bool {
    let of_hybrid = matches!(pass.name, "scene jumps" | "scene edges" | "scene lights" | "rotor disc");
    match pass.name {
        "scene" | "rotor decal, one pass" => !hybrid(),
        "sea state" => sea_split(),
        "scene under" => !dark && depth_first(),
        // The one solid pass or the other (`depth_first`).
        "scene dark" => hybrid() && dark,
        "scene thin" | "scene compose" => hybrid() && !dark,
        "scene solid" => hybrid() && !dark && (pass.depth == Some(Target::SceneSolidMasked)) == depth_first(),
        _ => !of_hybrid || hybrid(),
    }
}

/// Whether a pass is drawn now, or may be at any frame, its pipelines
/// and targets made (`depth_made`; either of the hybrid's, by the light).
fn made_now(pass: &Pass) -> bool {
    drawn_now(pass, false)
        || (hybrid() && matches!(pass.name, "scene thin" | "scene compose" | "scene dark"))
        || (hybrid() && pass.name == "scene solid" && pass.depth == Some(Target::SceneSolidDepth))
        || (depth_made() && matches!(pass.name, "scene under" | "scene solid"))
}

/// The pass a draw belongs to: as it is drawn now, if it is.
fn pass_of(draw: Draw) -> &'static Pass {
    let of = |made: fn(&Pass) -> bool| PASSES.iter().find(|pass| made(pass) && pass.draws.contains(&draw));
    of(|pass| drawn_now(pass, false))
        .or_else(|| of(made_now))
        .expect("every draw is in a pass")
}

/// The pass whose targets `draw`'s pipeline is made for in `light`: in the
/// dark what is thin is drawn into the solid surfaces' (`DARK_DRAWS`).
fn pass_in(draw: Draw, light: Daylight) -> &'static Pass {
    let thin = hybrid() && DARK_DRAWS.contains(&draw);
    let name = if light == Daylight::Dark { "scene dark" } else { "scene thin" };
    PASSES.iter().find(|pass| thin && pass.name == name).unwrap_or_else(|| pass_of(draw))
}

/// What a pass writes, before anything is drawn: the size of its first
/// colour target, and the bytes of every sample of every target it
/// writes, each written once. The surface is `width` by `height`.
fn pass_stats(pass: &Pass, surface: wgpu::TextureFormat, width: u32, height: u32) -> PassStats {
    let pixels = |target: Target| {
        let (w, h) = target_size(target, width, height);
        w as u64 * h as u64
    };
    let bytes = |target: Target| {
        let (format, samples) = target_format(target, surface);
        pixels(target) * samples as u64 * texel_bytes(format)
    };
    let written = pass.colors.iter().copied().chain(pass.resolve.iter().copied()).chain(pass.depth);
    let first = pass.colors.first().copied().or(pass.depth).expect("a pass draws into something");
    PassStats {
        name: pass.name,
        pixels: pixels(first),
        samples: target_format(first, surface).1,
        bytes_written: written.map(bytes).sum(),
        ..PassStats::default()
    }
}

/// Whether any light's glare could be seen this frame (`glare::drawn`):
/// the brightest the glare of any is at the eye, an upper bound of what
/// the GPU works out. Each light's intensity in its mode, its day mode
/// with the sun `glare::DAY_SUN` up and its brightest otherwise, over the
/// square of its distance; through the haze, at most as clear as the
/// thinnest air on the way, at its higher end, lets through at the
/// wavelength it hides least; and through the clouds, marched from the
/// eye to it through the same field the GPU draws (`clouds::field`),
/// but for the marine layer, whose map the page holds, and for the
/// erosion of the clouds' edges. The lights are taken brightest first,
/// each march stopping once what is left of it is too faint, and the
/// first that could be seen ends it. That light: where it is from the
/// eye, m, how many times the faintest drawn its glare is, and whether the
/// glare's passes draw it. They do not where the lights are few enough for
/// their own quads (`glare::few`): lights.wgsl takes the same rule from
/// `glare_weights`. With four samples the ground hides a quad pixel by pixel,
/// so the passes draw them all.
fn glare_drawn(view: &View, atmosphere: Option<&Atmosphere>, exposure: f64, picture: (u32, u32), hybrid: bool) -> Option<(Vec3, f64, bool)> {
    let half_up = (view.fov_y as f64 / 2.0).tan();
    let pixel_degrees = (2.0 * half_up / picture.1 as f64).to_degrees();
    // The field that the splat takes, wider than the picture (`GLARE_FIELD`):
    // a light outside it veils nothing in the picture.
    let field = half_up * GLARE_FIELD.0 as f64 / GLARE_FIELD.1 as f64;
    let field = (field * picture.0 as f64 / picture.1 as f64 + 0.01, field + 0.01);
    let to_camera = view.camera_rot.as_dquat().conjugate();
    let in_field = |offset: glam::DVec3| {
        let at = to_camera * offset;
        at.z < 0.0 && at.x.abs() <= -at.z * field.0 && at.y.abs() <= -at.z * field.1
    };
    let up = view.ground.up.as_dvec3();
    let sun_up = view.sun.direction.dot(view.ground.up).clamp(-1.0, 1.0).asin().to_degrees() as f64;
    let luminance = |c: Vec3| c.dot(Vec3::new(0.2126, 0.7152, 0.0722)) as f64;
    // The least the haze takes of a metre of the way at `height` m.
    let haze = |height: f64| {
        let Some(a) = atmosphere else { return 0.0 };
        let samples = a.density.len().max(2);
        let at = (height / a.top as f64).clamp(0.0, 1.0) * (samples - 1) as f64;
        let (i, f) = ((at.floor() as usize).min(samples - 2), at - at.floor());
        let d = a.density[i].as_dvec3() * (1.0 - f) + a.density[i + 1].as_dvec3() * f;
        (0..a.mie_extinction.len())
            .map(|w| a.rayleigh_scattering[w] as f64 * d.x + a.mie_extinction[w] as f64 * d.y + a.ozone_absorption[w] as f64 * d.z)
            .fold(f64::MAX, f64::min)
            .max(0.0)
    };
    let modes = if sun_up >= crate::glare::DAY_SUN { 1 } else { 3 };
    // The tests from the cheapest to the dearest, for there are thousands of
    // lamps: the haze only takes light away, so a light too faint without it
    // needs none worked out.
    let mut lights: Vec<(f64, glam::DVec3)> = view
        .lamps
        .iter()
        .filter_map(|lamp| {
            let offset = lamp.offset.as_dvec3();
            let d = offset.length();
            // A light by the eye draws its own (`glare::EYE`).
            let near = if lamp.switch[0] >= 1e9 { crate::glare::OWN } else { crate::glare::EYE };
            if d < near || !in_field(offset) {
                return None;
            }
            let cd = [lamp.day, lamp.twilight, lamp.night]
                .iter()
                .zip(lamp.mean.iter().zip(&lamp.glare))
                .take(modes)
                .map(|(c, (mean, share))| luminance(*c).max(*mean as f64) * *share as f64)
                .fold(0.0, f64::max);
            let clear = cd / (d * d).max(0.25);
            if !crate::glare::drawn(clear, exposure, pixel_degrees) {
                return None;
            }
            let high = view.ground.altitude + up.dot(offset).max(0.0);
            let e = clear * (-haze(high) * d).exp();
            crate::glare::drawn(e, exposure, pixel_degrees).then_some((e, offset))
        })
        .collect();
    lights.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Few, whatever hides them: the clouds need no march.
    let few = hybrid && lights.len() <= crate::glare::FEW && {
        let seen_to: Vec<f64> = lights.iter().map(|&(e, _)| crate::glare::seen_to(e, exposure, pixel_degrees)).collect();
        crate::glare::few(&seen_to, picture.0 as f64 * picture.1 as f64)
    };
    let seen = |(e, offset): (f64, glam::DVec3)| (offset.as_vec3(), crate::glare::drawn_ratio(e, exposure, pixel_degrees), !few);
    if few {
        return lights.first().copied().map(seen);
    }
    let Some(setup) = view.clouds.as_ref() else { return lights.first().copied().map(seen) };
    lights.into_iter().find(|&(e, offset)| {
        // The optical depth it may go through and still be seen.
        let room = (crate::glare::drawn_ratio(e, exposure, pixel_degrees)).ln();
        let d = offset.length();
        let steps = ((d / 25.0).ceil() as usize).clamp(8, 256);
        let step = d / steps as f64;
        let mut depth = 0.0;
        for n in 0..steps {
            let at = offset * ((n as f64 + 0.5) / steps as f64);
            depth += clouds::field::extinction(setup, None, at, view.ground.altitude + up.dot(at)) * step;
            if depth > room {
                return false;
            }
        }
        true
    }).map(seen)
}

/// Mirrors `Frame` in common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    cam_forward: [f32; 4],
    sun_dir: [f32; 4],
    moon_dir: [f32; 4],
    sun_light: [f32; 4],
    moon_light: [f32; 4],
    up: [f32; 4],
    sphere: [f32; 4],
    planet: [f32; 4],
    sky_x: [f32; 4],
    sky_y: [f32; 4],
    aerial: [f32; 4],
    viewport: [f32; 4],
    night: [f32; 4],
    celestial: [[f32; 4]; 3],
    ground_east: [f32; 4],
    ground_north: [f32; 4],
    ground_camera: [f32; 4],
    exposure: [f32; 4],
    field_origin: [f32; 4],
    field_east: [f32; 4],
    field_north: [f32; 4],
    field_up: [f32; 4],
    glow_origin: [f32; 4],
    glow_east: [f32; 4],
    glow_north: [f32; 4],
    noise_cell: [i32; 4],
    noise_frac: [f32; 4],
    spot_at: [[f32; 4]; 2],
    spot_axis: [[f32; 4]; 2],
    spot_peak: [[f32; 4]; 2],
    spot_ground: [f32; 4],
    city_light: [f32; 4],
    glare_weights: [[f32; 4]; 2],
    glare_near: [[f32; 4]; crate::glare::NEAR_ENTRIES / 4],
    tuning: [u32; 4],
    rotor_plane: [f32; 4],
    disc_rect: [f32; 4],
    turbine: [[f32; 4]; TURBINE_SLOTS / 4],
    aprons: [floodlight::Uniform; floodlight::KEPT],
}

/// Mirrors `Rotors` in common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RotorsUniform {
    rotors: [RotorUniform; MAX_ROTORS],
}

/// The rotors' uniform: `RotorsUniform`, common.wgsl's `Rotors`.
const ROTORS_UNIFORM: u32 = 26;

/// Mirrors `Atmosphere` in atmosphere.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct AtmosphereUniform {
    rayleigh_scattering: [f32; SPECTRUM],
    mie_scattering: [f32; SPECTRUM],
    mie_extinction: [f32; SPECTRUM],
    ozone_absorption: [f32; SPECTRUM],
    to_rgb: [[f32; SPECTRUM]; 3],
    misc: [f32; 4],
    density: [[f32; 4]; ATMOSPHERE_SAMPLES],
}

fn atmosphere_uniform(atmosphere: &Atmosphere) -> AtmosphereUniform {
    let mut density = [[0.0; 4]; ATMOSPHERE_SAMPLES];
    for (slot, d) in density.iter_mut().zip(&atmosphere.density) {
        // Air and aerosol fall off exponentially, and are interpolated
        // as logarithms; ozone is not, and can be 0.
        *slot = [d.x.max(1e-30).ln(), d.y.max(1e-30).ln(), d.z, 0.0];
    }
    AtmosphereUniform {
        rayleigh_scattering: atmosphere.rayleigh_scattering,
        mie_scattering: atmosphere.mie_scattering,
        mie_extinction: atmosphere.mie_extinction,
        ozone_absorption: atmosphere.ozone_absorption,
        to_rgb: atmosphere.to_rgb,
        misc: [atmosphere.mie_g, atmosphere.top, atmosphere.ground_albedo, 0.0],
        density,
    }
}

/// A star as the GPU takes it: one instance of a quad.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct StarVertex {
    direction: [f32; 3],
    illuminance: [f32; 3],
}

/// A light drawn as a point, as the GPU takes it: one instance of a
/// quad. Mirrors `LampIn` in lights.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LampVertex {
    offset: [f32; 3],
    radius: f32,
    day: [f32; 3],
    twilight: [f32; 3],
    night: [f32; 3],
    switch: [f32; 2],
    glare: [f32; 3],
    mean: [f32; 3],
}

/// The bytes of `RoadStyles` in roads.wgsl: the styles, then 32 rows of
/// the lighting table and its 6 colours, then the traffic's 8 rows of
/// odometers and its row of the hour (`TRAFFIC_OFFSET`), then the lamps
/// by the view (`LAMPS_OFFSET`).
const ROAD_STYLES_BYTES: u64 = LAMPS_OFFSET + LAMP_ROWS as u64 * 16;

/// The rows of the lamps by the view (`lamp_rows`).
const LAMP_ROWS: usize = road::traffic::LAMP_ROWS / 4 + (road::traffic::LAMP_ROWS * road::traffic::LAMP_ANGLES).div_ceil(2);

/// Where the lamps by the view begin in `RoadStyles`.
const LAMPS_OFFSET: u64 = (crate::ROAD_STYLES * size_of::<[[f32; 4]; 2]>() + 47 * 16) as u64;

/// The lamps by the view, as `RoadStyles` holds them: each row's mean
/// way (`road::traffic::spread_way`), four to a row; then
/// `road::traffic::lamp_table`, an entry of four halves to a pair of
/// words, two entries to a row.
fn lamp_rows() -> Vec<[u32; 4]> {
    use road::traffic::{LAMP_ROWS, lamp_table, spread, spread_way};
    let ways: Vec<f32> = (0..LAMP_ROWS).map(|r| spread_way(spread(r as f64 / (LAMP_ROWS - 1) as f64)) as f32).collect();
    let mut rows: Vec<[u32; 4]> = ways.chunks(4).map(|w| [w[0].to_bits(), w[1].to_bits(), w[2].to_bits(), w[3].to_bits()]).collect();
    let half = |v: f32| u32::from(road::grid::f16_bits(v));
    let entries: Vec<[u32; 2]> = lamp_table().iter().map(|e| [half(e[0]) | half(e[1]) << 16, half(e[2]) | half(e[3]) << 16]).collect();
    for pair in entries.chunks(2) {
        let second = pair.get(1).copied().unwrap_or([0; 2]);
        rows.push([pair[0][0], pair[0][1], second[0], second[1]]);
    }
    debug_assert_eq!(rows.len(), LAMP_ROWS);
    rows
}

/// Where the traffic's rows begin in `RoadStyles`.
const TRAFFIC_OFFSET: u64 = (crate::ROAD_STYLES * size_of::<[[f32; 4]; 2]>() + 38 * 16) as u64;

/// The traffic's rows of `RoadStyles` at a time and a place: every class
/// of speed's odometer at `utc`, and the share of a day's traffic in the
/// hour at the camera (`road::traffic`). The odometers are worked out in
/// f64 and sent as whole numbers, which the shader takes modulo 2^32.
fn traffic_rows(utc: f64, camera: glam::DVec3) -> [u32; 36] {
    let longitude = camera.y.atan2(camera.x).to_degrees();
    let mut rows = [0u32; 36];
    rows[..32].copy_from_slice(&road::traffic::odometers(utc));
    rows[32] = road::traffic::hour_share(utc, longitude).to_bits();
    rows
}

/// Mirrors `Aircraft` in aircraft.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct AircraftUniform {
    /// Each node's own axes to the model's. Rewritten every frame.
    nodes: [[[f32; 4]; 4]; MAX_NODES],
    /// Base colour, then metallic and roughness.
    materials: [[[f32; 4]; 2]; MAX_MATERIALS],
    /// The material of each band of each rotor's blades.
    rotor_materials: [[u32; 4]; MAX_ROTORS * model::BANDS / 4],
}

/// Mirrors `Rotor` in common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RotorUniform {
    hub: [f32; 4],
    axis: [f32; 4],
    first: [f32; 4],
    second: [f32; 4],
    turn: [f32; 4],
    afterimage: [f32; 4],
    bands: [[f32; 4]; model::BANDS],
}

/// How much of a rotor's blades its disc draws: none while the blur of
/// their tips over the exposure is under half a pixel, all of them once
/// it is two, smoothly between, so that a propeller spooling up has its
/// blades dissolve into the disc. Below half a pixel the blades' own
/// triangles are the sharper picture (the disc is a flat plate's
/// outline); above two, the triangles would strobe.
fn rotor_handover(sweep: f32, tip_pixels: f32) -> f32 {
    let t = ((sweep * tip_pixels - 0.5) / 1.5).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The rectangle of the picture, in pixels, that the rotors' discs drawn
/// this frame fall in: min x, min y, max x, max y. The tone curve and
/// the meter read their target only there (`disc_here`): read at every
/// point the meter reads, it cost the M1 Pro 0.35 ms a frame. The whole
/// picture where a disc reaches behind the camera.
/// The share of the scene's exposed light a linear picture shows
/// (`Tuning::linear_picture`): a lamp's point, four times the exposure at
/// most, stays under white.
pub const LINEAR_PICTURE: f32 = 0.125;

fn disc_rect(rotors: &[RotorUniform; MAX_ROTORS], view_proj: Mat4, picture: (u32, u32)) -> [f32; 4] {
    let (w, h) = (picture.0 as f32, picture.1 as f32);
    let mut rect = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for r in rotors.iter().filter(|r| r.hub[3] > 0.0 && r.turn[0] > 0.0) {
        let hub = Vec3::from_slice(&r.hub[..3]);
        let (first, second) = (Vec3::from_slice(&r.first[..3]), Vec3::from_slice(&r.second[..3]));
        let reach = r.first[3] * 1.05 + 0.05;
        for (a, b) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            let clip = view_proj * (hub + (first * a + second * b) * reach).extend(1.0);
            if clip.w <= 1e-3 {
                return [0.0, 0.0, w, h];
            }
            let (x, y) = ((clip.x / clip.w + 1.0) * 0.5 * w, (1.0 - clip.y / clip.w) * 0.5 * h);
            rect = [rect[0].min(x), rect[1].min(y), rect[2].max(x), rect[3].max(y)];
        }
    }
    // A pixel either side, for the filter of a picture drawn smaller.
    [rect[0] - 2.0, rect[1] - 2.0, rect[2] + 2.0, rect[3] + 2.0]
}

/// The plane of the rotors, facing away from the sun (`Frame::rotor_plane`
/// in common.wgsl): through the middle of their hubs, square to the mean
/// of their axes. A twin's rotors stand side by side in about one plane; of
/// a helicopter's, which do not, it is the larger's.
fn rotor_plane(rotors: &[RotorUniform; MAX_ROTORS], sun: Vec3) -> [f32; 4] {
    let present: Vec<&RotorUniform> = rotors.iter().filter(|r| r.hub[3] > 0.0).collect();
    if present.is_empty() {
        return [0.0, 0.0, 0.0, f32::MAX];
    }
    let largest = present.iter().map(|r| r.first[3]).fold(0.0, f32::max);
    let present: Vec<&RotorUniform> = present.into_iter().filter(|r| r.first[3] > 0.5 * largest).collect();
    let hub = present.iter().map(|r| Vec3::from_slice(&r.hub[..3])).sum::<Vec3>() / present.len() as f32;
    let axis = present.iter().map(|r| Vec3::from_slice(&r.axis[..3])).sum::<Vec3>().normalize_or_zero();
    let away = if axis.dot(sun) > 0.0 { -axis } else { axis };
    away.extend(away.dot(hub)).to_array()
}

/// How far a rotor's shadow can fall from its hub (`hub`, from the
/// camera) along the sunlight to reach the ground, m: to the ground as
/// a plane at the camera's height above it, with room for ground that
/// falls away beneath it, at most 2 km; none with the sun down.
fn shadow_reach(view: &View, hub: Vec3, tip: f32) -> f32 {
    let up = view.ground.up.normalize();
    let elevation = view.sun.direction.normalize().dot(up);
    if elevation <= 0.0 {
        return 0.0;
    }
    let above = (view.ground.height as f32 + hub.dot(up)).max(0.0) + tip + 30.0;
    (above / elevation.max(0.02)).min(2000.0)
}

/// The aircraft's rotors as the shaders take them this frame, their
/// places from the pose of their nodes in camera-relative axes (`model`
/// is `FrameUniform::model`), and the size of a pixel at a distance of
/// 1 m: `pixel`.
fn rotor_uniforms(aircraft: &Aircraft, view: &View, model: Mat4, pixel: f32) -> [RotorUniform; MAX_ROTORS] {
    let mut out = [RotorUniform::zeroed(); MAX_ROTORS];
    if !view.aircraft_drawn {
        return out;
    }
    for (slot, rotor) in out.iter_mut().zip(&aircraft.rotors) {
        let node = view.aircraft_nodes.get(rotor.node).copied().unwrap_or(Mat4::IDENTITY);
        // Broken off: shrunk to a point (`model::pose`).
        if node.determinant() == 0.0 {
            continue;
        }
        let to_view = model * node;
        let hub = to_view.transform_point3(rotor.axis * rotor.plane);
        let axis = to_view.transform_vector3(rotor.axis).normalize();
        let first = to_view.transform_vector3(rotor.first).normalize();
        let second = axis.cross(first);
        let sweep = view.aircraft_sweep.get(rotor.node).copied().unwrap_or(0.0).abs();
        let tip_pixels = rotor.tip / (hub.length().max(rotor.tip) * pixel);
        *slot = RotorUniform {
            hub: hub.extend(rotor.blades as f32).to_array(),
            axis: axis.extend(rotor.root).to_array(),
            first: first.extend(rotor.tip).to_array(),
            second: second.extend(sweep).to_array(),
            turn: [rotor_handover(sweep, tip_pixels), 2.0 * aircraft.bounds.1 / AIRCRAFT_SHADOW_SIZE as f32, shadow_reach(view, hub, rotor.tip), view.aircraft_cone.get(rotor.node).copied().unwrap_or(0.0)],
            afterimage: [view.aircraft_afterimage.get(rotor.node).copied().unwrap_or(0.0), 0.0, 0.0, 0.0],
            bands: std::array::from_fn(|i| {
                let b = rotor.bands[i];
                [b.width, b.centre, b.slope, b.offset]
            }),
        };
    }
    out
}

/// A corner of the aircraft's mesh, in the axes of the node it belongs to.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ModelVertex {
    position: [f32; 3],
    normal: [f32; 3],
    /// Indices into the uniform's `nodes` and `materials`; over the
    /// material's 8 bits, the rotor the triangle is a blade of, counted
    /// from 1, or 0.
    node: u16,
    material: u16,
}

/// Right-handed perspective projection looking down -z, with no far
/// plane and depth reversed: `near` away it is 1, and it falls as
/// near / distance towards 0 at infinity. w is the distance in front of
/// the camera. In 32-bit floats, which are finest near 0, that tells
/// centimetres apart at the horizon.
fn perspective(fov_y: f32, aspect: f32, near: f32) -> Mat4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    Mat4::from_cols_array_2d(&[
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, 0.0, -1.0],
        [0.0, 0.0, near, 0.0],
    ])
}

/// How far the haze volume reaches from a camera `altitude` metres above
/// sea level on a planet of `radius`, m: to the horizon, and beyond it as
/// far as the highest mountain could still be seen.
fn aerial_reach(altitude: f64, radius: f64) -> f64 {
    let horizon = |h: f64| (h.max(0.0) * (2.0 * radius + h.max(0.0))).sqrt();
    horizon(altitude) + horizon(9000.0)
}

/// Where the heightfield is: its origin and axes, and the radius of the
/// earth's curvature there.
#[derive(Clone, Copy, Debug, Default)]
struct FieldFrame {
    /// The height its values are relative to, m above the ellipsoid.
    reference: f32,
    origin: glam::DVec3,
    east: Vec3,
    north: Vec3,
    up: Vec3,
    radius: f64,
}

/// The plane that a glow field is made on (`Renderer::set_glow_field`): its
/// origin, ECEF, and its axes. Its own, not the heightfield's in use: a
/// glow field takes some frames to make after a new heightfield, and until
/// then the one in use lies where it was made.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlowPlane {
    pub origin: glam::DVec3,
    pub east: glam::DVec3,
    pub north: glam::DVec3,
}

/// The aircraft's shadow map's projection, from camera-relative world:
/// square across the sphere that holds the model, centred `centre` from
/// the camera, looking along the sunlight.
fn light_view_proj(sun: Vec3, centre: Vec3, radius: f32) -> Mat4 {
    let sun = sun.normalize();
    let reach = radius + 1.0;
    // Axes across the map, and depth: 0 at `reach` towards the sun from
    // the centre, 1 as far away from it.
    let x = sun.any_orthonormal_vector();
    let y = sun.cross(x);
    let eye = centre + sun * reach;
    let row = |axis: Vec3, scale: f32, offset: f32| glam::Vec4::new(axis.x * scale, axis.y * scale, axis.z * scale, offset);
    Mat4::from_cols(
        row(x, 1.0 / radius, -x.dot(eye) / radius),
        row(y, 1.0 / radius, -y.dot(eye) / radius),
        row(-sun, 1.0 / (2.0 * reach), sun.dot(eye) / (2.0 * reach)),
        glam::Vec4::new(0.0, 0.0, 0.0, 1.0),
    )
    .transpose()
}

// One rotor clock for each kind of turbine, in the order of
// `turbine_rotors::rotors` (landmark/turbines/rotors), and the upwind
// unit vector in east and north in the last two places. The angles are
// worked out in f64 and sent as a single turn each.
const TURBINE_SLOTS: usize = 20;
const _: () = assert!(turbine_rotors::CLOCKS + 2 <= TURBINE_SLOTS);

fn turbine_angles(wind: glam::DVec2, utc: f64) -> [[f32; 4]; TURBINE_SLOTS / 4] {
    let speed = wind.length();
    let bearing = -wind.try_normalize().unwrap_or(glam::DVec2::X);
    let mut slots = [0f32; TURBINE_SLOTS];
    for (slot, rotor) in slots.iter_mut().zip(turbine_rotors::rotors()) {
        *slot = turbine_rotors::angle(&rotor, speed, utc);
    }
    slots[TURBINE_SLOTS - 2] = bearing.y as f32;
    slots[TURBINE_SLOTS - 1] = bearing.x as f32;
    std::array::from_fn(|k| [slots[4 * k], slots[4 * k + 1], slots[4 * k + 2], slots[4 * k + 3]])
}

fn frame_uniform(view: &View, width: u32, rows: u32, detail: f32, bounds: (Vec3, f32), field: &FieldFrame, glow: &GlowPlane) -> FrameUniform {
    let aspect = width as f32 / rows as f32;
    let tan = (view.fov_y / 2.0).tan();
    let model = Mat4::from_rotation_translation(
        view.aircraft_rot,
        (view.aircraft_pos - view.camera_pos).as_vec3(),
    );
    let projection = perspective(view.fov_y, aspect, NEAR);
    let light = light_view_proj(view.sun.direction, model.transform_point3(bounds.0), bounds.1);
    // The ground sphere, in the terms the shader's intersection needs.
    // Worked out in f64: the quantities differ by many orders of magnitude.
    let ground = &view.ground;
    let height = ground.height.max(MIN_HEIGHT);
    let reach = ground.radius + height;
    let horizon_squared = height * (2.0 * ground.radius + height);
    let wrapped = ground.camera.rem_euclid(DVec2::splat(PATTERN_PERIOD));

    // Level axes for the sky-view table, the first towards the sun.
    let up = ground.up;
    let level = view.sun.direction - up * view.sun.direction.dot(up);
    let sky_x = if level.length() > 1e-4 { level.normalize() } else { up.any_orthonormal_vector() };
    let sky_y = up.cross(sky_x);
    let planet_radius = ground.radius;
    let aerial = aerial_reach(ground.altitude, planet_radius);
    let pixel = 2.0 * tan / rows as f32;
    // The glare's levels' weights and what they draw within each light's
    // quad, for a pixel of this angle (`glare`).
    let (glare_weights, glare_near) = crate::glare::uniform((pixel as f64).to_degrees());
    let celestial = view.celestial.to_cols_array_2d().map(|c| [c[0], c[1], c[2], 0.0]);
    let noise_origin = noise::Point::new(noise::volume(view.camera_pos, crate::waves::ORIGIN_CELL));

    FrameUniform {
        moon_dir: view.moon.direction.normalize().extend(view.moon.radius).to_array(),
        sun_light: view.sun.illuminance.extend(0.0).to_array(),
        moon_light: view.moon.illuminance.extend(view.moon_disc).to_array(),
        planet: [planet_radius as f32, 0.0, (planet_radius + ground.altitude) as f32, ground.altitude as f32],
        // And the camera's radius and the planet's the sky-view table is
        // made for: these, unless it is kept (`Renderer::render`).
        sky_x: sky_x.extend((planet_radius + ground.altitude) as f32).to_array(),
        sky_y: sky_y.extend(planet_radius as f32).to_array(),
        aerial: [aerial as f32, 1.0 / aerial as f32, 0.0, 0.0],
        viewport: [width as f32, rows as f32, pixel * pixel, detail],
        night: view.night.extend(0.0).to_array(),
        celestial,
        up: ground.up.extend(height as f32).to_array(),
        sphere: [
            reach as f32,
            horizon_squared as f32,
            (horizon_squared / (reach * reach)) as f32,
            0.0,
        ],
        ground_east: ground.east.extend(0.0).to_array(),
        ground_north: ground.north.extend(0.0).to_array(),
        ground_camera: [
            ground.camera.x as f32,
            ground.camera.y as f32,
            wrapped.x as f32,
            wrapped.y as f32,
        ],
        view_proj: (projection * Mat4::from_quat(view.camera_rot.conjugate())).to_cols_array_2d(),
        model: model.to_cols_array_2d(),
        light_view_proj: light.to_cols_array_2d(),
        cam_right: (view.camera_rot * Vec3::X * tan * aspect).extend(0.0).to_array(),
        cam_up: (view.camera_rot * Vec3::Y * tan).extend(0.0).to_array(),
        cam_forward: (view.camera_rot * Vec3::NEG_Z).extend(0.0).to_array(),
        sun_dir: view.sun.direction.normalize().extend(view.sun.radius).to_array(),
        // And the exposure the sky-view table is made with.
        exposure: [crate::exposure(view.ev100), crate::exposure(view.ev100), sky::day::solar_hour(view.camera_pos, view.sun.direction.as_dvec3()) as f32, 0.0],
        field_origin: (field.origin - view.camera_pos).as_vec3().extend(field.reference).to_array(),
        field_east: field.east.extend(0.0).to_array(),
        field_north: field.north.extend(0.0).to_array(),
        field_up: field.up.extend(field.radius as f32).to_array(),
        glow_origin: (glow.origin - view.camera_pos).as_vec3().extend(0.0).to_array(),
        glow_east: glow.east.as_vec3().extend(0.0).to_array(),
        glow_north: glow.north.as_vec3().extend(0.0).to_array(),
        noise_cell: [noise_origin.cell[0], noise_origin.cell[1], noise_origin.cell[2], 0],
        noise_frac: [noise_origin.frac[0] as f32, noise_origin.frac[1] as f32, noise_origin.frac[2] as f32, 0.0],
        spot_at: std::array::from_fn(|n| view.spots.get(n).map_or([0.0; 4], |s| s.offset.extend(s.peak.dot(crate::LUMINANCE)).to_array())),
        spot_axis: std::array::from_fn(|n| view.spots.get(n).map_or([0.0, 0.0, 1.0, 1.0], |s| s.axis.extend(s.half).to_array())),
        // And how far each can be seen to light anything, squared: past
        // it, nothing of it is worked out (`spot_light` in common.wgsl).
        spot_peak: std::array::from_fn(|n| view.spots.get(n).map_or([0.0; 4], |s| s.peak.extend(crate::spot_reach_squared(s.peak, crate::exposure(view.ev100))).to_array())),
        spot_ground: [0, 1, 2, 3].map(|n| view.spots.get(n).map_or(0.0, |s| f32::from(u8::from(s.ground)))),
        city_light: view.city_light.extend(0.0).to_array(),
        glare_weights,
        glare_near,
        tuning: [0; 4],
        rotor_plane: [0.0, 0.0, 0.0, f32::MAX],
        disc_rect: [0.0; 4],
        turbine: [[0.; 4]; TURBINE_SLOTS / 4],
        aprons: [[[0.0; 4]; 4]; floodlight::KEPT],
    }
}

/// Checks WGSL before it reaches the GPU, so a bad shader is an error
/// message instead of a lost device. Returns the shader as naga read it.
#[cfg(feature = "naga")]
fn validate(name: &str, source: &str) -> Result<naga::Module, String> {
    let module = naga::front::wgsl::parse_str(source)
        .map_err(|e| format!("{name}: {}", e.emit_to_string(source)))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        // `pack2x16float` and its inverse, which WGSL has on every
        // device, naga counts as this; and `sample_index`, which WGSL
        // has on every device too (the hybrid scene's depth prime).
        naga::valid::Capabilities::SHADER_FLOAT16_IN_FLOAT32 | naga::valid::Capabilities::MULTISAMPLED_SHADING,
    )
    .validate(&module)
    .map_err(|e| format!("{name}: {}", e.emit_to_string(source)))?;
    Ok(module)
}

/// A pipeline for each `Draw` of a frame, and the size of each one's
/// fragment shader.
#[derive(Default)]
struct Pipelines {
    pipelines: HashMap<Draw, MadePipeline>,
}

type MadePipeline = (wgpu::RenderPipeline, FragmentCost);

impl Pipelines {
    fn of(&self, draw: Draw) -> &wgpu::RenderPipeline {
        &self.pipelines.get(&draw).expect("a pipeline for every draw asked for").0
    }

    fn cost(&self, draw: Draw) -> FragmentCost {
        self.pipelines.get(&draw).map(|(_, cost)| *cost).unwrap_or_default()
    }
}

/// Pipeline layouts: one with the frame's bind group alone, one with a
/// terrain tile's as well, one with the aircraft's, and one with the
/// scene as a texture.
struct Layouts {
    frame_group: wgpu::BindGroupLayout,
    frame: wgpu::PipelineLayout,
    tile: wgpu::PipelineLayout,
    tile_group: wgpu::BindGroupLayout,
    aircraft: wgpu::PipelineLayout,
    aircraft_group: wgpu::BindGroupLayout,
    landmark: wgpu::PipelineLayout,
    landmark_group: wgpu::BindGroupLayout,
    bridges: wgpu::PipelineLayout,
    bridges_group: wgpu::BindGroupLayout,
    tonemap: wgpu::PipelineLayout,
    tonemap_group: wgpu::BindGroupLayout,
    prime: wgpu::PipelineLayout,
    prime_group: wgpu::BindGroupLayout,
    compose: wgpu::PipelineLayout,
    compose_group: wgpu::BindGroupLayout,
    edges: wgpu::PipelineLayout,
    edges_group: wgpu::BindGroupLayout,
    mask: wgpu::PipelineLayout,
    mask_group: wgpu::BindGroupLayout,
    jumps: wgpu::PipelineLayout,
    jumps_group: wgpu::BindGroupLayout,
    lamps: wgpu::PipelineLayout,
    decal: wgpu::PipelineLayout,
    decal_group: wgpu::BindGroupLayout,
    rotor: wgpu::PipelineLayout,
    lamps_group: wgpu::BindGroupLayout,
    /// The frame's group and the scene as the tonemap pass reads it.
    meter: wgpu::PipelineLayout,
    meter_group: wgpu::BindGroupLayout,
    meter_cells: wgpu::PipelineLayout,
    meter_cells_group: wgpu::BindGroupLayout,
    meter_read: wgpu::PipelineLayout,
    meter_read_group: wgpu::BindGroupLayout,
    /// The clouds' frame group, and the scene's distance and the noise
    /// for their march.
    clouds: wgpu::PipelineLayout,
    clouds_group: wgpu::BindGroupLayout,
    cloud_frame_group: wgpu::BindGroupLayout,
    /// The clouds' frame group, and the march and the clouds kept, for
    /// keeping them.
    cloud_resolve: wgpu::PipelineLayout,
    cloud_resolve_group: wgpu::BindGroupLayout,
    /// The frame's group and the noise, for the clouds' shadows.
    sun_shadow: wgpu::PipelineLayout,
    cloud_shadow_group: wgpu::BindGroupLayout,
    rain_map_group: wgpu::BindGroupLayout,
    rain_cells: wgpu::PipelineLayout,
    rain_map: wgpu::PipelineLayout,
    /// The frame's group and the tables' slices, for the tables summed
    /// from them.
    slices: wgpu::PipelineLayout,
    slices_group: wgpu::BindGroupLayout,
    /// A level of the glare's pyramid, for the halving after it; the
    /// clouds' frame group and the levels, for their sum.
    glare: wgpu::PipelineLayout,
    glare_group: wgpu::BindGroupLayout,
    /// The first level, filtered, for the first halving (`Draw::Glare1`).
    glare_first: wgpu::PipelineLayout,
    glare_first_group: wgpu::BindGroupLayout,
    glare_sum: wgpu::PipelineLayout,
    glare_sum_group: wgpu::BindGroupLayout,
    /// An empty group, for the tone curve's first.
    empty: wgpu::BindGroup,
}

impl Layouts {
    fn of(&self, draw: Draw) -> &wgpu::PipelineLayout {
        // The layout made of the groups `layout_groups` gives, which the
        // limits are counted from.
        match layout_groups(draw) {
            [Group::Frame, Group::Tile] => &self.tile,
            [Group::Frame, Group::Aircraft] => &self.aircraft,
            [Group::Frame, Group::Aircraft, Group::Lamps] => &self.rotor,
            [Group::Frame, Group::Landmark] => &self.landmark,
            [Group::Frame, Group::Bridges] => &self.bridges,
            [Group::Empty, Group::Tonemap] => &self.tonemap,
            [Group::Empty, Group::Prime] => &self.prime,
            [Group::Empty, Group::Compose] => &self.compose,
            [Group::Empty, Group::Edges] => &self.edges,
            [Group::Empty, Group::Mask] => &self.mask,
            [Group::Empty, Group::Jumps] => &self.jumps,
            [Group::Frame, Group::Lamps] => &self.lamps,
            [Group::Frame, Group::Decal] => &self.decal,
            [Group::Frame, Group::Meter] => &self.meter,
            [Group::CloudFrame, Group::MeterCells] => &self.meter_cells,
            [Group::Frame, Group::MeterRead] => &self.meter_read,
            [Group::CloudFrame, Group::Clouds] => &self.clouds,
            [Group::CloudFrame, Group::CloudResolve] => &self.cloud_resolve,
            [Group::Frame, Group::CloudShadow] => &self.sun_shadow,
            [Group::CloudFrame, Group::CloudShadow] => &self.rain_cells,
            [Group::CloudFrame, Group::RainMap] => &self.rain_map,
            [Group::Empty, Group::Glare] => &self.glare,
            [Group::Empty, Group::GlareFirst] => &self.glare_first,
            [Group::CloudFrame, Group::GlareSum] => &self.glare_sum,
            [Group::Frame, Group::Slices] => &self.slices,
            [Group::Frame] => &self.frame,
            groups => unreachable!("no layout of {groups:?}"),
        }
    }
}

/// A bind group of a pipeline's layout: see `group_entries`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Group {
    /// The frame's uniforms, the atmosphere's and the tables.
    Frame,
    /// A terrain tile's uniform, its roads and their styles.
    Tile,

    Aircraft,
    Landmark,
    /// The bridges' tables: each deck, the lines on them, each tile's
    /// origin (`bridges`).
    Bridges,
    /// The scene and the clouds for the tone curve; the scene and the
    /// clouds for the meter; the scene's distance and the noise for the
    /// clouds' march; the march, the clouds kept and the scene's
    /// distance for keeping them; the noise for the clouds' shadows.
    Tonemap,
    Meter,
    /// The meter's cells' reading: the clouds, the glare, the scene's
    /// distance and the rotors' discs, beside the clouds' frame group,
    /// which has few textures: with the frame's own, sixteen and the
    /// discs would be seventeen.
    MeterCells,
    /// What the meter reads: its cells (`Target::MeterCells`).
    MeterRead,
    Clouds,
    CloudResolve,
    CloudShadow,
    /// As `CloudShadow`, and the rain at each place, for its map.
    RainMap,
    /// A level of the glare's pyramid, for the halving after it; the
    /// levels, for their sum.
    Glare,
    /// The first level of the glare's pyramid, filtered, with its
    /// sampler: its 16-bit floats filter (`Draw::Glare1`).
    GlareFirst,
    GlareSum,
    /// The frame's uniforms and the tables the clouds read, which leaves
    /// room for their own textures within the 16 a stage may have.
    CloudFrame,
    /// The hybrid scene's (`Tuning::hybrid`): the solid surfaces' depth,
    /// for the thin pass's to start from; and the thin pass's colour and
    /// distance, to lay over the solid surfaces'. Apart: the thin pass
    /// may not read what it draws into.
    Prime,
    Compose,
    Edges,
    /// The depth-first hybrid scene's (`depth_first`): the thin pass's
    /// colour, its alpha its cover, and what the solid pass writes under
    /// it (`Target::SolidUnder`), for `Draw::ThinMask`.
    Mask,
    /// The solid surfaces and their distance, for `Draw::EdgeJumps`: the
    /// edges' group without what it writes.
    Jumps,
    /// The hybrid scene's thin pass's distance, resolved, for the lights
    /// drawn after it to be hidden by what it covers (lights.wgsl): a
    /// texel of nothing otherwise.
    Lamps,
    /// The solid surfaces' distance, for the rotors' shadow laid over
    /// them (rotor_decal.wgsl).
    Decal,
    /// The slices the multiple scattering and the irradiance tables are
    /// summed from (`MULTIPLE_SCATTERING_SLICES`).
    Slices,
    /// Nothing: a place-holder for a group a pipeline does not use.
    Empty,
}

impl Group {
    fn name(self) -> &'static str {
        match self {
            Group::Frame => "frame",
            Group::Tile => "tile",

            Group::Aircraft => "aircraft",
            Group::Landmark => "landmark",
            Group::Bridges => "bridges",
            Group::Tonemap => "tonemap",
            Group::Meter => "meter",
            Group::MeterRead => "meter read",
            Group::MeterCells => "meter cells",
            Group::Clouds => "clouds",
            Group::CloudResolve => "cloud resolve",
            Group::CloudShadow => "cloud shadow",
            Group::RainMap => "rain map",
            Group::CloudFrame => "cloud frame",
            Group::Glare => "glare",
            Group::GlareFirst => "glare first",
            Group::GlareSum => "glare sum",
            Group::Prime => "prime",
            Group::Compose => "compose",
            Group::Edges => "edges",
            Group::Mask => "mask",
            Group::Jumps => "jumps",
            Group::Lamps => "lamps",
            Group::Decal => "decal",
            Group::Slices => "slices",
            Group::Empty => "empty",
        }
    }
}

/// The groups of a draw's pipeline layout, in order: `Layouts::of`.
fn layout_groups(draw: Draw) -> &'static [Group] {
    match draw {
        Draw::Terrain | Draw::OpenWater | Draw::Shore | Draw::TerrainDepth | Draw::SeaState | Draw::Pavement | Draw::PavementClear | Draw::PavementSharp | Draw::PavementDepth => &[Group::Frame, Group::Tile],
        Draw::LandUnder | Draw::OpenUnder | Draw::ShoreUnder | Draw::PavementUnder | Draw::PavementUnflag => &[Group::Frame, Group::Tile],
        Draw::LargeUnder | Draw::SolidUnder => &[Group::Frame, Group::Bridges],
        Draw::ThinMask => &[Group::Empty, Group::Mask],
        Draw::EdgeJumps => &[Group::Empty, Group::Jumps],
        Draw::Aircraft | Draw::Blades | Draw::AircraftShadow | Draw::RotorShadow => &[Group::Frame, Group::Aircraft],
        // And what the thin pass covers, which hides it (`DISC_LAYER`).
        Draw::Rotor => &[Group::Frame, Group::Aircraft, Group::Lamps],
        Draw::Landmark | Draw::LandmarkLarge | Draw::BodiesUnder => &[Group::Frame, Group::Landmark],
        Draw::Placed | Draw::Plants | Draw::PlantsFar | Draw::PlantsLarge | Draw::PlantsUnder | Draw::LandmarkWholeShadow | Draw::LandmarkShadow | Draw::TreesShadow | Draw::LandmarkFaint | Draw::Buildings | Draw::BuildingsOpaque | Draw::BuildingsCheap | Draw::BuildingsLarge | Draw::BuildingsSolid | Draw::Bridges | Draw::BuildingsFrontShadow | Draw::BuildingsShadow | Draw::BridgesShadow => &[Group::Frame, Group::Bridges],
        Draw::Tonemap | Draw::Rain => &[Group::Empty, Group::Tonemap],
        Draw::DepthPrime => &[Group::Empty, Group::Prime],
        Draw::Compose => &[Group::Empty, Group::Compose],
        Draw::Edges => &[Group::Empty, Group::Edges],
        Draw::Lights | Draw::Effects => &[Group::Frame, Group::Lamps],
        Draw::RotorDecal => &[Group::Frame, Group::Decal],
        // The meter reads its cells alone, which the cells' pass made
        // from the scene, the clouds and the glare: so that neither
        // stage has more than the 16 textures WebGPU allows by default.
        Draw::MeterCells => &[Group::CloudFrame, Group::MeterCells],
        Draw::Meter => &[Group::Frame, Group::MeterRead],
        Draw::RainCells => &[Group::CloudFrame, Group::CloudShadow],
        Draw::RainMap => &[Group::CloudFrame, Group::RainMap],
        Draw::Clouds | Draw::RainClouds => &[Group::CloudFrame, Group::Clouds],
        Draw::CloudResolve | Draw::RainResolve => &[Group::CloudFrame, Group::CloudResolve],
        Draw::SunShadow => &[Group::Frame, Group::CloudShadow],
        // The splat reads the scene's distance as the meter does.
        Draw::GlareSplat => &[Group::Frame, Group::Meter],
        // The clouds' frame group, which leaves room for the levels.
        Draw::GlareSum => &[Group::CloudFrame, Group::GlareSum],
        Draw::Glare1 => &[Group::Empty, Group::GlareFirst],
        Draw::Glare2 | Draw::Glare3 | Draw::Glare4 | Draw::Glare5 | Draw::Glare6 => &[Group::Empty, Group::Glare],
        // The tables summed from their slices read the slices.
        Draw::MultipleScattering | Draw::Irradiance => &[Group::Frame, Group::Slices],
        _ => &[Group::Frame],
    }
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    buffer_entry(binding, visibility, wgpu::BufferBindingType::Uniform)
}

fn buffer_entry(binding: u32, visibility: wgpu::ShaderStages, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn sampler_entry(binding: u32, ty: wgpu::SamplerBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Sampler(ty), count: None }
}

/// A texture of `dimension` filtered by the fragment shader.
fn filtered_entry(binding: u32, dimension: wgpu::TextureViewDimension) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: dimension, multisampled: false },
        count: None,
    }
}

/// The tables of the frame's group the clouds' frame group has: the
/// atmosphere's, the haze, the heightfield's for the glow field below
/// its heights, and the marine layer's map.
const CLOUD_FRAME_TABLES: [u32; 7] = [3, 4, 5, 6, 7, 9, 24];

/// The noise and the weather map in the second group of the passes that
/// draw clouds: clouds.wgsl's bindings.
const CLOUD_LOW_BINDING: u32 = 8;
const CLOUD_HIGH_BINDING: u32 = 9;
const CLOUD_WEATHER_BINDING: u32 = 10;
const RAIN_MAP_BINDING: u32 = 11;

/// A texture read texel for texel by the fragment shader.
fn unfiltered_entry(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
        count: None,
    }
}

/// What a group holds. The renderer asks the device for WebGPU's default
/// limits and no more (`Renderer::new`), so that what draws on one GPU
/// draws on every one; `tests::every_pipeline_is_within_webgpu_s_default_limits`
/// counts these against them.
fn group_entries(group: Group) -> Vec<wgpu::BindGroupLayoutEntry> {
    let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let fragment = wgpu::ShaderStages::FRAGMENT;
    let float = wgpu::TextureSampleType::Float { filterable: false };
    match group {
        // Its uniforms, the atmosphere's and the others the scene
        // shares, the samplers, and the tables, which the stars read in
        // their vertex shader.
        Group::Frame | Group::CloudFrame => {
            let mut entries = vec![
                uniform_entry(0, both),
                uniform_entry(1, both),
                uniform_entry(WAVES_UNIFORM, both),
                uniform_entry(CASCADES_UNIFORM, both),
                uniform_entry(ROTORS_UNIFORM, both),
                uniform_entry(WATER_UNIFORM, both),
                uniform_entry(CLOUDS_UNIFORM, both),
                sampler_entry(TABLE_SAMPLER, wgpu::SamplerBindingType::Filtering),
                sampler_entry(SHADOW_SAMPLER, wgpu::SamplerBindingType::Comparison),
                sampler_entry(DEPTH_SAMPLER, wgpu::SamplerBindingType::NonFiltering),
                sampler_entry(CLOUD_SAMPLER, wgpu::SamplerBindingType::Filtering),
            ];
            let tables = TABLE_BINDINGS.into_iter().filter(|(binding, ..)| group == Group::Frame || CLOUD_FRAME_TABLES.contains(binding));
            for (binding, _, _, read) in tables {
                let sample_type = if read.is_depth() {
                    wgpu::TextureSampleType::Depth
                } else {
                    wgpu::TextureSampleType::Float { filterable: true }
                };
                entries.push(wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility: both,
                    ty: wgpu::BindingType::Texture { sample_type, view_dimension: read.dimension(), multisampled: false },
                    count: None,
                });
            }
            entries
        }
        // The terrain tile's uniform, and the table of its roads and what
        // the roads' styles paint, read where the ground is shaded; the
        // waves' tiles, read where it is water; and the tile's surface,
        // its normals and water at every sample (`Tile::surface`).
        Group::Tile => vec![
            uniform_entry(0, both),
            buffer_entry(1, fragment, wgpu::BufferBindingType::Storage { read_only: true }),
            uniform_entry(2, fragment),
            filtered_entry(3, wgpu::TextureViewDimension::D2Array),
            wgpu::BindGroupLayoutEntry { binding: 4, visibility: fragment, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            filtered_entry(5, wgpu::TextureViewDimension::D2),
            wgpu::BindGroupLayoutEntry { binding: 6, visibility: fragment, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            filtered_entry(7, wgpu::TextureViewDimension::D2Array),
            wgpu::BindGroupLayoutEntry { binding: 8, visibility: fragment, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            // The table of roads again, by fours (roads.wgsl, `road_quads`).
            buffer_entry(9, fragment, wgpu::BufferBindingType::Storage { read_only: true }),
        ],
        // The aircraft's nodes and materials, read by the vertex shader,
        // and its rotors' materials, by the disc's fragments.
        Group::Aircraft => vec![uniform_entry(0, wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT)],
        // A landmark's lines and the shared billboard face image.
        Group::Landmark => vec![
            uniform_entry(0, both),
            filtered_entry(1, wgpu::TextureViewDimension::D2),
            wgpu::BindGroupLayoutEntry { binding: 2, visibility: fragment, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
        ],
        Group::Bridges => {
            let storage = wgpu::BufferBindingType::Storage { read_only: true };
            vec![buffer_entry(0, both, storage), buffer_entry(1, fragment, storage), buffer_entry(2, both, storage)]
        }
        // The scene and the clouds, read texel for texel, and the
        // exposure the scene was stored with; the clouds packed in whole
        // numbers (cloud_march.wgsl).
        // And the lights' glare (composite.wgsl), and the scene's distance,
        // which the rain is hidden by.
        Group::Tonemap => vec![unfiltered_entry(0, float), uniform_entry(1, fragment), unfiltered_entry(2, wgpu::TextureSampleType::Uint), unfiltered_entry(3, float), unfiltered_entry(4, float), unfiltered_entry(6, float)],
        Group::Meter => vec![unfiltered_entry(2, wgpu::TextureSampleType::Uint), unfiltered_entry(3, float), unfiltered_entry(4, float)],
        Group::MeterCells => vec![unfiltered_entry(2, wgpu::TextureSampleType::Uint), unfiltered_entry(3, float), unfiltered_entry(4, float), unfiltered_entry(6, float)],
        Group::MeterRead => vec![unfiltered_entry(5, float)],
        Group::Glare => vec![unfiltered_entry(0, float)],
        Group::GlareFirst => vec![
            filtered_entry(0, wgpu::TextureViewDimension::D2),
            wgpu::BindGroupLayoutEntry { binding: 1, visibility: fragment, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
        ],
        Group::Slices => vec![unfiltered_entry(0, float), unfiltered_entry(1, float), unfiltered_entry(2, float)],
        Group::Prime => vec![unfiltered_entry(0, wgpu::TextureSampleType::Depth)],
        Group::Compose => vec![unfiltered_entry(1, float), unfiltered_entry(2, float)],
        Group::Mask => vec![unfiltered_entry(1, float), unfiltered_entry(6, float)],
        Group::Lamps => vec![unfiltered_entry(0, float), unfiltered_entry(1, wgpu::TextureSampleType::Depth)],
        Group::Decal => vec![unfiltered_entry(0, float)],
        // Filterable, for a sampler that gathers four texels at once
        // (hybrid.wgsl, `jumps`); nothing is filtered.
        Group::Edges | Group::Jumps => {
            let mut entries = vec![
                filtered_entry(3, wgpu::TextureViewDimension::D2),
                filtered_entry(4, wgpu::TextureViewDimension::D2),
                wgpu::BindGroupLayoutEntry { binding: 5, visibility: fragment, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ];
            // Where the edges are.
            if group == Group::Edges {
                entries.push(filtered_entry(7, wgpu::TextureViewDimension::D2));
                entries.push(uniform_entry(8, fragment));
            }
            entries
        }
        Group::GlareSum => (1..7).map(|binding| unfiltered_entry(binding, float)).collect(),
        Group::Clouds => vec![
            unfiltered_entry(0, float),
            filtered_entry(CLOUD_LOW_BINDING, wgpu::TextureViewDimension::D3),
            filtered_entry(CLOUD_HIGH_BINDING, wgpu::TextureViewDimension::D3),
            filtered_entry(CLOUD_WEATHER_BINDING, wgpu::TextureViewDimension::D2),
            filtered_entry(RAIN_MAP_BINDING, wgpu::TextureViewDimension::D2),
        ],
        Group::CloudResolve => vec![
            unfiltered_entry(0, wgpu::TextureSampleType::Uint),
            unfiltered_entry(1, wgpu::TextureSampleType::Uint),
            unfiltered_entry(2, float),
            filtered_entry(RAIN_MAP_BINDING, wgpu::TextureViewDimension::D2),
        ],
        Group::CloudShadow => vec![
            filtered_entry(CLOUD_LOW_BINDING, wgpu::TextureViewDimension::D3),
            filtered_entry(CLOUD_WEATHER_BINDING, wgpu::TextureViewDimension::D2),
        ],
        Group::RainMap => vec![
            filtered_entry(CLOUD_LOW_BINDING, wgpu::TextureViewDimension::D3),
            filtered_entry(CLOUD_WEATHER_BINDING, wgpu::TextureViewDimension::D2),
            filtered_entry(RAIN_MAP_BINDING, wgpu::TextureViewDimension::D2),
        ],
        Group::Empty => vec![],
    }
}

/// Assembles and preprocesses a draw's shader, and says how large it
/// is. With naga (the `naga` feature) it is checked and sized up here;
/// without, its size and where its counts go are what the build
/// prepared (`Shaders::prepared`), for the very source assembled.
/// A draw's files as one text with `defines` applied (`preprocess`):
/// all that the settings change of its shader. `defines` holds the
/// draw's own too.
fn joined(shaders: &Shaders, draw: Draw, defines: &[&str]) -> Result<String, String> {
    let parts = draw.sources().iter().map(|part| shaders.get(part)).collect::<Result<Vec<_>, _>>()?;
    preprocess(&parts.join("\n"), defines).map_err(|e| format!("{}: {e}", draw.name()))
}

fn source(shaders: &Shaders, draw: Draw, defines: &[&str]) -> Result<(String, FragmentCost), String> {
    let defines: Vec<&str> = defines.iter().chain(draw.own_defines()).copied().collect();
    let source = joined(shaders, draw, &defines)?;
    let counted = defines.contains(&"COUNT");
    let (source, cost) = sized(shaders, draw, &prepared_name(draw, &defines), source, counted)?;
    // What its entry points do not reach left out (`shake`).
    Ok((crate::shader::shake(&source, &[draw.vertex_entry(), draw.fragment_entry()]), cost))
}

#[cfg(feature = "naga")]
fn sized(_: &Shaders, draw: Draw, _: &str, mut source: String, counted: bool) -> Result<(String, FragmentCost), String> {
    let name = draw.name();
    let mut module = validate(name, &source)?;
    if counted {
        source = instrument(&source).map_err(|e| format!("{name}: counting its loops: {e}"))?;
        module = validate(name, &source)?;
    }
    // A shadow map is depth alone, with no fragment shader.
    let cost = match fragment_cost(&module, draw.fragment_entry()) {
        Some(cost) => cost,
        None if pass_of(draw).colors.is_empty() => FragmentCost::default(),
        None => return Err(format!("{name}: no fragment shader")),
    };
    Ok((source, cost))
}

#[cfg(not(feature = "naga"))]
fn sized(shaders: &Shaders, _: Draw, name: &str, source: String, counted: bool) -> Result<(String, FragmentCost), String> {
    let prepared = shaders.prepared(name, counted)?;
    if prepared.print != crate::shader::print(&source) {
        return Err(format!("{name}: what the build prepared is of another source"));
    }
    let source = if counted { crate::shader::insert(&source, &prepared.counters) } else { source };
    Ok((source, prepared.cost))
}

/// What a page built without naga needs of the shaders: every draw's,
/// drawn, and counted where it is in the counted pass.
#[cfg(feature = "naga")]
pub fn prepare(shaders: &Shaders) -> Result<crate::shader::Prepared, String> {
    let mut prepared = crate::shader::Prepared::default();
    for variant in variants() {
        let (name, counted, shader) = prepare_variant(shaders, &variant)?;
        prepared.insert(&name, counted, shader);
    }
    Ok(prepared)
}

/// One of the shaders the build prepares: a draw's, drawn or counted,
/// with what else it is defined with.
#[cfg(feature = "naga")]
pub struct Variant {
    draw: Draw,
    counted: bool,
    extra: Option<Vec<&'static str>>,
}

/// Every shader the build prepares, in the order `prepare` takes them.
/// Each is worked out alone (`prepare_variant`), so a tool may share
/// them out over its threads: `//render:prepare` does, 15 s of naga on
/// one core otherwise.
#[cfg(feature = "naga")]
pub fn variants() -> Vec<Variant> {
    let every = DRAWS
        .iter()
        .map(|&draw| (draw, false, None))
        // Counted in either way of drawing the scene: a page may be
        // switched between them (`samples`), and counts whichever it
        // draws.
        .chain(every_counted_draw().map(|draw| (draw, true, None)))
        .chain([(Draw::Pavement, false, PaintShown::Cover), (Draw::Pavement, false, PaintShown::Black)].map(|(d, c, p)| (d, c, Some(p.defines()))))
        .map(|(draw, counted, extra)| (draw, counted, extra.map(<[&str]>::to_vec)))
        .chain([(Draw::Buildings, "SAMPLE_MASK"), (Draw::BuildingsCheap, "SAMPLE_MASK"), (Draw::Edges, "EDGES_OFF"), (Draw::Terrain, "WET_ALPHA"), (Draw::Shore, "WET_ALPHA"), (Draw::OpenWater, "LIVE_PROBE"), (Draw::Rotor, "DISC_LAYER"), (Draw::Effects, "DISC_LAYER"), (Draw::Aircraft, "SELF_ROTOR_SHADOW")].map(|(draw, define)| (draw, false, Some(vec![define]))))
        .chain([Draw::Terrain, Draw::Shore].map(|draw| (draw, false, Some(vec!["WET_ALPHA", "LIVE_PROBE"]))))
        // The roads' far field nearer (`Tuning::roads_far`), drawn in
        // either way and counted.
        .chain([Draw::Terrain, Draw::Shore].into_iter().flat_map(|draw| [(draw, false, Some(vec!["WET_ALPHA", "ROADS_NEARER"])), (draw, false, Some(vec!["ROADS_NEARER"])), (draw, true, Some(vec!["ROADS_NEARER"]))]))
        // The walk not made where there is no road (`Tuning::roads_skip`).
        .chain([Draw::Terrain, Draw::Shore].into_iter().flat_map(|draw| [(draw, false, Some(vec!["WET_ALPHA", "ROADS_SKIP"])), (draw, false, Some(vec!["WET_ALPHA", "LIVE_PROBE", "ROADS_SKIP"])), (draw, false, Some(vec!["ROADS_SKIP"])), (draw, true, Some(vec!["ROADS_SKIP"]))]))
        // The aircraft's lights worked out once (`Tuning::spot_once`),
        // drawn in either way and counted.
        .chain([Draw::Terrain, Draw::Shore].into_iter().flat_map(|draw| [(draw, false, Some(vec!["WET_ALPHA", "SPOT_ONCE"])), (draw, false, Some(vec!["WET_ALPHA", "LIVE_PROBE", "SPOT_ONCE"])), (draw, false, Some(vec!["SPOT_ONCE"])), (draw, true, Some(vec!["SPOT_ONCE"]))]))
        // The land's haze marched (`Tuning::haze_truth`), drawn in
        // either way.
        .chain([Draw::Terrain, Draw::Shore].into_iter().flat_map(|draw| [(draw, false, Some(vec!["WET_ALPHA", "HAZE_TRUTH"])), (draw, false, Some(vec!["HAZE_TRUTH"]))]))
        // The land a flat colour (`Tuning::terrain_flat`), drawn in
        // either way.
        .chain([Draw::Terrain, Draw::Shore].into_iter().flat_map(|draw| [(draw, false, Some(vec!["WET_ALPHA", "TERRAIN_FLAT"])), (draw, false, Some(vec!["TERRAIN_FLAT"]))]))
        // The open water shaded from the sea's state, and the sea's pass
        // with one more value held (`sea_split`).
        .chain([(Draw::OpenWater, vec!["SEA_SHADE"]), (Draw::OpenWater, vec!["SEA_SHADE", "LIVE_PROBE"]), (Draw::SeaState, vec!["LIVE_PROBE"])].map(|(draw, extra)| (draw, false, Some(extra))))
        // The water's variants, and the shore's in the hybrid scene too.
        .chain(WATER_VARIANTS.iter().flat_map(|&variant| {
            [
                (Draw::OpenWater, vec![variant]),
                (Draw::Shore, vec![variant]),
                (Draw::Shore, vec!["WET_ALPHA", variant]),
                (Draw::SeaState, vec![variant]),
                (Draw::OpenWater, vec![variant, "SEA_SHADE"]),
            ]
            .map(|(draw, extra)| (draw, false, Some(extra)))
        }));
    // And each of the day's and the night's variants, with whatever else
    // it is drawn with.
    let every: Vec<(Draw, bool, Option<Vec<&str>>)> = every.collect();
    let lit: Vec<(Draw, bool, Option<Vec<&str>>)> = Daylight::ALL
        .iter()
        .filter_map(|light| Some((light.draws(), light.define()?)))
        .flat_map(|(draws, define)| {
            every
                .iter()
                .filter(|(draw, counted, _)| !counted && draws.contains(draw))
                .map(move |(draw, counted, extra)| (*draw, *counted, Some(extra.clone().unwrap_or_default().into_iter().chain([define]).collect())))
        })
        .collect();
    every.into_iter().chain(lit).map(|(draw, counted, extra)| Variant { draw, counted, extra }).collect()
}

/// What the build prepares of one shader: the name it is kept by,
/// whether it is the counted one, and what was worked out of it.
#[cfg(feature = "naga")]
pub fn prepare_variant(shaders: &Shaders, variant: &Variant) -> Result<(String, bool, crate::shader::PreparedShader), String> {
    let (draw, counted) = (variant.draw, variant.counted);
    let parts = draw.sources().iter().map(|part| shaders.get(part)).collect::<Result<Vec<_>, _>>()?;
    let mut all = defines(counted);
    all.extend(variant.extra.clone().unwrap_or_default());
    let defined: Vec<&str> = all.iter().chain(draw.own_defines()).copied().collect();
    let plain = preprocess(&parts.join("\n"), &defined).map_err(|e| format!("{}: {e}", draw.name()))?;
    let counters = if counted { crate::shader::counters(&plain).map_err(|e| format!("{}: {e}", draw.name()))? } else { Vec::new() };
    let (shaken, cost) = source(shaders, draw, &all)?;
    // What the page is given is checked as well: what `shake` keeps
    // of every variant is a valid shader.
    validate(draw.name(), &shaken)?;
    Ok((prepared_name(draw, &all), counted, crate::shader::PreparedShader { print: crate::shader::print(&plain), cost, counters }))
}

/// Which of the terrain's triangles a draw draws: those with no water,
/// those all water, and the shore's, part of each (`Shores`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Quadrants {
    Land,
    Open,
    Shore,
    /// All of them (`Draw::TerrainDepth`).
    All,
}

/// What a draw does with its pass's depth target.
#[derive(Clone, Copy)]
enum DepthUse {
    /// An opaque surface: drawn where it is the closest so far.
    Surface,
    /// Drawn at the farthest depth, where nothing else has been.
    Behind,
    /// Drawn where it is closer than what is there, without writing
    /// its own depth.
    Tested,
    /// Written everywhere, whatever is there (`Draw::DepthPrime`).
    Prime,
    /// Drawn whatever is there, which it reads to hide itself
    /// (`Draw::Lights` in the hybrid scene).
    Read,
}

/// What is drawn laid over what is there by how much of the pixel it
/// covers, the colour already multiplied by that: landmarks.
const OVER: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::One,
    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
    operation: wgpu::BlendOperation::Add,
};

/// The hybrid scene's solid pass keeps the share of water in its colour's
/// alpha (`DRY`, landmark.wgsl). What covers part of a pixel takes that
/// share of the water away.
const COVERS_WATER: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Zero,
    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
    operation: wgpu::BlendOperation::Add,
};

/// The far buildings (`Draw::BuildingsSolid`) do too, and leave their
/// share of the pixel, times `FAR_MARK`, as less than no water: what the
/// edges' pass averages (hybrid.wgsl, `calmed`).
const MARKS_FAR: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Constant,
    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
    operation: wgpu::BlendOperation::ReverseSubtract,
};

/// The mark of a pixel that the far buildings cover whole, as the solid
/// pass's blend constant: hybrid.wgsl's `FAR_MARK`. So small that the
/// water's share is as without it, and the shore's edge with it.
const FAR_MARK: wgpu::Color = wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 / 1024.0 };

/// What covers its pixels whole, and is no water.
const DRY: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Zero,
    dst_factor: wgpu::BlendFactor::Zero,
    operation: wgpu::BlendOperation::Add,
};

/// Laid over what is there by its alpha, by which its colour is not
/// multiplied yet.
const COVERED: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::SrcAlpha,
    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
    operation: wgpu::BlendOperation::Add,
};

/// Light let through multiplied by what is there: the faint parts of the
/// landmarks over each other in their shadow maps.
const MULTIPLY: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Zero,
    dst_factor: wgpu::BlendFactor::Src,
    operation: wgpu::BlendOperation::Add,
};

/// Light added to what is there, in the target's compressed form
/// (`compressed` in common.wgsl): s + d (1 - s). For small values that
/// is s + d; it never reaches 1, which the compression cannot hold;
/// and for c / (1 + c) of each channel it is a + b + ab of the values
/// before compression, a little more than their sum where both are
/// near white. The lights that are points.
const SCREEN: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::One,
    dst_factor: wgpu::BlendFactor::OneMinusSrc,
    operation: wgpu::BlendOperation::Add,
};

/// Light added to what is there: the stars over the sky.
const ADD: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::One,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
};

/// The variant of `draw`'s shader the tuning and the rest choose: every
/// define its source is built with. Every choice of a variant is made
/// here, so that `pipeline_key`, made from it, changes with every one
/// (`Renderer::set_tuning`).
fn draw_defines(draw: Draw, counting: bool, paint: PaintShown, tuning: Tuning) -> Vec<&'static str> {
    let mut defines = defines(counting);
    if draw == Draw::Pavement {
        defines.extend(paint.defines());
    }
    if matches!(draw, Draw::OpenWater | Draw::Shore | Draw::SeaState) {
        defines.extend(tuning.water_variant());
    }
    // The open water shaded from the sea's state (`sea_split`);
    // not when its waves are counted, which they are where they are
    // worked out (`water=counts`).
    if draw == Draw::OpenWater && tuning.hybrid && !counting && !tuning.water_counts {
        defines.push("SEA_SHADE");
    }
    // Not when counted: what the counting pass draws has no light
    // in it, and its shaders are the full ones.
    if !counting {
        defines.extend(tuning.light.shaders(draw).define());
    }
    // The buildings' cover as a sample mask in the hybrid scene
    // (landmark.wgsl, `SAMPLE_MASK`); in the dark, with one sample, as
    // the alpha they are blended by.
    if matches!(draw, Draw::Buildings | Draw::BuildingsCheap) && tuning.hybrid && tuning.light != Daylight::Dark && tuning.coverage && !counting {
        defines.push("SAMPLE_MASK");
    }
    // In the hybrid scene's solid pass, the land's and the shore's
    // water share in the colour's alpha, for its edges (terrain.wgsl).
    if matches!(draw, Draw::Terrain | Draw::Shore) && tuning.hybrid && !counting {
        defines.push("WET_ALPHA");
    }
    // The land's haze marched at each fragment (`Tuning::haze_truth`).
    if matches!(draw, Draw::Terrain | Draw::Shore) && tuning.haze_truth && !counting {
        defines.push("HAZE_TRUTH");
    }
    // The land a flat colour (`Tuning::terrain_flat`).
    if matches!(draw, Draw::Terrain | Draw::Shore) && tuning.terrain_flat && !counting {
        defines.push("TERRAIN_FLAT");
    }
    // One more value held through the fragment (`Tuning::live_probe`).
    if PROBED.iter().enumerate().any(|(bit, &probed)| probed == draw && tuning.live_probe & (1 << bit) != 0) && !counting {
        defines.push("LIVE_PROBE");
    }
    // The rotors' discs into their own target in the hybrid scene; and
    // there the aircraft shades the rotors' shadow on itself, which the
    // decal over the solid pass does not reach.
    if matches!(draw, Draw::Rotor | Draw::Effects) && tuning.hybrid && !counting {
        defines.push("DISC_LAYER");
    }
    if draw == Draw::Aircraft && tuning.hybrid && !counting {
        defines.push("SELF_ROTOR_SHADOW");
    }
    // The aircraft's lights on the land and a road worked out together
    // (`Tuning::spot_once`), counted too.
    if matches!(draw, Draw::Terrain | Draw::Shore) && tuning.spot_once {
        defines.push("SPOT_ONCE");
    }
    // The roads' far field nearer (`Tuning::roads_far`), counted too.
    if matches!(draw, Draw::Terrain | Draw::Shore) && tuning.roads_far != 0 {
        defines.push("ROADS_NEARER");
    }
    // The walk not made where the far field holds no road
    // (`Tuning::roads_skip`), counted too.
    if matches!(draw, Draw::Terrain | Draw::Shore) && tuning.roads_skip {
        defines.push("ROADS_SKIP");
    }
    // The solid surfaces' edges left as drawn (`Tuning::no_edges`).
    if draw == Draw::Edges && tuning.no_edges {
        defines.push("EDGES_OFF");
    }
    defines
}

/// What the tuning chooses of the pipelines: each draw's defines
/// (`draw_defines`), and what else of a pipeline it sets: the buildings'
/// cover as alpha to coverage, the hybrid scene's passes, the scene's
/// samples and narrowed targets, the buildings in the solid pass. The
/// pipelines are made again where it changes.
fn pipeline_key(tuning: Tuning) -> String {
    let defines: Vec<String> = DRAWS.iter().map(|&draw| format!("{}: {}", draw.name(), draw_defines(draw, false, PaintShown::Lit, tuning).join(" "))).collect();
    format!(
        "{} | coverage {} hybrid {} samples {} narrow {} solid buildings {} depth first {} made {}",
        defines.join("; "),
        tuning.coverage,
        tuning.hybrid,
        tuning.samples,
        tuning.narrow,
        tuning.solid_buildings,
        tuning.depth_first,
        tuning.depth_made()
    )
}

/// The pipelines that draw `draws` or, with `counting`, the ones that
/// count how much of the picture they shade: the same in everything but
/// what a fragment writes and how it is blended. See `Counting`.
/// What matters of a browser's error at making a pipeline: Safari's is
/// the whole of the Metal source it wrote, tens of thousands of
/// characters, and then the compiler's errors. The first words and the
/// errors' lines, kept short.
pub fn brief(error: &str) -> String {
    let first: String = error.lines().next().unwrap_or("").chars().take(160).collect();
    // With each error its next line, which in Chrome is the line of the
    // shader it is in: the shaders reach the browser without their
    // comments and layout (`//render:wgsl`), so the number of a line is
    // not the file's, and its text is what finds it.
    let lines: Vec<&str> = error.lines().skip(1).collect();
    let errors: Vec<String> = (0..lines.len())
        .filter(|&i| lines[i].contains("error"))
        .take(4)
        .map(|i| {
            let text = lines.get(i + 1).map(|l| l.trim()).filter(|l| !l.is_empty() && !l.contains("error"));
            let said: String = lines[i].trim().chars().take(300).collect();
            text.map_or(said.clone(), |text| format!("{said}: `{}`", text.chars().take(160).collect::<String>()))
        })
        .collect();
    if errors.is_empty() { error.chars().take(600).collect() } else { format!("{first}\n  {}", errors.join("\n  ")) }
}

fn pipelines(
    device: &wgpu::Device,
    layouts: &Layouts,
    surface: wgpu::TextureFormat,
    shaders: &Shaders,
    draws: &[Draw],
    counting: bool,
    paint: PaintShown,
    tuning: Tuning,
    broken: Option<&str>,
) -> Result<Pipelines, String> {
    let mut built = HashMap::new();
    for &draw in draws {
        // A draw of the scene as it is not drawn now (`made_now`) has no
        // pipeline.
        if !PASSES.iter().any(|pass| made_now(pass) && pass.draws.contains(&draw)) {
            continue;
        }
        let defines = draw_defines(draw, counting, paint, tuning);
        let (mut source, cost) = source(shaders, draw, &defines)?;
        if broken == Some(draw.name()) {
            source.push_str("\nfn broken( {\n");
        }
        let pass = pass_in(draw, tuning.light);
        // Into the solid surfaces' pass, whose colour's alpha is the
        // water's share: what covers a pixel takes it away.
        let in_dark = pass.name == "scene dark" && DARK_DRAWS.contains(&draw);
        let descriptor = wgpu::ShaderModuleDescriptor {
            label: Some(draw.name()),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        };
        let module = if UNBOUNDED_LOOPS.contains(&draw) {
            // SAFETY: every loop of the scene's shaders ends: each counts
            // to a bound or walks a table whose lists are finite
            // (`UNBOUNDED_LOOPS`).
            unsafe { device.create_shader_module_trusted(descriptor, wgpu::ShaderRuntimeChecks { force_loop_bounding: false, ..wgpu::ShaderRuntimeChecks::checked() }) }
        } else {
            device.create_shader_module(descriptor)
        };
        let depth_use = match draw {
            Draw::DepthPrime => Some(DepthUse::Prime),
            Draw::Terrain | Draw::OpenWater | Draw::Shore | Draw::TerrainDepth | Draw::SeaState | Draw::Aircraft | Draw::Targets | Draw::Landmark | Draw::LandmarkLarge | Draw::Placed | Draw::Plants | Draw::PlantsFar | Draw::PlantsLarge | Draw::Buildings | Draw::BuildingsOpaque | Draw::BuildingsCheap | Draw::BuildingsLarge | Draw::BuildingsSolid | Draw::Bridges | Draw::AircraftShadow | Draw::LandmarkWholeShadow | Draw::LandmarkShadow | Draw::TreesShadow | Draw::BuildingsFrontShadow | Draw::BuildingsShadow | Draw::BridgesShadow => {
                Some(DepthUse::Surface)
            }
            // The pavement's surface where it covers whole pixels, before
            // the terrain, which is then shaded only where it is above it.
            Draw::PavementDepth => Some(DepthUse::Surface),
            // The solid pass's depth as it draws it, and where the
            // pavement is drawn over the terrain, blended.
            Draw::LargeUnder | Draw::BodiesUnder | Draw::PlantsUnder | Draw::SolidUnder | Draw::PavementUnder | Draw::LandUnder | Draw::OpenUnder | Draw::ShoreUnder => Some(DepthUse::Surface),
            Draw::PavementUnflag => Some(DepthUse::Tested),
            // Nearest of all, over whatever is there, where it is not
            // discarded.
            Draw::ThinMask => Some(DepthUse::Prime),
            Draw::LandmarkFaint => Some(DepthUse::Tested),
            // Hidden by what is in front of it, hiding nothing: what is
            // behind shows through it.
            Draw::Rotor | Draw::Blades | Draw::Effects => Some(DepthUse::Tested),
            Draw::Sky | Draw::Stars => Some(DepthUse::Behind),
            // Through the window over the terrain, writing none
            // (pavement.wgsl).
            // Each light in the hybrid scene hidden by what is at its
            // place, its whole quad (lights.wgsl).
            Draw::Lights if hybrid() && !counting => Some(DepthUse::Read),
            Draw::Lights | Draw::Pavement | Draw::PavementClear | Draw::PavementSharp => Some(DepthUse::Tested),
            _ => None,
        };
        let depth_stencil = pass.depth.zip(depth_use).map(|(target, depth_use)| {
            let (write, compare) = match depth_use {
                DepthUse::Tested if is_shadow_map(pass) => (false, wgpu::CompareFunction::Less),
                _ if is_shadow_map(pass) => (true, wgpu::CompareFunction::Less),
                DepthUse::Surface => (true, CLOSER),
                DepthUse::Behind => (false, UNTOUCHED),
                DepthUse::Tested => (false, CLOSER),
                DepthUse::Prime => (true, wgpu::CompareFunction::Always),
                DepthUse::Read => (false, wgpu::CompareFunction::Always),
            };
            // A shadow map's surfaces are pushed back from the sun a
            // little, more where they slope away from it, so that a
            // surface does not shadow itself. The faint parts are at
            // the depth the parts drawn whole would be, and are tested
            // against them as they are.
            let bias = if is_shadow_map(pass) {
                wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                }
            } else {
                Default::default()
            };
            wgpu::DepthStencilState {
                format: target_format(target, surface).0,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias,
            }
        });
        // Counting adds what is drawn to what is there, in the channels
        // the blend constant picks.
        let blend = if counting {
            Some(wgpu::BlendState {
                color: COUNT_BLEND,
                alpha: COUNT_BLEND,
            })
        } else if matches!(draw, Draw::Stars | Draw::GlareSplat) {
            Some(wgpu::BlendState { color: ADD, alpha: ADD })
        } else if draw == Draw::Lights {
            Some(wgpu::BlendState { color: SCREEN, alpha: SCREEN })
        } else if draw == Draw::BuildingsSolid {
            Some(wgpu::BlendState { color: OVER, alpha: MARKS_FAR })
        } else if in_dark {
            let color = match draw {
                // Their colour is not multiplied by their cover
                // (`COVERAGE`, landmark.wgsl).
                Draw::Buildings | Draw::BuildingsCheap if tuning.coverage => COVERED,
                Draw::Landmark | Draw::Placed | Draw::Plants | Draw::PlantsFar | Draw::Bridges | Draw::Blades => OVER,
                _ => wgpu::BlendComponent::REPLACE,
            };
            let alpha = if color == wgpu::BlendComponent::REPLACE { DRY } else { COVERS_WATER };
            Some(wgpu::BlendState { color, alpha })
        } else if matches!(draw, Draw::Landmark | Draw::Placed | Draw::Plants | Draw::PlantsFar | Draw::Bridges | Draw::Pavement | Draw::PavementClear | Draw::PavementSharp | Draw::Compose | Draw::Rotor | Draw::Blades | Draw::Effects | Draw::Rain) {
            Some(wgpu::BlendState { color: OVER, alpha: OVER })
        } else if matches!(draw, Draw::LandmarkFaint | Draw::RotorShadow | Draw::RotorDecal) {
            Some(wgpu::BlendState { color: MULTIPLY, alpha: MULTIPLY })
        } else {
            None
        };
        // The parts drawn whole write depth alone.
        let write_mask = if matches!(draw, Draw::LandmarkWholeShadow | Draw::LandmarkShadow | Draw::TreesShadow | Draw::BuildingsFrontShadow | Draw::BuildingsShadow | Draw::BridgesShadow | Draw::PavementDepth | Draw::TerrainDepth | Draw::DepthPrime | Draw::LargeUnder | Draw::BodiesUnder | Draw::PlantsUnder | Draw::SolidUnder | Draw::PavementUnder) { wgpu::ColorWrites::empty() } else { wgpu::ColorWrites::ALL };
        let targets: Vec<Option<wgpu::ColorTargetState>> = pass
            .colors
            .iter()
            .enumerate()
            .filter(|&(_, &target)| !left_out(target))
            .map(|(i, &target)| {
                Some(wgpu::ColorTargetState {
                    format: target_format(target, surface).0,
                    // The scene's distance is what is nearest, written as it
                    // is: a part of a pixel a landmark covers is as near as
                    // the landmark.
                    // A light drawn as a point leaves the distance of what is
                    // behind it, which the clouds are marched to, being too
                    // small to hide anything, and adds to its metered light,
                    // and to the share of it the night's cap leaves out,
                    // what it adds if it is steady (`fs_out_light`,
                    // common.wgsl); a star leaves all of it.
                    blend: if i == 0 || counting {
                        blend
                    } else if draw == Draw::Lights {
                        Some(wgpu::BlendState { color: ADD, alpha: ADD })
                    } else if draw == Draw::Blades {
                        Some(wgpu::BlendState { color: OVER, alpha: OVER })
                    } else if matches!(draw, Draw::Pavement | Draw::PavementClear | Draw::PavementSharp | Draw::Compose) {
                        // The pavement is where the terrain is, and an
                        // edge's share of a pixel is as near as the
                        // grass beside it: its distance and metered
                        // light are blended by its cover, as its colour.
                        blend
                    } else {
                        None
                    },
                    write_mask: match draw {
                        // In the hybrid scene the pavement leaves the water
                        // share the solid pass keeps in the colour's alpha
                        // (`WET_ALPHA`) as it is.
                        Draw::Pavement | Draw::PavementClear | Draw::PavementSharp if hybrid() && !counting && i == 0 => wgpu::ColorWrites::COLOR,
                        _ if i == 0 || counting => write_mask,
                        Draw::Lights => wgpu::ColorWrites::GREEN | wgpu::ColorWrites::BLUE | wgpu::ColorWrites::ALPHA,
                        // The disc leaves the distance, the metered light
                        // and the cover of what is behind it: what it
                        // lets through is what the clouds are marched to
                        // and the lights hidden by.
                        // So do the tracers and the smoke.
                        Draw::Stars | Draw::Rotor | Draw::Effects => wgpu::ColorWrites::empty(),
                        _ => write_mask,
                    },
                })
            })
            .collect();
        let model_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<ModelVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint16x2],
        };
        let terrain_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<TerrainVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 2 => Float32],
        };
        let landmark_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<crate::landmark::Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3, 4 => Snorm8x4, 5 => Float32x2, 6 => Uint32],
        };
        let placements = wgpu::VertexBufferLayout {
            array_stride: size_of::<crate::landmark::Placement>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![7 => Float32x3, 8 => Uint32, 9 => Float32x4, 10 => Float32x3],
        };
        // One number for every instance: a stride of 0.
        let cascade_layout = wgpu::VertexBufferLayout {
            array_stride: 0,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![11 => Uint32],
        };
        let star_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<StarVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
        };
        let lamp_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<LampVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32x3, 3 => Float32x3, 4 => Float32x3, 5 => Float32x2, 6 => Float32x3, 7 => Float32x3],
        };
        let pavement_layout = wgpu::VertexBufferLayout {
            array_stride: crate::pavement::VERTEX_BYTES as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Snorm8x4, 3 => Snorm8x4, 4 => Snorm8x4, 5 => Float16x4, 6 => Float16x4],
        };
        let target_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<crate::combat::Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3],
        };
        let target_instances = wgpu::VertexBufferLayout {
            array_stride: size_of::<crate::combat::TargetInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![3 => Float32x4, 4 => Float32x4, 5 => Float32x4],
        };
        let sprite_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<crate::combat::SpriteInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4],
        };
        let drop_layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<crate::rain::Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
        };
        let buffers: Vec<Option<wgpu::VertexBufferLayout>> = match draw {
            Draw::Rain => vec![Some(drop_layout)],
            Draw::Targets => vec![Some(target_layout), Some(target_instances)],
            Draw::Effects => vec![Some(sprite_layout)],
            Draw::Terrain | Draw::OpenWater | Draw::Shore | Draw::TerrainDepth | Draw::SeaState | Draw::LandUnder | Draw::OpenUnder | Draw::ShoreUnder => vec![Some(terrain_layout)],
            Draw::Pavement | Draw::PavementClear | Draw::PavementSharp | Draw::PavementDepth | Draw::PavementUnder | Draw::PavementUnflag => vec![Some(pavement_layout)],
            Draw::Aircraft | Draw::Blades | Draw::AircraftShadow => vec![Some(model_layout)],
            Draw::Landmark | Draw::LandmarkLarge | Draw::BodiesUnder | Draw::Placed | Draw::Plants | Draw::PlantsFar | Draw::PlantsLarge | Draw::PlantsUnder => vec![Some(landmark_layout), Some(placements)],
            Draw::LandmarkWholeShadow | Draw::LandmarkShadow | Draw::TreesShadow | Draw::LandmarkFaint => vec![Some(landmark_layout), Some(placements), Some(cascade_layout)],
            Draw::Buildings | Draw::BuildingsOpaque | Draw::BuildingsCheap | Draw::BuildingsLarge | Draw::BuildingsSolid | Draw::Bridges | Draw::BuildingsFrontShadow | Draw::BuildingsShadow | Draw::BridgesShadow | Draw::LargeUnder | Draw::SolidUnder => vec![Some(landmark_layout)],
            Draw::Stars => vec![Some(star_layout)],
            Draw::Lights | Draw::GlareSplat => vec![Some(lamp_layout)],
            _ => vec![],
        };
        // The model's surfaces are closed and seen from outside only, and
        // so are a landmark's. A terrain skirt faces whichever way its
        // edge does. From the sun every face of a landmark is drawn:
        // a building stands on the ground without a floor. Of those all in
        // front of a cascade, the faces towards the sun are enough
        // (`covers::Open`).
        let cull_mode = matches!(draw, Draw::Aircraft | Draw::Blades | Draw::Landmark | Draw::LandmarkLarge | Draw::Placed | Draw::Plants | Draw::PlantsFar | Draw::PlantsLarge | Draw::PlantsUnder | Draw::Buildings | Draw::BuildingsOpaque | Draw::BuildingsCheap | Draw::BuildingsLarge | Draw::BuildingsSolid | Draw::Bridges | Draw::LargeUnder | Draw::BodiesUnder | Draw::SolidUnder | Draw::BuildingsFrontShadow).then_some(wgpu::Face::Back);
        // The rotors' shadow's cylinder from inside: each pixel it covers
        // once, the camera in it or not.
        let cull_mode = if draw == Draw::RotorDecal { Some(wgpu::Face::Front) } else { cull_mode };
        let first = pass.colors.first().copied().or(pass.depth).expect("a target");
        let make = || device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(draw.name()),
            layout: Some(layouts.of(draw)),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(draw.vertex_entry()),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState {
                cull_mode,
                ..Default::default()
            },
            depth_stencil,
            multisample: wgpu::MultisampleState {
                count: target_format(first, surface).1,
                // The buildings' cover, as samples (`Draw::Buildings`).
                alpha_to_coverage_enabled: matches!(draw, Draw::Buildings | Draw::BuildingsCheap) && !counting && tuning.coverage && !tuning.hybrid && target_format(first, surface).1 > 1,
                ..Default::default()
            },
            fragment: (!targets.is_empty()).then(|| wgpu::FragmentState {
                module: &module,
                entry_point: Some(draw.fragment_entry()),
                compilation_options: Default::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        });
        let pipeline = if std::env::var("RADV_DEBUG").is_ok_and(|flags| flags.contains("shaderstats")) {
            reported(&format!("{} | {}", draw.name(), defines.join(",")), |line| eprintln!("{line}"), make)
        } else {
            make()
        };
        built.insert(draw, (pipeline, cost));
    }
    Ok(Pipelines { pipelines: built })
}

/// Makes a pipeline between two lines that name it. Mesa's RADV writes
/// the statistics of a pipeline's shaders as it makes it, without its name
/// (deck/flights README, "Read the shader registers"). One is made at a
/// time, whatever the threads (`make_asides`): what is between the lines is
/// then of that pipeline alone.
fn reported<T>(name: &str, say: impl Fn(&str), make: impl FnOnce() -> T) -> T {
    static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _alone = ALONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    say(&format!("ezfs pipeline: {name}"));
    let made = make();
    say(&format!("ezfs pipeline made: {name}"));
    made
}

/// A pipeline being made aside (`crate::aside`): the browser's when it
/// is made, None where it was made there and then (a native device), or
/// why it could not be, briefly (`brief`).
type Aside = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<wgpu::RenderPipeline>, String>>>>;

/// Makes `draw`'s pipeline as `pipelines` does, in error scopes of its
/// own, aside where it can be (`crate::aside`): what wgpu was given, and
/// its making.
fn make_aside(device: &wgpu::Device, layouts: &Layouts, surface: wgpu::TextureFormat, shaders: &Shaders, draw: Draw, tuning: Tuning, broken: Option<&str>) -> (Result<Pipelines, String>, Aside) {
    // A test's internal error (`break-shader=<draw>:internal`): the
    // browser's own, as a compiler that fails on a shader gives.
    let failing = broken.and_then(|b| b.strip_suffix(":internal")).is_some_and(|name| name == draw.name());
    let scopes = if failing { crate::scopes::push_failing(device, &format!("a test's internal error, making {}", draw.name())) } else { crate::scopes::push(device) };
    let (made, mut aside) = crate::aside::aside(device, || pipelines(device, layouts, surface, shaders, &[draw], false, PaintShown::Lit, tuning, broken));
    // In a browser what they catch is of the shader module, its WGSL;
    // the pipeline's own faults are the answer to its making.
    let popped = scopes.pop();
    let aside = aside.pop();
    let making = Box::pin(async move {
        if let Some(error) = popped.await {
            return Err(brief(&error.to_string()));
        }
        match aside {
            Some(aside) => aside.await.map(Some).map_err(|e| brief(&e)),
            None => Ok(None),
        }
    });
    (made, making)
}

/// `make` (`make_aside`) for each of `wanted`, in order. In a browser one
/// after another, as each only asks for its pipeline. On a native device
/// each compiles its own there and then, so all the cores share them.
#[cfg(target_arch = "wasm32")]
fn make_asides<T>(wanted: &[T], make: impl Fn(&T) -> (Result<Pipelines, String>, Aside)) -> Vec<(Result<Pipelines, String>, Aside)> {
    wanted.iter().map(make).collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn make_asides<T: Sync>(wanted: &[T], make: impl Fn(&T) -> (Result<Pipelines, String>, Aside) + Sync) -> Vec<(Result<Pipelines, String>, Aside)> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let cores = std::thread::available_parallelism().map_or(1, usize::from).min(wanted.len());
    let mut made: Vec<_> = std::thread::scope(|scope| {
        let work = || {
            let mut made = Vec::new();
            while let Some((n, wanted)) = Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).and_then(|n| Some((n, wanted.get(n)?))) {
                let (pipelines, aside) = make(wanted);
                // Its answer is there at once, and another thread may take it.
                let answer = crate::aside::spawn(aside).take().unwrap_or_else(|| Err("its making did not end".into()));
                made.push((n, pipelines, answer));
            }
            made
        };
        let threads: Vec<_> = (0..cores).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    });
    made.sort_by_key(|(n, _, _)| *n);
    made.into_iter().map(|(_, pipelines, answer)| (pipelines, Box::pin(std::future::ready(answer)) as Aside)).collect()
}

/// `made`, the pipelines wgpu was given, with the browser's `pipeline`
/// in their place where it was made aside.
fn made_aside(made: Pipelines, pipeline: Option<wgpu::RenderPipeline>) -> HashMap<Draw, MadePipeline> {
    let mut pipelines = made.pipelines;
    if let Some(pipeline) = pipeline {
        pipelines.values_mut().for_each(|entry| entry.0 = pipeline.clone());
    }
    pipelines
}

/// A texture the renderer owns, and the view passes draw into or read.
struct Held {
    target: Target,
    texture: wgpu::Texture,
    /// The whole of it, as passes read it: an array if it has layers.
    view: wgpu::TextureView,
    /// Each layer alone, as a pass draws into it.
    layers: Vec<wgpu::TextureView>,
}

/// Creates the targets of `TARGETS` that `which` picks, the surface
/// being `width` by `height`.
/// The targets only the clouds draw into, and their history: a texel
/// each when the sky has none (`Renderer::set_clouded`).
const CLOUD_TARGETS: [Target; 3] = [Target::CloudMarch, Target::Clouds, Target::CloudHistory];

fn create_targets(device: &wgpu::Device, width: u32, height: u32, clouded: bool, which: impl Fn(&TargetDesc) -> bool) -> Vec<Held> {
    TARGETS
        .iter()
        .filter(|desc| which(desc))
        .map(|desc| {
            // What a pass reads can also be copied out, for `Counting`,
            // and a colour into, for what is uploaded.
            let read = if desc.read && format_of(desc).is_depth_stencil_format() {
                wgpu::TextureUsages::TEXTURE_BINDING
            } else if desc.read {
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST
            } else {
                wgpu::TextureUsages::empty()
            };
            let (w, h) = Scene::now().size(desc, width, height, clouded);
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(desc.label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: desc.layers,
                },
                mip_level_count: 1,
                sample_count: samples_of(desc),
                dimension: wgpu::TextureDimension::D2,
                format: format_of(desc),
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | read,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(if desc.layers > 1 { wgpu::TextureViewDimension::D2Array } else { wgpu::TextureViewDimension::D2 }),
                ..Default::default()
            });
            let layers = (0..desc.layers)
                .filter(|_| desc.layers > 1)
                .map(|layer| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: layer,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                })
                .collect();
            Held { target: desc.target, texture, view, layers }
        })
        .collect()
}

/// The bytes a set of targets takes.
fn held_bytes(held: &[Held]) -> u64 {
    held.iter()
        .map(|h| {
            let size = h.texture.size();
            size.width as u64 * size.height as u64 * size.depth_or_array_layers as u64 * h.texture.sample_count() as u64 * texel_bytes(h.texture.format())
        })
        .sum()
}

/// The render targets the size of the surface.
struct Targets {
    held: Vec<Held>,
    /// The scene and the clouds as the tonemap pass reads them.
    tonemap_group: wgpu::BindGroup,
    /// The scene's distance and the noise as the clouds' march reads
    /// them.
    clouds_group: wgpu::BindGroup,
    /// The march, the clouds kept and the scene's distance, for keeping
    /// them.
    resolve_group: wgpu::BindGroup,
    /// The scene and the clouds as the meter reads them.
    meter_group: wgpu::BindGroup,
    meter_cells_group: wgpu::BindGroup,
    meter_read_group: wgpu::BindGroup,
    /// Each level of the glare's pyramid but the last, for the halving
    /// after it; the levels, for their sum.
    glare_groups: Vec<wgpu::BindGroup>,
    glare_sum_group: wgpu::BindGroup,
    /// The scene's frame group with the sea's state in place of two
    /// tables, for the open water shaded from it (`SEA_BINDINGS`).
    sea_frame_group: wgpu::BindGroup,
    /// The hybrid scene's: see `Group::Prime`, `Group::Compose`.
    prime_group: wgpu::BindGroup,
    compose_group: wgpu::BindGroup,
    lamps_group: wgpu::BindGroup,
    decal_group: wgpu::BindGroup,
    edges_group: wgpu::BindGroup,
    mask_group: wgpu::BindGroup,
    jumps_group: wgpu::BindGroup,
}

fn targets(device: &wgpu::Device, layouts: &Layouts, picture: (u32, u32), tone: &wgpu::Buffer, tables: &Tables, clouded: bool) -> Targets {
    let held = create_targets(device, picture.0, picture.1, clouded, |desc| desc.size.is_none());
    bind_targets(device, layouts, held, tone, tables)
}

/// The bind groups that read the targets the size of the surface.
fn bind_targets(device: &wgpu::Device, layouts: &Layouts, held: Vec<Held>, tone: &wgpu::Buffer, tables: &Tables) -> Targets {
    let table = |target: Target| &tables.held.iter().find(|h| h.target == target).expect("a table").view;
    let (weather, rain_map) = (table(Target::CloudWeather), table(Target::RainMap));
    let view = |target: Target| &held.iter().find(|h| h.target == target).expect("a target").view;
    let scene = view(Target::Scene);
    let texture = |binding, target| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view(target)),
    };
    Targets {
        clouds_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("clouds"),
            layout: &layouts.clouds_group,
            entries: &[
                texture(0, Target::SceneDistanceResolved),
                wgpu::BindGroupEntry { binding: CLOUD_LOW_BINDING, resource: wgpu::BindingResource::TextureView(&tables.cloud_low_view) },
                wgpu::BindGroupEntry { binding: CLOUD_HIGH_BINDING, resource: wgpu::BindingResource::TextureView(&tables.cloud_high_view) },
                wgpu::BindGroupEntry { binding: CLOUD_WEATHER_BINDING, resource: wgpu::BindingResource::TextureView(weather) },
                wgpu::BindGroupEntry { binding: RAIN_MAP_BINDING, resource: wgpu::BindingResource::TextureView(rain_map) },
            ],
        }),
        resolve_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cloud resolve"),
            layout: &layouts.cloud_resolve_group,
            entries: &[
                texture(0, Target::CloudMarch),
                texture(1, Target::CloudHistory),
                texture(2, Target::SceneDistanceResolved),
                wgpu::BindGroupEntry { binding: RAIN_MAP_BINDING, resource: wgpu::BindingResource::TextureView(rain_map) },
            ],
        }),
        tonemap_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tonemap"),
            layout: &layouts.tonemap_group,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(scene),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: tone.as_entire_binding(),
                },
                texture(2, Target::Clouds),
                texture(3, Target::GlareSum),
                texture(4, Target::SceneDistanceResolved),
                texture(6, Target::RotorDisc),
            ],
        }),
        meter_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("meter"),
            layout: &layouts.meter_group,
            entries: &[texture(2, Target::Clouds), texture(3, Target::GlareSum), texture(4, Target::SceneDistanceResolved)],
        }),
        meter_cells_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("meter cells"),
            layout: &layouts.meter_cells_group,
            entries: &[texture(2, Target::Clouds), texture(3, Target::GlareSum), texture(4, Target::SceneDistanceResolved), texture(6, Target::RotorDisc)],
        }),
        meter_read_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("meter read"),
            layout: &layouts.meter_read_group,
            entries: &[wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&tables.held.iter().find(|h| h.target == Target::MeterCells).expect("the meter's cells").view),
            }],
        }),
        glare_groups: GLARE_LEVELS[..GLARE_LEVELS.len() - 1]
            .iter()
            .map(|&level| match level {
                // The first, filtered: its halving reads two texels a
                // fetch (glare.wgsl, `GLARE_FIRST`). Clamped to its edges,
                // as the other halvings' loads are.
                Target::Glare0 => device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("glare first"),
                    layout: &layouts.glare_first_group,
                    entries: &[
                        texture(0, level),
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&device.create_sampler(&wgpu::SamplerDescriptor {
                                label: Some("glare first"),
                                mag_filter: wgpu::FilterMode::Linear,
                                min_filter: wgpu::FilterMode::Linear,
                                ..Default::default()
                            })),
                        },
                    ],
                }),
                _ => device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("glare"), layout: &layouts.glare_group, entries: &[texture(0, level)] }),
            })
            .collect(),
        sea_frame_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sea frame"),
            layout: &layouts.frame_group,
            entries: &tables
                .scene_frame
                .iter()
                .map(|(binding, bound)| match SEA_BINDINGS.iter().find(|(b, _)| b == binding) {
                    Some(&(_, target)) => texture(*binding, target),
                    None => wgpu::BindGroupEntry { binding: *binding, resource: bound.resource() },
                })
                .collect::<Vec<_>>(),
        }),
        prime_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("prime"),
            layout: &layouts.prime_group,
            entries: &[texture(0, Target::SceneSolidDepth)],
        }),
        edges_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("edges"),
            layout: &layouts.edges_group,
            entries: &[
                texture(3, Target::SceneSolid),
                texture(4, Target::SceneDistanceResolved),
                wgpu::BindGroupEntry {
                    binding: 5,
                    // Clamped to the edge, as `textureLoad`s are clamped.
                    resource: wgpu::BindingResource::Sampler(&device.create_sampler(&wgpu::SamplerDescriptor { label: Some("edges"), ..Default::default() })),
                },
                texture(7, Target::EdgeJumps),
                wgpu::BindGroupEntry { binding: 8, resource: tone.as_entire_binding() },
            ],
        }),
        jumps_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("jumps"),
            layout: &layouts.jumps_group,
            entries: &[
                texture(3, Target::SceneSolid),
                texture(4, Target::SceneDistanceResolved),
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&device.create_sampler(&wgpu::SamplerDescriptor { label: Some("jumps"), ..Default::default() })),
                },
            ],
        }),
        compose_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("compose"),
            layout: &layouts.compose_group,
            entries: &[texture(1, Target::SceneThin), texture(2, Target::SceneDistanceThin)],
        }),
        mask_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mask"),
            layout: &layouts.mask_group,
            entries: &[texture(1, Target::SceneThin), texture(6, Target::SolidUnder)],
        }),
        decal_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("decal"),
            layout: &layouts.decal_group,
            entries: &[texture(0, Target::SceneDistanceResolved)],
        }),
        lamps_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lamps"),
            layout: &layouts.lamps_group,
            entries: &[texture(0, Target::SceneDistanceThin), texture(1, Target::SceneSolidDepth)],
        }),
        glare_sum_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glare sum"),
            layout: &layouts.glare_sum_group,
            entries: &GLARE_LEVELS[1..].iter().enumerate().map(|(n, &level)| texture(n as u32 + 1, level)).collect::<Vec<_>>(),
        }),
        held,
    }
}

/// The atmosphere's tables, and the frame's bind group as each stage
/// sees them.
struct Tables {
    held: Vec<Held>,
    /// The water's sky (`Target::WaterSky`) copied tile by tile into
    /// three dimensions: across, the azimuth from the light; down, the
    /// angle from the zenith; and in depth, the light's angle, its tiles
    /// one after another for each height of the water. A read filters
    /// between two angles of the light at once, where the table's tiles
    /// side by side took two reads.
    water_sky: wgpu::Texture,
    /// Textures that stand in for a table not yet made, one of each kind.
    _stand_in: Vec<wgpu::Texture>,
    /// The clouds' noise textures, uploaded (`Renderer::set_cloud_noise`):
    /// the shapes and the detail.
    cloud_low: wgpu::Texture,
    cloud_high: wgpu::Texture,
    cloud_low_view: wgpu::TextureView,
    cloud_high_view: wgpu::TextureView,
    groups: Vec<(Stage, wgpu::BindGroup)>,
    /// What the scene's frame group binds, each binding's resource.
    scene_frame: Vec<(u32, Bound)>,
    /// The clouds' frame group, every table in it made.
    cloud_frame: wgpu::BindGroup,
    /// The noise and the weather map for the clouds' shadows.
    cloud_shadow: wgpu::BindGroup,
    rain_map: wgpu::BindGroup,
    /// The slices of the tables summed from them.
    slices: wgpu::BindGroup,
}

/// A resource a bind group binds, owned.
enum Bound {
    Buffer(wgpu::Buffer),
    Sampler(wgpu::Sampler),
    View(wgpu::TextureView),
}

impl Bound {
    fn of(resource: &wgpu::BindingResource) -> Bound {
        match resource {
            wgpu::BindingResource::Buffer(binding) if binding.offset == 0 && binding.size.is_none() => Bound::Buffer(binding.buffer.clone()),
            wgpu::BindingResource::Sampler(sampler) => Bound::Sampler((*sampler).clone()),
            wgpu::BindingResource::TextureView(view) => Bound::View((*view).clone()),
            _ => unreachable!("the frame's group binds whole buffers, samplers and views"),
        }
    }

    fn resource(&self) -> wgpu::BindingResource<'_> {
        match self {
            Bound::Buffer(buffer) => buffer.as_entire_binding(),
            Bound::Sampler(sampler) => wgpu::BindingResource::Sampler(sampler),
            Bound::View(view) => wgpu::BindingResource::TextureView(view),
        }
    }
}

/// The bindings of the scene's frame group that the open water's
/// fragments shaded from the sea's state read the sea at, in place of
/// the tables they do not read: the multiple scattering's and the sky
/// view's (water.wgsl, `SEA_SHADE`).
const SEA_BINDINGS: [(u32, Target); 2] = [(4, Target::SeaSlopes), (6, Target::SeaFoam)];

impl Tables {
    fn group(&self, stage: Stage) -> &wgpu::BindGroup {
        &self.groups.iter().find(|(s, _)| *s == stage).expect("a group for every stage").1
    }
}

/// How a table is read.
#[derive(Clone, Copy, PartialEq)]
enum TableRead {
    Filtered,
    /// A depth map, compared.
    Compared,
    /// The same of an array of them, a layer for each cascade.
    FilteredLayers,
    ComparedLayers,
    /// Filtered in three dimensions: the water's sky (`Tables::water_sky`).
    Filtered3d,
}

impl TableRead {
    fn is_depth(self) -> bool {
        matches!(self, TableRead::Compared | TableRead::ComparedLayers)
    }

    fn dimension(self) -> wgpu::TextureViewDimension {
        match self {
            TableRead::Filtered | TableRead::Compared => wgpu::TextureViewDimension::D2,
            TableRead::FilteredLayers | TableRead::ComparedLayers => wgpu::TextureViewDimension::D2Array,
            TableRead::Filtered3d => wgpu::TextureViewDimension::D3,
        }
    }
}

/// The textures of the frame's group, after the uniforms and the
/// samplers: their binding, the target, the stage that makes it and
/// how it is read. The bindings are those of atmosphere.wgsl and
/// common.wgsl. The heightfield is uploaded, not made by a stage; it is
/// there from the first.
const TABLE_BINDINGS: [(u32, Target, Stage, TableRead); 13] = [
    (3, Target::Transmittance, Stage::Transmittance, TableRead::Filtered),
    (4, Target::MultipleScattering, Stage::MultipleScattering, TableRead::Filtered),
    (5, Target::Irradiance, Stage::Irradiance, TableRead::Filtered),
    (6, Target::SkyView, Stage::SkyView, TableRead::Filtered),
    (7, Target::Aerial, Stage::Aerial, TableRead::Filtered),
    (9, Target::Heightfield, Stage::Transmittance, TableRead::Filtered),
    (10, Target::SunShadow, Stage::SunShadow, TableRead::Filtered),
    (12, Target::AircraftShadow, Stage::AircraftShadow, TableRead::Compared),
    (14, Target::WaterSky, Stage::WaterSky, TableRead::Filtered3d),
    (15, Target::WaterReflectance, Stage::WaterReflectance, TableRead::Filtered),
    (19, Target::Cascades, Stage::Cascades, TableRead::ComparedLayers),
    (20, Target::CascadeCover, Stage::Cascades, TableRead::FilteredLayers),
    (24, Target::Coarse, Stage::Transmittance, TableRead::Filtered),
];

/// The cascades' uniform: `CascadesUniform`, common.wgsl's `Cascades`.
const CASCADES_UNIFORM: u32 = 18;

/// Mirrors `Cascades` in common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CascadesUniform {
    cascades: [CascadeUniform; shadow::CASCADES],
    /// `shadow::up_along`; the last is padding.
    up: [f32; 4],
    /// How high the casters reach (`shadow::Lit::tops`), four to a vector.
    tops: [shadow::Tops; shadow::CASCADES],
}

/// Mirrors `Cascade` in common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CascadeUniform {
    light: [[f32; 4]; 4],
    /// The size of a texel, m, a texel's share of the map (one over its
    /// size), and the cascade searched (`shadow::Lit::searched`); the last
    /// is padding.
    texel: [f32; 4],
}

/// The clouds' uniform, `clouds::Uniform`, clouds.wgsl's `Clouds`, and
/// the sampler that wraps around their noise. The marine layer's map is
/// among `TABLE_BINDINGS`, at 24.
const CLOUDS_UNIFORM: u32 = 22;
const CLOUD_SAMPLER: u32 = 25;

/// The waves' uniform: `waves::Uniform`, water.wgsl's `Waves`.
const WAVES_UNIFORM: u32 = 17;

/// The water's uniform: `water::Uniform`, water.wgsl's `Water`.
const WATER_UNIFORM: u32 = 13;

/// The samplers' bindings: filtering the tables, comparing depth in
/// the shadow maps, and reading the landmarks' shadow maps' depths as
/// they are, for the sun's penumbra (`cascade_blockers`, common.wgsl).
const TABLE_SAMPLER: u32 = 2;
const SHADOW_SAMPLER: u32 = 11;
const DEPTH_SAMPLER: u32 = 21;

fn tables(
    device: &wgpu::Device,
    layouts: &Layouts,
    frame: &wgpu::Buffer,
    atmosphere: &wgpu::Buffer,
    water: &wgpu::Buffer,
    waves: &wgpu::Buffer,
    cascades: &wgpu::Buffer,
    clouds: &wgpu::Buffer,
    rotors: &wgpu::Buffer,
) -> Tables {
    let held = create_targets(device, 1, 1, true, |desc| desc.size.is_some());
    let noise = |label, size| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: size },
            mip_level_count: mip_levels(size),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: CLOUD_NOISE_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    };
    let cloud_low = noise("cloud shapes", CLOUD_LOW);
    let cloud_high = noise("cloud detail", CLOUD_HIGH);
    let cloud_low_view = cloud_low.create_view(&Default::default());
    let cloud_high_view = cloud_high.create_view(&Default::default());
    // The noise wraps around on every axis, and is read from its levels
    // as finely as a sample sees it, between levels too.
    let cloud_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("cloud noise"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    });
    let stand_in_of = |label, format, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let stand_in = stand_in_of("stand-in", TABLE_FORMAT, wgpu::TextureUsages::TEXTURE_BINDING);
    let stand_in_depth = stand_in_of(
        "stand-in depth",
        DEPTH_FORMAT,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let stand_in_cover = stand_in_of("stand-in cover", CASCADE_COVER_FORMAT, wgpu::TextureUsages::TEXTURE_BINDING);
    let stand_in_cascades = stand_in_of(
        "stand-in cascades",
        CASCADE_FORMAT,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let stand_in_view = stand_in.create_view(&Default::default());
    // The water's sky (`Tables::water_sky`).
    let water_sky = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("water sky, by the light's angle"),
        size: wgpu::Extent3d {
            width: WATER_SKY_AZIMUTHS,
            height: WATER_SKY_ZENITHS,
            depth_or_array_layers: WATER_SKY_LIGHTS * WATER_SKY_HEIGHTS,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: TABLE_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let water_sky_view = water_sky.create_view(&Default::default());
    let stand_in_depth_view = stand_in_depth.create_view(&Default::default());
    let layered = |texture: &wgpu::Texture| {
        texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
    };
    let stand_in_cover_view = layered(&stand_in_cover);
    let stand_in_cascades_view = layered(&stand_in_cascades);
    // Clamped across the tables' heights; around the sky-view table's
    // azimuth, which closes on itself.
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("tables"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    // 1 where what is drawn is no farther from the sun than the map.
    let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("shadow"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        compare: Some(wgpu::CompareFunction::LessEqual),
        ..Default::default()
    });
    // The depths themselves, texel by texel.
    let depth_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("depth"),
        ..Default::default()
    });
    let frame_entries = |stage: Stage, which: &dyn Fn(u32) -> bool| {
            let mut entries = vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: atmosphere.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: WATER_UNIFORM,
                    resource: water.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: WAVES_UNIFORM,
                    resource: waves.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: TABLE_SAMPLER,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: SHADOW_SAMPLER,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: DEPTH_SAMPLER,
                    resource: wgpu::BindingResource::Sampler(&depth_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: CASCADES_UNIFORM,
                    resource: cascades.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: ROTORS_UNIFORM,
                    resource: rotors.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: CLOUDS_UNIFORM,
                    resource: clouds.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: CLOUD_SAMPLER,
                    resource: wgpu::BindingResource::Sampler(&cloud_sampler),
                },
            ];
            for (binding, target, made_by, read) in TABLE_BINDINGS.into_iter().filter(|(binding, ..)| which(*binding)) {
                // Never drawn into, so bound from the first, empty until
                // its table is made and copied in (`Renderer::precompute`).
                let view = if read == TableRead::Filtered3d {
                    &water_sky_view
                } else if made_by < stage {
                    &held.iter().find(|h| h.target == target).expect("a table").view
                } else {
                    match read {
                        TableRead::Filtered => &stand_in_view,
                        TableRead::Compared => &stand_in_depth_view,
                        TableRead::FilteredLayers => &stand_in_cover_view,
                        TableRead::ComparedLayers => &stand_in_cascades_view,
                        TableRead::Filtered3d => unreachable!("bound above"),
                    }
                };
                entries.push(wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(view),
                });
            }
            entries
    };
    // The scene's, owned, for the open water's own (`Targets::sea_frame_group`).
    let scene_frame = frame_entries(Stage::Scene, &|_| true).iter().map(|entry| (entry.binding, Bound::of(&entry.resource))).collect();
    let groups = STAGES
        .iter()
        .map(|&stage| {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("frame"),
                layout: &layouts.frame_group,
                entries: &frame_entries(stage, &|_| true),
            });
            (stage, group)
        })
        .collect();
    let cloud_frame = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("cloud frame"),
        layout: &layouts.cloud_frame_group,
        entries: &frame_entries(Stage::Scene, &|binding| CLOUD_FRAME_TABLES.contains(&binding)),
    });
    let weather = &held.iter().find(|h| h.target == Target::CloudWeather).expect("the weather map").view;
    let cloud_shadow = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("cloud shadow"),
        layout: &layouts.cloud_shadow_group,
        entries: &[
            wgpu::BindGroupEntry { binding: CLOUD_LOW_BINDING, resource: wgpu::BindingResource::TextureView(&cloud_low_view) },
            wgpu::BindGroupEntry { binding: CLOUD_WEATHER_BINDING, resource: wgpu::BindingResource::TextureView(weather) },
        ],
    });
    let view = |target: Target| &held.iter().find(|h| h.target == target).expect("a table's slices").view;
    let rain_map = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rain map"),
        layout: &layouts.rain_map_group,
        entries: &[
            wgpu::BindGroupEntry { binding: CLOUD_LOW_BINDING, resource: wgpu::BindingResource::TextureView(&cloud_low_view) },
            wgpu::BindGroupEntry { binding: CLOUD_WEATHER_BINDING, resource: wgpu::BindingResource::TextureView(weather) },
            wgpu::BindGroupEntry { binding: RAIN_MAP_BINDING, resource: wgpu::BindingResource::TextureView(view(Target::RainCells)) },
        ],
    });
    let slices = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("slices"),
        layout: &layouts.slices_group,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view(Target::MultipleScatteringLight)) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view(Target::MultipleScatteringShare)) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(view(Target::IrradianceSlices)) },
        ],
    });
    Tables {
        slices,
        held,
        scene_frame,
        water_sky,
        _stand_in: vec![stand_in, stand_in_depth, stand_in_cover, stand_in_cascades],
        cloud_low,
        cloud_high,
        cloud_low_view,
        cloud_high_view,
        groups,
        cloud_frame,
        cloud_shadow,
        rain_map,
    }
}

/// What some draws came to.
#[derive(Clone, Copy, Default)]
struct Drawn {
    draw_calls: u32,
    triangles: u64,
}

/// A buffer on its way back from the GPU. Reading takes the GPU as long
/// as it takes to get to the commands that wrote the buffer, some frames,
/// and nothing here waits for it.
struct Readback {
    buffer: wgpu::Buffer,
    /// One of `WAITING`, `MAPPED` and `FAILED`, set when the GPU answers.
    state: Arc<AtomicU8>,
}

const WAITING: u8 = 0;
const MAPPED: u8 = 1;
const FAILED: u8 = 2;

/// How a `Readback` stands.
enum Read {
    Waiting,
    /// The buffer's content. The buffer can be written again.
    Done(Vec<u8>),
    Failed,
}

impl Readback {
    /// Asks for the content of `buffer`, which must allow `MAP_READ`.
    /// The commands that write it must have been submitted, or given to
    /// `Queue::then`.
    fn start(queue: &Queue, buffer: wgpu::Buffer) -> Readback {
        let state = Arc::new(AtomicU8::new(WAITING));
        queue.then({
            let (buffer, state) = (buffer.clone(), state.clone());
            move |_| buffer.map_async(wgpu::MapMode::Read, .., move |result| state.store(if result.is_ok() { MAPPED } else { FAILED }, Ordering::Release))
        });
        Readback { buffer, state }
    }

    /// The content, if it has arrived. Call until it is not `Waiting`.
    fn poll(&self) -> Read {
        match self.state.load(Ordering::Acquire) {
            WAITING => Read::Waiting,
            MAPPED => {
                let Ok(view) = self.buffer.get_mapped_range(..) else {
                    return Read::Failed;
                };
                let bytes = view.to_vec();
                drop(view);
                self.buffer.unmap();
                Read::Done(bytes)
            }
            _ => Read::Failed,
        }
    }
}

/// Number of rows per command buffer for each table in `Renderer::precompute_bands`.
fn band_rows(name: &str) -> u32 {
    match name {
        // A slice a band, its pixels marching 160 steps each and 256.
        "multiple scattering slices" => MULTIPLE_SCATTERING_SIZE.1,
        "irradiance slices" => IRRADIANCE_SIZE.1,
        "water sky" => 32,
        _ => u32::MAX,
    }
}

/// How many frames' pass times may be on their way back from the GPU at
/// once. A frame drawn while that many are is not timed.
const TIMED_AT_ONCE: usize = 4;

/// Measures the GPU time of each pass with timestamp queries: the GPU
/// notes its clock at the start and at the end of every pass.
///
/// That is the time the GPU spent on the pass's commands, which is what
/// the passes are budgeted by. It leaves out the browser's compositor
/// and whatever the GPU does between passes.
///
/// Only WebGPU has these queries, and only where the adapter has the
/// `timestamp-query` feature. Browsers round the timestamps so that they
/// cannot be used to tell what else the machine is doing: Chrome to
/// 100 µs, unless it is started with its "WebGPU Developer Features"
/// flag (chrome://flags/#enable-webgpu-developer-features), which gives
/// them as the GPU does. A pass shorter than that reads as 0 or 0.1 ms.
/// (https://developer.chrome.com/blog/new-in-webgpu-121)
struct Timing {
    /// Two timestamps for each pass of a frame: its start, then its end.
    queries: wgpu::QuerySet,
    /// Where the timestamps are written when a frame's passes are done.
    resolved: wgpu::Buffer,
    /// Buffers to copy them into for reading back, and those on their
    /// way, oldest first, each with the number of its frame.
    free: Vec<wgpu::Buffer>,
    reading: VecDeque<(DrawnFrame, Readback)>,
    /// Nanoseconds per unit of the timestamps.
    period: f32,
    /// Every frame's GPU time as it arrives, with the frame's number,
    /// until taken (`Renderer::take_gpu_frame_times`); kept only once
    /// asked for (`Renderer::keep_gpu_frame_times`), and otherwise None.
    kept: Option<Vec<FrameTime>>,
}

/// A frame's GPU time as it arrived: its number, the time from its first
/// pass's start to its last's end, ms, and each pass's that ran, by name.
pub type FrameTime = (u64, f64, Vec<(&'static str, f64)>);

/// A frame whose timestamps are on their way back: its number, how the
/// rule had its buildings drawn (`buildings_order`), and its passes, each
/// with whether it ran: a pass that did not wrote no timestamps.
struct DrawnFrame {
    number: u64,
    way: Way,
    dark: bool,
    passes: Vec<(&'static str, bool)>,
}

/// A frame's times as they arrived, ms: each pass's, the whole frame's,
/// and that of the passes that the buildings' order changes.
struct Arrived {
    number: u64,
    way: Way,
    /// Whether its passes were the dark's (`Daylight::Dark`).
    dark: bool,
    passes: Vec<Option<f64>>,
    frame: Option<f64>,
    scene: Option<f64>,
}

/// The first and the last of the passes that the buildings' order
/// changes, in either order: the time from the start of the first that
/// ran to the last's end is what `buildings_order` compares.
const ORDERED_PASSES: [&str; 3] = ["scene under", "scene solid", "scene compose"];

/// How many passes run every frame.
const FRAME_PASS_COUNT: usize = {
    let (mut n, mut i) = (0, 0);
    while i < PASSES.len() {
        if matches!(PASSES[i].when, When::Always) {
            n += 1;
        }
        i += 1;
    }
    n
};

/// The bytes of a frame's timestamps.
const TIMESTAMP_BYTES: u64 = (2 * FRAME_PASS_COUNT * size_of::<u64>()) as u64;

impl Timing {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Timing {
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: TIMESTAMP_BYTES,
                usage,
                mapped_at_creation: false,
            })
        };
        Timing {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("pass times"),
                ty: wgpu::QueryType::Timestamp,
                count: 2 * FRAME_PASS_COUNT as u32,
            }),
            resolved: buffer("pass times", wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            free: (0..TIMED_AT_ONCE)
                .map(|_| buffer("pass times read", wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ))
                .collect(),
            reading: VecDeque::new(),
            period: queue.get_timestamp_period(),
            kept: None,
        }
    }

    /// The times of the frames whose timestamps have arrived since this
    /// was last called, oldest first.
    fn arrived(&mut self) -> Vec<Arrived> {
        let mut arrived = Vec::new();
        while let Some((frame, front)) = self.reading.front() {
            match front.poll() {
                Read::Waiting => break,
                Read::Done(bytes) => {
                    let ran: Vec<bool> = frame.passes.iter().map(|&(_, ran)| ran).collect();
                    let total = frame_time(&bytes, &ran, self.period);
                    let ordered: Vec<bool> = frame.passes.iter().map(|&(name, ran)| ran && ORDERED_PASSES.contains(&name)).collect();
                    let scene = frame_time(&bytes, &ordered, self.period);
                    let passes = pass_times(&bytes, self.period);
                    if let (Some(kept), Some(ms)) = (&mut self.kept, total) {
                        let each = frame.passes.iter().zip(&passes).filter_map(|(&(name, ran), ms)| Some((name, ms.filter(|_| ran)?))).collect();
                        kept.push((frame.number, ms, each));
                    }
                    arrived.push(Arrived { number: frame.number, way: frame.way, dark: frame.dark, passes, frame: total, scene });
                    self.free.extend(self.reading.pop_front().map(|(_, read)| read.buffer));
                }
                // The buffer is not used again: one frame fewer is timed
                // at once.
                Read::Failed => self.reading.pop_front().into_iter().for_each(|(_, read)| read.buffer.destroy()),
            }
        }
        arrived
    }
}

/// The time each pass took, ms, from a frame's timestamps as the GPU
/// wrote them: for each pass its start and its end, as 64-bit counts of
/// `period` nanoseconds. None for a pass whose clock ran backwards,
/// which a GPU's may when it is reset between the two.
fn pass_times(timestamps: &[u8], period: f32) -> Vec<Option<f64>> {
    let ticks: Vec<u64> = timestamps
        .chunks_exact(size_of::<u64>())
        .map(|bytes| u64::from_le_bytes(bytes.try_into().expect("eight bytes")))
        .collect();
    ticks
        .chunks_exact(2)
        .map(|pass| Some(pass[1].checked_sub(pass[0])? as f64 * period as f64 / 1e6))
        .collect()
}

/// The time from the start of a frame's first pass to the end of its
/// last, ms, from the same timestamps: of the passes that `ran`, since a
/// pass left out stamps nothing. This, not the sum of the pass times, is
/// what the frame cost the GPU: a GPU that puts off a pass's work until
/// it has seen the whole frame, as Apple's do, stamps the passes so
/// that they overlap, and their sum counts that work twice.
fn frame_time(timestamps: &[u8], ran: &[bool], period: f32) -> Option<f64> {
    let tick = |slot: usize| timestamps.get(8 * slot..8 * slot + 8).map(|bytes| u64::from_le_bytes(bytes.try_into().expect("eight bytes")));
    let first = tick(2 * ran.iter().position(|&r| r)?)?;
    let last = tick(2 * ran.iter().rposition(|&r| r)? + 1)?;
    Some(last.checked_sub(first)? as f64 * period as f64 / 1e6)
}

/// Counts how much of the picture each draw of the world shades, by
/// drawing it once more in a way that can be added up.
///
/// The draws of the scene's pass are issued as in any frame, with the
/// same depth test, into the same targets. But every fragment writes 1
/// and what it ran in its loops (`COUNT` in common.wgsl, and
/// `shader::instrument`), and these are added to what is there, in two
/// channels of their own for each draw: the blend constant picks them.
/// After the pass, a pixel's red is how many times the first draw
/// shaded it and its green what those fragments ran in loops, its blue
/// and alpha the same for the second, each the average of the pixel's
/// samples. The picture is read back, and the mean of a channel is how
/// many times over the whole target that draw shaded, or what it ran.
/// So a shader that walks a list costs what the walk did, where it
/// did, in the scene drawn: `DrawStats::work`.
///
/// What it counts is samples that passed the depth test when they were
/// drawn, so surfaces hidden by what was drawn before them cost
/// nothing, as on a GPU that tests depth before shading. It does not see
/// that a GPU runs the shader once for every triangle that touches a
/// pixel, which makes many small triangles cost more than this says.
struct Counting {
    /// Built when shading is first counted, and again after the shaders
    /// change.
    pipelines: Option<Pipelines>,
    /// Whether the next frame is to be counted.
    asked: bool,
    /// The counts on their way back, a picture for every two draws of
    /// the counted pass, then the clouds' depth with the samples their
    /// march took, each with its size.
    reading: Option<Vec<(Readback, u32, u32, bool)>>,
}

/// What a fragment writes when counting, 1, times the blend constant,
/// added to what is there.
const COUNT_BLEND: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Constant,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
};

/// The channels that each draw of the counted pass is counted in, as a
/// blend constant: its fragments, and what they ran in loops.
const COUNT_CHANNELS: [wgpu::Color; 2] = [
    wgpu::Color { r: 1.0, g: 1.0, b: 0.0, a: 0.0 },
    wgpu::Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 },
];

/// Operations to a unit of what a fragment writes of its loops' work
/// when counting: `counted` in common.wgsl.
const COUNT_WORK_UNIT: f64 = 1024.0;

/// The passes whose shading is counted: those that draw the world. With
/// four samples, the one scene pass; in the hybrid scene, its solid pass
/// and its thin pass, each counted just before it is drawn and their
/// counts one after the other in the record, so that the buildings,
/// landmarks, bridges and aircraft are held to their budgets as before.
/// Each is read from a target of `HDR_FORMAT`: its resolve, or its
/// colour where it has one sample. Each has more draws than there are
/// channels, so it is counted in rounds, two draws to a round: each
/// round draws the whole pass, for the depth to be what it is, with the
/// draws of the other rounds adding nothing. The build prepares the
/// counted shaders of every one (`prepare`): a page drawn in the hybrid
/// scene whose count's shaders were not, from the build of the other
/// way, waited for its count for good.
const COUNTED_PASSES: [&str; 5] = ["scene", "scene solid", "scene thin", "scene dark", "scene lights"];

/// The counted passes drawn now, in order.
fn counted_passes(dark: bool) -> impl Iterator<Item = &'static Pass> {
    frame_passes(dark).filter(|pass| COUNTED_PASSES.contains(&pass.name))
}

/// The slots a pass's counts take in the record: its rounds' channels.
fn count_slots(pass: &Pass) -> usize {
    pass.draws.len().div_ceil(COUNT_CHANNELS.len()) * COUNT_CHANNELS.len()
}

/// Where a draw of `pass` is in the record of counts, if it is counted.
fn counted_slot(pass: &Pass, draw: Draw, dark: bool) -> Option<usize> {
    let mut before = 0;
    for counted in counted_passes(dark) {
        if counted.name == pass.name {
            return counted.draws.iter().position(|d| *d == draw).map(|n| before + n);
        }
        before += count_slots(counted);
    }
    None
}

/// Every draw that may be counted, whichever scene is drawn: for the
/// build's shaders (`prepare`).
#[cfg(feature = "naga")]
fn every_counted_draw() -> impl Iterator<Item = Draw> {
    PASSES.iter().filter(|pass| COUNTED_PASSES.contains(&pass.name)).flat_map(|pass| pass.draws.iter().copied())
}

/// The bytes of a pixel of `HDR_FORMAT`: four 16-bit floats.
const COUNT_PIXEL_BYTES: u32 = 8;

/// The bytes of a row of counts in the buffer they are read into. WebGPU
/// wants rows to start at multiples of 256 bytes.
fn count_row_bytes(width: u32) -> u32 {
    (width * COUNT_PIXEL_BYTES).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}

/// The value of a 16-bit float (IEEE 754-2008 binary16) from its bits.
fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = ((bits >> 10) & 0x1f) as i32;
    let fraction = (bits & 0x3ff) as f32 / 1024.0;
    sign * match exponent {
        0 => fraction * 2f32.powi(-14),
        31 if fraction == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + fraction) * 2f32.powi(exponent - 15),
    }
}

/// The 16-bit float (IEEE 754-2008 binary16) nearest a value, as bits:
/// rounded to nearest, overflowing to infinity, with subnormals.
fn f32_to_half(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32;
    let mantissa = bits & 0x7f_ffff;
    if exponent == 0xff {
        return sign | 0x7c00 | if mantissa != 0 { 0x200 } else { 0 };
    }
    let e = exponent - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        let m = mantissa | 0x80_0000;
        let shift = (14 - e) as u32;
        let half = m >> shift;
        let rest = m & ((1 << shift) - 1);
        let round = (rest > (1 << (shift - 1))) || (rest == (1 << (shift - 1)) && half & 1 == 1);
        return sign | (half + round as u32) as u16;
    }
    let half = ((e as u32) << 10) | (mantissa >> 13);
    let rest = mantissa & 0x1fff;
    let round = rest > 0x1000 || (rest == 0x1000 && half & 1 == 1);
    sign | (half + round as u32) as u16
}

/// The mean of each channel of a picture of counts, `width` by `height`
/// pixels of `HDR_FORMAT` in rows of `count_row_bytes`.
fn mean_counts(picture: &[u8], width: u32, height: u32) -> [f64; 4] {
    let mut sums = [0.0; 4];
    for row in picture.chunks(count_row_bytes(width) as usize).take(height as usize) {
        for pixel in row.chunks_exact(COUNT_PIXEL_BYTES as usize).take(width as usize) {
            for (sum, channel) in sums.iter_mut().zip(pixel.chunks_exact(2)) {
                *sum += half(u16::from_le_bytes([channel[0], channel[1]])) as f64;
            }
        }
    }
    sums.map(|sum| sum / (width as f64 * height as f64))
}

/// The bytes of a row of the clouds' target as it is read back: four
/// 32-bit words a texel, in rows that start at multiples of 256 bytes.
fn march_row_bytes(width: u32) -> u32 {
    (width * 16).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}

/// The two 16-bit floats WGSL's `pack2x16float` put in a word: the
/// first in the low half.
fn unpack_halves(word: u32) -> [f32; 2] {
    [half(word as u16), half((word >> 16) as u16)]
}

/// The means of the clouds' march, `width` by `height` texels in rows
/// of `march_row_bytes`: the scene's distance (log2), the samples along
/// the ray and towards the light, and 0, as `mean_counts` gives four.
fn mean_march(picture: &[u8], width: u32, height: u32) -> [f64; 4] {
    let mut sums = [0.0; 4];
    for row in picture.chunks(march_row_bytes(width) as usize).take(height as usize) {
        for texel in row.chunks_exact(16).take(width as usize) {
            let word = |i: usize| u32::from_le_bytes(texel[4 * i..4 * i + 4].try_into().expect("four bytes"));
            let [_, depth] = unpack_halves(word(2));
            let [steps, light] = [word(3) & 0xfff, word(3) >> 12 & 0xfff].map(|n| n as f32);
            for (sum, value) in sums.iter_mut().zip([depth, steps, light, 0.0]) {
                *sum += value as f64;
            }
        }
    }
    sums.map(|sum| sum / (width as f64 * height as f64))
}

/// The rows a probed pixel takes in the buffer it is read into: see
/// `Renderer::copy_probe`.
const PROBE_ROWS: u64 = 2;

/// The scene's light at a pixel, exposed, from what its target holds,
/// with the clouds over it: `composited` in composite.wgsl, from the
/// scene's texel and the clouds' as cloud_resolve.wgsl packs it.
fn composite(stored: Vec3, texel: [u32; 4]) -> Vec3 {
    let [r, g] = unpack_halves(texel[0]);
    let [b, a] = unpack_halves(texel[1]);
    decoded(stored) * a + Vec3::new(r, g, b)
}

/// The frame before's camera and clouds, as far as keeping its clouds
/// needs them (cloud_resolve.wgsl).
struct KeptClouds {
    camera: glam::DVec3,
    /// The camera's axes as the frame's uniform has them.
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    exposure: f32,
    size: (u32, u32),
    utc: f64,
    /// The weather's layers and marine layer, none for no clouds.
    weather: Option<([Option<clouds::Layer>; clouds::MAX_LAYERS], Option<clouds::Marine>)>,
}

/// How many turns the clouds take to settle: `Renderer::clouds_settled`.
/// A still's, eight rounds, eight rays of each pixel's own, marched back
/// to back. A page flown or timed, two rounds in frames of its own: 128
/// frames, as long as before the march's block was 8, where eight
/// rounds would be 512, half a minute on the M1 Pro.
const CLOUDS_SETTLE: u32 = CLOUD_BLOCK * CLOUD_BLOCK * 8;
const CLOUDS_SETTLE_FLOWN: u32 = CLOUD_BLOCK * CLOUD_BLOCK * 2;

/// How many of the clouds' turns a still picture's frame marches, back
/// to back: sixteen, a frame's work on the GPU as it was with blocks of
/// 4 by 4, a quarter of a round of 8 by 8.
/// A program that draws stills has no page to keep alive, and draws the
/// scene behind them less often.
const CLOUDS_BACK_TO_BACK: u32 = if cfg!(target_arch = "wasm32") { 16 } else { 128 };

/// How far a still's exposure may be from the one its clouds were gathered
/// at, as a ratio, for them to be brought to it: four stops. The clouds
/// are kept as exposed light in 16-bit floats, which hold their full
/// precision for fourteen stops below 1. Beyond, as from day to night,
/// what was too dark to hold is lost, and they are gathered again.
const CLOUDS_REEXPOSED: f32 = 16.0;

/// How far the camera may move from one frame to the next, m, and the
/// clock run, s, for the frame before's clouds to be kept: beyond, it
/// has jumped.
const KEPT_REACH: f64 = 2000.0;
const KEPT_TIME: f64 = 2.0;

impl KeptClouds {
    /// Whether `now` is from the same place, looking the same way, at the
    /// same time, as this one: the exposure aside.
    fn same_place(&self, now: &KeptClouds) -> bool {
        self.camera == now.camera && self.right == now.right && self.up == now.up && self.forward == now.forward && self.utc == now.utc
    }

    /// Whether `now` sees exactly what this one did: the same camera, the
    /// same exposure, the same time.
    fn same_view(&self, now: &KeptClouds) -> bool {
        self.camera == now.camera && self.right == now.right && self.up == now.up && self.forward == now.forward && self.exposure == now.exposure && self.utc == now.utc
    }

    /// Whether a frame drawn now as `now` goes on from this one.
    fn continues(&self, now: &KeptClouds) -> bool {
        self.size == now.size
            && (now.camera - self.camera).length() <= KEPT_REACH
            && (now.utc - self.utc).abs() <= KEPT_TIME
            && self.weather == now.weather
            && self.exposure > 0.0
    }
}

/// Exposed light from what the scene's target holds: the inverse of the
/// compression of `exposed` in common.wgsl, as `decoded` in tonemap.wgsl.
fn decoded(stored: Vec3) -> Vec3 {
    let m = stored.max_element().min(1.0 - 1.0 / 1024.0);
    stored / (1.0 - m)
}

/// The log2 value that two bytes of the meter's pixel stand for: see
/// meter.wgsl.
fn meter_reading(high: u8, low: u8) -> f64 {
    const LOWEST: f64 = -24.0;
    const RANGE: f64 = 48.0;
    LOWEST + RANGE * (high as f64 + low as f64 / 255.0) / 255.0
}

/// The aircraft's model on the GPU.
struct Aircraft {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    /// The indices of what is not a rotor's blade, which come first; the
    /// blades' follow.
    body_count: u32,
    /// The first of those, without the nodes that the cockpit view leaves
    /// out (`model::Node::outside_only`).
    inside_count: u32,
    /// Its rotors (`model::rotors`), at most `MAX_ROTORS`.
    rotors: Vec<model::Rotor>,
    /// The size of the vertex and of the index buffer, bytes.
    vertex_bytes: u64,
    index_bytes: u64,
    /// Node transforms and materials: `AircraftUniform`.
    uniform: wgpu::Buffer,
    /// The same as it was drawn, in its own and in an enemy's livery
    /// (`combat::livery`).
    liveries: Box<[AircraftUniform; 2]>,
    bind_group: wgpu::BindGroup,
    node_count: usize,
    /// A sphere that holds it as it was drawn, centre and radius, in the
    /// model's axes: what its shadow map covers. Moving parts move
    /// within it.
    bounds: (Vec3, f32),
}

/// A sphere around a model as it was drawn, on the centre of the box that
/// holds it, with room for a propeller turning and surfaces moving.
fn bounds(model: &model::Model) -> (Vec3, f32) {
    model::bounds(model).map_or((Vec3::ZERO, 1.0), |(low, high)| ((low + high) / 2.0, (high - low).length() / 2.0 * 1.1))
}

/// Puts a model's triangles in one vertex and one index buffer, each
/// corner tagged with its node and its material, so the whole aircraft is
/// one draw whatever its parts are doing.
fn aircraft(
    device: &wgpu::Device,
    queue: &Queue,
    layout: &wgpu::BindGroupLayout,
    model: &model::Model,
) -> Result<Aircraft, String> {
    if model.nodes.len() > MAX_NODES || model.materials.len() > MAX_MATERIALS {
        return Err(format!(
            "the model has {} nodes and {} materials; the renderer takes {MAX_NODES} and {MAX_MATERIALS}",
            model.nodes.len(),
            model.materials.len(),
        ));
    }
    if let Some(material) = model.materials.iter().find(|m| m.double_sided) {
        return Err(format!(
            "material {:?} is double sided; the renderer draws surfaces from outside only",
            material.name
        ));
    }
    let rotors: Vec<model::Rotor> = model::rotors(model).into_iter().take(MAX_ROTORS).collect();
    // The blades' triangles after the rest, each corner tagged with its
    // rotor (`ModelVertex::material`).
    let (mut vertices, mut body, mut outside, mut blades) = (Vec::new(), Vec::<u32>::new(), Vec::<u32>::new(), Vec::<u32>::new());
    for (node, mesh) in model.nodes.iter().enumerate().filter_map(|(i, n)| Some((i, n.mesh?))) {
        let rotor = rotors.iter().position(|r| r.node == node);
        for primitive in &model.meshes[mesh].primitives {
            let first = vertices.len() as u32;
            let tagged = vertices.len() as u32 + primitive.positions.len() as u32;
            // Each corner twice where it is a rotor's, once untagged for
            // the hub and once tagged for the blades.
            vertices.extend(primitive.positions.iter().zip(&primitive.normals).map(|(p, n)| ModelVertex {
                position: p.to_array(),
                normal: n.to_array(),
                node: node as u16,
                material: primitive.material as u16,
            }));
            let Some(r) = rotor else {
                let part = if model.nodes[node].outside_only { &mut outside } else { &mut body };
                part.extend(primitive.indices.iter().map(|i| first + i));
                continue;
            };
            vertices.extend(primitive.positions.iter().zip(&primitive.normals).map(|(p, n)| ModelVertex {
                position: p.to_array(),
                normal: n.to_array(),
                node: node as u16,
                material: primitive.material as u16 | ((r as u16 + 1) << 8),
            }));
            for t in primitive.indices.chunks_exact(3) {
                if model::is_blade(&rotors[r], t.iter().map(|&i| primitive.positions[i as usize])) {
                    blades.extend(t.iter().map(|i| tagged + i));
                } else {
                    body.extend(t.iter().map(|i| first + i));
                }
            }
        }
    }
    let inside_count = body.len() as u32;
    let body_count = inside_count + outside.len() as u32;
    let indices: Vec<u32> = body.into_iter().chain(outside).chain(blades).collect();
    let mut uniform = AircraftUniform::zeroed();
    for (slot, material) in uniform.materials.iter_mut().zip(&model.materials) {
        *slot = [material.base_color, [material.metallic, material.roughness, 0.0, 0.0]];
    }
    for (n, rotor) in rotors.iter().enumerate() {
        for (i, band) in rotor.bands.iter().enumerate() {
            let at = n * model::BANDS + i;
            uniform.rotor_materials[at / 4][at % 4] = band.material as u32;
        }
    }
    let buffer = |label, contents: &[u8], usage| {
        queue.buffer(device, label, contents, usage)
    };
    let mut liveries = Box::new([uniform; 2]);
    for (slot, material) in liveries[1].materials.iter_mut().zip(&model.materials) {
        slot[0] = crate::combat::livery(&material.name, material.base_color);
    }
    let uniform = buffer(
        "aircraft",
        bytemuck::bytes_of(&uniform),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    Ok(Aircraft {
        vertices: buffer("aircraft vertices", bytemuck::cast_slice(&vertices), wgpu::BufferUsages::VERTEX),
        indices: buffer("aircraft indices", bytemuck::cast_slice(&indices), wgpu::BufferUsages::INDEX),
        index_count: indices.len() as u32,
        body_count,
        inside_count,
        rotors,
        vertex_bytes: size_of_val(vertices.as_slice()) as u64,
        index_bytes: size_of_val(indices.as_slice()) as u64,
        bind_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("aircraft"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        }),
        uniform,
        liveries,
        node_count: model.nodes.len(),
        bounds: bounds(model),
    })
}

/// A landmark's instances on the GPU, drawn in colour from this buffer
/// (after `INSTANCE_PREFIX` empty records, which nothing reads now) and
/// copied from it into its cascades' shadows (`CasterBatch`). Each
/// record's `ordinal` is the landmark's slot in the arena's parts, which
/// the shadow's shader places the instance by (landmark_shadow.wgsl), so
/// that landmarks of one prototype cast in one draw.
struct Placed {
    buffer: wgpu::Buffer,
    /// The same records for the processor, of what is drawn run by run
    /// (`Renderer::prepare_placed`): one write of all the runs in sight
    /// takes less of a frame than a copy on the GPU for each.
    records: Vec<crate::landmark::Placement>,
    count: u32,
    /// Of trees: where in `buffer`, after all, the few of each run begin that
    /// cast from `SPARSE_FROM` on, and where the last end. Else empty.
    sparse: Vec<u32>,
    /// What it has copies of: one thing, or each kind of tree.
    prototypes: Vec<std::sync::Arc<Prototype>>,
    runs: Vec<Stretch>,
    /// Of trees: how often they were halved (`thin::drawn`).
    halved: u8,
    /// Of trees: how many pixels wide they are where the first go.
    near_crown: f32,
}

impl Placed {
    /// Which instances cast for whole runs in a cascade.
    fn casting(&self, runs: &std::ops::Range<u32>, layer: usize) -> std::ops::Range<u32> {
        if layer < SPARSE_FROM || self.sparse.is_empty() {
            return runs.clone();
        }
        let first = self.runs.partition_point(|run| run.range.end <= runs.start);
        let end = self.runs.partition_point(|run| run.range.start < runs.end);
        self.sparse[first]..self.sparse[end]
    }
}

/// The first cascade that only the largest trees of a run cast into: one in
/// 2^`SPARSE`, and of a closed wood, whose trees shade each other and little
/// of the ground, one in 2^`CLOSED_SPARSE`, a little wider. It is always the
/// same trees, so no shadow comes or goes. ESTIMATES.
const SPARSE_FROM: usize = 2;
const SPARSE: u8 = 1;
const CLOSED_SPARSE: u8 = 2;
/// How many times as wide a tree of a closed wood casts: with more, a single
/// one has the shade of a grove.
const SPARSE_WIDE: f32 = 1.25;

/// Placements next to each other of one prototype, `PLACED_RUN` at most:
/// what is drawn, thinned and casts together.
struct Stretch {
    range: std::ops::Range<u32>,
    /// Which of `Placed::prototypes`.
    prototype: usize,
    /// The widest `scale` across, m: a tree's crown's radius.
    across: f32,
    /// How high they are for each metre of it.
    tall: f32,
}

impl Stretch {
    fn of(placements: &[crate::landmark::Placement], first: u32, prototype: usize) -> Stretch {
        let across = placements.iter().map(|p| p.scale[0]);
        Stretch {
            range: first..first + placements.len() as u32,
            prototype,
            across: across.clone().fold(0.0, f32::max),
            tall: placements.iter().map(|p| p.scale[2]).sum::<f32>() / across.sum::<f32>().max(1e-3),
        }
    }
}

/// The shapes of a placed thing.
struct Prototype {
    /// The landmark whose indices in the arena they are.
    key: u64,
    /// Its vertices and indices, hashed: placed landmarks with the same one
    /// are drawn together and cast their shadows together.
    like: u64,
    /// Its own shape first and then each coarser.
    shapes: Vec<Shape>,
    /// The crown for the nearest trees (`foliage`).
    near: Option<std::ops::Range<u32>>,
    /// Whether it is a tree, which is thinned out far off (`thin`).
    crown: bool,
    /// Whether it is drawn as `Draw::Plants`.
    plants: bool,
}

/// The key of the shapes of the trees in the landmarks' arena.
const TREES: u64 = u64::MAX;

/// A shape of a placed landmark.
struct Shape {
    /// Its indices, from the first of the landmark's in the arena.
    indices: std::ops::Range<u32>,
    /// `landmark::TreeShape::error`; 0 for the finest.
    error: f32,
    /// Where in `indices` a tree's trunk begins, after its crown; the end
    /// where there is none.
    trunk: u32,
}

/// The most a coarser shape of a run of trees may be from the finest, in
/// pixels (`Renderer::prepare_placed`).
pub const SHAPE_ERROR: f32 = 0.5;

/// The most that the outline of what casts a shadow may be from the finest's,
/// texels of the shadow map: before the cascade `SPARSE_FROM`, and from it on.
/// Near by, the shadow of a palm shows its fronds.
/// ESTIMATE: a tree farther off is a few pixels wide.
const CASTER_ERROR: [f32; 2] = [1.0, 4.0];

/// The finishes of the low plants (materials.wgsl, `FINISHES`). Each is a
/// plain colour and a roughness, with no grain, metal, panes or light of its
/// own, as a tree's leaves are.
const LOW_PLANTS: std::ops::RangeInclusive<u32> = 92..=95;

/// The finish of a tree's trunk: ballast, which `Draw::Plants` draws as its
/// plain colour (landmark.wgsl, `TRUNK`).
const TRUNK: u32 = 5;

/// A landmark's mesh with what `Renderer::upload_landmark` works out of it:
/// made on the thread that reads the mesh.
pub struct PreparedLandmark {
    turbine: bool,
    /// Of an airport, whose indices are in the order of the width of the
    /// part each triangle is of, the widest first: each width, m, and how
    /// many indices are of parts as wide or wider (`bodies`). Else none.
    bodies: Vec<(f32, u32)>,
    casting: Casting,
    /// Its indices, then those of `casting`.
    ready: crate::bridges::Prepared,
    lines: Vec<crate::landmark::Line>,
    placements: Vec<crate::landmark::Placement>,
    /// What it places, if not trees.
    prototype: Option<Prototype>,
    /// `Placed`'s.
    runs: Vec<Stretch>,
    halved: u8,
    near_crown: f32,
    /// `Landmark`'s.
    batched: bool,
    caster_groups: Vec<CasterGroup>,
    bounds: (Vec3, f32),
    merged_groups: Merged,
    /// The bytes of its placements and of its own shape.
    pub bytes: usize,
}

impl PreparedLandmark {
    /// Takes a landmark's mesh at one level, whose geometric error is
    /// at most `tolerance` m.
    pub fn new(mesh: crate::landmark::Mesh, tolerance: f32) -> PreparedLandmark {
        let turbine = !mesh.placements.is_empty() && mesh.vertices.iter().any(|vertex| vertex.material == 79);
        let bytes = mesh.placements.len() * size_of::<crate::landmark::Placement>() + mesh.vertices.len() * size_of::<crate::landmark::Vertex>() + mesh.indices.len() * size_of::<u32>();
        let mut prototype_groups = caster_groups(&mesh);
        // Billboard faces and concrete decks (landmark.wgsl,
        // `BILLBOARD_FACE`, `DECK_PAINT`) need `Draw::Landmark`.
        let batched = !mesh.placements.is_empty() && mesh.lines.is_empty() && !mesh.vertices.iter().any(|v| matches!(v.material & 255, 60 | 77));
        let plants = mesh.vertices.iter().all(|v| LOW_PLANTS.contains(&(v.material & 255)));
        let crate::landmark::Mesh { origin, vertices, mut indices, lines, placements, airport } = mesh;
        let bodies = if airport { bodies(&vertices, &mut indices) } else { Vec::new() };
        let whole = 0..indices.len() as u32;
        let mut ready = crate::bridges::Prepared::new(crate::bridges::Mesh {
            origin,
            vertices,
            indices,
            parts: vec![placed_part()],
            tallest: 0.0,
            buildings: false,
            cells: Vec::new(),
            tall: Vec::new(),
        });
        let mut casting = Casting { first: whole.end, bands: Vec::new() };
        if placements.is_empty() {
            let (indices, bands) = casting_order(&ready.vertices, &ready.indices);
            ready.indices.extend(indices);
            casting.bands = bands;
        }
        let mut like = 0;
        let mut merged = Vec::new();
        let mut caster_groups = if placements.is_empty() {
            merged.push(merged_groups(&prototype_groups));
            prototype_groups
        } else {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            bytemuck::cast_slice::<_, u8>(&ready.vertices).hash(&mut hasher);
            ready.indices.hash(&mut hasher);
            like = hasher.finish();
            // A rotating blade can occupy any point on its disc, and the
            // nacelle yaws. Enclose all orientations about the prototype hub.
            if turbine {
                for group in &mut prototype_groups {
                    group.radius += group.centre.length();
                    group.centre = Vec3::ZERO;
                }
            }
            let vertical = origin.normalize().as_vec3();
            merged.extend(placements.chunks(PLACED_RUN).map(|run| match run.len() {
                ..=FEW => run.iter().flat_map(|p| placed_caster_groups(std::slice::from_ref(p), &prototype_groups, vertical)).collect(),
                _ => merged_groups(&placed_groups(run, &prototype_groups, vertical)),
            }));
            placed_caster_groups(&placements, &prototype_groups, vertical)
        };
        // A cascade can draw a coarser level in place of the level in
        // sight. Each level is within its tolerance of the true shape, so
        // bounds grown by it hold the true shape, and a coarser level is
        // culled only where no finer level's shadow can reach the view.
        for group in caster_groups.iter_mut().chain(merged.iter_mut().flatten()) {
            group.radius += tolerance;
            group.high += tolerance;
            group.low -= tolerance;
        }
        PreparedLandmark {
            turbine,
            bodies,
            casting,
            ready,
            lines,
            prototype: Some(Prototype { key: 0, like, shapes: vec![Shape { trunk: whole.end, indices: whole, error: 0.0 }], near: None, crown: false, plants }),
            runs: placements.chunks(PLACED_RUN).enumerate().map(|(n, run)| Stretch::of(run, (n * PLACED_RUN) as u32, 0)).collect(),
            halved: 0,
            near_crown: 0.0,
            merged_groups: Merged::of(&merged),
            placements,
            batched,
            bounds: about(&caster_groups),
            caster_groups,
            bytes,
        }
    }

    pub fn of_trees(&self) -> bool {
        self.prototype.is_none()
    }

    /// How many vertices, indices and placements it has.
    pub fn counts(&self) -> (usize, usize, usize) {
        (self.ready.vertices.len(), self.casting.first as usize, self.placements.len())
    }

    /// Takes a tile of trees, whose shapes are `Renderer::upload_trees`'s.
    pub fn trees(trees: crate::landmark::Trees) -> PreparedLandmark {
        let crate::landmark::Trees { origin, placements, stands, halved, closed } = trees;
        let vertical = origin.normalize().as_vec3();
        let mut runs = Vec::new();
        let mut first = 0;
        for (kind, count) in stands {
            let stand = &placements[first..first + count as usize];
            runs.extend(stand.chunks(PLACED_RUN).enumerate().map(|(n, run)| Stretch::of(run, (first + n * PLACED_RUN) as u32, kind)));
            first += count as usize;
        }
        // Each tree of a coarser level casts for those that are left out.
        let wide = widened_shade(halved);
        let widest = if closed { wide.max(SPARSE_WIDE) } else { wide };
        let (mut caster_groups, mut merged) = (Vec::new(), Vec::new());
        for run in &runs {
            let held: Vec<CasterGroup> = placements[run.range.start as usize..run.range.end as usize]
                .iter()
                .map(|p| {
                    let [x, y, tall] = [p.scale[0] * wide, p.scale[1] * wide, p.scale[2]];
                    let centre = Vec3::from(p.translation) + glam::Quat::from_array(p.rotation) * Vec3::new(0.0, 0.0, 0.5 * tall);
                    // A crown's shoulder may be a third of its radius aside.
                    let radius = (0.52 * tall).hypot(1.2 * x.max(y) * widest / wide);
                    CasterGroup { centre, radius, high: centre.dot(vertical) + radius, low: centre.dot(vertical) - radius, thinnest: 1.4 * x.min(y), widest: 2.0 * x.max(y) }
                })
                .collect();
            caster_groups.push(enclosing(&held));
            merged.push(merged_groups(&held));
        }
        PreparedLandmark {
            turbine: false,
            bodies: Vec::new(),
            casting: Casting::default(),
            ready: crate::bridges::Prepared::new(crate::bridges::Mesh { origin, vertices: Vec::new(), indices: Vec::new(), parts: vec![placed_part()], tallest: 0.0, buildings: false, cells: Vec::new(), tall: Vec::new() }),
            lines: Vec::new(),
            prototype: None,
            runs,
            halved,
            near_crown: if closed { crate::thin::CLOSED_CROWN } else { crate::thin::NEAR_CROWN },
            batched: true,
            bounds: about(&caster_groups),
            caster_groups,
            merged_groups: Merged::of(&merged),
            bytes: size_of_val(&placements[..]),
            placements,
        }
    }
}

/// The one part in the arena that a landmark's place is read from.
fn placed_part() -> crate::bridges::Part {
    crate::bridges::Part { lines: Vec::new(), fade: [0.0; 2], building: Default::default() }
}

/// How many times as wide a tree of a level halved so often casts its
/// shadow: a wood then has as much shade.
fn widened_shade(halved: u8) -> f32 {
    2f32.powf(f32::from(halved) / 2.0)
}

/// Puts the triangles in the order of `PreparedLandmark::bodies`, else as
/// they were, and gives that. A part's width is its cross-section's lesser
/// way, by which the shader draws it whole or faint (parts.wgsl, `widened`).
fn bodies(vertices: &[crate::landmark::Vertex], indices: &mut Vec<u32>) -> Vec<(f32, u32)> {
    let width = |triangle: &[u32]| {
        let v = &vertices[triangle[0] as usize];
        2.0 * Vec3::from(v.reach_right).length().min(Vec3::from(v.reach_up).length())
    };
    let mut triangles: Vec<(f32, [u32; 3])> = indices.chunks_exact(3).map(|t| (width(t), [t[0], t[1], t[2]])).collect();
    triangles.sort_by(|a, b| b.0.total_cmp(&a.0));
    *indices = triangles.iter().flat_map(|t| t.1).collect();
    let mut bodies: Vec<(f32, u32)> = Vec::new();
    for (n, (width, _)) in triangles.iter().enumerate() {
        let count = 3 * (n as u32 + 1);
        match bodies.last_mut().filter(|body| body.0 == *width) {
            Some(body) => body.1 = count,
            None => bodies.push((*width, count)),
        }
    }
    bodies
}

/// The triangles that a landmark casts with where it is not placed: they
/// follow its own in the arena, the thickest parts' first.
#[derive(Clone, Default)]
struct Casting {
    /// How many indices are its own, before them.
    first: u32,
    /// Each thickness (`half_thickness`), and how many indices are of parts
    /// as thick or thicker.
    bands: Vec<(f32, u32)>,
}

impl Casting {
    fn count(&self) -> u32 {
        self.bands.last().map_or(0, |band| band.1)
    }

    /// How many of the first are of parts that a map of texels of `texel` m
    /// has whole, wherever the sun is: nothing in them is widened or faint
    /// (`widened`, parts.wgsl).
    fn whole(&self, texel: f32) -> u32 {
        self.bands[..self.bands.partition_point(|band| band.0 >= 0.5 * texel)].last().map_or(0, |band| band.1)
    }
}

/// `Casting`'s triangles and bands. The inside of a tunnel casts nothing
/// (landmark_shadow.wgsl).
fn casting_order(vertices: &[crate::landmark::Vertex], indices: &[u32]) -> (Vec<u32>, Vec<(f32, u32)>) {
    let mut triangles: Vec<(f32, [u32; 3])> = indices
        .chunks_exact(3)
        .map(|t| [t[0], t[1], t[2]])
        .filter(|t| !t.iter().all(|&i| (96..=98).contains(&(vertices[i as usize].material & 255))))
        .map(|t| (t.iter().map(|&i| half_thickness(&vertices[i as usize])).fold(f32::INFINITY, f32::min), t))
        .collect();
    triangles.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut bands: Vec<(f32, u32)> = Vec::new();
    for band in triangles.chunk_by(|a, b| a.0 == b.0) {
        bands.push((band[0].0, bands.last().map_or(0, |band| band.1) + 3 * band.len() as u32));
    }
    (triangles.into_iter().flat_map(|t| t.1).collect(), bands)
}

/// The least half thickness, m, that a vertex's part shows from any side:
/// the smaller singular value of its section's two reaches, or half its
/// length. Infinite for what is no part, which is never widened.
fn half_thickness(vertex: &crate::landmark::Vertex) -> f32 {
    let (right, up) = (Vec3::from(vertex.reach_right), Vec3::from(vertex.reach_up));
    if right == Vec3::ZERO && up == Vec3::ZERO {
        return f32::INFINITY;
    }
    let (sum, product) = (right.length_squared() + up.length_squared(), right.cross(up).length());
    let section = product * (2.0 / (sum + (sum * sum - 4.0 * product * product).max(0.0).sqrt())).sqrt();
    section.min(vertex.place[2])
}

/// The most placements that are drawn or cast together.
const PLACED_RUN: usize = crate::thin::RUN;

const INSTANCE_PREFIX: usize = shadow::CASCADES - 1;
const INSTANCE_BYTES: u64 = size_of::<crate::landmark::Placement>() as u64;

struct Landmark {
    turbine: bool,
    /// `PreparedLandmark`'s.
    bodies: Vec<(f32, u32)>,
    casting: Casting,
    placed: Option<Placed>,
    origin: glam::DVec3,
    /// Where it is relative to the camera, rewritten every frame it is
    /// drawn, and its lines: `landmark::Uniform`.
    uniform: wgpu::Buffer,
    lines: Vec<crate::landmark::Line>,
    bind_group: wgpu::BindGroup,
    /// Placed, with no lines, billboard art or painted deck: drawn with
    /// others of its prototype (`Draw::Placed`) if it has no lamps either.
    batched: bool,
    /// Bounds of nearby triangles, or contiguous instance runs, for
    /// rejecting empty shadow draws.
    caster_groups: Vec<CasterGroup>,
    /// A sphere about all of them (`about`).
    bounds: (Vec3, f32),
    /// Bounds by place (`merged_groups`), for how high it reaches where
    /// (`Renderer::caster_heights`): of all of it, or, where it is placed, of
    /// each run, whose few copies may stand all over an airport.
    merged_groups: Merged,
}

/// Keys in original draw order. A single mesh uses its existing arena
/// range. Multiple meshes copy only their indices when membership changes.
/// The placed landmarks' instances that cast, run by run
/// (`PLACED_RUN`), are copied together into `instances`, those of one
/// prototype one after another in draw order, and each prototype is one
/// draw (`placed`): copied again only when the runs change.
/// The placed landmarks drawn together (`Draw::Placed`): their keys, in
/// the order of the view, and the records of their instances in
/// `instances`, those of one prototype and shape one after another. Each is
/// one draw (`placed`). Of trees and low plants only the runs in sight
/// (`runs`), each in the coarsest shape good enough for it
/// (`Renderer::prepare_placed`). Written again only when the runs change.
#[derive(Default)]
struct PlacedBatch {
    keys: Vec<u64>,
    /// What the runs were chosen from: the camera on its grid, and
    /// `Renderer::landmarks_detail`.
    chosen: Option<(crate::cull::Eye, f32, bool)>,
    /// Where the camera truly was in the last frame, its turn, and the
    /// tangent of half its field of view: for `trees_seen`.
    seen: Option<(glam::DVec3, glam::Quat, f32)>,
    /// The runs of instances copied, in their order there.
    runs: Vec<PlacedRun>,
    placed: Vec<PlacedDraw>,
    instances: Option<wgpu::Buffer>,
}

/// `Renderer::placed`: the trees and low plants, which are chosen anew as the
/// camera moves, and the rest, which are not.
const VEGETATION: usize = 0;
const OTHERS: usize = 1;

/// Placements of a landmark one after another, and which of them are drawn:
/// a bit for each of a run of trees thinned out (`thin`), else all.
struct PlacedRun {
    key: u64,
    range: std::ops::Range<u32>,
    drawn: Option<u32>,
}

/// What is drawn of one prototype in one of its shapes.
#[derive(Default)]
struct PlacedShape {
    runs: Vec<PlacedRun>,
    records: Vec<crate::landmark::Placement>,
}

impl PlacedShape {
    fn whole(&mut self, key: u64, range: std::ops::Range<u32>, held: &[crate::landmark::Placement]) {
        self.records.extend_from_slice(&held[range.start as usize..range.end as usize]);
        match self.runs.last_mut().filter(|run| run.key == key && run.range.end == range.start && run.drawn.is_none()) {
            Some(run) => run.range.end = range.end,
            None => self.runs.push(PlacedRun { key, range, drawn: None }),
        }
    }

    fn thinned(&mut self, key: u64, range: std::ops::Range<u32>, held: &[crate::landmark::Placement], thin: &crate::thin::Thin) {
        let mut drawn = 0;
        for (n, (record, [across, up])) in held[range.start as usize..range.end as usize].iter().zip(thin.0).enumerate() {
            if across > 0.0 {
                let [x, y, z] = record.scale;
                self.records.push(crate::landmark::Placement { scale: [x * across, y * across, z * up], ..*record });
                drawn |= 1 << n;
            }
        }
        self.runs.push(PlacedRun { key, range, drawn: Some(drawn) });
    }

    /// Those of a run that `trees` has a bit of.
    fn some(&mut self, key: u64, range: std::ops::Range<u32>, held: &[crate::landmark::Placement], trees: u32) {
        self.records.extend(held[range.start as usize..range.end as usize].iter().enumerate().filter(|(n, _)| trees >> n & 1 == 1).map(|(_, record)| *record));
        self.runs.push(PlacedRun { key, range, drawn: Some(trees) });
    }
}

/// What of a run of trees is drawn in one shape.
enum Part {
    Whole,
    Thinned(crate::thin::Thin),
    /// The trees with a bit here.
    Some(u32),
}

/// The most shapes a tree has.
const SHAPES: usize = 4;

/// A draw of `Draw::Placed`, `Draw::Plants`, `Draw::PlantsFar` or `Draw::PlantsLarge`: which,
/// its indices in the arena, where its instances begin, and how many.
struct PlacedDraw {
    indices: std::ops::Range<u32>,
    at: u32,
    instances: u32,
    draw: Draw,
    /// Which of the prototype's shapes it is.
    shape: usize,
}

#[derive(Default)]
struct CasterBatch {
    /// Each draw: what it draws, in which of its shapes, where its
    /// instances begin in `instances`, and how many.
    placed: Vec<(std::sync::Arc<Prototype>, usize, u32, u32)>,
    /// The runs whose casters (`Placed::casting`) are copied into
    /// `instances`, in their order there.
    runs: Vec<(u64, std::ops::Range<u32>)>,
    instances: Option<wgpu::Buffer>,
    keys: Vec<u64>,
    packed: Option<wgpu::Buffer>,
    first: u32,
    count: u32,
    /// How many of `count`, the first, `Draw::LandmarkWholeShadow` draws.
    whole: u32,
}

/// What a frame chose its shadows' casters from: `Renderer::shadow_casting`.
struct CastingSeen {
    camera: glam::DVec3,
    up: Vec3,
    sun: Vec3,
    elevation: f32,
    rotation: glam::Quat,
    tan_y: f32,
    aspect: f32,
    landmarks: Vec<u64>,
    /// `View::bridge_cascaded`.
    cast: [Vec<u64>; shadow::CASCADES],
}

#[derive(Clone, Copy)]
struct CasterGroup {
    centre: Vec3,
    radius: f32,
    /// How high it reaches from the landmark's origin along the vertical
    /// there, m.
    high: f32,
    /// How low.
    low: f32,
    thinnest: f32,
    widest: f32,
}

/// A sphere about all of the groups, its centre and radius: what cannot
/// see it sees none of them. A little larger than it must be, for the
/// rounding of its own numbers.
fn about(groups: &[CasterGroup]) -> (Vec3, f32) {
    let (low, high) = groups.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), g| (low.min(g.centre - g.radius), high.max(g.centre + g.radius)));
    let centre = if groups.is_empty() { Vec3::ZERO } else { (low + high) / 2.0 };
    let radius = groups.iter().map(|g| (g.centre - centre).length() + g.radius).fold(0.0, f32::max);
    (centre, 1.001 * radius + 0.1)
}

/// A single sphere around an airfield reaches the innermost shadow map
/// even when every building misses it. Bin triangles by their centres,
/// then enclose every vertex of every triangle in its bin. Bin width
/// changes only how tightly the bounds fit, never what is drawn.
fn caster_groups(mesh: &crate::landmark::Mesh) -> Vec<CasterGroup> {
    let vertical = mesh.origin.normalize().as_vec3();
    let mut groups = HashMap::new();
    for triangle in mesh.indices.chunks_exact(3) {
        let vertices = [0, 1, 2].map(|i| &mesh.vertices[triangle[i] as usize]);
        let points = vertices.map(|v| Vec3::from(v.position));
        let centre = (points[0] + points[1] + points[2]) / 3.0;
        let cell = (centre / shadow::CASCADE_REACH[0] as f32).floor().as_ivec3();
        let (low, high, thinnest, widest, top, bottom) = groups.entry(cell).or_insert((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY), f32::INFINITY, 0.0_f32, f32::NEG_INFINITY, f32::INFINITY));
        for (v, p) in vertices.into_iter().zip(points) {
            *low = low.min(p);
            *high = high.max(p);
            *top = top.max(p.dot(vertical));
            *bottom = bottom.min(p.dot(vertical));
            let right = Vec3::from(v.reach_right);
            let up = Vec3::from(v.reach_up);
            // The thin axis lies in the section's plane. Its projected
            // half-width is bounded by the diagonals above, and below by
            // the smaller singular value of the two section axes.
            let major = right.length().max(up.length());
            let minor = if major > 0.0 { right.cross(up).length() / (right.length_squared() + up.length_squared()).sqrt() } else { 0.0 };
            *thinnest = thinnest.min(2.0 * minor.min(v.place[2]));
            let diameter = if minor == 0.0 { f32::INFINITY } else { 2.0 * (right + up).length().max((right - up).length()) };
            *widest = widest.max(diameter);
        }
    }
    groups
        .into_values()
        .map(|(low, high, thinnest, widest, top, bottom)| CasterGroup { centre: (low + high) / 2.0, radius: (high - low).length() / 2.0, high: top, low: bottom, thinnest, widest })
        .collect()
}

/// Each placement's own copy of the prototype's groups.
fn placed_groups(placements: &[crate::landmark::Placement], prototype: &[CasterGroup], vertical: Vec3) -> Vec<CasterGroup> {
    placements
        .iter()
        .flat_map(|p| {
            let scale = Vec3::from(p.scale);
            prototype.iter().map(move |g| {
                let centre = Vec3::from(p.translation) + glam::Quat::from_array(p.rotation) * (scale * g.centre);
                let radius = g.radius * scale.max_element();
                CasterGroup { centre, radius, high: centre.dot(vertical) + radius, low: centre.dot(vertical) - radius, thinnest: g.thinnest * scale.min_element(), widest: g.widest * scale.max_element() }
            })
        })
        .collect()
}

/// The bounds of each run's `merged_groups`, one run after another: every
/// frame reads them all, so they are in one place in memory.
struct Merged {
    groups: Vec<shadow::Bounds>,
    /// Where each run's end.
    ends: Vec<u32>,
}

impl Merged {
    fn of(runs: &[Vec<CasterGroup>]) -> Merged {
        Merged {
            groups: runs.iter().flatten().map(|g| shadow::Bounds { centre: g.centre, radius: g.radius, low: g.low, high: g.high }).collect(),
            ends: runs.iter().scan(0, |end, run| { *end += run.len() as u32; Some(*end) }).collect(),
        }
    }

    /// Those of the runs from `first` up to `end`, or to the last.
    fn runs(&self, first: usize, end: usize) -> &[shadow::Bounds] {
        let start = |n: usize| n.checked_sub(1).map_or(0, |n| self.ends[n] as usize);
        &self.groups[start(first)..start(end.min(self.ends.len()))]
    }
}

/// Conservative bounds of contiguous instance runs, built once at upload.
fn placed_caster_groups(placements: &[crate::landmark::Placement], prototype: &[CasterGroup], vertical: Vec3) -> Vec<CasterGroup> {
    placements
        .chunks(PLACED_RUN)
        .map(|run| enclosing(&placed_groups(run, prototype, vertical)))
        .collect()
}

/// One group that holds all of `held`.
fn enclosing(held: &[CasterGroup]) -> CasterGroup {
    let low = held.iter().map(|g| g.centre - g.radius).fold(Vec3::INFINITY, Vec3::min);
    let far = held.iter().map(|g| g.centre + g.radius).fold(Vec3::NEG_INFINITY, Vec3::max);
    CasterGroup {
        centre: (low + far) / 2.0,
        radius: (far - low).length() / 2.0,
        high: held.iter().map(|g| g.high).fold(f32::NEG_INFINITY, f32::max),
        low: held.iter().map(|g| g.low).fold(f32::INFINITY, f32::min),
        thinnest: held.iter().map(|g| g.thinnest).fold(f32::INFINITY, f32::min),
        widest: held.iter().map(|g| g.widest).fold(0.0, f32::max),
    }
}

/// The most copies in a run whose groups are merged into one for each copy: a few
/// aircraft on an apron, whose sphere together covers most of a finer
/// cascade's squares. Chosen.
const FEW: usize = 8;

/// Fewer groups that hold the same: how high a landmark reaches is asked
/// every frame of every group, and downtown has thousands of
/// `caster_groups`.
fn merged_groups(groups: &[CasterGroup]) -> Vec<CasterGroup> {
    let tight = |held: Vec<CasterGroup>| {
        let about = enclosing(&held);
        CasterGroup { radius: held.iter().map(|g| (g.centre - about.centre).length() + g.radius).fold(0.0, f32::max), ..about }
    };
    shadow::lumps(groups.to_vec(), |group| group.centre).into_iter().map(tight).collect()
}

/// A terrain tile on the GPU.
struct Tile {
    origin: glam::DVec3,
    vertices: wgpu::Buffer,
    /// The slot of its `TileUniform`: where the tile is relative to the
    /// camera, set in every frame it is drawn (`Renderer::place_tiles`).
    slot: u32,
    bind_group: wgpu::BindGroup,
    /// The table of roads the bind group has, by its key; `None` for
    /// the table with no roads.
    roads: Option<u64>,
    /// Its surface at every sample, whatever stride it is drawn at:
    /// the normal and the fraction of water (`surface_levels`).
    surface: wgpu::Texture,
    surface_view: wgpu::TextureView,
    /// How much of each quadrant is water (`terrain::water_of_quadrants`).
    water: [terrain::QuadrantWater; 4],
    /// For a tile partly water and partly land, what is under each triangle
    /// of each of `terrain::index_lists`; empty for others.
    triangle_waters: Vec<Vec<terrain::TriangleWater>>,
    /// For a tile partly water and partly land, its triangles at the
    /// strides its quadrants were last drawn at (`TileDraw::strides`),
    /// sorted (`Renderer::prepare_shores`).
    shores: Option<([usize; 4], Shores)>,
}

/// The triangles of a tile that is partly water and partly land, all four
/// quadrants', sorted (`terrain::split_triangles`): those of the open
/// water, `..open`; those of the land, `open..land`; and the shore's,
/// `land..`. Three draws for the whole tile: `Draw::Terrain`,
/// `Draw::OpenWater` and `Draw::Shore`.
struct Shores {
    indices: wgpu::Buffer,
    open: u32,
    land: u32,
    end: u32,
}

impl Tile {
    /// Frees its buffers on the GPU now: see `Queue::destroy`.
    fn destroy(self, queue: &Queue) {
        queue.destroy(&self.vertices);
        queue.destroy_texture(&self.surface);
        if let Some((_, shores)) = &self.shores {
            queue.destroy(&shores.indices);
        }
    }
}

/// How many pixels across a building must be, its least extent at its
/// tile's farthest from the camera, to be drawn in the hybrid scene's
/// solid pass (`Draw::BuildingsLarge`). At 8 the clips flicker as with
/// none, but houses' edges against each other, which are no distance
/// jump for the edges' pass, part from four samples' at 1.5% of Sutro
/// Tower's picture, more than `hybrid_test` allows.
/// What a cell's place in `opaque_buildings` says where it is a cell of
/// houses drawn cheaply, whole (`Draw::BuildingsCheap`).
pub(crate) const CHEAP_CELL: u32 = u32::MAX;

/// What a cell's place in `opaque_buildings` says where it is a cell drawn
/// whole in the hybrid scene's solid pass (`Draw::BuildingsSolid`).
pub(crate) const FAR_CELL: u32 = u32::MAX - 1;

/// How far the camera flies, m, until the buildings are put in order again,
/// the nearest first (`split_buildings`): chosen. The order only saves the
/// GPU what nearer buildings hide.
const REORDERED: f64 = 100.0;

/// The least room, indices, that a section of the buildings drawn has for
/// tiles that outgrow their places: chosen, a few cells.
const SPARE_INDICES: u32 = 12_288;

/// From how many metres a pixel at the buildings' detail, at a cell's
/// nearest to the camera, its buildings are drawn with one sample, laid
/// over the ground by their cover (`Draw::BuildingsSolid`): where low
/// buildings begin to fade (landmark.wgsl). Beyond it, four samples a
/// pixel cost the Deck most of its frame over a city.
const FAR_PIXEL: f32 = 3.2;

const LARGE_PIXELS: f32 = 16.0;

/// How many pixels across, by the lesser way of its cross-section, an
/// airport's body must be at the airport's farthest from the camera to be
/// drawn with one sample (`Draw::LandmarkLarge`).
const BODY_PIXELS: f32 = 4.0;

/// How many pixels across, the lesser way, a crown must be to be drawn with
/// one sample (`Draw::PlantsLarge`): as a building (`LARGE_PIXELS`). Its
/// trunk is drawn with four.
const PLANT_PIXELS: f32 = 16.0;

/// A run whose widest crown is less than this many pixels wide is lit at its
/// corners (`Draw::PlantsFar`).
const FAR_PLANT: f32 = 8.0;

/// How many pixels across a crown is where the first of its bumps rises
/// (`foliage::near`): `NEAR_PLANT` in landmark.wgsl.
const NEAR_PLANT: f32 = 32.0;

/// What a tile's surface is read with: where a pixel of it spans
/// samples, filtered as anisotropically as `anisotropy` allows (16, the
/// most the GPU does, unless tuned: `Tuning::anisotropy`), to keep the
/// normals' detail on ground seen edge-on.
fn surface_sampler(device: &wgpu::Device, anisotropy: u16) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("tile surface"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: anisotropy,
        ..Default::default()
    })
}

/// The format of a tile's surface: the normal's x, y and z, and the
/// fraction of water, as the vertices have them (`TerrainVertex`).
const SURFACE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Snorm;

/// What `Renderer::upload_tile` works out from a tile's mesh.
pub struct PreparedTile {
    levels: Vec<(u32, Vec<[i8; 4]>)>,
    water: [terrain::QuadrantWater; 4],
    triangle_waters: Vec<Vec<terrain::TriangleWater>>,
}

impl PreparedTile {
    pub fn new(mesh: &TileMesh) -> PreparedTile {
        let water = terrain::water_of_quadrants(&mesh.vertices);
        let shore = water.iter().any(|q| q.some) && !water.iter().all(|q| q.all);
        let triangle_waters = if shore {
            let shares: Vec<i8> = mesh.vertices.iter().map(|v| v.normal_water[3]).collect();
            let wet = terrain::WetSamples::new(&shares);
            terrain::index_lists().iter().map(|triangles| terrain::triangle_waters(triangles, &wet)).collect()
        } else {
            Vec::new()
        };
        PreparedTile {
            levels: surface_levels(&mesh.vertices),
            water,
            triangle_waters,
        }
    }
}

/// The mean of four texels of a tile's surface. Its last value is the
/// fraction of water, or below 0 the ground's cover
/// (`terrain::Tile::cover_at`): where any of the four has water, the
/// mean is the water's, and the cover does not take from it.
fn surface_mean(four: [[f32; 4]; 4]) -> [f32; 4] {
    let mut mean = plain_mean(four);
    let water = four.iter().map(|t| t[3].max(0.0) / 4.0).sum::<f32>();
    if water > 0.0 {
        mean[3] = water;
    }
    mean
}

/// The mean of each value of four texels.
#[inline(always)]
fn plain_mean([a, b, c, d]: [[f32; 4]; 4]) -> [f32; 4] {
    std::array::from_fn(|n| (a[n] + b[n] + c[n] + d[n]) * 0.25)
}

/// The next coarser level of a surface `side` texels a side, each texel
/// the `mean` of the four it covers: an odd side's last row and column
/// are left out.
fn coarser(level: &[[f32; 4]], side: usize, mean: impl Fn([[f32; 4]; 4]) -> [f32; 4]) -> Vec<[f32; 4]> {
    let mut next = Vec::with_capacity((side / 2) * (side / 2));
    for rows in level.chunks_exact(2 * side) {
        let (south, north) = rows.split_at(side);
        next.extend(south.chunks_exact(2).zip(north.chunks_exact(2)).map(|(s, n)| mean([s[0], s[1], n[0], n[1]])));
    }
    next
}

/// The levels of a tile's surface, finest first, each a square of
/// texels in rows from the south: the first a texel to a sample of the
/// grid, so that the normals and the water are the samples' own
/// wherever the tile is drawn at a coarser stride; each next half as
/// many a side, each texel the mean of the four it covers, its normal
/// not made whole again: how much shorter it is says how much the
/// normals under it differ.
fn surface_levels(vertices: &[TerrainVertex]) -> Vec<(u32, Vec<[i8; 4]>)> {
    let grid = terrain::GRID;
    // A byte as its fraction, and that as a byte again, for each of
    // the bytes there are: a table, not a division and a rounding for
    // each of a tile's quarter of a million.
    let fraction: [f32; 256] = std::array::from_fn(|b| (b as u8 as i8) as f32 / 127.0);
    let again: [i8; 256] = fraction.map(terrain::byte);
    let samples = &vertices[..grid * grid];
    let mut level: Vec<[f32; 4]> = samples.iter().map(|v| v.normal_water.map(|b| fraction[b as u8 as usize])).collect();
    let mut side = grid;
    let mut levels = vec![(side as u32, samples.iter().map(|v| v.normal_water.map(|b| again[b as u8 as usize])).collect())];
    // Few tiles have both water and cover: in the rest the plain mean is
    // the same. The sign bits say which there are.
    let (cover, water) = samples.iter().fold((0i8, 0i8), |(cover, water), v| (cover | v.normal_water[3], water | v.normal_water[3].wrapping_neg()));
    let both = cover < 0 && water < 0;
    while side > 1 {
        let next = side / 2;
        // Rows of the finer level by twos, and in them the texels by twos:
        // with an odd side its last row and column are left out.
        level = if both { coarser(&level, side, surface_mean) } else { coarser(&level, side, plain_mean) };
        side = next;
        levels.push((side as u32, level.iter().map(|t| t.map(terrain::byte)).collect()));
    }
    levels
}

/// `surface_levels` with each byte worked out for itself: what it must
/// give.
#[cfg(test)]
fn plain_surface_levels(vertices: &[TerrainVertex]) -> Vec<(u32, Vec<[i8; 4]>)> {
    let grid = terrain::GRID;
    let mut level: Vec<[f32; 4]> = (0..grid * grid).map(|n| vertices[n].normal_water.map(|v| v as f32 / 127.0)).collect();
    let mut side = grid;
    let byte = |v: f32| (v.clamp(-1.0, 1.0) * 127.0).round() as i8;
    let mut levels = vec![(side as u32, level.iter().map(|t| t.map(byte)).collect())];
    while side > 1 {
        let next = side / 2;
        level = (0..next * next)
            .map(|n| {
                let (i, j) = (n % next, n / next);
                surface_mean([(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| level[(2 * j + b).min(side - 1) * side + (2 * i + a).min(side - 1)]))
            })
            .collect();
        side = next;
        levels.push((side as u32, level.iter().map(|t| t.map(byte)).collect()));
    }
    levels
}

#[cfg(test)]
#[test]
fn the_cover_of_the_ground_takes_nothing_from_the_water() {
    let at = |w: f32| [0.0, 0.0, 1.0, w];
    assert_eq!(surface_mean([at(1.0), at(-1.0), at(0.0), at(-0.5)]), at(0.25));
    assert_eq!(surface_mean([at(-1.0), at(-0.5), at(0.0), at(-0.5)]), at(-0.5));
}

#[cfg(test)]
#[test]
fn a_surface_is_the_plain_one() {
    // Every byte there is, in every place of a vertex, in no order.
    let vertices: Vec<TerrainVertex> = (0..terrain::VERTICES)
        .map(|n| TerrainVertex { position: [0.0; 3], normal_water: [n * 7, n * 13 + n / 257, n * 31 + n / 5, n / 3].map(|b| b as u8 as i8), height: 0.0 })
        .collect();
    assert!(surface_levels(&vertices) == plain_surface_levels(&vertices));
}

/// So few triangles of pavement are not worth a draw of their own
/// (`Renderer::find_pavement_runs`). Chosen.
const FEW_PAVED: usize = 100;

/// What to draw of a chunk of pavement's squares: ranges of its indices, and
/// which of the pavement's draws draws them, by how the landmarks may shade
/// them.
type PavementRuns = Vec<(std::ops::Range<u32>, Draw)>;

/// A chunk of an airport's pavement on the GPU: `landmark_paving`.
struct PavedChunk {
    origin: glam::DVec3,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// Where each square's indices are (`pavement::Chunk`).
    all: Vec<u32>,
    body: Vec<u32>,
    skirts: Vec<u32>,
    squares: Vec<shadow::Bounds>,
    parts: Vec<Vec<crate::pavement::Part>>,
    grid_per_metre: [[f32; 3]; 2],
    /// The slot of its `PavementUniform`, set in every frame it is drawn
    /// (`Renderer::place_tiles`).
    slot: u32,
    bind_group: wgpu::BindGroup,
    /// The table of roads and the far field bound (`bind_pavement`): the
    /// field's key, a far mesh's own among them.
    roads: Option<u64>,
    field: Option<u64>,
}

/// A level of an airport's pavement on the GPU: how far below the
/// finest ground it may lie, its chunks, and on a far mesh the far field
/// it draws.
struct PavedLevel {
    below: f32,
    chunks: Vec<PavedChunk>,
    field: Option<PavedField>,
}

/// An airport's far field on the GPU (`pavement::Field`): its texture,
/// bound where a terrain tile's surface is (pavement.wgsl, `far`), and
/// where it lies.
struct PavedField {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    origin: glam::DVec3,
    east: [f32; 3],
    north: [f32; 3],
    /// West, south, texel, width and height.
    grid: [f32; 5],
}

impl PavedLevel {
    fn destroy(&self, queue: &Queue) {
        self.chunks.iter().for_each(|chunk| chunk.destroy(queue));
        if let Some(field) = &self.field {
            queue.destroy_texture(&field.texture);
        }
    }
}

impl PavedChunk {
    fn destroy(&self, queue: &Queue) {
        queue.destroy(&self.vertices);
        queue.destroy(&self.indices);
    }
}

/// Mirrors `Tile` in terrain.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TileUniform {
    offset: [f32; 4],
    road_place: [f32; 4],
    road_metres: [f32; 4],
    land: [f32; 4],
}

/// The tiles of the land's colour on the GPU: each in a cell of 33 x 33
/// texels of the layers after the waves' in their tiles' array
/// (`wave_tiles`), so that the terrain reads it through a texture it has
/// bound already: its pipelines are at WebGPU's default limit of sixteen
/// textures a stage. A tile changes its colour by its uniform alone.
/// Cell 0 is what a tile is drawn with until its own has come: `NO_LAND`.
struct LandAtlas {
    /// The cell of each tile of the land held, by its key.
    cells: ids::KeyMap<u64, u32>,
    free: Vec<u32>,
}

/// Cells of the land's atlas along a side of a layer, and layers.
const LAND_CELLS_ACROSS: u32 = WAVE_TILE_SIDE / land::SIDE as u32;
const LAND_LAYERS: u32 = 5;
/// Tiles of the land the GPU holds at once: 244 and `NO_LAND`. A page
/// holds the tiles its view draws and those drawn in the last ten
/// seconds; past this many a tile is drawn with the finest of its
/// ancestors the page holds.
const LAND_CELLS: u32 = LAND_CELLS_ACROSS * LAND_CELLS_ACROSS * LAND_LAYERS;

/// What a tile is drawn with until its land has come: a reflectance in
/// linear sRGB as a dull, dry grassland's.
const NO_LAND: [f32; 3] = [0.12, 0.095, 0.045];

impl LandAtlas {
    fn new(queue: &wgpu::Queue, texture: &wgpu::Texture) -> LandAtlas {
        let atlas = LandAtlas { cells: Default::default(), free: (1..LAND_CELLS).rev().collect() };
        atlas.write(queue, texture, 0, &vec![land::encode_snorm(NO_LAND); land::SIDE * land::SIDE]);
        atlas
    }

    /// The layer of the waves' tiles a cell is in, and its first texel.
    fn origin(cell: u32) -> (u32, u32, u32) {
        let per_layer = LAND_CELLS_ACROSS * LAND_CELLS_ACROSS;
        let (layer, n) = (WAVE_TILE_LAYERS + cell / per_layer, cell % per_layer);
        let side = land::SIDE as u32;
        (layer, (n % LAND_CELLS_ACROSS) * side, (n / LAND_CELLS_ACROSS) * side)
    }

    fn write(&self, queue: &wgpu::Queue, texture: &wgpu::Texture, cell: u32, texels: &[[i8; 4]]) {
        let side = land::SIDE as u32;
        let (z, x, y) = Self::origin(cell);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d { x, y, z }, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(texels),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
            wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        );
    }

    /// The `land` of a tile's uniform: where in the waves' tiles a point
    /// of the tile, counted 0 to 256 east and north, has its land's
    /// colour, in texels: its place times x plus yz; and the layer.
    fn place(&self, draw: Option<crate::LandDraw>) -> [f32; 4] {
        let (d, cell) = draw.and_then(|d| self.cells.get(&d.key).map(|cell| (d, *cell))).unwrap_or((crate::LandDraw { key: 0, place: [1.0, 0.0, 0.0] }, 0));
        let (layer, x, y) = Self::origin(cell);
        // A unit of the land's tile, 256 to its side, in texels; and the
        // middle of its first point's texel.
        let texel = (land::SIDE - 1) as f32 / 256.0;
        [d.place[0] * texel, d.place[1] * texel + x as f32 + 0.5, d.place[2] * texel + y as f32 + 0.5, layer as f32]
    }
}

/// Mirrors `Chunk` in pavement.wgsl: a tile's, how a chunk's grid
/// changes with a metre (`pavement::Chunk::grid_per_metre`), and where
/// its airport's far field is.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PavementUniform {
    tile: TileUniform,
    grid_east: [f32; 4],
    grid_north: [f32; 4],
    field_origin: [f32; 4],
    field_east: [f32; 4],
    field_north: [f32; 4],
    field_size: [f32; 4],
}

/// The table of a tile with no roads: `road::grid::empty`, a header
/// that says there are no cells.
const NO_ROADS: [u32; 16] = [0; 16];

/// A table of roads on the GPU: the table, and its far field as a
/// texture (`road_far`).
struct RoadTable {
    buffer: wgpu::Buffer,
    far: wgpu::Texture,
    far_view: wgpu::TextureView,
}

impl RoadTable {
    fn new(device: &wgpu::Device, queue: &Queue, label: &str, table: &[u32]) -> RoadTable {
        let buffer = queue.buffer(device, label, bytemuck::cast_slice(table), wgpu::BufferUsages::STORAGE);
        let levels = road_far(table);
        let far = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("roads' far field"),
            size: wgpu::Extent3d { width: levels[0].0, height: levels[0].0, depth_or_array_layers: 2 },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, (side, texels)) in levels.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &far, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(texels),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(*side) },
                wgpu::Extent3d { width: *side, height: *side, depth_or_array_layers: 2 },
            );
        }
        let far_view = far.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        RoadTable { buffer, far, far_view }
    }

    fn bytes(&self) -> u64 {
        self.buffer.size() + far_bytes(self.far.width())
    }

    fn destroy(&self, queue: &Queue) {
        queue.destroy(&self.buffer);
        queue.destroy_texture(&self.far);
    }
}

/// Cells along a side of a table's far field at its finest level:
/// `road::grid::FAR`, which roads.wgsl has as `ROAD_FAR`.
const ROAD_FAR: usize = 64;

/// The texels of a far field's levels, `side` a side, finest first.
fn far_bytes(side: u32) -> u64 {
    std::iter::successors(Some(side as u64), |&s| (s > 1).then_some(s / 2)).map(|s| s * s * 4 * 2).sum()
}

/// A table's far field (`road::grid`, "The table"), as the texture its
/// shares are read from in roads.wgsl: at each level, `road::grid::FAR`
/// cells a side and half as many at each next down to one, the share
/// of each cell's ground that is dark pavement for each of the four
/// groups of fading in the first layer, light in the second, byte for
/// byte as the table has them. A texel's middle is its cell's: the
/// texture read at a level, with its mipmaps' linear filter and its
/// edges clamped, is the table read between its cells and its levels
/// as roads.wgsl did. The third of a cell's words, the lit roads'
/// illuminance, is read from the table: it is a square of its bytes,
/// which a filter would mix before squaring. A table with nothing in
/// it has one texel of nothing.
fn road_far(table: &[u32]) -> Vec<(u32, Vec<u32>)> {
    let far = ROAD_FAR;
    if table.first() != Some(&1) {
        return vec![(1, vec![0; 2])];
    }
    let base = table[4] as usize;
    let mut levels = Vec::new();
    let (mut side, mut before) = (far, 0);
    while side >= 1 {
        let cells = side * side;
        let texels = (0..2).flat_map(|part| (0..cells).map(move |n| (part, n))).map(|(part, n)| table[base + 3 * (before + n) + part]).collect();
        levels.push((side as u32, texels));
        before += cells;
        side /= 2;
    }
    levels
}

/// An arena of the bridges (`bridges::VERTICES` and the rest) of
/// `capacity` slots.
fn bridge_buffer(device: &wgpu::Device, which: usize, capacity: u32) -> wgpu::Buffer {
    use crate::bridges::{INDICES, SLOT_BYTES, VERTICES};
    let usage = match which {
        VERTICES => wgpu::BufferUsages::VERTEX,
        INDICES => wgpu::BufferUsages::INDEX,
        _ => wgpu::BufferUsages::STORAGE,
    };
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("bridges"),
        size: (capacity.max(1) as u64 * SLOT_BYTES[which]).next_multiple_of(16),
        usage: usage | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Copies the `runs` of indices of `from` one after another into `to` from
/// index `at`, with the frame's other copies (`Renderer::copying`).
fn copy_runs(device: &wgpu::Device, copying: &mut Option<wgpu::CommandEncoder>, from: &wgpu::Buffer, runs: &[std::ops::Range<u32>], to: &wgpu::Buffer, at: u32) {
    let encoder = copying.get_or_insert_with(|| device.create_command_encoder(&Default::default()));
    let mut at = u64::from(at) * 4;
    for run in runs.iter().filter(|run| !run.is_empty()) {
        let bytes = run.len() as u64 * 4;
        encoder.copy_buffer_to_buffer(from, u64::from(run.start) * 4, to, at, bytes);
        at += bytes;
    }
}

/// Writes a tile's `runs` of `from` in its `place` of a section of the
/// buildings drawn, or, where they are too many for it, in a place at the
/// section's end. What it leaves is zeros. False where the section has no
/// room.
fn rewrite(device: &wgpu::Device, copying: &mut Option<wgpu::CommandEncoder>, from: &wgpu::Buffer, runs: &[std::ops::Range<u32>], to: &wgpu::Buffer, section: &mut crate::bridges::Written, place: &mut crate::bridges::Place) -> bool {
    let count = runs.iter().map(|run| run.len() as u32).sum::<u32>();
    let mut clear = |at: u32, count: u32| {
        if count > 0 {
            let encoder = copying.get_or_insert_with(|| device.create_command_encoder(&Default::default()));
            encoder.clear_buffer(to, u64::from(at) * 4, Some(u64::from(count) * 4));
        }
    };
    let was = *place;
    if count > was.room {
        // A little more than it needs: it may grow again.
        let room = (count + count / 8).next_multiple_of(3);
        if section.range.end + room > section.room {
            return false;
        }
        clear(was.at, was.count);
        *place = crate::bridges::Place { at: section.range.end, count, room };
        section.range.end += room;
        clear(place.at + count, room - count);
    } else {
        clear(was.at + count, was.count.saturating_sub(count));
        place.count = count;
    }
    section.indices = section.indices + count - was.count;
    copy_runs(device, copying, from, runs, to, place.at);
    true
}

fn bridges_bind_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, parts: &wgpu::Buffer, lines: &wgpu::Buffer, tiles: &wgpu::Buffer) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("bridges"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: parts.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: lines.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: tiles.as_entire_binding() },
        ],
    })
}

/// The room for vertices, indices, parts, lines and tiles, MiB, that the
/// native program makes at its start for the bridges and buildings of a
/// dense city, and for its landmarks. An arena that grows in flight takes a
/// new block of memory from the driver: 30 to 40 ms on the Steam Deck. It
/// also holds the old and the new arena at once. A browser makes room as
/// the scene needs it.
const CITY_ROOM: [u64; 5] = [144, 36, 4, 1, 1];
const LANDMARK_ROOM: [u64; 5] = [40, 4, 1, 1, 1];

/// The share of each arena that stays free of tiles out of sight, for
/// the tiles that come: a choice.
const ROOM_TO_KEEP: f64 = 0.25;

/// The bridges' arenas, empty, with `room` for what is to come, and each no
/// larger than `most` MiB, if that is not 0.
fn bridges(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, room: [u64; 5], most: u32) -> crate::bridges::Bridges {
    let slots = |n: usize, mib: u64| ((mib << 20) / crate::bridges::SLOT_BYTES[n]).min(u64::from(arena_slots(device, n))) as u32;
    // A tile's slot has so many bits of a part's word.
    let named = |n: usize| if n == crate::bridges::TILES { 1 << crate::bridges::SLOT_BITS } else { u32::MAX };
    let limit = |n: usize| (if most == 0 { arena_slots(device, n) } else { slots(n, most.into()) }).min(named(n));
    let room = |n: usize| if cfg!(target_arch = "wasm32") { 0 } else { slots(n, room[n]).min(limit(n)) };
    let buffers: Vec<wgpu::Buffer> = (0..5).map(|n| bridge_buffer(device, n, room(n))).collect();
    let [vertices, indices, parts, lines, tiles]: [wgpu::Buffer; 5] = buffers.try_into().ok().expect("five arenas");
    let bind_group = bridges_bind_group(device, layout, &parts, &lines, &tiles);
    crate::bridges::Bridges {
        places: Vec::new(),
        drawn: crate::bridges::Run::new(device),
        split: crate::bridges::Split::new(device),
        casting: Vec::new(),
        casters: Default::default(),
        vertices,
        indices,
        parts,
        lines,
        tiles,
        bind_group,
        ranges: std::array::from_fn(|n| crate::bridges::Ranges::limited(limit(n)).with(room(n))),
        held: Default::default(),
        refused: Default::default(),
    }
}

/// The most slots arena `n` may have: one buffer as large as the device
/// allows, and a storage buffer, bound whole, no larger than one binding.
fn arena_slots(device: &wgpu::Device, n: usize) -> u32 {
    use crate::bridges::{INDICES, SLOT_BYTES, VERTICES};
    let limits = device.limits();
    let bytes = if n == VERTICES || n == INDICES {
        limits.max_buffer_size
    } else {
        limits.max_buffer_size.min(u64::from(limits.max_storage_buffer_binding_size))
    };
    (bytes / SLOT_BYTES[n]).min(u64::from(u32::MAX)) as u32
}

pub struct Renderer {
    /// First, for it goes first: what its thread was given is done while
    /// the rest is there, the window's surface with it.
    queue: Queue,
    /// The instance the surface is made with: a lost surface is made
    /// again with it (`replace_surface`).
    instance: wgpu::Instance,
    /// Why it stopped drawing, if it has: see `Failure`.
    failure: Arc<std::sync::Mutex<Option<Failure>>>,
    /// The first frames' error scopes, by frame, not yet answered.
    scopes: Vec<(String, crate::scopes::Popped)>,
    /// The last things made and frames drawn (`note`).
    made: std::sync::Mutex<VecDeque<String>>,
    ui: Option<crate::ui::Overlay>,
    /// What the frame is drawn into: the canvas's or a window's surface,
    /// or a texture of the surface's format, for a native program that
    /// draws with no window (`Output`).
    output: Output,
    device: wgpu::Device,
    backend: wgpu::Backend,
    /// The adapter as the graphics API names it: a native program's
    /// report says what it timed.
    adapter_info: wgpu::AdapterInfo,
    /// What keeps the memory taken ahead (`memory_ahead`).
    _memory_ahead: Vec<wgpu::Buffer>,
    config: wgpu::SurfaceConfiguration,
    layouts: Layouts,
    tiles: ids::KeyMap<u64, Tile>,
    /// The uniforms of the tiles and of the pavement's chunks.
    slots: Slots,
    landmarks: ids::KeyMap<u64, Landmark>,
    billboard_art: wgpu::TextureView,
    billboard_sampler: wgpu::Sampler,
    landmark_arena: crate::bridges::Bridges,
    identity_placements: wgpu::Buffer,
    /// Each kind of tree (`upload_trees`).
    trees: Vec<std::sync::Arc<Prototype>>,
    /// The numbers of the cascades, 0 to 4, each read as the cascade of
    /// every instance of a landmark's shadow draw (landmark_shadow.wgsl).
    cascade_numbers: wgpu::Buffer,
    caster_batches: [[CasterBatch; 2]; shadow::CASCADES],
    /// Each cascade's layers as its last pass left them: cleared, with
    /// nothing drawn into them. A cascade with nothing to draw again is
    /// not cleared again (`cascade_empty`).
    cleared_cascades: [bool; shadow::CASCADES],
    /// The part of each cascade's map that this frame reads and draws
    /// (`shadow::read`).
    read_cascades: [[u32; 4]; shadow::CASCADES],
    placed: [PlacedBatch; 2],
    /// The map's bridges: `bridges`.
    bridges: crate::bridges::Bridges,
    /// The frame's copies of what its draws read together (`copy_runs`),
    /// for the GPU before its passes, all at once.
    copying: Option<wgpu::CommandEncoder>,
    /// The tables of roads, each as `road::grid` lays it out, and the
    /// one for where there are none.
    roads: ids::KeyMap<u64, RoadTable>,
    /// Airports' pavement, by the key of the landmark's level.
    pavement: ids::KeyMap<u64, PavedLevel>,
    no_roads: RoadTable,
    /// What the roads' far field is read with (`RoadTable`).
    road_far_sampler: wgpu::Sampler,
    /// What each style of road is painted with: `RoadStyles` in
    /// roads.wgsl.
    road_styles: wgpu::Buffer,
    /// The waves' tiles (`set_wave_tiles`), and how they are read: round
    /// and round, bilinearly.
    wave_tiles: wgpu::Texture,
    wave_tiles_view: wgpu::TextureView,
    wave_sampler: wgpu::Sampler,
    surface_sampler: wgpu::Sampler,
    no_surface_view: wgpu::TextureView,
    land: LandAtlas,
    no_triangle: wgpu::Buffer,
    /// Index buffers for each of `STRIDES`, with the number of indices in
    /// one quadrant.
    tile_indices: Vec<(wgpu::Buffer, u32)>,
    /// The size of those buffers together, bytes.
    tile_index_bytes: u64,
    frame_buffer: wgpu::Buffer,
    /// The landmarks' shadow maps' uniform, and the cascades of the
    /// frame being drawn.
    cascades_buffer: wgpu::Buffer,
    /// The rotors' uniform (`RotorsUniform`), written every frame.
    rotors_buffer: wgpu::Buffer,
    cascades: Option<shadow::Made>,
    /// What the frame being drawn chose its casters from
    /// (`shadow_casting`).
    casting_seen: Option<CastingSeen>,
    /// The water's uniform: `water::Uniform`.
    water_buffer: wgpu::Buffer,
    /// What the atmosphere is made of: `set_atmosphere`.
    atmosphere_buffer: wgpu::Buffer,
    /// The atmosphere, for how much haze a light's glare comes through
    /// (`glare_drawn`).
    atmosphere: Option<Atmosphere>,
    /// The waves' uniform, and the wind it was worked out for, m/s.
    waves_buffer: wgpu::Buffer,
    waves: (f64, Box<crate::waves::Uniform>),
    /// The exposure, for the meter and the tone curve.
    tone_buffer: wgpu::Buffer,
    /// The clouds' uniform: `clouds::Uniform`.
    clouds_buffer: wgpu::Buffer,
    /// What the coarse level's table holds, as 16-bit floats: the
    /// marine layer's spill, ground and distance (km), and the fetch
    /// (km). See `set_marine`.
    coarse: Vec<[u16; 4]>,
    pipelines: Pipelines,
    /// The variants for other lights than the picture's, once made, each
    /// by the light it is for (`Daylight::variant`): kept, so that dusk and
    /// dawn make each only once (`set_light`).
    spare: HashMap<(Draw, Daylight), MadePipeline>,
    /// Those being made aside (`make_spare`), each with what wgpu was
    /// given for it and its making.
    spare_making: HashMap<(Draw, Daylight), (Pipelines, crate::aside::Spawned<Result<Option<wgpu::RenderPipeline>, String>>)>,
    /// Whether the last frame would have been drawn with another light's
    /// variants, which are being made aside: `waiting_for_pipelines`.
    light_waiting: bool,
    /// Why the spare variants could not be made aside, if they could
    /// not: they are then made as before, there and then.
    spare_refused: Option<String>,
    /// Air Combat's meshes, instances and pipelines, once a view has had
    /// a fight (`prepare_fight`).
    fight: Option<FightDrawn>,
    /// The rain's instances and pipelines, once a view has had clouds that
    /// can rain (`prepare_rain`).
    rain: Option<RainDrawn>,
    /// How many pipelines have been made since the start: each a pause
    /// of the GPU's, which the switch between day and night must not
    /// cost (`pipelines_made`).
    made_since: u32,
    targets: Targets,
    /// The meter's reading on its way back, if one is, with the exposure and the sun's elevation
    /// of the frame it is of.
    metering: Option<(Readback, f32, f64, u64)>,
    /// The number of the next frame drawn.
    frame: u64,
    /// The frame before's camera and clouds, for keeping the clouds
    /// from it, and how many frames they have been kept for.
    clouds_kept: Option<KeptClouds>,
    /// Where and when the last frame was, and whether it was one of the
    /// dark's (`dark_now`).
    dark_seen: Option<(crate::dark::Seen, bool)>,
    /// Whether the thin pass's distance holds nothing: what the lights and
    /// the discs read, where the dark leaves that pass out.
    thin_empty: bool,
    clouds_kept_for: u32,
    /// The exposure at the first of those frames: `CLOUDS_REEXPOSED`.
    clouds_gathered_at: f32,
    /// The last frame's `View::clouds_still`.
    clouds_still: bool,
    /// What the canvas last said when asked for a texture to draw into.
    surface_said: &'static str,
    /// The traffic's rows the last frame sent (`traffic_rows`).
    traffic_sent: [u32; 36],
    /// What the surface says to every request, for a test: a surface
    /// that gives no texture (`refuse_surface`).
    refused: Option<&'static str>,
    /// When the surface last gave a texture after a wait for one
    /// (`REFRESH_WAIT`), ms on the renderer's clock: just after one of
    /// the display's refreshes, with a FIFO surface (`refreshed`).
    refreshed: Option<f64>,
    /// How long the last frame waited for the picture before it to be
    /// presented and for a texture, ms (`waited`).
    waited: f64,
    /// What the sky-view table and the haze volume were made for, with
    /// the renderer's tuning then, and the axes with the radii
    /// (`FrameUniform::sky_x`, `sky_y`), the exposure and the haze reach
    /// (`aerial_reach`) they were made with: they are kept while
    /// `sky_view::holds`.
    sky_view_made: Option<(crate::sky_view::Made, [u32; 4], [[f32; 4]; 2], f32, [f32; 2])>,
    /// The table of the terrain's and the clouds' shadows as it stands, and
    /// the band of it that this frame makes: all of it for none
    /// (`sun_shadow`).
    sun_shadow_made: Option<crate::sun_shadow::Made>,
    sun_shadow_band: Option<u32>,
    /// Whether the buildings are drawn before the ground is shaded, where
    /// the GPU's times decide it (`Tuning::depth_timed`).
    order: Order,
    /// Pixels of the scene asked to be read, and those on their way back
    /// with the exposure they were drawn with: see `probe`.
    probe_asked: Option<Vec<(u32, u32)>>,
    probing: Option<(Readback, Vec<(u32, u32)>, f32, bool)>,
    /// The meter's readbacks that failed, all told.
    meter_failures: u32,
    /// Whether the sky has clouds, for which the cloud targets are the
    /// picture's size and the cloud passes run: `set_clouded`.
    clouded: bool,
    /// The size the scene is drawn at, pixels: the canvas's times the
    /// render scale (`set_scale`), which the tone curve's pass scales up
    /// to the canvas.
    picture: (u32, u32),
    scale: f32,
    /// The factor the picture's height is taken by for the buildings'
    /// tiles (`set_buildings_detail`).
    buildings_detail: f32,
    /// The same for the landmarks, the trees among them.
    landmarks_detail: f32,
    tables: Tables,
    aircraft: Aircraft,
    /// How much of each rotor's blades its disc draws this frame
    /// (`rotor_handover`): which of the aircraft's draws draw them.
    rotor_turn: [f32; MAX_ROTORS],
    /// One instance for each star, and how many.
    stars: wgpu::Buffer,
    star_count: u32,
    /// The roadway lights of each landmark, by its number in the list of
    /// landmarks (a landmark's key is that times 256 and its level).
    landmark_lamps: ids::KeyMap<u64, crate::landmark::Lamps>,
    /// Each landmark's lit window luminance, cd/m² (`Uniform::window`).
    landmark_windows: ids::KeyMap<u64, f32>,
    /// One instance for each light drawn as a point this frame, in a
    /// buffer that grows as needed, and how many.
    lamps: wgpu::Buffer,
    lamp_count: u32,
    /// The floodlit aprons, and those in the heightfield's table.
    aprons: floodlight::Aprons,
    /// Where the heightfield in use is.
    field: FieldFrame,
    /// Where the glow field in use is.
    glow: GlowPlane,
    /// The shaders in use, for building the counting pipelines.
    shaders: Shaders,
    /// How the paint is drawn (`show_paint_cover`).
    paint_cover: PaintShown,
    /// Of each of the frame's pavement draws (`find_pavement_runs`).
    pavement_runs: Vec<PavementRuns>,
    tuning: Tuning,
    /// None where the GPU's clock cannot be read.
    timing: Option<Timing>,
    counting: Counting,
    /// The page's clock, ms, where it has given one (`set_clock`): what
    /// `Stats::cpu_laps` are timed by.
    clock: Option<std::rc::Rc<dyn Fn() -> f64>>,
}

/// Puts the stars in a buffer of instances.
fn star_buffer(device: &wgpu::Device, queue: &Queue, stars: &[Star]) -> wgpu::Buffer {
    let vertices: Vec<StarVertex> = stars
        .iter()
        .map(|s| StarVertex {
            direction: s.direction.to_array(),
            illuminance: s.illuminance.to_array(),
        })
        .collect();
    // A buffer may not be empty.
    let bytes: &[u8] = if vertices.is_empty() { &[0; size_of::<StarVertex>()] } else { bytemuck::cast_slice(&vertices) };
    queue.buffer(device, "stars", bytes, wgpu::BufferUsages::VERTEX)
}

/// A buffer for `capacity` lights drawn as points.
fn lamp_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("lamps"),
        size: (capacity.max(1) * size_of::<LampVertex>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// The pipelines being made aside for what a view has begun to want, each
/// with its light.
type Making = Vec<(Daylight, Pipelines, crate::aside::Spawned<Result<Option<wgpu::RenderPipeline>, String>>)>;

/// What the renderer holds of the rain (`Renderer::prepare_rain`).
struct RainDrawn {
    instances: wgpu::Buffer,
    /// How many drops there are.
    drops: u32,
    /// Whether the clouds drawn now can rain, and their pipeline is made.
    clouds: bool,
    making: Making,
}

/// What the renderer holds of Air Combat (`Renderer::prepare_fight`).
struct FightDrawn {
    /// Both meshes, and each one's indices among them.
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    balloon: std::ops::Range<u32>,
    zeppelin: std::ops::Range<u32>,
    target_instances: wgpu::Buffer,
    sprite_instances: wgpu::Buffer,
    /// How many of the targets are balloons, which come first; how many
    /// targets and sprites there are.
    balloons: u32,
    targets: u32,
    sprites: u32,
    /// Each flyer's own `AircraftUniform`, for the aircraft whose model the
    /// renderer has, and whether it holds the enemy's livery; and those of
    /// them in the picture.
    flyers: Vec<(wgpu::Buffer, wgpu::BindGroup, bool)>,
    seen: Vec<usize>,
    /// The pipelines being made aside, each with its light.
    making: Making,
}

impl FightDrawn {
    fn new(device: &wgpu::Device, queue: &Queue, making: Making) -> Self {
        let (balloon, zeppelin) = (crate::combat::balloon(), crate::combat::zeppelin());
        let base = balloon.vertices.len() as u32;
        let vertices: Vec<_> = balloon.vertices.into_iter().chain(zeppelin.vertices).collect();
        let split = balloon.indices.len() as u32;
        let indices: Vec<u32> = balloon.indices.into_iter().chain(zeppelin.indices.into_iter().map(|i| i + base)).collect();
        let buffer = |label, contents: &[u8], usage| queue.buffer(device, label, contents, usage);
        FightDrawn {
            vertices: buffer("targets", bytemuck::cast_slice(&vertices), wgpu::BufferUsages::VERTEX),
            balloon: 0..split,
            zeppelin: split..indices.len() as u32,
            indices: buffer("target indices", bytemuck::cast_slice(&indices), wgpu::BufferUsages::INDEX),
            target_instances: instance_buffer(device, 1024),
            sprite_instances: instance_buffer(device, 16384),
            balloons: 0,
            targets: 0,
            sprites: 0,
            flyers: Vec::new(),
            seen: Vec::new(),
            making,
        }
    }
}

fn instance_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some("combat instances"), size, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

/// Writes a frame's instances, into a larger buffer if they need one.
fn put(device: &wgpu::Device, queue: &Queue, buffer: &mut wgpu::Buffer, bytes: &[u8]) {
    if bytes.len() as u64 > buffer.size() {
        queue.destroy(&std::mem::replace(buffer, instance_buffer(device, (bytes.len() as u64).next_power_of_two())));
    }
    if !bytes.is_empty() {
        queue.write_buffer(buffer, 0, bytes);
    }
}

fn lamp_vertex(lamp: &Lamp) -> LampVertex {
    LampVertex {
        offset: lamp.offset.to_array(),
        radius: lamp.radius,
        day: lamp.day.to_array(),
        twilight: lamp.twilight.to_array(),
        night: lamp.night.to_array(),
        switch: lamp.switch,
        glare: lamp.glare,
        mean: lamp.mean,
    }
}

/// What the page says in a browser that has no WebGPU, the one graphics
/// API the simulator draws with.
/// Firefox has it on computers only: on Android it is behind a flag
/// (deploy/README.md, "Phones"), so it is not named for phones.
/// Readouts, not a sentence: what it needs, which browsers have it, and
/// this one's.
pub const NO_WEBGPU: &str = "No WebGPU\n\
     Needs         WebGPU\n\
     Browsers      Chrome, Edge, Safari; Firefox on a computer\n\
     This browser  no WebGPU";

/// What the renderer's start needs only after it has asked for its
/// pipelines: a page downloads these while the browser makes them.
pub struct Late<'a> {
    pub model: &'a model::Model,
    pub atmosphere: &'a Atmosphere,
    pub stars: &'a [Star],
}

/// Whether the browser offers WebGPU. Having `navigator.gpu` is not
/// enough: a browser may have it and still have no adapter to give,
/// which this asks for too.
pub async fn webgpu() -> bool {
    wgpu::util::is_browser_webgpu_supported().await
}

/// The texture a frame is drawn into where there is no surface.
fn offscreen(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen frame"),
        size: wgpu::Extent3d { width: config.width, height: config.height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: config.format,
        usage: config.usage,
        view_formats: &[],
    })
}

/// Where a frame is drawn: a surface that is presented, or a texture
/// that is not, read back on request (`Renderer::read_picture`).
enum Output {
    Surface(wgpu::Surface<'static>),
    Texture(wgpu::Texture),
}

/// What a native program draws into (`Renderer::new_native`): a window,
/// or nothing to show, a texture of `OFFSCREEN_FORMAT`.
pub enum NativeTarget {
    Window(wgpu::SurfaceTarget<'static>),
    Offscreen,
    /// No window yet: a texture in the format of the window's surface, which
    /// comes later (`Renderer::show_in`).
    Hidden(wgpu::TextureFormat),
    /// No GPU: wgpu's no-op device, which checks every call and draws
    /// nothing. For tests of what the program does, not of its picture.
    Null,
}

/// The format of a frame drawn with no window: the canvas's in Chrome
/// on Linux, macOS and Windows (`navigator.gpu.getPreferredCanvasFormat`).
pub const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// What the renderer's start tells whoever starts it, as each step
/// begins (true) and ends (false), with what it is or found:
/// `adapter`, `device`, `pipeline <name>` for each draw.
pub type Said<'a> = &'a dyn Fn(&str, bool, &str);

/// The bytes a terrain tile holds on the GPU: its vertices, and its
/// surface's texels at every level. About 1.7 MB: the ground's tiles were
/// 350 of the 450 MB an iPhone held when its device was lost (README,
/// "Memory").
pub fn tile_bytes() -> u64 {
    let surface: u64 = std::iter::successors(Some(terrain::GRID as u64), |&side| (side > 1).then_some(side / 2)).map(|side| side * side * 4).sum();
    (terrain::VERTICES * size_of::<TerrainVertex>()) as u64 + surface
}

/// The picture's size at `scale` of the canvas's.
pub fn scaled((width, height): (u32, u32), scale: f32) -> (u32, u32) {
    let of = |side: u32| ((side as f32 * scale).round() as u32).clamp(1, side.max(1));
    (of(width), of(height))
}

/// A size in pixels with no side over `most`, the most of the device's
/// textures, nor under 1: both sides made smaller by one factor. The
/// browser or the desktop scales the picture up again.
pub fn fitted((width, height): (u32, u32), most: u32) -> (u32, u32) {
    let longest = u64::from(width.max(height).max(most));
    let of = |side: u32| ((u64::from(side) * u64::from(most) / longest) as u32).max(1);
    (of(width), of(height))
}

/// Why the renderer stopped drawing: its device lost, or an error
/// nobody asked for (`Renderer::failure`).
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub kind: FailureKind,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// The device is gone: what the browser does when the GPU's process
    /// is stopped, or a command buffer fails (out of memory, a fault, a
    /// watchdog). A new device may draw.
    Lost,
    /// An allocation was refused: a new device asking for less may draw.
    OutOfMemory,
    /// A validation or internal error: the page's own fault, which a new
    /// device would make again.
    Error,
}

impl FailureKind {
    /// Whether a new device, asking for less, may draw where this one
    /// failed.
    pub fn recoverable(self) -> bool {
        matches!(self, FailureKind::Lost | FailureKind::OutOfMemory)
    }
}

/// The frames drawn in error scopes of their own (`Renderer::render`).
const SCOPED_FRAMES: u64 = 4;

/// The things made and frames drawn a failure says came before it.
const MADE_KEPT: usize = 8;

/// Whether a device destroyed by the page (`Renderer::lose_device`, a
/// test's switch) is taken as lost, as one the browser takes away is.
static LOSE_ON_DESTROY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Has the allocator hold `bytes` before anything is loaded, or what of it the
/// driver gives, and gives what keeps them (`crate::memory::take_ahead`).
fn memory_ahead(device: &wgpu::Device, bytes: u64) -> Vec<wgpu::Buffer> {
    let held = || device.generate_allocator_report().map(|report| report.total_reserved_bytes);
    crate::memory::take_ahead(bytes, held, |size| {
        let scopes = crate::scopes::push(device);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("memory ahead"), size, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        // A native device answers at once.
        let refused = scopes.pop().as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop()));
        matches!(refused, std::task::Poll::Ready(None)).then_some(buffer)
    })
}

impl Renderer {
    pub async fn new(
        target: wgpu::SurfaceTarget<'static>,
        width: u32,
        height: u32,
        shaders: &Shaders,
        model: &model::Model,
        atmosphere: &Atmosphere,
        stars: &[Star],
    ) -> Result<Renderer, String> {
        Renderer::new_observed(target, width, height, 1.0, shaders, std::future::ready(Late { model, atmosphere, stars }), &|_, _, _| {}, None, Tuning::default()).await
    }

    /// `new`, saying each step of the start as it goes (`Said`). Each
    /// pipeline is made in error scopes of its own and waited on, so
    /// that a shader the browser cannot compile, or a pipeline it
    /// refuses, fails the start here, by name, rather than as an
    /// uncaptured error later. With `broken`, the draw of that name is
    /// given a shader that does not compile: for a test of that.
    #[allow(clippy::too_many_arguments)]
    pub async fn new_observed(
        target: wgpu::SurfaceTarget<'static>,
        width: u32,
        height: u32,
        scale: f32,
        shaders: &Shaders,
        late: impl Future<Output = Late<'_>>,
        said: Said<'_>,
        broken: Option<&str>,
        tuning: Tuning,
    ) -> Result<Renderer, String> {
        // WebGPU, and nothing else: a browser without it is told so.
        if !webgpu().await {
            return Err(NO_WEBGPU.into());
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(target).map_err(|e| e.to_string())?;
        Renderer::start(instance, Some(surface), OFFSCREEN_FORMAT, None, width, height, scale, shaders, late, said, broken, tuning, 0).await
    }

    /// The renderer of a native program (native/): the same as the
    /// page's, on Vulkan, Metal or DirectX 12 through wgpu rather than a
    /// browser's WebGPU, drawing into a window's surface presented as
    /// `present` says, or with no window into a texture. The device is
    /// asked for what the page asks of WebGPU, and nothing more.
    #[allow(clippy::too_many_arguments)]
    pub async fn new_native(
        target: NativeTarget,
        present: wgpu::PresentMode,
        width: u32,
        height: u32,
        scale: f32,
        shaders: &Shaders,
        late: impl Future<Output = Late<'_>>,
        said: Said<'_>,
        tuning: Tuning,
        ahead: u64,
    ) -> Result<Renderer, String> {
        let instance = wgpu::Instance::new(match target {
            NativeTarget::Null => wgpu::InstanceDescriptor {
                backends: wgpu::Backends::NOOP,
                backend_options: wgpu::BackendOptions { noop: wgpu::NoopBackendOptions::enabled(), ..Default::default() },
                ..wgpu::InstanceDescriptor::new_without_display_handle()
            },
            _ => wgpu::InstanceDescriptor { backends: wgpu::Backends::PRIMARY, ..wgpu::InstanceDescriptor::new_without_display_handle_from_env() },
        });
        let hidden = match target {
            NativeTarget::Hidden(format) => Some(format),
            _ => None,
        };
        let surface = match target {
            NativeTarget::Window(target) => Some(instance.create_surface(target).map_err(|e| e.to_string())?),
            NativeTarget::Offscreen | NativeTarget::Hidden(_) | NativeTarget::Null => None,
        };
        Renderer::start(instance, surface, hidden.unwrap_or(OFFSCREEN_FORMAT), Some(present), width, height, scale, shaders, late, said, None, tuning, ahead).await
    }

    /// The start that the page's renderer and a native program's share:
    /// the adapter, the device, the pipelines and everything they draw
    /// with. With no surface, frames are drawn into a texture of `offscreen_format`.
    #[allow(clippy::too_many_arguments)]
    async fn start(
        instance: wgpu::Instance,
        surface: Option<wgpu::Surface<'static>>,
        offscreen_format: wgpu::TextureFormat,
        present: Option<wgpu::PresentMode>,
        width: u32,
        height: u32,
        scale: f32,
        shaders: &Shaders,
        late: impl Future<Output = Late<'_>>,
        said: Said<'_>,
        broken: Option<&str>,
        tuning: Tuning,
        ahead: u64,
    ) -> Result<Renderer, String> {
        // The tuning is the start's, its samples and targets among it,
        // so that a page that asks for one sample, or less, makes its
        // pipelines and targets once, as it draws them: made by default
        // and then again, a phone compiled every pipeline twice.
        let tuning = tuning.lit();
        let light = tuning.light;
        set_scene(tuning);
        said("adapter", true, "high-performance");
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: surface.as_ref(),
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        let adapter_info = adapter.get_info();
        let backend = adapter.get_info().backend;
        said("adapter", false, &format!("{:?}", adapter.get_info()));
        let tuning = tuning.on(&adapter_info, adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY));
        set_scene(tuning);
        // The device is given all the limits the adapter has. WebGPU
        // guarantees the scene's format, HDR_FORMAT, as a multisampled
        // target that resolves.
        // WebGPU's default limits and nothing more, whatever the adapter
        // offers: what draws here then draws on every device with
        // WebGPU, and a pipeline that would need more fails here as it
        // would there. `tests::every_pipeline_is_within_webgpu_s_default_limits`
        // holds the pipelines to them.
        // But a native window may be wider than their textures: three 4K
        // screens in a row are. A page's canvas is not (`fitted`).
        let mut required_limits = wgpu::Limits::defaults();
        if present.is_some() {
            required_limits.max_texture_dimension_2d = adapter.limits().max_texture_dimension_2d;
        }
        let (width, height) = fitted((width, height), required_limits.max_texture_dimension_2d);
        // Pass times are measured where they can be, and done without
        // elsewhere: see `Timing`.
        let required_features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
        said("device", true, &format!("WebGPU's default limits, textures to {} pixels; features: {required_features:?}", required_limits.max_texture_dimension_2d));
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features,
                required_limits,
                memory_hints: wgpu::MemoryHints::Performance,
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        // Record device loss and uncaught errors in `Renderer::failure`. The browser can report the failure or retry with reduced settings.
        // Avoid a panic inside the browser callback. Native targets report these failures with a panic.
        let failure: Arc<std::sync::Mutex<Option<Failure>>> = Arc::default();
        device.set_device_lost_callback({
            let failure = failure.clone();
            move |reason, message| {
                if matches!(reason, wgpu::DeviceLostReason::Destroyed) && !LOSE_ON_DESTROY.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                let lost = Failure { kind: FailureKind::Lost, message: format!("The GPU stopped ({reason:?}): {message}") };
                if cfg!(not(target_arch = "wasm32")) {
                    panic!("{}", lost.message);
                }
                failure.lock().expect("the failure is only set").get_or_insert(lost);
            }
        });
        // Not wgpu's own: it panics on a browser's internal error
        // (`crate::scopes`).
        crate::scopes::on_uncaptured(&device, {
            let failure = failure.clone();
            move |error| {
                let kind = match error.kind {
                    crate::scopes::Kind::OutOfMemory => FailureKind::OutOfMemory,
                    _ => FailureKind::Error,
                };
                let error = Failure { kind, message: format!("GPU error: {error}") };
                if cfg!(not(target_arch = "wasm32")) {
                    panic!("{}", error.message);
                }
                failure.lock().expect("the failure is only set").get_or_insert(error);
            }
        });
        said("device", false, "");
        let timing = (!required_features.is_empty()).then(|| Timing::new(&device, &queue));
        let mut config = match &surface {
            Some(surface) => surface
                .get_default_config(&adapter, width.max(1), height.max(1))
                .ok_or("the surface is not supported by this adapter")?,
            None => wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                format: offscreen_format,
                width: width.max(1),
                height: height.max(1),
                present_mode: wgpu::PresentMode::Fifo,
                desired_maximum_frame_latency: 2,
                alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                view_formats: Vec::new(),
                color_space: wgpu::SurfaceColorSpace::Auto,
            },
        };
        // A native window's surface may offer sRGB encoding first; the
        // page's canvas never does. The same format without it, as the
        // canvas has.
        if present.is_some() && config.format.is_srgb() {
            config.format = config.format.remove_srgb_suffix();
        }
        if let Some(present) = present {
            config.present_mode = present;
        }
        // The browser's preferred canvas format, which WebGPU allows only
        // without sRGB encoding: the tone map encodes (tonemap.wgsl).
        if config.format.is_srgb() {
            return Err(format!("the canvas's format, {:?}, encodes sRGB, which the tone map does itself", config.format));
        }
        let output = match surface {
            Some(surface) => {
                surface.configure(&device, &config);
                Output::Surface(surface)
            }
            None => Output::Texture(offscreen(&device, &config)),
        };

        let queue = Queue::new(queue);
        let group = |g: Group| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(g.name()),
                entries: &group_entries(g),
            })
        };
        let frame_group = group(Group::Frame);
        let frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Written once the atmosphere has come (`Late`).
        let atmosphere_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atmosphere"),
            size: size_of::<AtmosphereUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let aircraft_group = group(Group::Aircraft);
        let tile_group = group(Group::Tile);

        let no_roads = RoadTable::new(&device, &queue, "no roads", &NO_ROADS);
        let road_far_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("roads' far field"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let road_styles = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("road styles"),
            size: ROAD_STYLES_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&road_styles, LAMPS_OFFSET, bytemuck::cast_slice(&lamp_rows()));
        let wave_tiles = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("wave tiles"),
            // And the land's colour after them: `LandAtlas`.
            size: wgpu::Extent3d { width: WAVE_TILE_SIDE, height: WAVE_TILE_SIDE, depth_or_array_layers: WAVE_TILE_LAYERS + LAND_LAYERS },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: WAVE_TILES_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let land = LandAtlas::new(&queue, &wave_tiles);
        let wave_tiles_view = wave_tiles.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let wave_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wave tiles"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let surface_sampler = surface_sampler(&device, tuning.anisotropy);
        let (billboard_art, billboard_sampler) = crate::landmark::billboard_art(&device, &queue)?;
        // What an airport's pavement, drawn with the tile's layout, has
        // bound for a tile's surface: it has none of its own.
        let no_surface = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("no tile surface"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SURFACE_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let no_surface_view = no_surface.create_view(&wgpu::TextureViewDescriptor::default());

        // A triangle of one vertex three times, which covers no pixel: what
        // a draw is given to have its pipeline used from the first frame
        // (`draw_buildings_large`).
        let no_triangle = queue.buffer(&device, "no triangle", bytemuck::cast_slice(&[0u32; 3]), wgpu::BufferUsages::INDEX);
        let landmark_group = group(Group::Landmark);
        let bridges_group = group(Group::Bridges);
        let tonemap_group = group(Group::Tonemap);
        let prime_group = group(Group::Prime);
        let compose_group = group(Group::Compose);
        let edges_group = group(Group::Edges);
        let mask_group = group(Group::Mask);
        let jumps_group = group(Group::Jumps);
        let lamps_group = group(Group::Lamps);
        let decal_group = group(Group::Decal);
        let meter_group = group(Group::Meter);
        let meter_cells_group = group(Group::MeterCells);
        let meter_read_group = group(Group::MeterRead);
        let clouds_group = group(Group::Clouds);
        let cloud_frame_group = group(Group::CloudFrame);
        let cloud_resolve_group = group(Group::CloudResolve);
        let cloud_shadow_group = group(Group::CloudShadow);
        let rain_map_group = group(Group::RainMap);
        let glare_group = group(Group::Glare);
        let glare_first_group = group(Group::GlareFirst);
        let glare_sum_group = group(Group::GlareSum);
        let slices_group = group(Group::Slices);
        let empty_group = group(Group::Empty);
        let tone_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tone"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = |label, groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        // Each as `layout_groups` lists its groups.
        let layouts = Layouts {
            frame: layout("frame", &[Some(&frame_group)]),
            slices: layout("slices", &[Some(&frame_group), Some(&slices_group)]),
            slices_group,
            tile: layout("tile", &[Some(&frame_group), Some(&tile_group)]),

            aircraft: layout("aircraft", &[Some(&frame_group), Some(&aircraft_group)]),
            landmark: layout("landmark", &[Some(&frame_group), Some(&landmark_group)]),
            bridges: layout("bridges", &[Some(&frame_group), Some(&bridges_group)]),
            // The tone curve has no use for the frame's group: the scene's
            // is the second, as the meter's is, after an empty one.
            tonemap: layout("tonemap", &[Some(&empty_group), Some(&tonemap_group)]),
            prime: layout("prime", &[Some(&empty_group), Some(&prime_group)]),
            compose: layout("compose", &[Some(&empty_group), Some(&compose_group)]),
            edges: layout("edges", &[Some(&empty_group), Some(&edges_group)]),
            mask: layout("mask", &[Some(&empty_group), Some(&mask_group)]),
            jumps: layout("jumps", &[Some(&empty_group), Some(&jumps_group)]),
            lamps: layout("lamps", &[Some(&frame_group), Some(&lamps_group)]),
            decal: layout("decal", &[Some(&frame_group), Some(&decal_group)]),
            rotor: layout("rotor", &[Some(&frame_group), Some(&aircraft_group), Some(&lamps_group)]),
            meter: layout("meter", &[Some(&frame_group), Some(&meter_group)]),
            meter_read: layout("meter read", &[Some(&frame_group), Some(&meter_read_group)]),
            meter_cells: layout("meter cells", &[Some(&cloud_frame_group), Some(&meter_cells_group)]),
            clouds: layout("clouds", &[Some(&cloud_frame_group), Some(&clouds_group)]),
            cloud_resolve: layout("cloud resolve", &[Some(&cloud_frame_group), Some(&cloud_resolve_group)]),
            sun_shadow: layout("sun shadow", &[Some(&frame_group), Some(&cloud_shadow_group)]),
            rain_cells: layout("rain cells", &[Some(&cloud_frame_group), Some(&cloud_shadow_group)]),
            rain_map: layout("rain map", &[Some(&cloud_frame_group), Some(&rain_map_group)]),
            glare: layout("glare", &[Some(&empty_group), Some(&glare_group)]),
            glare_first: layout("glare first", &[Some(&empty_group), Some(&glare_first_group)]),
            glare_first_group,
            glare_sum: layout("glare sum", &[Some(&cloud_frame_group), Some(&glare_sum_group)]),
            glare_group,
            glare_sum_group,
            empty: device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("empty"), layout: &empty_group, entries: &[] }),
            clouds_group,
            cloud_frame_group,
            cloud_resolve_group,
            cloud_shadow_group,
            rain_map_group,
            meter_group,
            meter_cells_group,
            meter_read_group,
            frame_group,
            tile_group,
            aircraft_group,
            landmark_group,
            bridges_group,
            tonemap_group,
            prime_group,
            compose_group,
            edges_group,
            mask_group,
            jumps_group,
            lamps_group,
            decal_group,
        };
        let mut tile_index_bytes = 0;
        let tile_indices = terrain::index_lists()
            .iter()
            .map(|indices| {
                tile_index_bytes += size_of_val(indices.as_slice()) as u64;
                let buffer = queue.buffer(&device, "tile indices", bytemuck::cast_slice(indices), wgpu::BufferUsages::INDEX);
                (buffer, indices.len() as u32 / 4)
            })
            .collect::<Vec<_>>();

        // Every pipeline the scene draws with, asked for in the order a
        // frame draws with them (`frame_order`), each made aside in a
        // browser (`aside`): compiled while the page goes on, and said
        // done on its own, so that the loading bar moves pipeline by
        // pipeline. Every few seconds the start says how many are made
        // and which it is still waiting for, the longest first: a phone
        // that took minutes, or never finished, says which.
        // In a native program the variants for the other lights too
        // (`spare`), so that the switch
        // between them at dusk, at dawn or as clouds come draws at once:
        // there a pipeline is made there and then, and the frame waits.
        // A page makes those aside once its first picture is complete
        // (`make_spare`).
        let order = frame_order();
        let spare_now = !cfg!(target_arch = "wasm32");
        let wanted: Vec<(Draw, Daylight)> = order
            .iter()
            .map(|&draw| (draw, light.variant(draw)))
            .chain(drawn_varied().filter(|_| spare_now).flat_map(|draw| variants_beside(draw, light)))
            .collect();
        let step_of = |draw: Draw, variant: Daylight| format!("pipeline {}{}", draw.name(), if variant != light.variant(draw) { format!(" ({}'s)", variant.name()) } else { String::new() });
        said("pipelines", true, &format!("{}", wanted.len()));
        let mut making: Vec<Option<Aside>> = Vec::new();
        let mut made: Vec<(Draw, Daylight, Pipelines, f64)> = Vec::new();
        let (mut built, mut other) = (HashMap::new(), HashMap::new());
        // Every pipeline the browser cannot make is said, not the first
        // alone: a device nobody here has is asked once, not once a
        // fault.
        let mut refused: Vec<String> = vec![];
        let mut took: Vec<(String, f64)> = Vec::new();
        let began = crate::aside::clock();
        let mut timer = crate::aside::after(HEARTBEAT_MS);
        // What one pipeline's answer does: kept, or refused by name.
        macro_rules! answered {
            ($n:expr, $result:expr) => {{
                let (draw, variant, pipelines, asked) = &mut made[$n];
                let step = step_of(*draw, *variant);
                match $result {
                    Err(error) => {
                        refused.push(format!("{}: {error}", draw.name()));
                        said(&step, false, "refused");
                    }
                    Ok(pipeline) => {
                        let pipelines = made_aside(std::mem::take(pipelines), pipeline);
                        if *variant == light.variant(*draw) { built.extend(pipelines) } else { other.extend(pipelines.into_iter().map(|(draw, entry)| ((draw, *variant), entry))) }
                        took.push((draw.name().to_string(), crate::aside::clock() - *asked));
                        said(&step, false, &format!("{} of {}", took.len() + refused.len(), wanted.len()));
                    }
                }
            }};
        }
        // Still waiting: how many are made, and for which, the longest
        // first.
        macro_rules! heartbeat {
            () => {{
                let now = crate::aside::clock();
                let mut waiting: Vec<(f64, &str)> = making.iter().zip(&made).filter(|(m, _)| m.is_some()).map(|(_, (draw, _, _, asked))| (now - asked, draw.name())).collect();
                waiting.sort_by(|a, b| b.0.total_cmp(&a.0));
                let names: Vec<String> = waiting.iter().take(4).map(|(ms, name)| format!("{name} {:.1} s", ms / 1000.0)).collect();
                said("pipelines made", false, &format!("{} of {}; waiting for {}", took.len() + refused.len(), wanted.len(), names.join(", ")));
                timer = crate::aside::after(HEARTBEAT_MS);
            }};
        }
        let asides = make_asides(&wanted, |&(draw, variant)| {
            make_aside(&device, &layouts, config.format, shaders, draw, Tuning { light: variant, ..tuning }, broken)
        });
        for (&(draw, variant), (pipelines, aside)) in wanted.iter().zip(asides) {
            said(&step_of(draw, variant), true, "");
            making.push(Some(aside));
            made.push((draw, variant, pipelines?, crate::aside::clock()));
        }
        // What needs no pipeline is made while the browser makes them:
        // the wait is the longest of the start, and this the most of the
        // start's own work.
        // The browser is sent what a task asked of it when the task
        // ends: this one ends here, or the pipelines would be asked for
        // after all of this.
        #[cfg(target_arch = "wasm32")]
        crate::aside::after(0.0).await;
        // The glare's tables, which the first frame's uniform is fitted
        // from: the same for every picture.
        crate::glare::tables();
        // The water's constants, and the wind, which is written again
        // every frame.
        let water_buffer = queue.buffer(&device, "water", bytemuck::bytes_of(&crate::water::uniform()), wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        // The waves: the wind's tables and the time's phases, written
        // every frame.
        let waves = crate::waves::uniform(0.0);
        let waves_buffer = queue.buffer(&device, "waves", bytemuck::bytes_of(&waves), wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let cascades_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cascades"),
            size: size_of::<CascadesUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // The clouds' uniform, written every frame.
        let clouds_buffer = queue.buffer(&device, "clouds", bytemuck::bytes_of(&crate::clouds::uniform(None, 1.0, 0, None)), wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let rotors_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rotors"),
            size: size_of::<RotorsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // What the pipelines do not need, which may still be on its way.
        let Late { model, atmosphere, stars } = late.await;
        queue.write_buffer(&atmosphere_buffer, 0, bytemuck::bytes_of(&atmosphere_uniform(atmosphere)));
        let tables = tables(&device, &layouts, &frame_buffer, &atmosphere_buffer, &water_buffer, &waves_buffer, &cascades_buffer, &clouds_buffer, &rotors_buffer);
        // The picture's targets at the scale it will first be drawn at:
        // made at the canvas's size and then again at the scale, a
        // phone's held both at once (`size_picture`).
        let scale = scale.clamp(crate::scale::STEP, 1.0);
        let picture = scaled((config.width, config.height), scale);
        let targets = targets(&device, &layouts, picture, &tone_buffer, &tables, false);
        let aircraft = aircraft(&device, &queue, &layouts.aircraft_group, model)?;
        let landmark_arena = bridges(&device, &layouts.bridges_group, LANDMARK_ROOM, 0);
        let bridges = bridges(&device, &layouts.bridges_group, CITY_ROOM, tuning.city_room);
        loop {
            let Some((n, result)) = crate::aside::first(&mut making, &mut timer).await else {
                if making.iter().all(Option::is_none) {
                    break;
                }
                heartbeat!();
                continue;
            };
            answered!(n, result);
        }
        if !refused.is_empty() {
            said("pipelines", false, &format!("{} of {} made, {} refused", took.len(), wanted.len(), refused.len()));
            return Err(format!("The browser cannot make {} of {} pipelines:\n{}", refused.len(), wanted.len(), refused.join("\n")));
        }
        took.sort_by(|a, b| b.1.total_cmp(&a.1));
        let slowest: Vec<String> = took.iter().take(5).map(|(name, ms)| format!("{name} {ms:.0} ms")).collect();
        said("pipelines", false, &format!("{} made in {:.0} ms; slowest {}", took.len(), crate::aside::clock() - began, slowest.join(", ")));
        let pipelines = Pipelines { pipelines: built };
        let mut renderer = Renderer {
            ui: None,
            bridges,
            copying: None,
            trees: Vec::new(),
            identity_placements: queue.buffer(&device, "single landmark placement", bytemuck::cast_slice(&[crate::landmark::Placement::zeroed(); shadow::CASCADES]), wgpu::BufferUsages::VERTEX),
            cascade_numbers: queue.buffer(&device, "cascade numbers", bytemuck::cast_slice(&std::array::from_fn::<u32, { shadow::CASCADES }, _>(|n| n as u32)), wgpu::BufferUsages::VERTEX),
            landmark_arena,
            caster_batches: Default::default(),
            cleared_cascades: [false; shadow::CASCADES],
            read_cascades: [[0; 4]; shadow::CASCADES],
            placed: Default::default(),
            failure,
            scopes: Vec::new(),
            made: Default::default(),
            output,
            instance,
            _memory_ahead: if adapter_info.backend == wgpu::Backend::Vulkan && adapter_info.device_type == wgpu::DeviceType::IntegratedGpu { memory_ahead(&device, ahead) } else { Vec::new() },
            adapter_info,
            stars: star_buffer(&device, &queue, stars),
            star_count: stars.len() as u32,
            lamps: lamp_buffer(&device, 256),
            landmark_lamps: Default::default(),
            landmark_windows: Default::default(),
            lamp_count: 0,
            device,
            queue,
            backend,
            config,
            layouts,
            tiles: Default::default(),
            slots: Slots::default(),
            landmarks: Default::default(),
            billboard_art,
            billboard_sampler,
            roads: Default::default(),
            pavement: Default::default(),
            no_roads,
            road_far_sampler,
            road_styles,
            wave_tiles,
            wave_tiles_view,
            wave_sampler,
            surface_sampler,
            no_surface_view,
            land,
            no_triangle,
            tile_indices,
            tile_index_bytes,
            frame_buffer,
            cascades_buffer,
            rotors_buffer,
            cascades: None,
            casting_seen: None,
            atmosphere_buffer,
            atmosphere: Some(atmosphere.clone()),
            tone_buffer,
            water_buffer,
            waves_buffer,
            clouds_buffer,
            coarse: vec![[f32_to_half(clouds::marine::UNREACHED), 0, 0, f32_to_half(2000.0)]; HEIGHTFIELD_SIZE * HEIGHTFIELD_SIZE],
            waves: (0.0, Box::new(waves)),
            metering: None,
            frame: 0,
            clouds_kept: None,
            dark_seen: None,
            thin_empty: false,
            clouds_kept_for: 0,
            clouds_gathered_at: 0.0,
            clouds_still: false,
            surface_said: "",
            traffic_sent: [0; 36],
            refused: None,
            refreshed: None,
            waited: 0.0,
            sky_view_made: None,
            sun_shadow_made: None,
            sun_shadow_band: None,
            order: Order::default(),
            clouded: false,
            picture,
            scale,
            buildings_detail: 1.0,
            landmarks_detail: 1.0,
            probe_asked: None,
            probing: None,
            meter_failures: 0,
            pipelines,
            targets,
            tables,
            aircraft,
            shaders: shaders.clone(),
            paint_cover: PaintShown::Lit,
            pavement_runs: Vec::new(),
            tuning,
            rotor_turn: [0.0; MAX_ROTORS],
            spare: other,
            spare_making: HashMap::new(),
            light_waiting: false,
            spare_refused: None,
            fight: None,
            rain: None,
            made_since: 0,
            aprons: floodlight::Aprons::default(),
            field: FieldFrame::default(),
            glow: GlowPlane::default(),
            timing,
            clock: None,
            counting: Counting {
                pipelines: None,
                asked: false,
                reading: None,
            },
        };
        renderer.note(format!("device, {} pipelines", renderer.pipelines.pipelines.len()));
        renderer.note(format!("targets {}x{}, samples {}; canvas {}x{}", renderer.picture.0, renderer.picture.1, renderer.tuning.scene_samples().name(), renderer.config.width, renderer.config.height));
        renderer.precompute();
        renderer.note("tables computed".into());
        renderer.write_coarse();
        // The variants for the lights that may follow, asked for now and
        // made aside while the ground comes: not waited for.
        if !renderer.tuning.spare_late {
            renderer.make_spare();
        }
        Ok(renderer)
    }

    /// Fills the tables that depend on nothing but the atmosphere: the
    /// passes of `PASSES` that run once, each in bands of rows
    /// (`precompute_bands`), a command buffer each, submitted one after
    /// another.
    fn precompute(&self) {
        for (_, buffers) in self.precompute_bands() {
            for buffer in buffers {
                self.queue.submit([buffer]);
            }
        }
    }

    /// Fill each table in bands of `band_rows` rows. Submit one command buffer per band to limit GPU execution time.
    /// Use a separate buffer to copy the water sky table into three dimensions.
    fn precompute_bands(&self) -> Vec<(&'static str, Vec<wgpu::CommandBuffer>)> {
        let mut tables = Vec::new();
        for desc in PASSES.iter().filter(|pass| pass.when == When::Once) {
            let (width, height) = target_size(desc.colors[0], 1, 1);
            let rows = band_rows(desc.name).min(height).max(1);
            let mut buffers = Vec::new();
            for top in (0..height).step_by(rows as usize) {
                let mut encoder = self.device.create_command_encoder(&Default::default());
                {
                    let mut pass = self.begin_pass(&mut encoder, None, desc, wgpu::Color::BLACK, None);
                    pass.set_scissor_rect(0, top, width, rows.min(height - top));
                    for &draw in desc.draws {
                        self.draw(&mut pass, &self.pipelines, draw, None, desc.layer);
                    }
                }
                buffers.push(encoder.finish());
            }
            tables.push((desc.name, buffers));
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        // The water's sky into three dimensions (`Tables::water_sky`).
        let sky = &self.tables.held.iter().find(|h| h.target == Target::WaterSky).expect("the water's sky").texture;
        for height in 0..WATER_SKY_HEIGHTS {
            for light in 0..WATER_SKY_LIGHTS {
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: sky,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: light * WATER_SKY_AZIMUTHS, y: height * WATER_SKY_ZENITHS, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.tables.water_sky,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: 0, y: 0, z: height * WATER_SKY_LIGHTS + light },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d { width: WATER_SKY_AZIMUTHS, height: WATER_SKY_ZENITHS, depth_or_array_layers: 1 },
                );
            }
        }
        tables.push(("water sky in three dimensions", vec![encoder.finish()]));
        tables
    }

    /// The graphics API in use, for display.
    /// Why the renderer stopped drawing, if it has: its device lost, or
    /// an error nobody asked for. The first; nothing is drawn after it.
    pub fn failure(&self) -> Option<Failure> {
        self.failure.lock().expect("the failure is only set").clone()
    }

    /// Destroys the device as a browser that takes it away does, and
    /// has it taken as lost: for a test of what the page does then
    /// (`lose=device`).
    pub fn lose_device(&self) {
        self.queue.wait();
        LOSE_ON_DESTROY.store(true, std::sync::atomic::Ordering::Relaxed);
        self.device.destroy();
    }

    /// Release GPU resources when the page closes or restarts. Do not submit more draws or report this release as device loss.
    pub fn release(&self) {
        self.queue.wait();
        LOSE_ON_DESTROY.store(false, std::sync::atomic::Ordering::Relaxed);
        self.note("released".into());
        self.device.destroy();
    }

    pub fn backend(&self) -> &'static str {
        match self.backend {
            wgpu::Backend::BrowserWebGpu => "WebGPU",
            other => other.to_str(),
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// The size it draws at for a window or a canvas of `size` (`fitted`).
    pub fn fitted(&self, size: (u32, u32)) -> (u32, u32) {
        fitted(size, self.device.limits().max_texture_dimension_2d)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        (self.config.width, self.config.height) = self.fitted((width, height));
        self.reconfigure();
        self.size_picture();
    }

    /// Configures the surface again as `config` has it, or makes the
    /// texture drawn into without one at its size.
    fn reconfigure(&mut self) {
        self.queue.wait();
        match &mut self.output {
            Output::Surface(surface) => surface.configure(&self.device, &self.config),
            Output::Texture(texture) => {
                texture.destroy();
                *texture = offscreen(&self.device, &self.config);
            }
        }
    }

    /// The present mode and the format of what the frame is drawn into.
    pub fn output(&self) -> (wgpu::PresentMode, wgpu::TextureFormat, bool) {
        (self.config.present_mode, self.config.format, matches!(self.output, Output::Surface(_)))
    }

    /// The adapter the device is of, as the graphics API names it.
    pub fn adapter_info(&self) -> &wgpu::AdapterInfo {
        &self.adapter_info
    }

    /// Lets the GPU's answers through: what was read back, the times,
    /// work done. A browser does this by itself; a native program calls
    /// it, each frame, or with `wait` until everything submitted is done.
    pub fn poll(&self, wait: bool) {
        if wait {
            self.queue.wait();
        }
        let poll = if wait { wgpu::PollType::wait_indefinitely() } else { wgpu::PollType::Poll };
        let _ = self.device.poll(poll);
    }

    /// The last frame drawn with no window, as rows of BGRA bytes, top
    /// first, `width * 4` bytes each; None for a frame on a surface. It
    /// waits for the GPU.
    pub fn read_picture(&self) -> Option<(u32, u32, Vec<u8>)> {
        let Output::Texture(texture) = &self.output else { return None };
        let (width, height) = (self.config.width, self.config.height);
        let row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("picture read"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.poll(true);
        let mapped = buffer.slice(..).get_mapped_range().ok()?;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        mapped.chunks(row as usize).for_each(|r| pixels.extend_from_slice(&r[..width as usize * 4]));
        drop(mapped);
        buffer.destroy();
        Some((width, height, pixels))
    }

    /// The size the scene is drawn at, pixels: `picture`.
    pub fn picture_size(&self) -> (u32, u32) {
        self.picture
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Draws the scene and its passes at `scale` of the canvas's size,
    /// from `scale::STEP` to 1, and the tone curve's pass scales the
    /// picture up to the canvas: fewer pixels shaded where the GPU
    /// cannot keep up. Anything drawn over the canvas (the HUD) is the
    /// page's, at its own size.
    /// The page chooses the buildings' tiles as for a picture `detail`
    /// times as tall (the app's `Eye::pixels` for them: the rung's
    /// detail and the reach, `scale::Level`), and the low buildings fade
    /// before a coarser tile leaves them out (landmark.wgsl) at the same
    /// pixels. 1 draws as the picture's pixels say.
    pub fn set_buildings_detail(&mut self, detail: f32) {
        self.buildings_detail = if detail.is_finite() && detail > 0.0 { detail } else { 1.0 };
    }

    /// The page chooses the landmarks' levels as for a picture `detail`
    /// times as tall: groups of trees take their shapes so too
    /// (`prepare_placed`).
    pub fn set_landmarks_detail(&mut self, detail: f32) {
        self.landmarks_detail = if detail.is_finite() && detail > 0.0 { detail } else { 1.0 };
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale.clamp(crate::scale::STEP, 1.0);
        self.size_picture();
    }

    /// Makes the targets the picture's size, if it has changed.
    fn size_picture(&mut self) {
        let picture = scaled((self.config.width, self.config.height), self.scale);
        if picture == self.picture && self.targets.held.iter().any(|h| h.target == Target::Scene && h.texture.width() == picture.0 && h.texture.height() == picture.1) {
            return;
        }
        self.picture = picture;
        self.remake_targets();
    }

    /// Makes the picture's targets again, at its size and the samples
    /// now. The old are destroyed first: made before they were freed,
    /// both sets were held at once, 360 MB and 140 on an iPhone's canvas
    /// at the fidelity's first level (`memory`).
    fn remake_targets(&mut self) {
        self.targets.held.iter().for_each(|held| self.queue.destroy_texture(&held.texture));
        self.targets = targets(&self.device, &self.layouts, self.picture, &self.tone_buffer, &self.tables, self.clouded);
        self.note(format!("targets {}x{}, samples {}", self.picture.0, self.picture.1, self.tuning.scene_samples().name()));
        self.thin_empty = false;
        // Nothing of the clouds is kept at another size.
        self.clouds_kept = None;
        self.order = self.order.resized();
    }

    /// Gives the waves their tiles: the file `waves::tiles` describes.
    pub fn set_wave_tiles(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.note("wave tiles".into());
        let tiles = crate::waves::tiles::Tiles::decode(bytes)?;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.wave_tiles, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            tiles.bytes(),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(WAVE_TILE_SIDE * 4), rows_per_image: Some(WAVE_TILE_SIDE) },
            wgpu::Extent3d { width: WAVE_TILE_SIDE, height: WAVE_TILE_SIDE, depth_or_array_layers: WAVE_TILE_LAYERS },
        );
        Ok(())
    }

    /// Gives the clouds their noise textures: the file `clouds::tables`
    /// describes, every level of each.
    pub fn set_cloud_noise(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.note("cloud noise".into());
        clouds::tables::check(bytes)?;
        let mut at = 8;
        for (texture, size) in [(&self.tables.cloud_low, CLOUD_LOW), (&self.tables.cloud_high, CLOUD_HIGH)] {
            for level in 0..mip_levels(size) {
                let side = size >> level;
                let length = (side * side * side * 4) as usize;
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    &bytes[at..at + length],
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
                    wgpu::Extent3d { width: side, height: side, depth_or_array_layers: side },
                );
                at += length;
            }
        }
        // Clouds kept from the frame before were marched through other
        // noise; a clear sky kept none, and stays settled.
        if self.clouds_kept.as_ref().is_some_and(|k| k.weather.is_some()) {
            self.clouds_kept = None;
        }
        Ok(())
    }

    /// Makes the clouds' targets the picture's size, for a sky with
    /// clouds, or a texel, for a clear one. Only those three are made
    /// again, and the old freed at once: making every target again on
    /// a change of weather held two sets of them on the GPU together,
    /// and ran a worker's card out of memory.
    fn set_clouded(&mut self, clouded: bool) {
        self.clouded = clouded;
        self.note(format!("cloud targets, {}", if clouded { "clouded" } else { "clear" }));
        // The old freed before the new are made.
        self.targets.held.iter().filter(|h| CLOUD_TARGETS.contains(&h.target)).for_each(|h| self.queue.destroy_texture(&h.texture));
        let made = create_targets(&self.device, self.picture.0, self.picture.1, clouded, |desc| CLOUD_TARGETS.contains(&desc.target));
        let mut held: Vec<Held> = std::mem::take(&mut self.targets.held);
        for new in made {
            let slot = held.iter_mut().find(|h| h.target == new.target).expect("every cloud target is held");
            *slot = new;
        }
        self.targets = bind_targets(&self.device, &self.layouts, held, &self.tone_buffer, &self.tables);
        // The shadow maps' grid goes on: only the weather has changed.
        let grid = self.cascades;
        self.drop_kept_clouds();
        self.cascades = grid;
    }

    /// Copies the clouds resolved into what is kept of them, for the
    /// next frame's, or turn's, to start from.
    fn keep_clouds(&self, encoder: &mut wgpu::CommandEncoder) {
        let texture = |target: Target| &self.targets.held.iter().find(|h| h.target == target).expect("a target").texture;
        encoder.copy_texture_to_texture(
            texture(Target::Clouds).as_image_copy(),
            texture(Target::CloudHistory).as_image_copy(),
            wgpu::Extent3d { width: self.picture.0, height: self.picture.1, depth_or_array_layers: 1 },
        );
    }

    /// Copies the haze's light added and let through, made at once by
    /// one march, side by side into the table the shaders read: one
    /// texture, for WebGPU's 16 to a stage.
    fn join_aerial(&self, encoder: &mut wgpu::CommandEncoder) {
        let texture = |target: Target| &self.tables.held.iter().find(|h| h.target == target).expect("a table").texture;
        let half = wgpu::Extent3d { width: AERIAL_ATLAS.0 / 2, height: AERIAL_ATLAS.1, depth_or_array_layers: 1 };
        encoder.copy_texture_to_texture(texture(Target::AerialAdded).as_image_copy(), texture(Target::Aerial).as_image_copy(), half);
        encoder.copy_texture_to_texture(
            texture(Target::AerialThrough).as_image_copy(),
            wgpu::TexelCopyTextureInfo { origin: wgpu::Origin3d { x: AERIAL_ATLAS.0 / 2, y: 0, z: 0 }, ..texture(Target::Aerial).as_image_copy() },
            half,
        );
    }

    /// Forgets the clouds kept from the frames before: after a cut, a
    /// new scene or start, the next frame's clouds are its own. And the
    /// sky-view table, which is made again: a still is drawn from tables
    /// made for it. And the grid of the shadow maps, which goes on from
    /// frame to frame.
    pub fn drop_kept_clouds(&mut self) {
        self.cascades = None;
        self.clouds_kept = None;
        self.clouds_kept_for = 0;
        self.dark_seen = None;
        self.sky_view_made = None;
        self.sun_shadow_made = None;
    }

    /// Has a still drawn at `ev100` from now on: forgets its sky-view
    /// table, which is made again, and its kept clouds if that is too far
    /// from the exposure they were gathered at (`CLOUDS_REEXPOSED`).
    pub fn reexpose(&mut self, ev100: f32) {
        let ratio = crate::exposure(ev100) / self.clouds_gathered_at;
        if !(1.0 / CLOUDS_REEXPOSED..=CLOUDS_REEXPOSED).contains(&ratio) {
            self.drop_kept_clouds();
        }
        self.sky_view_made = None;
        self.sun_shadow_made = None;
    }

    /// Forgets the order in which the buildings and bridges are drawn: a
    /// new scene orders them from its own camera, though it draws the
    /// tiles the scene before it drew.
    pub fn drop_drawing_order(&mut self) {
        let b = &mut self.bridges;
        b.drawn.clear();
        b.split.clear();
    }

    /// Whether the clouds drawn are as fine as they get: every pixel's
    /// own rays have been marched eight times since the camera last
    /// jumped or the weather last changed (cloud_resolve.wgsl) in a
    /// still, twice in a page flown (`View::clouds_still`). At once
    /// without clouds.
    pub fn clouds_settled(&self) -> bool {
        self.clouds_kept_for >= if self.clouds_still { CLOUDS_SETTLE } else { CLOUDS_SETTLE_FLOWN } || self.clouds_kept.as_ref().is_some_and(|k| k.weather.is_none())
    }

    /// Draws an airport's pavement black and its paint as how much of
    /// each pixel it covers, in the scene's light as it is stored, not
    /// lit: for a test that reads it back (`PAINT_COVER` in
    /// pavement.wgsl) and holds it to the geometry; or, `Black`, the
    /// paint black too, the same picture without it, to take away.
    /// Switches off what `tuning` says, to find where a GPU's time goes.
    /// Only the buildings' cover as samples is made into the pipelines;
    /// the rest is read as the frame is drawn, so that a page can step
    /// through them (`survey` in app/src/lib.rs).
    /// Says whether it made pipelines again, which the browser compiles
    /// as they are first drawn with: the frames after are slow.
    /// Whether the meter is left out (`meter=off`): the exposure then
    /// stays where it is, settled.
    /// The meter's readbacks that failed, all told.
    pub fn meter_failures(&self) -> u32 {
        self.meter_failures
    }

    pub fn unmetered(&self) -> bool {
        self.tuning.no_meter
    }

    /// Whether a reading of the meter is on its way back.
    pub fn metering(&self) -> bool {
        self.metering.is_some()
    }

    /// The traffic's rows the last frame sent to the shaders: every
    /// class of speed's odometer, then the hour's share (`traffic_rows`).
    pub fn traffic_sent(&self) -> [u32; 36] {
        self.traffic_sent
    }

    /// What the canvas last said when asked for a texture to draw into.
    pub fn surface_said(&self) -> &'static str {
        self.surface_said
    }

    /// When the surface last gave a texture after waiting for one, ms
    /// on the renderer's clock (`set_clock`): just after a refresh of
    /// the display, which a FIFO surface waits for. None with no
    /// surface, or one that never made a frame wait.
    pub fn refreshed(&self) -> Option<f64> {
        self.refreshed
    }

    /// How long the last frame waited until it had a texture to draw into,
    /// ms: until the picture before it was presented, and then for the
    /// surface. None of it is work.
    pub fn waited(&self) -> f64 {
        self.waited
    }

    /// Whether the last frame had a texture to draw into: the surface
    /// gave one, or there is no surface.
    pub fn surface_gave(&self) -> bool {
        matches!(self.surface_said, "success" | "suboptimal" | "offscreen" | "")
    }

    /// Makes every request for a texture say `said` (`"timeout"`,
    /// `"outdated"`, `"lost"`...) and give none, or ends that: for a test
    /// of what the program does with a surface that cannot be had.
    pub fn refuse_surface(&mut self, said: Option<&'static str>) {
        self.refused = said;
    }

    /// Makes the window's surface again, for a surface that stays lost
    /// (`wgpu::CurrentSurfaceTexture::Lost`), and configures it as the
    /// last one was. A renderer with no surface keeps its texture.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn replace_surface(&mut self, target: wgpu::SurfaceTarget<'static>) -> Result<(), String> {
        if !matches!(self.output, Output::Surface(_)) {
            return Ok(());
        }
        self.queue.wait();
        let surface = self.instance.create_surface(target).map_err(|e| e.to_string())?;
        surface.configure(&self.device, &self.config);
        self.output = Output::Surface(surface);
        Ok(())
    }

    /// Draws into a window from now on: for a renderer that started
    /// `NativeTarget::Hidden`. A surface that has not its format is an error
    /// of the device's.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn show_in(&mut self, target: wgpu::SurfaceTarget<'static>) -> Result<(), String> {
        self.queue.wait();
        let surface = self.instance.create_surface(target).map_err(|e| e.to_string())?;
        self.config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        surface.configure(&self.device, &self.config);
        self.output = Output::Surface(surface);
        Ok(())
    }

    pub fn set_tuning(&mut self, tuning: Tuning) -> Result<bool, String> {
        // The light's variants are the renderer's to choose, and the
        // shadow maps' size the start's.
        let tuning = Tuning { light: self.tuning.light, cascade_size: self.tuning.cascade_size, ..tuning }.on(&self.adapter_info, self.timing.is_some()).lit();
        let resample = tuning.samples != self.tuning.samples || tuning.narrow != self.tuning.narrow || tuning.hybrid != self.tuning.hybrid || tuning.depth_first != self.tuning.depth_first || tuning.depth_made() != self.tuning.depth_made();
        // Include all shader variants and other pipeline settings in `pipeline_key`.
        let remake = resample || pipeline_key(tuning) != pipeline_key(self.tuning);
        let refilter = tuning.anisotropy != self.tuning.anisotropy;
        // What a cascade leaves out can change with the tuning.
        self.cleared_cascades.fill(false);
        self.tuning = tuning;
        if refilter {
            // Every tile's bind group made again with the new sampler.
            self.surface_sampler = surface_sampler(&self.device, tuning.anisotropy);
            let keys: Vec<u64> = self.tiles.keys().copied().collect();
            for key in keys {
                let tile = &self.tiles[&key];
                let roads = tile.roads.and_then(|k| self.roads.get(&k)).unwrap_or(&self.no_roads);
                let bind_group = self.tile_group(tile.slot, roads, &tile.surface_view);
                self.tiles.get_mut(&key).expect("listed above").bind_group = bind_group;
            }
        }
        if !remake {
            return Ok(false);
        }
        if resample {
            // The scene's targets made again with the new samples.
            set_scene(tuning);
            self.remake_targets();
        }
        let shaders = self.shaders.clone();
        self.set_shaders(&shaders).map(|()| true)
    }

    pub fn show_paint_cover(&mut self, shown: PaintShown) -> Result<(), String> {
        self.paint_cover = shown;
        let shaders = self.shaders.clone();
        self.set_shaders(&shaders)
    }

    /// Swaps in new shaders. On error the current ones stay in use.
    pub fn set_shaders(&mut self, shaders: &Shaders) -> Result<(), String> {
        self.pipelines = pipelines(&self.device, &self.layouts, self.config.format, shaders, &self.draws(), false, self.paint_cover, self.tuning, None)?;
        // And the variants for the other lights, made now too, so that
        // the switch between them makes none (`set_light`).
        self.spare_making.clear();
        let fighting = OF_COMBAT.into_iter().filter(|&draw| waits(draw) && self.fight.is_some());
        self.spare = self.variants_now(shaders, varied().chain(fighting).flat_map(|draw| variants_beside(draw, self.tuning.light)))?;
        self.shaders = shaders.clone();
        self.counting.pipelines = None;
        self.sky_view_made = None;
        self.sun_shadow_made = None;
        self.precompute();
        Ok(())
    }

    /// Replaces what the atmosphere is made of, as the weather changes,
    /// and fills its tables again.
    pub fn set_atmosphere(&mut self, atmosphere: &Atmosphere) {
        self.note("atmosphere".into());
        self.atmosphere = Some(atmosphere.clone());
        self.sky_view_made = None;
        self.sun_shadow_made = None;
        self.queue.write_buffer(&self.atmosphere_buffer, 0, bytemuck::bytes_of(&atmosphere_uniform(atmosphere)));
        self.precompute();
    }

    /// Replaces the heightfield the terrain's shadows are worked out
    /// from.
    pub fn set_heightfield(&mut self, field: &Heightfield) {
        self.note("heightfield".into());
        let size = HEIGHTFIELD_SIZE as u32;
        assert_eq!(field.heights.len(), 2 * HEIGHTFIELD_SIZE * HEIGHTFIELD_SIZE, "two levels of heights");
        let texture = &self.tables.held.iter().find(|h| h.target == Target::Heightfield).expect("the heightfield").texture;
        // Relative to the middle of the fine level.
        let half = HEIGHTFIELD_SIZE / 2;
        let reference = field.heights[half * HEIGHTFIELD_SIZE + half];
        let relative: Vec<u16> = field.heights.iter().map(|h| f32_to_half(h - reference)).collect();
        // The fetch, km.
        assert_eq!(field.fetch.len(), HEIGHTFIELD_SIZE * HEIGHTFIELD_SIZE, "a fetch for every height of the coarse level");
        for (texel, f) in self.coarse.iter_mut().zip(&field.fetch) {
            texel[3] = f32_to_half(f / 1000.0);
        }
        self.queue.write_texture(
            texture.as_image_copy(),
            bytemuck::cast_slice(&relative),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(2 * size),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: size,
                height: 2 * size,
                depth_or_array_layers: 1,
            },
        );
        self.set_marine(&field.marine);
        self.sun_shadow_made = None;
        self.field = FieldFrame {
            reference,
            origin: field.origin,
            east: field.east.as_vec3(),
            north: field.north.as_vec3(),
            up: field.up.as_vec3(),
            radius: field.radius,
        };
    }

    /// Replaces where the marine layer reaches over the heightfield's
    /// coarse level: for each point, row by row as its heights, the
    /// height the sea would rise to to reach it and the ground, m above
    /// mean sea level, and how far the air has come, m
    /// (`clouds::marine::build`). Empty is nowhere.
    pub fn set_marine(&mut self, points: &[[f32; 3]]) {
        for (k, texel) in self.coarse.iter_mut().enumerate() {
            let p = points.get(k).copied().unwrap_or([clouds::marine::UNREACHED, 0.0, 0.0]);
            texel[..3].copy_from_slice(&[f32_to_half(p[0]), f32_to_half(p[1]), f32_to_half(p[2] / 1000.0)]);
        }
        self.write_coarse();
    }

    /// Writes the coarse level's maps, the marine layer's reach and the
    /// fetch, into their table.
    fn write_coarse(&self) {
        let size = HEIGHTFIELD_SIZE as u32;
        let texture = &self.tables.held.iter().find(|h| h.target == Target::Coarse).expect("the coarse level").texture;
        self.queue.write_texture(
            texture.as_image_copy(),
            bytemuck::cast_slice(&self.coarse),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8 * size),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
        );
    }

    /// The light the land sends up around the origin of `plane`, on it:
    /// `GLOW_FIELD_SIZE` squared cells `GLOW_FIELD_CELL`
    /// metres across, rows from the south, each from the west, lm/m².
    /// The coarser levels are made here, each cell the mean of four, and
    /// written below the heights in the heightfield's table
    /// (`GLOW_FIELD_TEXELS`); lumens a square metre, which 16-bit floats
    /// hold to a thousandth.
    pub fn set_glow_field(&mut self, plane: GlowPlane, glow: &[f32]) {
        self.note("glow field".into());
        self.glow = plane;
        // The city's glow is in the sky-view table.
        self.sky_view_made = None;
        let n = crate::GLOW_FIELD_SIZE;
        assert_eq!(glow.len(), n * n, "a glow field is GLOW_FIELD_SIZE square");
        let (width, height) = GLOW_FIELD_TEXELS;
        let mut atlas = vec![0u16; (width * height) as usize];
        let mut level = glow.to_vec();
        let (mut side, mut row) = (n, 0usize);
        loop {
            for j in 0..side {
                for i in 0..side {
                    atlas[(row + j) * width as usize + i] = f32_to_half(level[j * side + i]);
                }
            }
            if side == 1 {
                break;
            }
            row += side;
            let half = side / 2;
            level = (0..half * half)
                .map(|k| {
                    let (j, i) = (k / half, k % half);
                    (level[2 * j * side + 2 * i] + level[2 * j * side + 2 * i + 1] + level[(2 * j + 1) * side + 2 * i] + level[(2 * j + 1) * side + 2 * i + 1]) / 4.0
                })
                .collect();
            side = half;
        }
        let texture = &self.tables.held.iter().find(|h| h.target == Target::Heightfield).expect("the heightfield").texture;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: HEIGHTFIELD_TEXELS.1, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&atlas),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2 * width), rows_per_image: None },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
    }

    /// Adds an apron that floodlights light.
    pub fn add_apron(&mut self, apron: floodlight::Apron) {
        self.note("floodlit apron".into());
        assert_eq!(apron.cells.len(), floodlight::ACROSS * floodlight::ALONG, "a floodlit apron's cells");
        self.aprons.all.push(apron);
    }

    /// The aprons for a frame from `camera`, those that come near written
    /// into the table.
    fn place_aprons(&mut self, camera: glam::DVec3) -> [floodlight::Uniform; floodlight::KEPT] {
        let (uniform, fill) = self.aprons.frame(camera);
        let (width, rows) = (floodlight::ACROSS as u32, (floodlight::ALONG * floodlight::PARTS) as u32);
        for (place, n) in fill {
            let cells = &self.aprons.all[n].cells;
            let texels: Vec<u16> = (0..floodlight::PARTS).flat_map(|part| cells.iter().map(move |cell| f32_to_half(cell[part]))).collect();
            let texture = &self.tables.held.iter().find(|h| h.target == Target::Heightfield).expect("the heightfield").texture;
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: APRON_ROW + place as u32 * rows, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&texels),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2 * width), rows_per_image: None },
                wgpu::Extent3d { width, height: rows, depth_or_array_layers: 1 },
            );
        }
        uniform
    }

    /// Replaces the stars.
    pub fn set_stars(&mut self, stars: &[Star]) {
        self.queue.destroy(&std::mem::replace(&mut self.stars, star_buffer(&self.device, &self.queue, stars)));
        self.star_count = stars.len() as u32;
    }

    /// The number the next frame drawn will have, as `Metered::frame`.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Whether the GPU time of each pass is measured: `PassStats::gpu_ms`.
    pub fn times_passes(&self) -> bool {
        self.timing.is_some()
    }

    /// Keeps the GPU time of every frame that is timed from now on, for
    /// `take_gpu_frame_times`, rather than only the latest to arrive in
    /// each frame's `Stats`. For a page whose frames are taken one by
    /// one (the gallery's clips); nothing else should ask, since what is
    /// kept grows until taken. Does nothing where nothing is timed.
    pub fn keep_gpu_frame_times(&mut self) {
        if let Some(timing) = &mut self.timing {
            timing.kept.get_or_insert_with(Vec::new);
        }
    }

    /// The GPU times kept since this was last called, each with the
    /// number its frame had (`frame` while it was drawn), oldest first:
    /// first pass to last, ms, as `Stats::gpu_ms`. What has arrived from
    /// the GPU since the last frame is looked for first, so frames
    /// drawn already arrive without another being drawn. A frame drawn
    /// while `TIMED_AT_ONCE` others were on their way is not timed.
    pub fn take_gpu_frame_times(&mut self) -> Vec<FrameTime> {
        let Some(timing) = &mut self.timing else { return Vec::new() };
        // What arrives here is not in a frame's `Stats`: the latest
        // matters only for the HUD, which takes the next.
        let _ = timing.arrived();
        timing.kept.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// Gives the renderer a clock, ms, to time its own work in a frame
    /// by (`Stats::cpu_laps`).
    pub fn set_clock(&mut self, clock: Box<dyn Fn() -> f64>) {
        self.clock = Some(clock.into());
    }

    /// Asks for a count of how much of the picture each draw shades. The
    /// next frame is counted as it is drawn, and the count is in the
    /// `Stats` of the frame it arrives in, a few frames on:
    /// `DrawStats::coverage`. Counting draws the world a second time, so
    /// it is for a scene that stands still, not for every frame.
    pub fn count_fragments(&mut self) -> Result<(), String> {
        if self.counting.pipelines.is_none() {
            let draws: Vec<Draw> = counted_passes(self.dark()).flat_map(|pass| pass.draws.iter().copied()).filter(|draw| self.draws().contains(draw)).collect();
            self.counting.pipelines =
                Some(pipelines(&self.device, &self.layouts, self.config.format, &self.shaders, &draws, true, self.paint_cover, self.tuning, None)?);
        }
        self.counting.asked = true;
        Ok(())
    }

    /// Asks for the luminance of some pixels of the scene, as drawn in
    /// the next frame with the clouds over it, before the tone curve:
    /// what the tone curve's pass is given. `Stats::probed`, in the
    /// frame the reading arrives in. For tests that check what is drawn
    /// against the real world.
    pub fn probe(&mut self, pixels: &[(u32, u32)]) -> Result<(), String> {
        self.probe_asked = Some(pixels.to_vec());
        Ok(())
    }

    /// Copies the asked-for pixels of the scene into a new buffer, a
    /// row of 256 bytes for each.
    ///
    /// For each pixel, `PROBE_ROWS` rows: the scene's texel, its
    /// distance, and the four texels of the clouds around it, from which
    /// `probed` lays the clouds over the scene as the tone curve's pass
    /// does (composite.wgsl).
    fn copy_probe(&self, encoder: &mut wgpu::CommandEncoder, pixels: &[(u32, u32)]) -> wgpu::Buffer {
        let row = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("probe"),
            size: row * PROBE_ROWS * pixels.len().max(1) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let texture = |target: Target| &self.targets.held.iter().find(|h| h.target == target).expect("a target").texture;
        let mut copy = |target: Target, x: u32, y: u32, slot: u64| {
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: texture(target),
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout { offset: row * slot, bytes_per_row: Some(row as u32), rows_per_image: None },
                },
                wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            );
        };
        for (i, &(x, y)) in pixels.iter().enumerate() {
            // Asked for on the canvas; read where the picture has it.
            let x = (x * self.picture.0 / self.config.width).min(self.picture.0 - 1);
            let y = (y * self.picture.1 / self.config.height).min(self.picture.1 - 1);
            let first = PROBE_ROWS * i as u64;
            copy(Target::Scene, x, y, first);
            if self.clouded {
                copy(Target::Clouds, x, y, first + 1);
            }
        }
        buffer
    }

    /// A flag that is set once the GPU has drawn everything asked of
    /// it so far. A tool that draws frames faster than the display shows
    /// them waits for this between frames it has to wait between
    /// anyway: frames drawn in a loop meanwhile would queue up on the
    /// GPU, and whatever is read back (the meter's reading) would come
    /// only after all of them.
    pub fn when_drawn(&self) -> Arc<AtomicBool> {
        let drawn = Arc::new(AtomicBool::new(false));
        self.on_drawn(|| (), {
            let drawn = drawn.clone();
            move || drawn.store(true, Ordering::Release)
        });
        drawn
    }

    /// Calls `given` once everything asked of the GPU so far is with it, and
    /// `done` once it has drawn all of that: for the page to time it. Either
    /// may be called on another thread.
    pub fn on_drawn(&self, given: impl FnOnce() + Send + 'static, done: impl FnOnce() + Send + 'static) {
        self.queue.then(move |queue| {
            given();
            queue.on_submitted_work_done(done);
        });
    }

    /// Waits until everything asked of the GPU so far is with it.
    pub fn submitted(&self) {
        self.queue.wait();
    }

    /// The probed pixels that have arrived since this was last called,
    /// if they did: luminance, cd/m², as linear sRGB.
    fn probed(&mut self) -> Option<Vec<Vec3>> {
        let (read, pixels, exposure, clouded) = self.probing.as_ref()?;
        let (exposure, clouded) = (*exposure, *clouded);
        let pixels = match read.poll() {
            Read::Waiting => return None,
            Read::Done(bytes) => Some(
                pixels
                    .iter()
                    .enumerate()
                    .map(|(i, _)| {
                        let row = |k: u64| &bytes[((PROBE_ROWS * i as u64 + k) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64) as usize..];
                        let halves = |r: &[u8], c: usize| half(u16::from_le_bytes([r[2 * c], r[2 * c + 1]]));
                        let scene = Vec3::new(halves(row(0), 0), halves(row(0), 1), halves(row(0), 2));
                        let words = |r: &[u8]| -> [u32; 4] { std::array::from_fn(|w| u32::from_le_bytes(r[4 * w..4 * w + 4].try_into().expect("four bytes"))) };
                        // Without clouds the clouds' texel is not drawn.
                        let clear = [0, f32_to_half(1.0) as u32 * 65536, 0, 0];
                        composite(scene, if clouded { words(row(1)) } else { clear }) / exposure
                    })
                    .collect(),
            ),
            Read::Failed => None,
        };
        if let Some((readback, ..)) = self.probing.take() {
            self.queue.destroy(&readback.buffer);
        }
        pixels
    }

    /// Replaces the aircraft's model. On error the current one stays.
    pub fn set_model(&mut self, model: &model::Model) -> Result<(), String> {
        let old = std::mem::replace(&mut self.aircraft, aircraft(&self.device, &self.queue, &self.layouts.aircraft_group, model)?);
        [&old.vertices, &old.indices, &old.uniform].into_iter().for_each(|buffer| self.queue.destroy(buffer));
        if let Some(fight) = &mut self.fight {
            // They are of the model that was.
            fight.flyers.drain(..).for_each(|(uniform, ..)| self.queue.destroy(&uniform));
            fight.seen.clear();
        }
        Ok(())
    }

    /// Puts a terrain tile's mesh on the GPU under `key`.
    pub fn upload_tile(&mut self, key: u64, mesh: &TileMesh) {
        self.upload_prepared_tile(key, mesh, PreparedTile::new(mesh));
    }

    /// `upload_tile` with what it works out from `mesh` made before, on
    /// another thread perhaps.
    pub fn upload_prepared_tile(&mut self, key: u64, mesh: &TileMesh, prepared: PreparedTile) {
        self.note(format!("tile {key:x}"));
        assert_eq!(mesh.vertices.len(), terrain::VERTICES, "a tile mesh has a fixed shape");
        let vertices = self.queue.buffer(&self.device, "tile", bytemuck::cast_slice(&mesh.vertices), wgpu::BufferUsages::VERTEX);
        let slot = self.slots.take(&self.device);
        let PreparedTile { levels, water, triangle_waters } = prepared;
        let surface = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tile surface"),
            size: wgpu::Extent3d { width: levels[0].0, height: levels[0].0, depth_or_array_layers: 1 },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SURFACE_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (n, (side, texels)) in levels.iter().enumerate() {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &surface, mip_level: n as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(texels),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(*side) },
                wgpu::Extent3d { width: *side, height: *side, depth_or_array_layers: 1 },
            );
        }
        let surface_view = surface.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.tile_group(slot, &self.no_roads, &surface_view);
        let old = self.tiles.insert(
            key,
            Tile {
                origin: mesh.origin,
                vertices,
                slot,
                bind_group,
                roads: None,
                surface,
                surface_view,
                water,
                triangle_waters,
                shores: None,
            },
        );
        if let Some(old) = old {
            self.slots.give(old.slot);
            old.destroy(&self.queue);
        }
    }

    /// A terrain tile's bind group, with a table of roads and its surface.
    fn tile_group(&self, slot: u32, roads: &RoadTable, surface: &wgpu::TextureView) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tile"),
            layout: &self.layouts.tile_group,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.slots.binding(slot) },
                wgpu::BindGroupEntry { binding: 1, resource: roads.buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 9, resource: roads.buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: self.road_styles.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&self.wave_tiles_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.wave_sampler) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(surface) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&self.surface_sampler) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&roads.far_view) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::Sampler(&self.road_far_sampler) },
            ],
        })
    }

    /// Puts a tile of the land's colour on the GPU under `key`: its
    /// points as `land::LandTile::blend` gives them, or writes them
    /// again where it is held. False where the atlas is full.
    pub fn upload_land(&mut self, key: u64, texels: &[[i8; 4]]) -> bool {
        self.note(format!("land {key:x}"));
        assert_eq!(texels.len(), land::SIDE * land::SIDE);
        let cell = match self.land.cells.get(&key) {
            Some(cell) => *cell,
            None => {
                let Some(cell) = self.land.free.pop() else { return false };
                self.land.cells.insert(key, cell);
                cell
            }
        };
        self.land.write(&self.queue, &self.wave_tiles, cell, texels);
        true
    }

    /// Lets a tile of the land's colour go: what was drawn with it is
    /// drawn with `NO_LAND` until it is given another.
    pub fn drop_land(&mut self, key: u64) {
        if let Some(cell) = self.land.cells.remove(&key) {
            self.land.free.push(cell);
        }
    }

    /// Puts a tile of roads on the GPU under `key`: its table, as
    /// `road::grid` lays it out.
    pub fn upload_roads(&mut self, key: u64, table: &[u32]) {
        self.note(format!("roads {key:x}"));
        let roads = RoadTable::new(&self.device, &self.queue, "roads", table);
        self.drop_roads(key);
        self.roads.insert(key, roads);
    }

    /// Frees a table of roads, and gives each tile whose bind group has
    /// it the table with none until `bind_roads` gives it another.
    pub fn drop_roads(&mut self, key: u64) {
        let Some(table) = self.roads.remove(&key) else { return };
        let keys: Vec<u64> = self.tiles.iter().filter(|(_, tile)| tile.roads == Some(key)).map(|(k, _)| *k).collect();
        for k in keys {
            let bind_group = self.tile_group(self.tiles[&k].slot, &self.no_roads, &self.tiles[&k].surface_view);
            let tile = self.tiles.get_mut(&k).expect("found above");
            tile.bind_group = bind_group;
            tile.roads = None;
        }
        self.unbind_pavement(|chunk| chunk.roads == Some(key));
        table.destroy(&self.queue);
    }

    /// Gives chunks of pavement neither roads nor a far field, until
    /// `bind_pavement` gives them others.
    fn unbind_pavement(&mut self, from: impl Fn(&PavedChunk) -> bool) {
        for chunk in self.pavement.values_mut().flat_map(|level| &mut level.chunks).filter(|chunk| from(chunk)) {
            chunk.bind_group = Self::group_of(&self.device, &self.layouts.tile_group, self.slots.binding(chunk.slot), (&self.no_roads, &self.road_far_sampler), &self.road_styles, (&self.wave_tiles_view, &self.wave_sampler), (&self.no_surface_view, &self.surface_sampler));
            chunk.roads = None;
            chunk.field = None;
        }
    }

    /// What each style of road is painted with, by its number.
    /// How each rank of class of road is lit (`road::lighting::table`),
    /// and the white of the street lights and of the land's other light.
    pub fn set_road_lighting(&mut self, table: &[[f32; 4]; 32], colours: &[[f32; 4]; 6]) {
        let offset = (crate::ROAD_STYLES * size_of::<[[f32; 4]; 2]>()) as u64;
        self.queue.write_buffer(&self.road_styles, offset, bytemuck::cast_slice(table));
        self.queue.write_buffer(&self.road_styles, offset + 32 * 16, bytemuck::cast_slice(colours));
    }

    pub fn set_road_styles(&mut self, styles: &[crate::RoadStyle]) {
        let mut uniform = [[[0f32; 4]; 2]; crate::ROAD_STYLES];
        for (slot, style) in uniform.iter_mut().zip(styles) {
            *slot = [style.line, style.kind];
        }
        self.queue.write_buffer(&self.road_styles, 0, bytemuck::cast_slice(&uniform));
    }

    /// Gives each terrain tile about to be drawn the table of roads its
    /// draw names, where it has another.
    fn bind_roads(&mut self, draws: &[crate::TileDraw]) {
        for draw in draws {
            let wanted = draw.roads.map(|roads| roads.key).filter(|key| self.roads.contains_key(key));
            let Some(tile) = self.tiles.get(&draw.key) else { continue };
            if tile.roads == wanted {
                continue;
            }
            let table = wanted.map_or(&self.no_roads, |key| &self.roads[&key]);
            let bind_group = self.tile_group(tile.slot, table, &tile.surface_view);
            let tile = self.tiles.get_mut(&draw.key).expect("found above");
            tile.bind_group = bind_group;
            tile.roads = wanted;
        }
    }

    /// Puts a level of an airport's pavement on the GPU under the key of
    /// the landmark's level it is drawn with; it goes with it
    /// (`drop_landmark`).
    pub fn upload_pavement(&mut self, key: u64, mesh: &crate::pavement::Mesh) {
        self.note(format!("pavement {key:x}"));
        self.drop_pavement(key);
        let field = mesh.field.as_ref().map(|field| self.upload_field(field));
        let slots: Vec<u32> = mesh.chunks.iter().map(|_| self.slots.take(&self.device)).collect();
        let chunks = mesh
            .chunks
            .iter()
            .zip(slots)
            .map(|(chunk, slot)| {
                let buffer = |label, contents: &[u8], usage| self.queue.buffer(&self.device, label, contents, usage);
                PavedChunk {
                    origin: chunk.origin,
                    vertices: buffer("pavement", &chunk.vertices, wgpu::BufferUsages::VERTEX),
                    indices: buffer("pavement", bytemuck::cast_slice(&chunk.indices), wgpu::BufferUsages::INDEX),
                    all: chunk.all.clone(),
                    body: chunk.body.clone(),
                    skirts: chunk.skirts.clone(),
                    squares: chunk.squares.clone(),
                    parts: chunk.parts.clone(),
                    grid_per_metre: chunk.grid_per_metre,
                    bind_group: Self::group_of(&self.device, &self.layouts.tile_group, self.slots.binding(slot), (&self.no_roads, &self.road_far_sampler), &self.road_styles, (&self.wave_tiles_view, &self.wave_sampler), (&self.no_surface_view, &self.surface_sampler)),
                    slot,
                    roads: None,
                    field: None,
                }
            })
            .collect();
        self.pavement.insert(key, PavedLevel { below: mesh.below, chunks, field });
    }

    fn drop_pavement(&mut self, key: u64) {
        if let Some(level) = self.pavement.remove(&key) {
            level.chunks.iter().for_each(|chunk| self.slots.give(chunk.slot));
            if level.field.is_some() {
                self.unbind_pavement(|chunk| chunk.field == Some(key));
            }
            level.destroy(&self.queue);
        }
    }

    /// An airport's far field as a texture with its levels, read through
    /// the tiles' surfaces' sampler: filtered, its levels too, and
    /// anisotropic as the tuning says (`Tuning::anisotropy`).
    fn upload_field(&self, field: &crate::pavement::Field) -> PavedField {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pavement far field"),
            size: wgpu::Extent3d { width: field.width, height: field.height, depth_or_array_layers: 1 },
            mip_level_count: field.levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let (mut w, mut h) = (field.width, field.height);
        for (level, texels) in field.levels.iter().enumerate() {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(texels),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            w = w.div_ceil(2).max(1);
            h = h.div_ceil(2).max(1);
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        PavedField {
            texture,
            view,
            origin: field.origin,
            east: field.east,
            north: field.north,
            grid: [field.west, field.south, field.texel, field.width as f32, field.height as f32],
        }
    }

    /// A bind group of the terrain's layout: a uniform, a table of
    /// roads, the roads' styles and the waves' tiles.
    fn group_of(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, uniform: wgpu::BindingResource, roads: (&RoadTable, &wgpu::Sampler), styles: &wgpu::Buffer, waves: (&wgpu::TextureView, &wgpu::Sampler), surface: (&wgpu::TextureView, &wgpu::Sampler)) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pavement"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform },
                wgpu::BindGroupEntry { binding: 1, resource: roads.0.buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 9, resource: roads.0.buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: styles.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(waves.0) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(waves.1) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(surface.0) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(surface.1) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&roads.0.far_view) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::Sampler(roads.1) },
            ],
        })
    }

    /// Gives each chunk of pavement about to be drawn the table of roads
    /// and the far field its draw names.
    fn bind_pavement(&mut self, draws: &[crate::pavement::Draw]) {
        for draw in draws {
            let roads = draw.roads.map(|roads| roads.key).filter(|key| self.roads.contains_key(key));
            let view = draw.field.and_then(|key| Some((key, self.pavement.get(&key)?.field.as_ref()?.view.clone())));
            let field = view.as_ref().map(|(key, _)| *key);
            let Some(chunk) = self.pavement.get_mut(&draw.key).and_then(|level| level.chunks.get_mut(draw.chunk)) else { continue };
            if chunk.roads == roads && chunk.field == field {
                continue;
            }
            let table = roads.map_or(&self.no_roads, |key| &self.roads[&key]);
            let surface = view.as_ref().map_or(&self.no_surface_view, |(_, view)| view);
            chunk.bind_group = Self::group_of(&self.device, &self.layouts.tile_group, self.slots.binding(chunk.slot), (table, &self.road_far_sampler), &self.road_styles, (&self.wave_tiles_view, &self.wave_sampler), (surface, &self.surface_sampler));
            chunk.roads = roads;
            chunk.field = field;
        }
    }

    /// Puts a landmark's mesh on the GPU under `key`.
    pub fn upload_landmark(&mut self, key: u64, landmark: PreparedLandmark) {
        self.note(format!("landmark {key:x}"));
        self.drop_landmark(key);
        let PreparedLandmark { turbine, bodies, casting, ready, lines, placements, prototype, runs, halved, near_crown, batched, caster_groups, bounds, merged_groups, .. } = landmark;
        Self::upload_parts(&self.device, &self.queue, &self.layouts.bridges_group, &mut self.landmark_arena, key, &ready);
        // The landmark's one part's slot (`upload_parts`), for its shadows.
        let slot = self.landmark_arena.held.get(&key).map_or(0, |held| held.parts.0);
        let buffer = |label, contents: &[u8], usage| {
            self.queue.buffer(&self.device, label, contents, usage)
        };
        let uniform = buffer(
            "landmark",
            bytemuck::bytes_of(&crate::landmark::uniform(&lines, None, 0.0, ready.origin)),
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let placed = (!placements.is_empty()).then(|| {
            let records: Vec<_> = placements.iter().map(|p| crate::landmark::Placement { ordinal: slot, ..*p }).collect();
            let wide = widened_shade(halved);
            let mut table = vec![crate::landmark::Placement::zeroed(); INSTANCE_PREFIX];
            let widened = |p: &crate::landmark::Placement, wide: f32| crate::landmark::Placement { scale: [p.scale[0] * wide, p.scale[1] * wide, p.scale[2]], ..*p };
            table.extend(records.iter().map(|p| widened(p, wide)));
            let mut sparse = Vec::new();
            let closed = near_crown >= crate::thin::CLOSED_CROWN;
            let sparser = if closed { CLOSED_SPARSE } else { SPARSE }.saturating_sub(halved);
            if near_crown > 0.0 && sparser > 0 {
                let wide = if closed { SPARSE_WIDE } else { wide };
                for run in &runs {
                    sparse.push((table.len() - INSTANCE_PREFIX) as u32);
                    let mut trees = records[run.range.start as usize..run.range.end as usize].to_vec();
                    let size = |p: &crate::landmark::Placement| p.scale[0] * p.scale[2];
                    trees.sort_by(|a, b| size(b).total_cmp(&size(a)));
                    table.extend(trees[..trees.len().div_ceil(1 << sparser)].iter().map(|p| widened(p, wide)));
                }
                sparse.push((table.len() - INSTANCE_PREFIX) as u32);
            }
            Placed {
                records,
                buffer: buffer("placed landmark", bytemuck::cast_slice(&table), wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC),
                count: placements.len() as u32,
                sparse,
                prototypes: prototype.map_or_else(|| self.trees.clone(), |prototype| vec![Prototype { key, ..prototype }.into()]),
                runs,
                halved,
                near_crown,
            }
        });
        let landmark = Landmark {
            turbine,
            bodies,
            casting,
            placed,
            origin: ready.origin,
            bind_group: self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("landmark"),
                layout: &self.layouts.landmark_group,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.billboard_art) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.billboard_sampler) },
                ],
            }),
            uniform,
            lines,
            batched,
            bounds,
            caster_groups,
            merged_groups,
        };
        self.landmarks.insert(key, landmark);
    }

    /// Whether the shapes of the trees are on the GPU (`upload_trees`).
    pub fn has_trees(&self) -> bool {
        !self.trees.is_empty()
    }

    /// Puts the shapes of each kind of tree on the GPU, in the order that
    /// `landmark::Trees::stands` numbers them: before any tile of trees.
    pub fn upload_trees(&mut self, kinds: &[crate::landmark::TreeKind]) {
        let (mut vertices, mut indices) = (Vec::new(), Vec::new());
        let mut add = |shape: &[crate::landmark::Vertex], triangles: &[u32]| {
            let (first, from) = (vertices.len() as u32, indices.len() as u32);
            vertices.extend_from_slice(shape);
            indices.extend(triangles.iter().map(|i| i + first));
            from..indices.len() as u32
        };
        let trees = kinds.iter().enumerate().map(|(n, kind)| {
            let trunk = |shape: &crate::landmark::TreeShape| shape.indices.iter().position(|&i| shape.vertices[i as usize].material & 255 == TRUNK).unwrap_or(shape.indices.len());
            let shapes: Vec<Shape> = kind
                .shapes
                .iter()
                .map(|shape| {
                    let indices = add(&shape.vertices, &shape.indices);
                    Shape { trunk: indices.start + trunk(shape) as u32, indices, error: shape.error }
                })
                .collect();
            let finest = &kind.shapes[0];
            let near = crate::foliage::near(&finest.vertices, &finest.indices[..trunk(finest)], kind.leaves).map(|(near, triangles)| add(&near, &triangles));
            Prototype { key: TREES, like: TREES - n as u64, shapes, near, crown: true, plants: true }.into()
        });
        self.trees = trees.collect();
        let ready = crate::bridges::Prepared::new(crate::bridges::Mesh { origin: glam::DVec3::Z, vertices, indices, parts: vec![placed_part()], tallest: 0.0, buildings: false, cells: Vec::new(), tall: Vec::new() });
        Self::upload_parts(&self.device, &self.queue, &self.layouts.bridges_group, &mut self.landmark_arena, TREES, &ready);
    }

    /// Puts a tile of bridges on the GPU under `key`: into the arenas,
    /// each deck given a slot (`bridges`).
    /// With no room it is refused (`refuses_bridges`), and may be asked
    /// for again in each frame.
    pub fn upload_bridges(&mut self, key: u64, tile: &crate::bridges::Prepared) {
        if !self.bridges.refused.contains(&key) {
            self.note(format!("bridges {key:x}"));
        }
        self.drop_bridges(key);
        Self::upload_parts(&self.device, &self.queue, &self.layouts.bridges_group, &mut self.bridges, key, tile);
    }

    fn upload_parts(device: &wgpu::Device, queue: &Queue, layout: &wgpu::BindGroupLayout,
        b: &mut crate::bridges::Bridges, key: u64, tile: &crate::bridges::Prepared) {
        use crate::bridges::{INDICES, LINES, PARTS, SLOT_BYTES, TILES, VERTICES};
        let crate::bridges::Prepared { vertices, indices, parts, .. } = tile;
        let line_count: u32 = parts.iter().map(|p| p.lines.len().min(crate::landmark::MAX_LINES) as u32).sum();
        let counts = [vertices.len() as u32, indices.len() as u32, parts.len() as u32, line_count, 1];
        let before: Vec<u32> = b.ranges.iter().map(|r| r.capacity).collect();
        let Some(starts) = crate::bridges::take_all(&mut b.ranges, counts) else {
            // The arenas are as large as the device allows: the tile is
            // not drawn rather than the page failing.
            b.refused.insert(key);
            return;
        };
        if (0..5).any(|n| b.ranges[n].capacity != before[n]) {
            Self::grow_arena(device, queue, layout, b, &before);
        }
        let vertices: Vec<crate::landmark::Vertex> = vertices
            .iter()
            .map(|v| crate::landmark::Vertex { material: (v.material & 255) | ((v.material >> 8) + starts[PARTS]) << 8, ..*v })
            .collect();
        let indices: Vec<u32> = indices.iter().map(|i| i + starts[VERTICES]).collect();
        let mut lines = Vec::new();
        let parts: Vec<crate::bridges::PartUniform> = parts
            .iter()
            .map(|part| {
                let first = starts[LINES] + lines.len() as u32;
                lines.extend(part.lines.iter().take(crate::landmark::MAX_LINES).map(crate::bridges::line_uniform));
                crate::bridges::PartUniform {
                    // A building has no lines: its words are its look.
                    lines: match part.building.words() {
                        [0, 0, 0] => [first, part.lines.len().min(crate::landmark::MAX_LINES) as u32, starts[TILES], 0],
                        [x, y, w] => [x, y, starts[TILES] | part.building.block_word(), w],
                    },
                    fade: [part.fade[0], part.fade[1], part.building.look, part.building.window],
                }
            })
            .collect();
        let write = |buffer: &wgpu::Buffer, which: usize, bytes: &[u8]| {
            if !bytes.is_empty() {
                queue.write_buffer(buffer, starts[which] as u64 * SLOT_BYTES[which], bytes);
            }
        };
        write(&b.vertices, VERTICES, bytemuck::cast_slice(&vertices));
        write(&b.indices, INDICES, bytemuck::cast_slice(&indices));
        write(&b.parts, PARTS, bytemuck::cast_slice(&parts));
        write(&b.lines, LINES, bytemuck::cast_slice(&lines));
        b.held.insert(
            key,
            crate::bridges::Held {
                made: crate::bridges::made(),
                origin: tile.origin,
                vertices: (starts[VERTICES], counts[VERTICES]),
                indices: (starts[INDICES], counts[INDICES]),
                parts: (starts[PARTS], counts[PARTS]),
                lines: (starts[LINES], counts[LINES]),
                tile: starts[TILES],
                eased: Default::default(),
                centre: tile.centre,
                radius: tile.radius,
                around: tile.around,
                tallest: tile.tallest,
                buildings: tile.buildings,
                cells: tile.cells.clone(),
                far: tile.far.clone(),
                tall: tile.tall.clone(),
            },
        );
    }

    /// Whether the bridges' and buildings' arenas have `ROOM_TO_KEEP` for
    /// tiles that are out of sight: only in the native program, which makes
    /// room for a city at its start.
    pub fn keeps_bridges(&self) -> bool {
        use crate::bridges::{INDICES, PARTS, VERTICES};
        !cfg!(target_arch = "wasm32") && [VERTICES, INDICES, PARTS].iter().all(|&n| self.bridges.ranges[n].spare() > ROOM_TO_KEEP)
    }

    /// Whether a tile of bridges or buildings that is wanted found no room.
    pub fn refuses_bridges(&self) -> bool {
        !self.bridges.refused.is_empty()
    }

    pub fn drop_bridges(&mut self, key: u64) {
        Self::drop_parts(&mut self.bridges, key);
    }

    fn drop_parts(b: &mut crate::bridges::Bridges, key: u64) {
        use crate::bridges::{INDICES, LINES, PARTS, TILES, VERTICES};
        b.refused.remove(&key);
        if let Some(held) = b.held.remove(&key) {
            b.ranges[VERTICES].give(held.vertices.0, held.vertices.1);
            b.ranges[INDICES].give(held.indices.0, held.indices.1);
            b.ranges[PARTS].give(held.parts.0, held.parts.1);
            b.ranges[LINES].give(held.lines.0, held.lines.1);
            b.ranges[TILES].give(held.tile, 1);
            // What is drawn names what has gone: made again.
            if b.drawn.keys.contains(&key) {
                b.drawn.clear();
            }
            b.casting.retain(|k| *k != key);
            if b.split.tiles.iter().any(|(k, _)| *k == key) {
                b.split.clear();
            }
        }
    }

    /// How the last frame drew the trees and low plants of the tiles in
    /// sight, each by itself and from where the camera truly was: for a
    /// test that none is missing (app/tests/headless_trees.rs).
    pub fn trees_seen(&self) -> crate::landmark::TreesSeen {
        let mut seen = crate::landmark::TreesSeen::default();
        let plants = &self.placed[VEGETATION];
        let Some((camera, turn, tan_y)) = plants.seen else { return seen };
        let (tan_x, pixel) = (tan_y * self.picture.0 as f32 / self.picture.1 as f32, 2.0 * tan_y / self.picture.1 as f32);
        for (key, landmark) in &self.landmarks {
            let Some(placed) = &landmark.placed else { continue };
            seen.held += u64::from(placed.count);
            if !plants.keys.contains(key) || !placed.prototypes[0].plants {
                continue;
            }
            // The shape each is drawn in, if any.
            let mut drawn = vec![None; placed.count as usize];
            let mut at = 0;
            for run in &plants.runs {
                let draw = plants.placed.iter().find(|draw| (draw.at..draw.at + draw.instances).contains(&at)).unwrap();
                at += run.drawn.map_or(run.range.end - run.range.start, u32::count_ones);
                if run.key == *key {
                    let shape = draw.shape;
                    (run.range.clone()).enumerate().filter(|(i, _)| run.drawn.is_none_or(|drawn| drawn >> i & 1 == 1)).for_each(|(_, n)| drawn[n as usize] = Some(shape));
                }
            }
            seen.drawn += drawn.iter().flatten().count() as u64;
            let offset = (landmark.origin - camera).as_vec3();
            for (record, shape, run) in placed.runs.iter().flat_map(|run| run.range.clone().map(move |n| (n as usize, run))).map(|(n, run)| (&placed.records[n], drawn[n], run)) {
                let prototype = &placed.prototypes[run.prototype];
                let foot = offset + Vec3::from(record.translation);
                let up = glam::Quat::from_array(record.rotation) * Vec3::Z * record.scale[2];
                let inside = [0.0, 0.5, 1.0].iter().any(|share| {
                    let p = turn.conjugate() * (foot + up * *share);
                    p.z < 0.0 && p.x.abs() <= -p.z * tan_x && p.y.abs() <= -p.z * tan_y
                });
                let pixels = record.scale[0] / (foot.length() * pixel);
                if !inside || (prototype.crown && 2.0 * pixels < placed.near_crown) {
                    continue;
                }
                seen.in_sight += 1;
                match shape {
                    None => seen.missing += 1,
                    Some(shape) => seen.error = seen.error.max(prototype.shapes[shape].error * pixels * self.landmarks_detail),
                }
            }
        }
        seen
    }

    /// The cascades of the landmarks' shadow maps in the next frame, for a
    /// camera at `camera`, ECEF, with the sun towards `sun`.
    pub fn cascades(&self, camera: glam::DVec3, sun: Vec3) -> [shadow::Cascade; shadow::CASCADES] {
        shadow::cascades_after(self.cascades.as_ref(), camera, sun, self.tuning.cascade_size)
    }

    /// What the last frame drew into the shadow maps, and what it drew
    /// in sight: for a test that no shadow in the picture is missing
    /// (app/tests/headless_shadow_pop.rs).
    pub fn shadow_casting(&self) -> Option<shadow::Casting> {
        let (seen, cascades) = (self.casting_seen.as_ref()?, self.cascades?.cascades);
        let b = &self.bridges;
        let drawn: ids::KeySet<u64> = b.drawn.keys.iter().copied().chain(b.split.tiles.iter().map(|tile| tile.0)).collect();
        // Each cell of each tile with something in it, and whether the
        // part of it each cascade takes (`prepare_bridge_casters`) was
        // drawn there.
        // The ranges have no index twice, and a cell can lie in two of them.
        let covered = |layer: usize, range: std::ops::Range<u32>| {
            b.casters[layer].ranges.iter().map(|r| r.end.min(range.end).saturating_sub(r.start.max(range.start))).sum::<u32>() == range.len() as u32
        };
        let mut tiles = Vec::new();
        for key in &b.casting {
            let held = &b.held[key];
            let (tile, end) = (held.indices.0, held.indices.0 + held.indices.1);
            if end == tile {
                continue;
            }
            let offset = (held.origin - seen.camera).as_vec3();
            let whole = held.cells.len() < 2;
            let highest = |cell: &crate::bridges::Cell| cell.whole.from_camera(offset, cell.up, seen.up).high;
            let cells: Vec<(Vec3, f32, f32, std::ops::Range<u32>, &[crate::bridges::Band], f32)> = if whole {
                vec![(held.centre, held.radius, held.cells.iter().map(highest).fold(f32::NEG_INFINITY, f32::max), tile..end, &[], f32::INFINITY)]
            } else {
                held.cells.iter().filter(|c| c.count > 0).map(|c| (c.centre, c.radius, highest(c), tile + c.offset..tile + c.offset + c.count, &c.bands[..], c.thickest)).collect()
            };
            for (centre, radius, high, range, bands, thickest) in cells {
                let cascades = std::array::from_fn(|layer| {
                    let half_texel = (cascades[layer].texel * crate::bridges::CUT_TEXELS[layer]) as f32;
                    let count = bands.iter().find(|band| band.thinnest <= half_texel).map_or(range.len() as u32, |band| band.indices);
                    covered(layer, range.start..range.start + count)
                });
                tiles.push(shadow::Caster {
                    key: *key,
                    centre: offset + centre,
                    radius,
                    high,
                    tallest: held.tallest,
                    widest: f32::INFINITY,
                    thickest,
                    buildings: held.buildings,
                    drawn: drawn.contains(key),
                    cascades,
                });
            }
        }
        // Each group of each landmark drawn in sight; a cascade may draw
        // the landmark at a coarser level (`View::cascaded`), whose key
        // is the same above its level's eight bits.
        let mut landmarks = Vec::new();
        for key in &seen.landmarks {
            let Some(landmark) = self.landmarks.get(key) else { continue };
            let offset = (landmark.origin - seen.camera).as_vec3();
            let vertical = landmark.origin.normalize().as_vec3();
            let same = |k: &u64| k >> 8 == key >> 8;
            for (i, group) in landmark.caster_groups.iter().enumerate() {
                let start = landmark.placed.as_ref().map_or(0, |placed| placed.runs[i].range.start);
                let cascades = std::array::from_fn(|layer| {
                    self.caster_batches[layer].iter().any(|batch| {
                        // A run of another level holds other groups.
                        batch.keys.iter().any(same) || batch.runs.iter().any(|(k, range)| same(k) && (k != key || landmark.turbine || range.contains(&start)))
                    })
                });
                landmarks.push(shadow::Caster {
                    key: *key,
                    centre: offset + group.centre,
                    radius: group.radius,
                    high: shadow::top(offset, group.centre, group.radius, group.high, vertical, seen.up),
                    // How far its shadow is followed: as tall as its sphere.
                    // A run of trees is far wider than it is high.
                    tallest: if landmark.placed.as_ref().is_some_and(|placed| placed.near_crown > 0.0) { group.high - group.low } else { 2.0 * group.radius },
                    widest: group.widest,
                    thickest: f32::INFINITY,
                    buildings: false,
                    drawn: true,
                    cascades,
                });
            }
        }
        let triangles = std::array::from_fn(|layer| b.casters[layer].ranges.iter().map(|r| r.len() as u64).sum::<u64>() / 3);
        Some(shadow::Casting { cascades, up: seen.up, sun: seen.sun, elevation: seen.elevation, rotation: seen.rotation, tan_y: seen.tan_y, aspect: seen.aspect, tiles, landmarks, cast: seen.cast.clone(), triangles })
    }

    /// How much the buildings of each of these tiles have the colours of
    /// the blocks that they are merged in a level up: all of it where the
    /// page swaps the two, so that no colour changes there.
    pub fn ease_buildings(&mut self, tiles: impl IntoIterator<Item = (u64, crate::bridges::Eased)>) {
        for (key, eased) in tiles {
            if let Some(held) = self.bridges.held.get_mut(&key) {
                held.eased = eased;
            }
        }
    }

    pub fn has_bridges(&self, key: u64) -> bool {
        self.bridges.held.contains_key(&key)
    }

    /// The arenas made as large as their ranges now are, what they held
    /// copied into the new ones.
    fn grow_arena(device: &wgpu::Device, queue: &Queue, layout: &wgpu::BindGroupLayout, b: &mut crate::bridges::Bridges, before: &[u32]) {
        use crate::bridges::SLOT_BYTES;
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut old = Vec::new();
        let buffers = [&mut b.vertices, &mut b.indices, &mut b.parts, &mut b.lines, &mut b.tiles];
        for (n, buffer) in buffers.into_iter().enumerate() {
            let capacity = b.ranges[n].capacity;
            if capacity == before[n] {
                continue;
            }
            let grown = bridge_buffer(device, n, capacity);
            encoder.copy_buffer_to_buffer(buffer, 0, &grown, 0, before[n] as u64 * SLOT_BYTES[n]);
            old.push(std::mem::replace(buffer, grown));
        }
        queue.submit([encoder.finish()]);
        // The copies out of them are submitted.
        old.iter().for_each(|buffer| queue.destroy(buffer));
        b.bind_group = bridges_bind_group(device, layout, &b.parts, &b.lines, &b.tiles);
    }

    /// Where the tiles drawn are from the camera, and, if that set has
    /// changed, their indices copied together.
    fn prepare_bridges(&mut self, keys: &[u64], casters: &[u64], camera: glam::DVec3, pixel: f32) {
        let large = if self.tuning.large_pixels == 0 { LARGE_PIXELS } else { self.tuning.large_pixels as f32 };
        let hybrid = self.tuning.hybrid;
        let far = match (self.tuning.solid_buildings, self.tuning.far_thin) {
            (true, _) => Some(0.0),
            (false, thin) => (!thin).then_some(FAR_PIXEL),
        };
        let drawn_as = Self::opaque_buildings(&self.bridges.held, keys, camera, pixel, self.buildings_detail, hybrid.then_some(large), !self.tuning.houses_full, far.filter(|_| hybrid));
        let b = &mut self.bridges;
        let keys: Vec<u64> = keys.iter().copied().filter(|k| b.held.contains_key(k)).collect();
        let drawn: ids::KeySet<u64> = keys.iter().copied().collect();
        let extra: Vec<u64> = casters.iter().copied().filter(|k| b.held.contains_key(k) && !drawn.contains(k)).collect();
        let offsets: Vec<_> = keys.iter().chain(&extra).map(|key| &b.held[key]).map(|held| (held.tile, (held.origin - camera).as_vec3().extend(held.eased.word()).to_array())).collect();
        b.place(&self.queue, offsets);
        let decks = keys.iter().copied().filter(|key| !b.held[key].buildings).collect();
        Self::pack(&self.device, &self.queue, &mut self.copying, &b.held, &b.indices, &mut b.drawn, decks, camera, pixel);
        Self::split_buildings(&self.device, &mut self.copying, b, &keys, &drawn_as, camera);
        b.casting = b.drawn.keys.iter().chain(&b.split.order).copied().chain(extra).collect();
    }

    /// The buildings drawn this frame, as the scene draws them (`Split`).
    /// Of the tiles drawn before, only those with a cell now drawn another
    /// way are written again. With other tiles, with no room left, or with
    /// the camera `REORDERED` from where it was, all are, the nearest first
    /// in each section.
    fn split_buildings(device: &wgpu::Device, copying: &mut Option<wgpu::CommandEncoder>, b: &mut crate::bridges::Bridges, keys: &[u64], drawn_as: &ids::KeyMap<u64, Vec<crate::bridges::CellDrawn>>, camera: glam::DVec3) {
        use crate::bridges::{Place, SECTIONS, Written, parts};
        let mut tiles: Vec<(u64, Vec<crate::bridges::CellDrawn>)> = keys
            .iter()
            .filter(|k| b.held[*k].buildings)
            .map(|k| (*k, drawn_as.get(k).cloned().unwrap_or_else(|| vec![(0, 0); b.held[k].cells.len()])))
            .collect();
        tiles.sort_unstable_by_key(|&(key, _)| key);
        let split = &mut b.split;
        let same = tiles.len() == split.tiles.len() && tiles.iter().zip(&split.tiles).all(|(now, was)| now.0 == was.0);
        if same && (camera - split.ordered).length() < REORDERED {
            let fits = tiles.iter().zip(&split.tiles).zip(&mut split.places).filter(|((now, was), _)| now.1 != was.1).all(|((now, was), places)| {
                let held = &b.held[&now.0];
                (0..SECTIONS).all(|n| {
                    let runs = parts(n, held, &now.1);
                    runs == parts(n, held, &was.1) || rewrite(device, copying, &b.indices, &runs, &split.buffer, &mut split.sections[n], &mut places[n])
                })
            });
            if fits {
                split.tiles = tiles;
                return;
            }
        }
        let gap = |key: &u64| {
            let h = &b.held[key];
            ((h.origin + h.centre.as_dvec3() - camera).length() - h.radius as f64).max(0.0)
        };
        let mut nearest: Vec<_> = tiles.iter().enumerate().map(|(n, (key, _))| (gap(key), n)).collect();
        nearest.sort_by(|x, y| x.0.total_cmp(&y.0));
        split.places = vec![[Place::default(); SECTIONS]; tiles.len()];
        let mut sections: Vec<(u32, Vec<std::ops::Range<u32>>)> = Vec::with_capacity(SECTIONS);
        let mut at = 0;
        for n in 0..SECTIONS {
            let start = at;
            let mut runs: Vec<std::ops::Range<u32>> = Vec::new();
            for &(_, tile) in &nearest {
                let (key, drawn) = &tiles[tile];
                let own = parts(n, &b.held[key], drawn);
                let count = own.iter().map(|run| run.len() as u32).sum();
                split.places[tile][n] = Place { at, count, room: count };
                at += count;
                runs.extend(own);
            }
            split.sections[n] = Written { range: start..at, room: at + (at - start) / 8 + SPARE_INDICES, indices: at - start };
            sections.push((start, runs));
            at = split.sections[n].room;
        }
        let bytes = u64::from(at) * 4;
        // Not destroyed: this frame may have written to it (`rewrite`).
        if bytes > split.buffer.size() {
            split.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("buildings drawn"),
                size: (bytes * 5 / 4).next_multiple_of(65536),
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        for (start, runs) in &sections {
            copy_runs(device, copying, &b.indices, runs, &split.buffer, *start);
        }
        split.order = nearest.iter().map(|&(_, tile)| tiles[tile].0).collect();
        split.tiles = tiles;
        split.ordered = camera;
    }

    /// The tiles of buildings among `keys` that cover the whole of every
    /// pixel they are drawn over this frame: at their farthest from the
    /// camera, where a pixel is `pixel` radians, none of their parts is
    /// thinner than a pixel, which the vertex shader would widen and draw
    /// fainter (`widened`, parts.wgsl: a building's half plan and half
    /// height, `Held::thinnest`), and none has begun to fade, by the
    /// pixel's size on the ground as the shader takes it, for a line of
    /// sight as shallow as any to the tile can be (`landmark_fade`).
    fn opaque_buildings(held: &ids::KeyMap<u64, crate::bridges::Held>, keys: &[u64], camera: glam::DVec3, pixel: f32, detail: f32, large: Option<f32>, cheap: bool, far_pixel: Option<f32>) -> ids::KeyMap<u64, Vec<(u32, u32)>> {
        keys.iter()
            .filter_map(|&key| {
                let h = held.get(&key).filter(|h| h.buildings)?;
                let cells: Vec<(u32, u32)> = h
                    .cells
                    .iter()
                    .map(|cell| {
                        // The cell at its farthest from the camera.
                        let middle = h.origin + cell.centre.as_dvec3();
                        let far = (middle - camera).length() + cell.radius as f64;
                        let across = (far * pixel as f64) as f32;
                        // How steeply any of the cell is seen at least: the
                        // camera's height over its highest, over the
                        // farthest it is; as shallow as the shader lets it
                        // be (`landmark_fade`'s floor), where the camera
                        // is no higher than its top.
                        let up = middle.normalize();
                        let over = ((camera - h.origin).dot(up) - cell.whole.high as f64).max(0.0);
                        let level = ((over / far) as f32).max(0.01);
                        let on_ground = across / level.sqrt();
                        // The most of its triangles, the thickest
                        // buildings' first, that are drawn whole; and of
                        // those, the buildings at least `LARGE_PIXELS`
                        // across, in the hybrid scene (`Draw::BuildingsLarge`).
                        // A cell of houses alone where even at its nearest a
                        // house (`crate::HOUSE`) is `crate::HOUSE_CHEAP`
                        // pixels or fewer: drawn cheaply, whole.
                        let near = ((middle - camera).length() - cell.radius as f64).max(1.0);
                        if far_pixel.is_some_and(|from| (near * pixel as f64) as f32 >= from * detail) {
                            return (FAR_CELL, FAR_CELL);
                        }
                        if cheap && cell.thickest <= crate::HOUSE_THICKNESS && crate::HOUSE <= crate::HOUSE_CHEAP * (near * pixel as f64) as f32 {
                            return (CHEAP_CELL, CHEAP_CELL);
                        }
                        // Low buildings fade from 3.2 m/screen-pixel at
                        // the buildings' pixels, `detail` times the
                        // picture's (landmark.wgsl). They must use the
                        // coverage pass then: the opaque pass ignores
                        // its mask.
                        // A half thickness of at least (19.2 + SINK)/2
                        // guarantees the building is above the fade's
                        // height range, including its buried 4 m skirt.
                        let shown = |band: &&crate::bridges::Band| on_ground <= band.fade_start
                            && (across <= 3.2 * detail || band.thinnest >= (19.2 + 4.0) / 2.0);
                        let prefix = cell.bands.iter().filter(shown).filter(|band| across <= 2.0 * band.thinnest).map(|band| band.indices).max().unwrap_or(0);
                        let wide = match large {
                            Some(large) => cell.bands.iter().filter(shown).filter(|band| large * across <= 2.0 * band.thinnest).map(|band| band.indices).max().unwrap_or(0).min(prefix),
                            None => 0,
                        };
                        (wide, prefix)
                    })
                    .collect();
                cells.iter().any(|c| c.1 > 0 || c.0 == FAR_CELL).then_some((key, cells))
            })
            .collect()
    }

    /// Copies the indices of the tiles of decks `keys` together into `run`,
    /// the farthest first, if the set or what is seen of it has changed: of
    /// each cell the triangles with any cover from the camera's place on the
    /// grid, where a pixel is `pixel` rad (`bridges::Cell::seen`). Ordered
    /// when the set changes, not as the camera moves.
    #[allow(clippy::too_many_arguments)]
    fn pack(device: &wgpu::Device, queue: &Queue, copying: &mut Option<wgpu::CommandEncoder>, held: &ids::KeyMap<u64, crate::bridges::Held>, indices: &wgpu::Buffer, run: &mut crate::bridges::Run, mut keys: Vec<u64>, camera: glam::DVec3, pixel: f32) {
        let mut set = keys.clone();
        set.sort_unstable();
        let mut was = run.keys.clone();
        was.sort_unstable();
        let chosen = (crate::cull::on_grid(camera), pixel);
        if set == was && run.chosen == chosen {
            return;
        }
        if set == was {
            keys.clone_from(&run.keys);
        } else {
            let gap = |key: &u64| ((held[key].origin - camera).length() - held[key].radius as f64).max(0.0);
            keys.sort_by(|a, b| gap(b).total_cmp(&gap(a)).then(a.cmp(b)));
        }
        let mut ranges: Vec<std::ops::Range<u32>> = Vec::new();
        for held in keys.iter().map(|key| &held[key]) {
            let offset = (held.origin - chosen.0).as_vec3();
            let first = ranges.len();
            for (n, cell) in held.cells.iter().enumerate() {
                let seen = held.far.get(n).map_or(cell.offset..cell.offset + cell.count, |far| cell.seen(far, offset, crate::cull::STEP_OFF, pixel));
                let range = held.indices.0 + seen.start..held.indices.0 + seen.end;
                match ranges[first..].last_mut() {
                    _ if range.is_empty() => {}
                    Some(last) if range.start == last.end => last.end = range.end,
                    _ => ranges.push(range),
                }
            }
        }
        (run.keys, run.chosen) = (keys, chosen);
        if ranges == run.ranges {
            return;
        }
        run.count = ranges.iter().map(|run| run.len() as u32).sum();
        let bytes = u64::from(run.count) * 4;
        if bytes > run.buffer.size() {
            queue.destroy(&run.buffer);
            run.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bridges drawn"),
                // A quarter more than now, in 64 kB: room to grow without
                // holding twice what is drawn.
                size: (bytes * 5 / 4).next_multiple_of(65536),
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        copy_runs(device, copying, indices, &ranges, &run.buffer, 0);
        run.ranges = ranges;
    }

    pub fn drop_landmark(&mut self, key: u64) {
        if let Some(placed) = self.landmarks.remove(&key).and_then(|l| l.placed) {
            self.queue.destroy(&placed.buffer);
        }
        self.drop_pavement(key);
        Self::drop_parts(&mut self.landmark_arena, key);
        for batch in self.placed.iter_mut().filter(|batch| batch.keys.contains(&key)) {
            batch.keys.clear();
            batch.runs.clear();
            batch.chosen = None;
            batch.placed.clear();
        }
        for batch in self.caster_batches.iter_mut().flatten().filter(|batch| batch.keys.contains(&key)) {
            batch.keys.clear();
            batch.count = 0;
            batch.whole = 0;
        }
        // Its instances copied into a cascade's: copied again, from what
        // is held then.
        for batch in self.caster_batches.iter_mut().flatten().filter(|batch| batch.runs.iter().any(|(k, _)| *k == key)) {
            batch.runs.clear();
            batch.placed.clear();
        }
    }

    pub fn drop_tile(&mut self, key: u64) {
        if let Some(tile) = self.tiles.remove(&key) {
            self.slots.give(tile.slot);
            tile.destroy(&self.queue);
        }
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    /// `Stats::drawn_bytes` for a view.
    fn drawn_bytes(&self, view: &View, tile_vertex_bytes: u64) -> u64 {
        use ids::KeySet;
        let tiles: KeySet<u64> = view.terrain.iter().map(|draw| draw.key).filter(|key| self.tiles.contains_key(key)).collect();
        let tables: KeySet<u64> = view.terrain.iter().filter_map(|draw| draw.roads.map(|roads| roads.key)).chain(view.pavement.iter().filter_map(|draw| draw.roads.map(|roads| roads.key))).collect();
        let landmarks: KeySet<u64> = view.landmarks.iter().chain(&view.casters).copied().collect();
        let paved: KeySet<(u64, usize)> = view.pavement.iter().map(|draw| (draw.key, draw.chunk)).collect();
        let paved_bytes: u64 = paved
            .iter()
            .filter_map(|(key, n)| self.pavement.get(key).and_then(|level| level.chunks.get(*n)))
            .map(|chunk| chunk.vertices.size() + chunk.indices.size())
            .sum();
        let slot_bytes = crate::bridges::SLOT_BYTES;
        let bridges: KeySet<u64> = view.bridges.iter().copied().collect();
        // Tiles held only for their shadows, and the indices copied together
        // for each cascade.
        let casting_bytes = view
            .bridge_casters
            .iter()
            .filter(|key| !bridges.contains(key))
            .filter_map(|key| self.bridges.held.get(key))
            .map(|held| {
                held.vertices.1 as u64 * slot_bytes[crate::bridges::VERTICES]
                    + held.indices.1 as u64 * slot_bytes[crate::bridges::INDICES]
                    + held.parts.1 as u64 * slot_bytes[crate::bridges::PARTS]
                    + held.lines.1 as u64 * slot_bytes[crate::bridges::LINES]
            })
            .sum::<u64>()
            + self.bridges.casters.iter().filter(|casters| casters.ranges.len() > 1).flat_map(|casters| &casters.ranges).map(|range| range.len() as u64 * 4).sum::<u64>();
        let slot = crate::bridges::SLOT_BYTES;
        // The clouds' noise, every level of it, when the clouds are
        // marched; and the lights drawn as points, as many as there are.
        let noise = |size: u64| (0..mip_levels(size as u32) as u64).map(|level| (size >> level).pow(3) * texel_bytes(CLOUD_NOISE_FORMAT)).sum::<u64>();
        let clouds = if view.clouds.is_some() { noise(CLOUD_LOW as u64) + noise(CLOUD_HIGH as u64) } else { 0 };
        held_bytes(&self.targets.held)
            + casting_bytes
            + held_bytes(&self.tables.held)
            + clouds
            // The waves' tiles, and the land's colour after them.
            + (WAVE_TILE_SIDE * WAVE_TILE_SIDE * (WAVE_TILE_LAYERS + LAND_LAYERS)) as u64 * texel_bytes(WAVE_TILES_FORMAT)
            + (view.lamps.len() * size_of::<LampVertex>()) as u64
            + self.aircraft.vertex_bytes
            + self.aircraft.index_bytes
            + self.stars.size()
            + self.tile_index_bytes
            + tiles.len() as u64 * tile_vertex_bytes
            + tables.iter().filter_map(|key| self.roads.get(key)).map(RoadTable::bytes).sum::<u64>()
            + landmarks.iter().filter_map(|key| self.landmarks.get(key)?.placed.as_ref()).map(|p| p.buffer.size()).sum::<u64>()
            + paved_bytes
            + landmarks.iter().filter_map(|key| self.landmark_arena.held.get(key)).map(|l| l.vertices.1 as u64 * slot[crate::bridges::VERTICES] + l.indices.1 as u64 * 4).sum::<u64>()
            + bridges
                .iter()
                .filter_map(|key| self.bridges.held.get(key))
                .map(|held| {
                    // Its vertices, its indices twice (as held, and as
                    // drawn in the order of the frame), parts and lines.
                    held.vertices.1 as u64 * slot[crate::bridges::VERTICES]
                        + 2 * held.indices.1 as u64 * slot[crate::bridges::INDICES]
                        + held.parts.1 as u64 * slot[crate::bridges::PARTS]
                        + held.lines.1 as u64 * slot[crate::bridges::LINES]
                })
                .sum::<u64>()
    }

    /// Draws a frame and reports the work it took. Nothing is drawn, and
    /// no passes are reported, when the surface is not ready.
    /// Which light's shaders draw `view`: the day's where the sun is at
    /// least `DAY_ELEVATION` up beyond the arc from the camera to its
    /// horizon, so that it is that high wherever the ground in view is,
    /// and the clouds leave the ground at least `WINDOWS_FIRST` of the
    /// sky's light; the night's where no point in view has the sun
    /// (`sunless`), and the dark's deep in the night (`dark_now`).
    pub fn light(&self, view: &View) -> Daylight {
        if self.tuning.no_day {
            return Daylight::Dusk;
        }
        let elevation = sun_elevation(view);
        let horizon = (view.ground.radius / (view.ground.radius + view.ground.altitude.max(0.0))).acos();
        let share = view.clouds.as_ref().map_or(1.0, crate::clouds::sky_share);
        if elevation >= DAY_ELEVATION + horizon && share * sky::day::least_sky_light(elevation - horizon) >= WINDOWS_FIRST {
            Daylight::Day
        } else if self.dark_now(view) {
            Daylight::Dark
        } else if sunless(elevation, view.ground.altitude, view.ground.radius) {
            Daylight::Night
        } else {
            Daylight::Dusk
        }
    }

    /// Whether `view` is drawn in the dark (`Daylight::Dark`): by the sun,
    /// and by how the frame before was, where this one goes on from it
    /// (`crate::dark`).
    fn dark_now(&self, view: &View) -> bool {
        let now = crate::dark::Seen { utc: view.utc, camera: view.camera_pos };
        let was = self.dark_seen.filter(|(seen, _)| seen.continues(&now)).map(|(_, dark)| dark);
        self.tuning.hybrid && !self.tuning.no_dark && crate::dark::dark(was, sun_elevation(view), view.ground.altitude, view.ground.radius)
    }

    /// Whether the day's shaders draw `view` (`light`).
    pub fn day(&self, view: &View) -> bool {
        self.light(view) == Daylight::Day
    }

    /// How many pipelines have been made since the start, other than
    /// for new shaders or tuning (`set_shaders`).
    pub fn pipelines_made(&self) -> u32 {
        self.made_since
    }

    /// Whether it draws in the dark (`Daylight::Dark`).
    fn dark(&self) -> bool {
        self.tuning.light == Daylight::Dark
    }

    /// The light whose shaders the last frame was drawn with.
    pub fn daylight(&self) -> Daylight {
        self.tuning.light
    }

    /// Draws with `light`'s variants, making them the first time, and
    /// keeping the others.
    fn set_light(&mut self, light: Daylight) {
        self.light_waiting = false;
        let old = self.tuning.light;
        if light == old {
            return;
        }
        self.poll_spare();
        let differs = |draw: &Draw| light.variant(*draw) != old.variant(*draw);
        let changed: Vec<Draw> = drawn_varied().filter(differs).collect();
        let missing: Vec<(Draw, Daylight)> = changed.iter().map(|&draw| (draw, light.variant(draw))).filter(|key| !self.spare.contains_key(key)).collect();
        if !missing.is_empty() {
            // In a browser they are made aside, and the scene drawn as
            // it is until they are: no frame waits for them.
            if cfg!(target_arch = "wasm32") && self.spare_refused.is_none() {
                self.make_aside(missing);
                self.light_waiting = true;
                return;
            }
            self.made_since += missing.len() as u32;
            // On a failure the variants drawn now stay.
            let shaders = self.shaders.clone();
            let Ok(made) = self.variants_now(&shaders, missing) else { return };
            self.spare.extend(made);
        }
        for draw in changed {
            let Some(entry) = self.spare.remove(&(draw, light.variant(draw))) else { continue };
            if let Some(was) = self.pipelines.pipelines.insert(draw, entry) {
                self.spare.insert((draw, old.variant(draw)), was);
            }
        }
        // Those that waited for a fight, one of which may still be on its way
        // (`prepare_fight`): it is not drawn until it comes.
        for draw in OF_COMBAT.into_iter().filter(|&draw| waits(draw)).filter(differs) {
            if let Some(was) = self.pipelines.pipelines.remove(&draw) {
                self.spare.insert((draw, old.variant(draw)), was);
            }
            if let Some(entry) = self.spare.remove(&(draw, light.variant(draw))) {
                self.pipelines.pipelines.insert(draw, entry);
            }
        }
        self.tuning.light = light;
        if (light == Daylight::Dark) != (old == Daylight::Dark) {
            // The count's pipelines are of the passes drawn before.
            self.counting.pipelines = None;
        }
    }

    /// The variants `wanted`, made there and then.
    fn variants_now(&self, shaders: &Shaders, wanted: impl IntoIterator<Item = (Draw, Daylight)>) -> Result<HashMap<(Draw, Daylight), MadePipeline>, String> {
        let mut made = HashMap::new();
        for (draw, light) in wanted {
            let of = pipelines(&self.device, &self.layouts, self.config.format, shaders, &[draw], false, self.paint_cover, Tuning { light, ..self.tuning }, None)?;
            made.extend(of.pipelines.into_iter().map(|(draw, entry)| ((draw, light), entry)));
        }
        Ok(made)
    }

    /// Whether the last frame was not drawn as it would be with every
    /// pipeline made: it waited for its light's variants, made aside
    /// (`set_light`). A picture is neither complete nor settled while
    /// this holds.
    pub fn waiting_for_pipelines(&self) -> bool {
        self.light_waiting || self.fight.as_ref().is_some_and(|fight| !fight.making.is_empty()) || self.rain.as_ref().is_some_and(|rain| !rain.making.is_empty())
    }

    /// What the renderer has of the variants for the lights that may
    /// follow the picture's, for a test to say: "<light> made" or "<light>
    /// <n> of <m> made" for each.
    pub fn spare_said(&self) -> String {
        if let Some(error) = &self.spare_refused {
            return format!("refused: {error}");
        }
        let light = self.tuning.light;
        let said = light.next().iter().map(|next| {
            let wanted: Vec<(Draw, Daylight)> = drawn_varied().filter(|&draw| next.variant(draw) != light.variant(draw)).map(|draw| (draw, next.variant(draw))).collect();
            let made = wanted.iter().filter(|key| self.spare.contains_key(key)).count();
            if made == wanted.len() { format!("{} made", next.name()) } else { format!("{} {made} of {} made", next.name(), wanted.len()) }
        });
        said.collect::<Vec<_>>().join(", ")
    }

    /// Begins making aside the variants for the lights that may follow
    /// the picture's, if they are not made or being made: what a page
    /// does once a picture is complete, so that they are ready at dusk
    /// without the start waiting for them.
    pub fn make_spare(&mut self) {
        self.poll_spare();
        if self.spare_refused.is_some() {
            return;
        }
        let light = self.tuning.light;
        let wanted: Vec<(Draw, Daylight)> = light
            .next()
            .iter()
            .flat_map(|next| drawn_varied().map(|draw| (draw, next.variant(draw))))
            .filter(|&(draw, variant)| variant != light.variant(draw))
            .collect();
        self.make_aside(wanted);
    }

    /// Begins making aside those of `wanted` that are not made or being
    /// made.
    fn make_aside(&mut self, wanted: Vec<(Draw, Daylight)>) {
        let mut asked = 0;
        for (draw, light) in wanted {
            if self.spare.contains_key(&(draw, light)) || self.spare_making.contains_key(&(draw, light)) {
                continue;
            }
            let (made, aside) = make_aside(&self.device, &self.layouts, self.config.format, &self.shaders, draw, Tuning { light, ..self.tuning }, None);
            match made {
                Ok(made) => self.spare_making.insert((draw, light), (made, crate::aside::spawn(aside))),
                Err(error) => {
                    self.spare_refused = Some(error);
                    return;
                }
            };
            asked += 1;
        }
        if asked > 0 {
            self.note(format!("{asked} spare pipelines asked"));
        }
    }

    /// Takes what the browser has made of the spare variants
    /// (`set_light`). One it could not make leaves the variants drawn
    /// now, and is noted.
    fn poll_spare(&mut self) {
        let mut answered = Vec::new();
        for (&key, (_, spawned)) in self.spare_making.iter_mut() {
            if let Some(result) = spawned.take() {
                answered.push((key, result));
            }
        }
        for (key, result) in answered {
            let Some((made, _)) = self.spare_making.remove(&key) else { continue };
            match result {
                Ok(pipeline) => self.spare.extend(made_aside(made, pipeline).into_iter().map(|(draw, entry)| ((draw, key.1), entry))),
                Err(error) => {
                    self.note(format!("a spare pipeline refused: {error}"));
                    self.spare_refused = Some(error);
                    self.spare_making.clear();
                    return;
                }
            }
        }
    }

    pub fn set_ui_image(&mut self,key:u64,size:(u32,u32),rgba:&[u8]) {
        let ui=self.ui.get_or_insert_with(||crate::ui::Overlay::new(&self.device,self.config.format));
        ui.image(&self.device,&self.queue,key,size,rgba);
    }

    pub fn reset_ui_capture(&mut self) {
        if let Some(ui) = &mut self.ui { ui.frozen = false; }
    }

    /// The overlay's frame as last set, for a test to read or to make a
    /// picture of.
    pub fn ui(&self) -> Option<&crate::ui::Frame> {
        self.ui.as_ref().map(|ui| ui.frame())
    }

    pub fn set_ui(&mut self, frame: Option<crate::ui::Frame>) {
        if let Some(frame) = frame {
            let ui = self.ui.get_or_insert_with(|| crate::ui::Overlay::new(&self.device, self.config.format));
            ui.set_frame(frame);
        } else { self.ui = None; }
    }

    /// Draws a frame of `view`; nothing, once the renderer has failed
    /// (`failure`). The first `SCOPED_FRAMES` are drawn in error scopes
    /// of their own, out of memory, validation and internal, so that an
    /// error that comes before a lost device says which frame it was;
    /// what they caught is the failure, as an uncaptured error would be.
    pub fn render(&mut self, view: &View) -> Stats {
        self.poll_scopes();
        if self.failure().is_some() {
            return Stats::default();
        }
        self.traffic_sent = traffic_rows(view.utc, view.camera_pos);
        self.queue.write_buffer(&self.road_styles, TRAFFIC_OFFSET, bytemuck::cast_slice(&self.traffic_sent));
        let scoped = cfg!(target_arch = "wasm32") && self.frame < SCOPED_FRAMES;
        let scopes = scoped.then(|| crate::scopes::push(&self.device));
        self.note(format!("frame {} begun at {}x{}", self.frame + 1, self.picture.0, self.picture.1));
        let stats = self.render_frame(view);
        self.note(format!("frame {} given", self.frame));
        if let Some(scopes) = scopes {
            self.scopes.push((format!("frame {}", self.frame), scopes.pop()));
        }
        stats
    }

    /// Takes what the first frames' error scopes caught, as far as the
    /// browser has said.
    fn poll_scopes(&mut self) {
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        let failure = self.failure.clone();
        self.scopes.retain_mut(|(what, scope)| match scope.as_mut().poll(&mut context) {
            std::task::Poll::Pending => true,
            std::task::Poll::Ready(None) => false,
            std::task::Poll::Ready(Some(error)) => {
                let kind = if error.kind == crate::scopes::Kind::OutOfMemory { FailureKind::OutOfMemory } else { FailureKind::Error };
                failure.lock().expect("the failure is only set").get_or_insert(Failure { kind, message: format!("GPU error in {what}: {error}") });
                false
            }
        });
    }

    /// Notes something made, or a frame drawn, for a failure to say what
    /// came just before it (`made`).
    fn note(&self, what: String) {
        let mut made = self.made.lock().expect("only noted");
        if made.len() == MADE_KEPT {
            made.pop_front();
        }
        made.push_back(what);
    }

    /// The last things the renderer made and the frames it drew, the
    /// latest last.
    pub fn made(&self) -> Vec<String> {
        self.made.lock().expect("only noted").iter().cloned().collect()
    }

    /// The tuning it draws with.
    pub fn tuning(&self) -> Tuning {
        self.tuning
    }

    /// Whether its clouds' targets are the picture's size (`set_clouded`).
    pub fn clouded(&self) -> bool {
        self.clouded
    }

    /// How this frame's buildings are drawn, by the times that `arrived`
    /// of the frames before (`buildings_order`), and has it drawn so.
    fn order_buildings(&mut self, arrived: &[Arrived]) -> Way {
        // In the dark there is one way, the buildings first in the one
        // pass. The rule goes on from what it knew once the dark ends.
        if self.dark() {
            self.order = self.order.resized();
            return Way { depth_first: false, other: false };
        }
        if !self.tuning.depth_timed {
            return Way { depth_first: self.tuning.depth_first, other: false };
        }
        let timed = arrived.iter().fold(self.order, |order, frame| match (frame.scene, frame.frame) {
            (Some(scene), Some(whole)) if !frame.dark => order.timed(frame.number, frame.way, Time { scene: scene as f32, frame: whole as f32 }),
            _ => order,
        });
        let (order, way) = timed.next(self.frame);
        self.order = order;
        SCENE_DEPTH_FIRST.store(way.depth_first, std::sync::atomic::Ordering::Relaxed);
        way
    }

    fn render_frame(&mut self, view: &View) -> Stats {
        self.dark_seen = Some((crate::dark::Seen { utc: view.utc, camera: view.camera_pos }, self.dark_now(view)));
        self.set_light(self.light(view));
        let arrived = self.timing.as_mut().map(Timing::arrived).unwrap_or_default();
        let way = self.order_buildings(&arrived);
        let dark = self.dark();
        let clock = self.clock.clone();
        let mut laps = crate::Laps::new(clock.as_deref());
        // A tile's vertices, and its surface's texels at every level.
        let tile_vertex_bytes = tile_bytes();
        let mut stats = Stats {
            passes: Vec::new(),
            draws: Vec::new(),
            tiles_held: self.tiles.len() as u32,
            tiles_refused: (self.bridges.refused.len() + self.landmark_arena.refused.len()) as u32,
            target_bytes: held_bytes(&self.targets.held) + held_bytes(&self.tables.held),
            vertex_bytes: self.aircraft.vertex_bytes
                + self.pavement.values().flat_map(|level| &level.chunks).map(|c| c.vertices.size()).sum::<u64>()
                + self.tiles.len() as u64 * tile_vertex_bytes
                + self.landmark_arena.vertices.size()
                + self.identity_placements.size()
                + self.cascade_numbers.size()
                + self.caster_batches.iter().flatten().filter_map(|b| b.instances.as_ref()).map(wgpu::Buffer::size).sum::<u64>()
                + self.landmarks.values().filter_map(|l| l.placed.as_ref()).map(|p| p.buffer.size()).sum::<u64>()
                + self.bridges.vertices.size()
                + self.stars.size()
                + self.lamps.size(),
            index_bytes: self.aircraft.index_bytes
                + self.pavement.values().flat_map(|level| &level.chunks).map(|c| c.indices.size()).sum::<u64>()
                + self.tile_index_bytes
                + self.tiles.values().filter_map(|tile| tile.shores.as_ref()).map(|(_, shores)| shores.indices.size()).sum::<u64>()
                + self.landmark_arena.indices.size()
                + self.caster_batches.iter().flatten().filter_map(|b| b.packed.as_ref()).map(wgpu::Buffer::size).sum::<u64>()
                + self.bridges.indices.size()
                + self.bridges.drawn.buffer.size()
                + self.bridges.split.buffer.size()
                + self.bridges.casters.iter().filter_map(|casters| casters.packed.as_ref()).map(wgpu::Buffer::size).sum::<u64>(),
            table_bytes: self.roads.values().map(RoadTable::bytes).sum(),
            drawn_bytes: self.drawn_bytes(view, tile_vertex_bytes),
            gpu_frame_ms: None,
            metered: None,
            probed: None,
            sky_view_made: false,
            glare_light: None,
            cpu_laps: Vec::new(),
        };
        laps.lap("render: counts");
        if let Some(said) = self.refused {
            self.surface_said = said;
            return stats;
        }
        let frame = match &self.output {
            Output::Surface(surface) => {
                // The picture before is presented first.
                self.queue.wait();
                laps.lap("render: queue");
                self.waited = laps.took.last().map_or(0.0, |(_, ms)| *ms);
                let current = surface.get_current_texture();
                // A wait for the display, not work: out of the CPU's time (`ACQUIRE`).
                laps.lap(ACQUIRE);
                self.waited += laps.took.last().map_or(0.0, |(_, ms)| *ms);
                if laps.took.last().is_some_and(|(_, ms)| *ms >= REFRESH_WAIT) {
                    self.refreshed = Some(laps.at());
                }
                self.surface_said = match &current {
                    wgpu::CurrentSurfaceTexture::Success(_) => "success",
                    wgpu::CurrentSurfaceTexture::Suboptimal(_) => "suboptimal",
                    wgpu::CurrentSurfaceTexture::Outdated => "outdated",
                    wgpu::CurrentSurfaceTexture::Lost => "lost",
                    wgpu::CurrentSurfaceTexture::Timeout => "timeout",
                    wgpu::CurrentSurfaceTexture::Occluded => "occluded",
                    wgpu::CurrentSurfaceTexture::Validation => "validation",
                };
                match current {
                    wgpu::CurrentSurfaceTexture::Success(frame)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => Some(frame),
                    wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                        surface.configure(&self.device, &self.config);
                        return stats;
                    }
                    _ => return stats,
                }
            }
            Output::Texture(_) => {
                self.surface_said = "offscreen";
                None
            }
        };
        laps.lap("render: surface");
        self.bind_roads(&view.terrain);
        self.prepare_shores(&view.terrain);
        self.bind_pavement(&view.pavement);
        self.place_tiles(view);
        // A pixel's angle, as the shaders have it (`frame_uniform`).
        let pixel = 2.0 * (view.fov_y / 2.0).tan() / self.picture.1 as f32;
        self.prepare_bridges(&view.bridges, &view.bridge_casters, view.camera_pos, pixel);
        laps.lap("render: bridges");
        self.write_lamps(&view.lamps);
        let mut uniform = frame_uniform(view, self.picture.0, self.picture.1, self.buildings_detail, self.aircraft.bounds, &self.field, &self.glow);
        uniform.aprons = self.place_aprons(view.camera_pos);
        // At night no surface looks its shadows up: they are the sun's.
        // Nor does any in twilight, where the sun lights nothing in view; and
        // none looks up the landmarks' where it lights nothing so near.
        let sunlit_from = self.sunlit_from(view);
        let no_shadows = self.tuning.no_shadows || sunlit_from == f32::INFINITY;
        let last = self.cascades(view.camera_pos, view.sun.direction)[shadow::CASCADES - 1];
        let no_landmark_shadow = self.tuning.no_landmark_shadow || f64::from(sunlit_from) > shadow::shaded_to(&last);
        uniform.tuning[0] = Tuning { no_shadows, no_landmark_shadow, ..self.tuning }.bits();
        uniform.tuning[2] = self.tuning.roads_far;
        uniform.tuning[3] = self.tuning.traffic_part;
        let rotors = rotor_uniforms(&self.aircraft, view, Mat4::from_cols_array_2d(&uniform.model), pixel);
        self.rotor_turn = rotors.map(|r| if r.hub[3] > 0.0 { r.turn[0] } else { 0.0 });
        uniform.rotor_plane = rotor_plane(&rotors, view.sun.direction);
        let (fighting, effects_rect) = self.prepare_fight(view, Mat4::from_cols_array_2d(&uniform.model), Mat4::from_cols_array_2d(&uniform.view_proj));
        self.prepare_rain(view, Mat4::from_cols_array_2d(&uniform.view_proj));
        let raining = self.rain.as_ref().is_some_and(|rain| rain.clouds);
        let (march, resolve) = if raining { (Draw::RainClouds, Draw::RainResolve) } else { (Draw::Clouds, Draw::CloudResolve) };
        // Whether the discs' own pass draws anything, for it and for what
        // lays it over the scene (composite.wgsl, `disc_drawn`).
        let rotors_drawn = view.aircraft_drawn && !self.aircraft.rotors.is_empty();
        let discs = view.aircraft_drawn && !self.tuning.no_rotor_discs && self.rotor_turn.iter().take(self.aircraft.rotors.len()).any(|&k| k > 0.0);
        let disc_drawn = hybrid() && (discs || effects_rect.is_some());
        self.queue.write_buffer(&self.rotors_buffer, 0, bytemuck::bytes_of(&RotorsUniform { rotors }));
        let depth_first = self.tuning.prepass.unwrap_or_else(|| crate::terrain_order::depth_first(self.adapter_info.vendor, view.camera_rot * Vec3::NEG_Z, view.ground.up));
        // The sky-view table, kept while it stands for the sky within its
        // tolerance (`sky_view`), and read as it was made.
        let sky_now = crate::sky_view::Made {
            height: view.ground.altitude,
            radius: view.ground.radius,
            sun_elevation: (view.sun.direction.normalize().dot(view.ground.up) as f64).clamp(-1.0, 1.0).asin().to_degrees(),
            sun_light: view.sun.illuminance.to_array(),
            clouded: view.clouds.is_some(),
            night: crate::sky_view::Night {
                camera: view.camera_pos,
                sun: view.sun.direction.normalize(),
                moon: view.moon.direction.normalize(),
                moon_light: view.moon.illuminance.to_array(),
                sky: view.night.to_array(),
                exposure: uniform.exposure[1],
            },
        };
        let sky_kept = self.sky_view_made.filter(|(made, tuning, ..)| *tuning == uniform.tuning && crate::sky_view::holds(made, &sky_now));
        match sky_kept {
            Some((made, _, axes, exposure, aerial)) => {
                // By day the table turns with the sun, which is all that
                // lights it. At night its azimuths stay the world's: the
                // moon and the cities do not turn with the sun.
                if made.sun_elevation < crate::sky_view::DAY_ELEVATION {
                    [uniform.sky_x, uniform.sky_y] = axes;
                }
                uniform.sky_x[3] = axes[0][3];
                uniform.sky_y[3] = axes[1][3];
                uniform.exposure[1] = exposure;
                uniform.aerial[..2].copy_from_slice(&aerial);
            }
            None => {
                self.sky_view_made = Some((sky_now, uniform.tuning, [uniform.sky_x, uniform.sky_y], uniform.exposure[1], [uniform.aerial[0], uniform.aerial[1]]))
            }
        }
        stats.sky_view_made = sky_kept.is_none();
        // After the sky-view table's tuning is compared: the discs are not
        // in it.
        uniform.tuning[1] = u32::from(disc_drawn);
        uniform.disc_rect = disc_rect(&rotors, Mat4::from_cols_array_2d(&uniform.view_proj), self.picture);
        if let Some(r) = effects_rect {
            let d = uniform.disc_rect;
            uniform.disc_rect = [d[0].min(r[0]), d[1].min(r[1]), d[2].max(r[2]), d[3].max(r[3])];
        }
        // The glare's passes, where any light's glare could be seen
        // (`glare::drawn`); the tone curve and the meter are told.
        let glare_drawn = {
            let light = glare_drawn(view, self.atmosphere.as_ref(), uniform.exposure[0] as f64, self.picture, self.tuning.hybrid);
            stats.glare_light = light;
            light.is_some_and(|(_, _, passes)| passes)
        };
        uniform.glare_weights[0][0] = if glare_drawn { 1.0 } else { 0.0 };

        // The sky's clouds: their targets the picture's size or a texel,
        // their passes run or not.
        let clouded = view.clouds.is_some();
        if clouded != self.clouded {
            self.set_clouded(clouded);
        }
        // The tone curve's: the exposure, and whether there are clouds to
        // lay over the scene (composite.wgsl).
        // And the picture's size over the canvas's, which it scales up
        // to where they differ.
        let scaled = self.picture != (self.config.width, self.config.height);
        // And from where to where the far buildings are averaged with their
        // neighbours, log2 of m, and how much (hybrid.wgsl, `calmed`).
        let from = FAR_PIXEL * self.buildings_detail / pixel;
        let calm = if self.tuning.far_crawl { 0.0 } else { far_calm(sun_elevation(view)) };
        let far = [from.log2(), (CALM_WHOLE * from).log2(), calm as f32, 0.0];
        let tone = [
            [uniform.exposure[0], if clouded { 1.0 } else { 0.0 }, if glare_drawn { 1.0 } else { 0.0 }, if disc_drawn { 1.0 } else { 0.0 }],
            [self.picture.0 as f32 / self.config.width as f32, self.picture.1 as f32 / self.config.height as f32, if scaled { 1.0 } else { 0.0 }, if self.tuning.linear_picture { LINEAR_PICTURE } else { 0.0 }],
            uniform.disc_rect,
            [view.pale, 0.0, 0.0, 0.0],
            far,
        ];
        self.queue.write_buffer(&self.tone_buffer, 0, bytemuck::bytes_of(&tone));
        let wind = crate::water::wind(view.wind.x, view.wind.y);
        self.queue.write_buffer(&self.water_buffer, 0, bytemuck::bytes_of(&wind));
        let speed = view.wind.length();
        if speed != self.waves.0 {
            self.waves = (speed, Box::new(crate::waves::uniform(speed)));
        }
        crate::waves::at_time(&mut self.waves.1, view.utc);
        let kept = KeptClouds {
            camera: view.camera_pos,
            right: uniform.cam_right,
            up: uniform.cam_up,
            forward: uniform.cam_forward,
            exposure: uniform.exposure[0],
            size: self.picture,
            utc: view.utc,
            weather: view.clouds.as_ref().map(|s| (s.layers.map(|l| l.map(|l| l.layer)), s.marine.map(|m| m.marine))),
        };
        // The clouds of the frame before are kept unless the camera has
        // jumped, the picture's size or the weather has changed, or the
        // clock has jumped.
        // A place in the clouds now was, in the frame before, where the
        // wind has carried it from since.
        let carried = view.clouds.as_ref().map_or(glam::DVec3::ZERO, |s| s.wind);
        self.clouds_still = view.clouds_still;
        let settled = self.clouds_settled();
        let steady = self.clouds_kept.as_ref().is_some_and(|was| was.continues(&kept) && was.same_place(&kept));
        let (right, up, forward, exposure) = (kept.right, kept.up, kept.forward, kept.exposure);
        let previous = self.clouds_kept.as_ref().filter(|was| was.continues(&kept)).map(|was| crate::clouds::Previous {
            right: was.right,
            up: was.up,
            forward: was.forward,
            exposure: was.exposure,
            moved: (kept.camera - was.camera - carried * (kept.utc - was.utc)).as_vec3().to_array(),
            // Settled, with nothing changed since, the clouds kept are
            // kept as they are: a still is the same picture however many
            // frames it is drawn for. And its exposure changes only how
            // they are exposed.
            frozen: settled && (was.same_view(&kept) || view.clouds_still && was.same_place(&kept)),
            still: was.same_place(&kept),
        });
        // The march's turns count from when the clouds began to be kept,
        // so that a still has the same rays whenever it began.
        self.clouds_kept_for = if previous.is_some() { self.clouds_kept_for.saturating_add(1) } else { 0 };
        if previous.is_none() {
            self.clouds_gathered_at = exposure;
        }
        // The terrain's and the clouds' shadows: a band of the table, or the
        // whole under clouds, after a cut, and where the pass draws nothing,
        // only a clear.
        let whole = clouded || previous.is_none() || self.tuning.leaves_out(Draw::SunShadow);
        let (band, made) = crate::sun_shadow::turn(self.sun_shadow_made.filter(|_| !whole), view.sun.direction.normalize());
        (self.sun_shadow_band, self.sun_shadow_made) = (band, Some(made).filter(|_| !clouded));
        self.clouds_kept = Some(kept);
        // A still picture, complete and with nothing moved since the
        // frame before, has its clouds' turns marched back to back, each
        // as a frame of its own would march it: the same uniform, the
        // same scene behind (the last frame's, which is this one's), and
        // the clouds kept from the turn before. It settles in a few frames
        // instead of CLOUDS_SETTLE, the same picture.
        let mut previous = previous;
        if view.clouds_back_to_back && clouded && steady && !settled {
            let extra = (CLOUDS_BACK_TO_BACK - 1).min(CLOUDS_SETTLE.saturating_sub(self.clouds_kept_for + 1));
            for _ in 0..extra {
                let turn = crate::clouds::uniform(view.clouds.as_ref(), view.aircraft_cloud_light, self.clouds_kept_for as u64, previous);
                self.queue.write_buffer(&self.clouds_buffer, 0, bytemuck::bytes_of(&turn));
                let mut encoder = self.device.create_command_encoder(&Default::default());
                // The rain's map first, where it can rain.
                for draw in [Draw::RainCells, Draw::RainMap, march, resolve].into_iter().filter(|draw| raining || !matches!(draw, Draw::RainCells | Draw::RainMap)) {
                    let desc = pass_of(draw);
                    let mut pass = self.begin_pass(&mut encoder, None, desc, wgpu::Color::BLACK, None);
                    self.draw(&mut pass, &self.pipelines, draw, Some(view), desc.layer);
                }
                self.keep_clouds(&mut encoder);
                self.queue.submit([encoder.finish()]);
                self.clouds_kept_for += 1;
                previous = Some(crate::clouds::Previous { right, up, forward, exposure, moved: [0.0; 3], frozen: false, still: true });
            }
        }
        let clouds = crate::clouds::uniform(view.clouds.as_ref(), view.aircraft_cloud_light, self.clouds_kept_for as u64, previous);
        self.queue.write_buffer(&self.clouds_buffer, 0, bytemuck::bytes_of(&clouds));
        self.queue.write_buffer(&self.waves_buffer, 0, bytemuck::bytes_of(self.waves.1.as_ref()));
        stats.metered = self.metered();
        stats.probed = self.probed();
        // Where each part of the aircraft is. A view made for another model
        // leaves the nodes it does not cover where they were drawn.
        let nodes: Vec<[[f32; 4]; 4]> = (0..self.aircraft.node_count)
            .map(|i| view.aircraft_nodes.get(i).copied().unwrap_or(Mat4::IDENTITY).to_cols_array_2d())
            .collect();
        self.queue
            .write_buffer(&self.aircraft.uniform, 0, bytemuck::cast_slice(&nodes));
        // The landmarks' shadow maps, and where each landmark drawn or
        // casting a shadow is: once, for every draw of it.
        let cascades = self.cascades(view.camera_pos, view.sun.direction);
        self.cascades = Some(shadow::Made { camera: view.camera_pos, sun: view.sun.direction, size: self.tuning.cascade_size, cascades });
        // The discs are lit at their corners, wherever the camera looks.
        let discs: Vec<(Vec3, f32)> = rotors.iter().filter(|rotor| rotor.hub[3] > 0.0).map(|rotor| (Vec3::from_slice(&rotor.hub), 1.5 * rotor.first[3])).collect();
        let sight = shadow::Sight::new(view.sun.direction, view.camera_rot, (view.fov_y * 0.5).tan(), self.picture.0 as f32 / self.picture.1 as f32);
        self.read_cascades = cascades.map(|cascade| shadow::read(&cascade, &sight, &discs, self.tuning.cascade_size));
        let floors = cascades.map(|cascade| shadow::shades_above(&cascade, &sight, &discs, view.ground.up, view.sun.direction));
        let mut turn_turbines = false;
        let mut placed = ids::KeySet::default();
        let mut offsets = Vec::with_capacity(view.landmarks.len() + view.casters.len());
        for (n, key) in view.landmarks.iter().chain(&view.casters).enumerate() {
            let Some(landmark) = self.landmarks.get(key).filter(|_| placed.insert(*key)) else { continue };
            turn_turbines |= landmark.turbine;
            let drawn = n < view.landmarks.len();
            let offset = (landmark.origin - view.camera_pos).as_vec3();
            offsets.push((self.landmark_arena.held[key].tile, offset.extend(0.).to_array()));
            // Only a landmark drawn by itself reads its uniform
            // (`draw_landmarks`). The placed landmarks drawn together
            // (`prepare_placed`) and the shadows' casters read the arena's
            // tiles alone: a city's tiles of trees are hundreds of them.
            let together = self.is_batched(*key, landmark);
            if together || !drawn {
                continue;
            }
            let window = self.landmark_windows.get(&(key >> 8)).copied().unwrap_or(0.0);
            let mut uniform = crate::landmark::uniform(&landmark.lines, self.landmark_lamps.get(&(key >> 8)), window, landmark.origin);
            uniform.offset[..3].copy_from_slice(&offset.to_array());
            self.queue.write_buffer(&landmark.uniform, 0, bytemuck::bytes_of(&uniform));
        }
        self.landmark_arena.place(&self.queue, offsets);

        if turn_turbines { uniform.turbine = turbine_angles(view.wind, view.utc); }
        self.queue
            .write_buffer(&self.frame_buffer, 0, bytemuck::bytes_of(&uniform));
        self.prepare_placed(view);
        laps.lap("render: uniforms");
        self.prepare_casters(view, &cascades, &floors, sunlit_from);
        laps.lap("render: casters");
        let mut heights = shadow::Heights::new(&cascades, view.ground.up, view.ground.height as f32);
        self.caster_heights(view, &mut heights);
        self.prepare_bridge_casters(view, &cascades, &floors, &mut heights, sunlit_from);
        // The GPU copies while the frame's passes are recorded.
        if let Some(copying) = self.copying.take() {
            self.queue.submit([copying.finish()]);
        }
        let lit = shadow::Lit::new(&mut heights, view.sun.direction.normalize(), view.sun.radius);
        self.pavement_runs = self.find_pavement_runs(view, &lit);
        let cascades_uniform = CascadesUniform {
            cascades: std::array::from_fn(|n| CascadeUniform {
                light: cascades[n].light.to_cols_array_2d(),
                texel: [cascades[n].texel as f32, 1.0 / self.tuning.cascade_size as f32, lit.searched[n] as f32, 0.0],
            }),
            up: shadow::up_along(&cascades[0], view.ground.up).extend(0.0).to_array(),
            tops: lit.tops(),
        };
        self.queue.write_buffer(&self.cascades_buffer, 0, bytemuck::bytes_of(&cascades_uniform));
        self.casting_seen = Some(CastingSeen {
            camera: view.camera_pos,
            up: view.ground.up,
            sun: view.sun.direction,
            elevation: view.sun.direction.dot(view.ground.up).asin(),
            rotation: view.camera_rot,
            tan_y: (view.fov_y * 0.5).tan(),
            aspect: self.picture.0 as f32 / self.picture.1 as f32,
            landmarks: view.landmarks.clone(),
            cast: view.bridge_cascaded.clone(),
        });
        laps.lap("render: bridge casters");
        // Single-caster batches read the mesh's existing index range.
        stats.drawn_bytes += self.caster_batches.iter().flatten().filter(|batch| batch.keys.len() > 1).map(|batch| u64::from(batch.count) * 4).sum::<u64>();
        // And the placed landmarks' instances copied together for them.
        stats.drawn_bytes += self.caster_batches.iter().flatten().flat_map(|batch| &batch.placed).map(|(_, _, _, n)| u64::from(*n) * INSTANCE_BYTES).sum::<u64>();
        stats.drawn_bytes += self.placed.iter().flat_map(|batch| &batch.placed).map(|draw| u64::from(draw.instances) * INSTANCE_BYTES).sum::<u64>();

        // The latest that the GPU has sent back since the last frame,
        // and whether there is room to measure this one. A trial's
        // frames in the way not chosen are not the flight's.
        let times = arrived.iter().rfind(|frame| !frame.way.other);
        stats.gpu_frame_ms = times.and_then(|times| times.frame);
        let counts = self.counts_arrived();
        let timed = self.timing.as_mut().and_then(|timing| timing.free.pop());
        let counted = self.counting.asked && self.counting.reading.is_none();

        let surface = match (&frame, &self.output) {
            (Some(frame), _) => frame.texture.create_view(&Default::default()),
            (None, Output::Texture(texture)) => texture.create_view(&Default::default()),
            (None, Output::Surface(_)) => unreachable!("a surface's frame was taken above"),
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let scene_surface = self.ui.as_mut().map(|ui| ui.scene(&self.device, (self.config.width, self.config.height), self.config.format));
        let mut count_buffers: Option<Vec<wgpu::Buffer>> = None;
        let mut ran = vec![false; frame_passes(dark).count()];
        if !dark {
            self.thin_empty = false;
        } else if !std::mem::replace(&mut self.thin_empty, true) {
            encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nothing thin"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.view_of(Target::SceneDistanceThin),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
        }
        // The meter's pixel is copied out only when the last copy is back
        // (`meter_buffer` below); in the other frames nothing reads it.
        let metered_now = self.metering.is_none() && !self.tuning.no_meter;
        for (i, desc) in frame_passes(dark).enumerate() {
            // The meter's passes are not drawn in a frame whose reading
            // is not read.
            if !metered_now && desc.draws.iter().any(|d| matches!(d, Draw::Meter | Draw::MeterCells)) {
                continue;
            }
            // A cascade with nothing to draw is not cleared again: its
            // last pass left its layers as a clear makes them.
            if let (Some(Target::Cascades), Some(layer)) = (desc.depth, desc.layer) {
                let empty = self.cascade_empty(layer);
                if empty && self.cleared_cascades[layer as usize] {
                    continue;
                }
                self.cleared_cascades[layer as usize] = empty;
            }
            // A clear sky draws no clouds: neither their weather map, nor
            // their march, nor what is kept of them.
            if !clouded && desc.draws.iter().any(|d| matches!(d, Draw::CloudWeather | Draw::Clouds | Draw::CloudResolve)) {
                continue;
            }
            // Nor, where it cannot rain, the rain's map.
            if !raining && desc.draws.iter().any(|d| matches!(d, Draw::RainCells | Draw::RainMap)) {
                continue;
            }
            // Nor the sky-view table and the haze volume, where they are
            // kept: they are made and kept together (`sky_view`).
            if !stats.sky_view_made && desc.draws.iter().any(|d| matches!(d, Draw::SkyView | Draw::Aerial)) {
                continue;
            }
            // Nor the discs' pass, where there is no disc.
            if !disc_drawn && desc.name == "rotor disc" {
                continue;
            }
            // Nor the sea's state, where no open water is drawn: nothing
            // reads it then.
            if desc.name == "sea state" && !self.open_water_drawn(view) {
                continue;
            }
            // Nor the rotors' shadow, where no rotor is drawn: nothing
            // reads it then (`Frame::rotor_plane`, common.wgsl).
            if !rotors_drawn && matches!(desc.name, "rotor shadow" | "rotor decal, one pass") {
                continue;
            }
            // Nor, where no light's glare could be seen, the glare's.
            if !glare_drawn && desc.draws.iter().any(|d| matches!(d, Draw::GlareSplat | Draw::GlareSum) || d.glare_level().is_some()) {
                continue;
            }
            ran[i] = true;
            // The count goes just before the pass it counts, after the
            // tables it reads are made; the pass then draws over it.
            if counted && COUNTED_PASSES.contains(&desc.name) {
                let buffers = self.count(&mut encoder, &surface, view, desc);
                count_buffers.get_or_insert_with(Vec::new).extend(buffers);
            }
            let timestamps = self.timing.as_ref().filter(|_| timed.is_some()).map(|timing| {
                wgpu::RenderPassTimestampWrites {
                    query_set: &timing.queries,
                    beginning_of_pass_write_index: Some(2 * i as u32),
                    end_of_pass_write_index: Some(2 * i as u32 + 1),
                }
            });
            let mut pass = self.begin_pass(&mut encoder, Some(scene_surface.as_ref().unwrap_or(&surface)), desc, wgpu::Color::BLACK, timestamps);
            if desc.draws.contains(&Draw::BuildingsSolid) {
                pass.set_blend_constant(FAR_MARK);
            }
            if let (Some(Target::Cascades), Some(layer)) = (desc.depth, desc.layer) {
                let [x, y, width, height] = self.read_cascades[layer as usize];
                pass.set_scissor_rect(x, y, width, height);
            }
            if let Some(band) = self.band_of(desc) {
                let (width, rows) = (HEIGHTFIELD_TEXELS.0, HEIGHTFIELD_TEXELS.1 / crate::sun_shadow::BANDS);
                pass.set_scissor_rect(0, band * rows, width, rows);
            }
            // The rotors' shadow is softened by a texel of the aircraft's
            // shadow map, and drawn at its texels, in a corner of its layer
            // (`rotor_through`, common.wgsl).
            if desc.name == "rotor shadow" {
                let size = ROTOR_SHADOW_SIZE.min(self.tuning.cascade_size) as f32;
                pass.set_viewport(0.0, 0.0, size, size, 0.0, 1.0);
            }
            let mut drawn = PassStats {
                // The passes of a frame drawn the other way are not these.
                gpu_ms: times.filter(|times| times.way.depth_first == way.depth_first && times.dark == dark).and_then(|times| times.passes[i]),
                ..if desc.colors.contains(&Target::Surface) {
                    pass_stats(desc, self.config.format, self.config.width, self.config.height)
                } else {
                    pass_stats(desc, self.config.format, self.picture.0, self.picture.1)
                }
            };
            for &draw in desc.draws.iter().filter(|draw| (fighting || !OF_COMBAT.contains(draw)) && ([march, resolve].contains(draw) || !matches!(draw, Draw::Clouds | Draw::RainClouds | Draw::CloudResolve | Draw::RainResolve)) && (depth_first || **draw != Draw::TerrainDepth)) {
                let Drawn { draw_calls, triangles } = self.draw(&mut pass, &self.pipelines, draw, Some(view), desc.layer);
                drawn.draw_calls += draw_calls;
                drawn.triangles += triangles;
                // A count is of the draws of the counted pass, in order.
                let channel = counted_slot(desc, draw, dark);
                let counted = counts.as_ref().zip(channel).map(|(counts, channel)| (counts[2 * channel], counts[2 * channel + 1]));
                let cost = self.pipelines.cost(draw);
                stats.draws.push(DrawStats {
                    triangles,
                    name: draw.name(),
                    pass: desc.name,
                    cost,
                    coverage: if draw.fills_its_target() { Some(1.0) } else { counted.map(|(coverage, _)| coverage) },
                    // What a fragment ran outside loops, and on average
                    // what it ran in them.
                    work: counted.map(|(coverage, looped)| cost.unlooped as f64 + if coverage > 0.0 { looped / coverage } else { 0.0 }),
                    march: (draw == march)
                        .then(|| counts.as_ref().map(|counts| [counts[counts.len() - 3], counts[counts.len() - 2]]))
                        .flatten(),
                });
            }
            stats.passes.push(drawn);
            drop(pass);
            // The clouds kept, for the next frame's to start from.
            if desc.draws.contains(&Draw::CloudResolve) {
                self.keep_clouds(&mut encoder);
            }
            // The haze's two halves into the one table that is read.
            if desc.draws.contains(&Draw::Aerial) {
                self.join_aerial(&mut encoder);
            }
        }
        laps.lap("render: passes");
        // The meter's pixel, unless the last is still on its way.
        // The samples the clouds' march took, read with the counts.
        let march_buffer = count_buffers.as_ref().map(|_| self.copy_march(&mut encoder));
        // Skip readback when the exposure meter is off. Its empty target would drive exposure to the maximum.
        let meter_buffer = metered_now.then(|| {
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("meter"),
                size: wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let meter = &self.tables.held.iter().find(|h| h.target == Target::Meter).expect("the meter").texture;
            encoder.copy_texture_to_buffer(
                meter.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT),
                        rows_per_image: None,
                    },
                },
                wgpu::Extent3d {
                    width: 2,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            buffer
        });
        // The pixels asked for, once the last are back.
        let probe = match (&self.probe_asked, &self.probing) {
            (Some(pixels), None) => Some((self.copy_probe(&mut encoder, pixels), pixels.clone())),
            _ => None,
        };
        if let (Some(timing), Some(buffer)) = (&self.timing, &timed) {
            encoder.resolve_query_set(&timing.queries, 0..2 * FRAME_PASS_COUNT as u32, &timing.resolved, 0);
            encoder.copy_buffer_to_buffer(&timing.resolved, 0, buffer, 0, TIMESTAMP_BYTES);
        }
        if let Some(ui) = &mut self.ui { ui.draw(&self.device, &self.queue, &mut encoder, &surface); }
        self.queue.then(move |queue| {
            queue.submit([encoder.finish()]);
            if let Some(frame) = frame {
                queue.present(frame);
            }
        });
        laps.lap("render: submit");

        // Ask for what was measured, now that the commands are with the GPU.
        if let (Some(timing), Some(buffer)) = (&mut self.timing, timed) {
            let passes = frame_passes(dark).map(|pass| pass.name).zip(ran).collect();
            timing.reading.push_back((DrawnFrame { number: self.frame, way, dark, passes }, Readback::start(&self.queue, buffer)));
        }
        if let Some((buffer, count)) = probe {
            self.probe_asked = None;
            self.probing = Some((Readback::start(&self.queue, buffer), count, uniform.exposure[0], self.clouded));
        }
        if let Some(buffer) = meter_buffer {
            let sun = view.sun.direction.normalize().dot(view.ground.up.normalize()).clamp(-1.0, 1.0).asin().to_degrees() as f64;
            self.metering = Some((Readback::start(&self.queue, buffer), view.ev100, sun, self.frame));
        }
        if let Some(buffers) = count_buffers {
            self.counting.asked = false;
            let (width, height) = self.picture;
            let mut reading: Vec<(Readback, u32, u32, bool)> = buffers.into_iter().map(|b| (Readback::start(&self.queue, b), width, height, false)).collect();
            if let Some((buffer, w, h)) = march_buffer {
                reading.push((Readback::start(&self.queue, buffer), w, h, true));
            }
            self.counting.reading = Some(reading);
        }
        self.frame += 1;
        laps.lap("render: readbacks");
        stats.cpu_laps = laps.took;
        stats
    }

    /// A target to draw into or read.
    fn view_of(&self, target: Target) -> &wgpu::TextureView {
        let held = self.targets.held.iter().chain(&self.tables.held);
        &held.into_iter().find(|h| h.target == target).expect("the target is one of TARGETS").view
    }

    /// A layer of a target that has several, to draw into.
    fn layer_of(&self, target: Target, layer: u32) -> &wgpu::TextureView {
        let held = self.targets.held.iter().chain(&self.tables.held);
        let held = held.into_iter().find(|h| h.target == target).expect("the target is one of TARGETS");
        held.layers.get(layer as usize).expect("a target with layers")
    }

    /// The band of its table that a pass draws in this frame, if not the
    /// whole (`sun_shadow`).
    fn band_of(&self, desc: &Pass) -> Option<u32> {
        self.sun_shadow_band.filter(|_| desc.name == "sun shadow")
    }

    /// Begins a pass of `PASSES`, with its targets cleared. `surface` is
    /// the canvas, for a pass that draws into it.
    fn begin_pass<'e>(
        &self,
        encoder: &'e mut wgpu::CommandEncoder,
        surface: Option<&wgpu::TextureView>,
        desc: &Pass,
        clear: wgpu::Color,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites>,
    ) -> wgpu::RenderPass<'e> {
        let target = |target: Target| match (target, desc.layer) {
            (Target::Surface, _) => surface.expect("the canvas, for the pass that draws into it"),
            (held, Some(layer)) => self.layer_of(held, layer),
            (held, None) => self.view_of(held),
        };
        // A shadow map's cover starts with all the light let through.
        let clear = if is_shadow_map(desc) || desc.name == "rotor shadow" { wgpu::Color::WHITE } else { clear };
        // The glare's splat adds each light's to nothing, its mean for
        // the meter in alpha too.
        let clear = if desc.colors.iter().any(|t| GLARE_LEVELS.contains(t) || *t == Target::GlareSum) { wgpu::Color::TRANSPARENT } else { clear };
        // The hybrid scene's thin pass starts with nothing covered, and
        // its composition lays that over what the solid pass drew.
        let clear = if desc.name == "scene thin" { wgpu::Color::TRANSPARENT } else { clear };
        // The discs' target holds nothing where there is none.
        let clear = if matches!(desc.name, "rotor disc" | "sea state") { wgpu::Color::TRANSPARENT } else { clear };
        // A table made once is made in bands (`precompute_bands`), each
        // a pass of its own over the rows before it: every texel is
        // drawn, so nothing is cleared.
        let load = if matches!(desc.name, "scene compose" | "scene lights" | "rotor decal, one pass") || desc.when == When::Once || self.band_of(desc).is_some() { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(clear) };
        // A colour target with several samples is only there to be
        // resolved, and depth only serves the pass that wrote it, so
        // neither is kept.
        let colors: Vec<Option<wgpu::RenderPassColorAttachment>> = desc
            .colors
            .iter()
            .enumerate()
            .filter(|&(_, &color)| !left_out(color))
            .map(|(i, &color)| {
                let resolve = desc.resolve.get(i).copied();
                // With one sample (`Tuning::samples`) there is nothing to
                // resolve: the pass draws into what it would resolve into.
                let (color, resolve) = match resolve {
                    Some(into) if target_desc(color).is_some_and(|d| samples_of(d) == 1) => (into, None),
                    _ => (color, resolve),
                };
                Some(wgpu::RenderPassColorAttachment {
                    view: target(color),
                    depth_slice: None,
                    resolve_target: resolve.map(target),
                    ops: wgpu::Operations {
                        load,
                        store: match resolve {
                            Some(_) => wgpu::StoreOp::Discard,
                            None => wgpu::StoreOp::Store,
                        },
                    },
                })
            })
            .collect();
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(desc.name),
            color_attachments: &colors,
            depth_stencil_attachment: desc.depth.map(|depth| wgpu::RenderPassDepthStencilAttachment {
                view: target(depth),
                // A shadow map is read by later passes, and the hybrid
                // scene's solid depth by its thin pass. The lights' pass
                // only reads the solid depth, as a texture too: each
                // light is hidden by what is at its own place
                // (lights.wgsl).
                depth_ops: (!(depth == Target::SceneSolidDepth && matches!(desc.name, "scene lights" | "rotor disc"))).then(|| if is_shadow_map(desc) {
                    wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }
                } else if depth == Target::SceneSolidDepth && desc.name != "sea state" {
                    wgpu::Operations {
                        load: wgpu::LoadOp::Clear(FARTHEST),
                        store: wgpu::StoreOp::Store,
                    }
                } else {
                    wgpu::Operations {
                        load: wgpu::LoadOp::Clear(FARTHEST),
                        store: wgpu::StoreOp::Discard,
                    }
                }),
                stencil_ops: None,
            }),
            timestamp_writes,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    /// Draws the counted pass so that its shading adds up, once for
    /// every four of its draws, and copies each result into a new
    /// buffer; the buffers are returned to be read once the commands are
    /// submitted. See `Counting`.
    fn count(&self, encoder: &mut wgpu::CommandEncoder, surface: &wgpu::TextureView, view: &View, desc: &Pass) -> Vec<wgpu::Buffer> {
        let pipelines = self.counting.pipelines.as_ref().expect("built when the count was asked for");
        let (width, height) = self.picture;
        // Resolved, or (the hybrid scene's solid pass) of one sample.
        let resolved = *desc.resolve.first().or(desc.colors.first()).expect("the counted pass has a colour");
        // The hybrid scene's lights are drawn over the composed scene and
        // its distance, which the meter reads in the same frame: they are
        // counted into textures of their own of the same formats, made for
        // the count and let go after it, with the solid surfaces' depth
        // read as their pass reads it.
        let scratch: Option<[wgpu::Texture; 2]> = (desc.name == "scene lights").then(|| {
            [desc.colors[0], desc.colors[1]].map(|target| {
                let format = target_desc(target).map_or(HDR_FORMAT, format_of);
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("lights counted"),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                })
            })
        });
        let counts = match &scratch {
            Some([colour, _]) => colour,
            None => &self.targets.held.iter().find(|h| h.target == resolved).expect("a target").texture,
        };
        (0..desc.draws.len().div_ceil(COUNT_CHANNELS.len()))
            .map(|round| {
                let mut pass = match &scratch {
                    Some(textures) => {
                        let views = textures.each_ref().map(|t| t.create_view(&Default::default()));
                        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("lights counted"),
                            color_attachments: &views
                                .iter()
                                .map(|view| {
                                    Some(wgpu::RenderPassColorAttachment {
                                        view,
                                        depth_slice: None,
                                        resolve_target: None,
                                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                                    })
                                })
                                .collect::<Vec<_>>(),
                            depth_stencil_attachment: desc.depth.map(|depth| wgpu::RenderPassDepthStencilAttachment {
                                view: self.view_of(depth),
                                depth_ops: None,
                                stencil_ops: None,
                            }),
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        })
                    }
                    None => self.begin_pass(encoder, Some(surface), desc, wgpu::Color::TRANSPARENT, None),
                };
                for (n, &draw) in desc.draws.iter().enumerate() {
                    // A draw of another round is drawn for its depth, and
                    // adds nothing.
                    let channel = if n / COUNT_CHANNELS.len() == round { COUNT_CHANNELS[n % COUNT_CHANNELS.len()] } else { wgpu::Color::TRANSPARENT };
                    pass.set_blend_constant(channel);
                    self.draw(&mut pass, pipelines, draw, Some(view), desc.layer);
                }
                drop(pass);
                let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("counts"),
                    size: count_row_bytes(width) as u64 * height as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                encoder.copy_texture_to_buffer(
                    counts.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(count_row_bytes(width)),
                            rows_per_image: None,
                        },
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
                buffer
            })
            .collect()
    }

    /// The meter's reading that has arrived since this was last called,
    /// if one did. It is of a frame a few frames back.
    fn metered(&mut self) -> Option<Metered> {
        let (readback, ev100, sun, frame) = self.metering.as_ref()?;
        let reading = match readback.poll() {
            Read::Waiting => return None,
            Read::Done(bytes) => Some(Metered {
                picture: meter_reading(bytes[0], bytes[1]),
                incident: meter_reading(bytes[2], bytes[3]),
                highlight: meter_reading(bytes[4], bytes[5]),
                lights: meter_reading(bytes[6], bytes[7]),
                ev100: *ev100,
                sun: *sun,
                frame: *frame,
            }),
            Read::Failed => {
                self.meter_failures += 1;
                None
            }
        };
        if let Some((readback, ..)) = self.metering.take() {
            self.queue.destroy(&readback.buffer);
        }
        reading
    }

    /// The count that has arrived since this was last called, if one
    /// did: for each draw of the counted pass, in order, how many times
    /// over the target it shaded. Nothing until every round is back.
    ///
    /// After the counted pass's draws, four values a picture, come the
    /// means of the clouds' depth target: the samples along a ray in
    /// the second, towards the light in the third.
    fn counts_arrived(&mut self) -> Option<Vec<f64>> {
        let rounds = self.counting.reading.as_ref()?;
        let mut counts = Vec::new();
        let mut failed = false;
        // A readback gives its content once: none is asked until all
        // have theirs.
        if rounds.iter().any(|(read, _, _, _)| read.state.load(Ordering::Acquire) == WAITING) {
            return None;
        }
        for (read, width, height, clouds) in rounds {
            match read.poll() {
                Read::Waiting => return None,
                Read::Done(picture) if *clouds => counts.extend(mean_march(&picture, *width, *height)),
                Read::Done(picture) => {
                    // Each draw's coverage, then what its fragments ran
                    // in loops, operations over the target.
                    let [r, g, b, a] = mean_counts(&picture, *width, *height);
                    counts.extend([r, g * COUNT_WORK_UNIT, b, a * COUNT_WORK_UNIT]);
                }
                Read::Failed => failed = true,
            }
        }
        self.counting.reading.take().into_iter().flatten().for_each(|(readback, ..)| self.queue.destroy(&readback.buffer));
        (!failed).then_some(counts)
    }

    /// Copies the clouds' march, which holds the samples it took, into
    /// a new buffer to be read with the counts.
    fn copy_march(&self, encoder: &mut wgpu::CommandEncoder) -> (wgpu::Buffer, u32, u32) {
        let texture = &self.targets.held.iter().find(|h| h.target == Target::CloudMarch).expect("a target").texture;
        let (width, height) = (texture.width(), texture.height());
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("march"),
            size: march_row_bytes(width) as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(march_row_bytes(width)),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        (buffer, width, height)
    }

    /// Issues one of a pass's draws with the pipeline `pipelines` has
    /// for it. The tables made once are drawn without a view.
    fn draw(&self, pass: &mut wgpu::RenderPass, pipelines: &Pipelines, draw: Draw, view: Option<&View>, layer: Option<u32>) -> Drawn {
        // Air Combat's and the rain's, whose pipelines may still be on their way.
        if self.tuning.leaves_out(draw) || (OF_COMBAT.contains(&draw) || OF_RAIN.contains(&draw)) && !pipelines.pipelines.contains_key(&draw) {
            return Drawn::default();
        }
        // `Pavement` draws it, in its own order (`draw_pavement`).
        if matches!(draw, Draw::PavementClear | Draw::PavementSharp) {
            return Drawn::default();
        }
        pass.set_pipeline(pipelines.of(draw));
        pass.set_bind_group(0, self.tables.group(draw.stage()), &[]);
        if draw == Draw::OpenWater && sea_split() {
            pass.set_bind_group(0, &self.targets.sea_frame_group, &[]);
        }
        if matches!(draw, Draw::MultipleScattering | Draw::Irradiance) {
            pass.set_bind_group(1, &self.tables.slices, &[]);
        }
        match draw {
            Draw::Terrain => self.draw_terrain(pass, view.expect("a view"), Quadrants::Land),
            Draw::OpenWater => self.draw_terrain(pass, view.expect("a view"), Quadrants::Open),
            Draw::Shore => self.draw_terrain(pass, view.expect("a view"), Quadrants::Shore),
            Draw::TerrainDepth => self.draw_terrain(pass, view.expect("a view"), Quadrants::All),
            Draw::SeaState => self.draw_terrain(pass, view.expect("a view"), Quadrants::Open),
            Draw::Pavement => self.draw_pavement(pass, view.expect("a view"), false, self.shades_pavement_apart(pipelines).then_some(pipelines)),
            Draw::PavementDepth | Draw::PavementUnder => self.draw_pavement(pass, view.expect("a view"), true, None),
            Draw::PavementUnflag => self.draw_pavement(pass, view.expect("a view"), false, None),
            Draw::LandUnder => self.draw_terrain(pass, view.expect("a view"), Quadrants::Land),
            Draw::OpenUnder => self.draw_terrain(pass, view.expect("a view"), Quadrants::Open),
            Draw::ShoreUnder => self.draw_terrain(pass, view.expect("a view"), Quadrants::Shore),
            Draw::LargeUnder => self.draw_buildings_always(pass, Section::Large),
            Draw::SolidUnder => self.draw_buildings_always(pass, Section::Far),
            // An aircraft that is not drawn casts no shadow: its shadow
            // map is cleared and left empty.
            Draw::AircraftShadow | Draw::Blades | Draw::Rotor | Draw::RotorShadow | Draw::RotorDecal if view.is_some_and(|view| !view.aircraft_drawn) => Drawn::default(),
            // The blades apart from the rest, which is shaded as it was
            // before there were rotors; never into the shadow map, which
            // the rotors' discs stand in for (`Draw::RotorShadow`).
            Draw::AircraftShadow => self.draw_aircraft(pass, 0..self.aircraft.body_count),
            Draw::Aircraft => {
                let count = if view.is_some_and(|view| view.from_cockpit) { self.aircraft.inside_count } else { self.aircraft.body_count };
                let own = view.is_none_or(|view| view.aircraft_drawn).then(|| self.draw_aircraft(pass, 0..count)).unwrap_or_default();
                let flyers = self.draw_flyers(pass);
                Drawn { draw_calls: own.draw_calls + flyers.draw_calls, triangles: own.triangles + flyers.triangles }
            }
            Draw::Blades if self.rotor_turn.iter().take(self.aircraft.rotors.len()).any(|&k| k < 1.0) => self.draw_aircraft(pass, self.aircraft.body_count..self.aircraft.index_count),
            Draw::Blades => Drawn::default(),
            Draw::Rotor if self.rotor_turn.iter().take(self.aircraft.rotors.len()).any(|&k| k > 0.0) => self.draw_rotors(pass, true),
            Draw::RotorShadow => self.draw_rotors(pass, false),
            Draw::RotorDecal => {
                // A cylinder of 24 sides and two caps a rotor.
                pass.set_bind_group(1, &self.targets.decal_group, &[]);
                let rotors = self.aircraft.rotors.len() as u32;
                pass.draw(0..12 * 24, 0..rotors);
                Drawn { draw_calls: 1, triangles: (4 * 24 * rotors) as u64 }
            }
            Draw::Rotor => Drawn::default(),
            Draw::Targets => self.draw_targets(pass),
            Draw::Effects => self.draw_effects(pass),
            Draw::Landmark => self.draw_landmarks(pass, view.expect("a view"), false),
            Draw::LandmarkLarge | Draw::BodiesUnder => self.draw_landmarks(pass, view.expect("a view"), true),
            Draw::Placed | Draw::Plants | Draw::PlantsFar | Draw::PlantsLarge => self.draw_placed(pass, draw),
            Draw::PlantsUnder => self.draw_placed(pass, Draw::PlantsLarge),
            Draw::Buildings => self.draw_buildings(pass, Section::Rest),
            Draw::BuildingsCheap => self.draw_buildings_always(pass, Section::Cheap),
            Draw::BuildingsOpaque => self.draw_buildings(pass, Section::Opaque),
            Draw::BuildingsLarge => self.draw_buildings_always(pass, Section::Large),
            Draw::BuildingsSolid => self.draw_buildings_always(pass, Section::Far),
            Draw::Bridges => self.draw_bridges(pass),
            Draw::LandmarkWholeShadow | Draw::LandmarkShadow | Draw::TreesShadow | Draw::LandmarkFaint => {
                self.draw_casters(pass, layer.expect("a cascade"), draw)
            }
            Draw::BuildingsFrontShadow | Draw::BuildingsShadow | Draw::BridgesShadow => self.draw_bridge_casters(pass, layer.expect("a cascade"), draw),
            Draw::Stars => self.draw_stars(pass),
            Draw::Lights => {
                // What the hybrid scene's thin pass covers, to hide them
                // by (a texel of nothing otherwise); the splat, which
                // draws them too, has its own.
                pass.set_bind_group(1, &self.targets.lamps_group, &[]);
                self.draw_lamps(pass)
            }
            Draw::DepthPrime | Draw::Compose | Draw::Edges | Draw::ThinMask | Draw::EdgeJumps => {
                pass.set_bind_group(0, &self.layouts.empty, &[]);
                let group = match draw {
                    Draw::DepthPrime => &self.targets.prime_group,
                    Draw::Compose => &self.targets.compose_group,
                    Draw::ThinMask => &self.targets.mask_group,
                    Draw::EdgeJumps => &self.targets.jumps_group,
                    _ => &self.targets.edges_group,
                };
                pass.set_bind_group(1, group, &[]);
                self.draw_triangle(pass)
            }
            Draw::Tonemap => {
                pass.set_bind_group(0, &self.layouts.empty, &[]);
                pass.set_bind_group(1, &self.targets.tonemap_group, &[]);
                self.draw_triangle(pass)
            }
            Draw::Meter => {
                pass.set_bind_group(1, &self.targets.meter_read_group, &[]);
                self.draw_triangle(pass)
            }
            Draw::MeterCells => {
                pass.set_bind_group(0, &self.tables.cloud_frame, &[]);
                pass.set_bind_group(1, &self.targets.meter_cells_group, &[]);
                self.draw_triangle(pass)
            }
            Draw::Rain => self.draw_rain(pass),
            Draw::Clouds | Draw::RainClouds => {
                pass.set_bind_group(0, &self.tables.cloud_frame, &[]);
                pass.set_bind_group(1, &self.targets.clouds_group, &[]);
                self.draw_triangle(pass)
            }
            Draw::CloudResolve | Draw::RainResolve => {
                pass.set_bind_group(0, &self.tables.cloud_frame, &[]);
                pass.set_bind_group(1, &self.targets.resolve_group, &[]);
                self.draw_triangle(pass)
            }
            Draw::RainCells | Draw::RainMap => {
                pass.set_bind_group(0, &self.tables.cloud_frame, &[]);
                pass.set_bind_group(1, if draw == Draw::RainMap { &self.tables.rain_map } else { &self.tables.cloud_shadow }, &[]);
                self.draw_triangle(pass)
            }
            Draw::SunShadow => {
                pass.set_bind_group(1, &self.tables.cloud_shadow, &[]);
                self.draw_triangle(pass)
            }
            Draw::GlareSplat => {
                pass.set_bind_group(1, &self.targets.meter_group, &[]);
                self.draw_lamps(pass)
            }
            Draw::GlareSum => {
                pass.set_bind_group(0, &self.tables.cloud_frame, &[]);
                pass.set_bind_group(1, &self.targets.glare_sum_group, &[]);
                self.draw_triangle(pass)
            }
            _ if let Some(level) = draw.glare_level() => {
                pass.set_bind_group(0, &self.layouts.empty, &[]);
                pass.set_bind_group(1, &self.targets.glare_groups[level - 1], &[]);
                self.draw_triangle(pass)
            }
            _ => self.draw_triangle(pass),
        }
    }

    /// Sorts the triangles of the tiles drawn that are partly water, at
    /// the strides their quadrants are drawn at, where they were last
    /// sorted at others (`Shores`).
    fn prepare_shores(&mut self, terrain: &[crate::TileDraw]) {
        for draw in terrain {
            let Some(tile) = self.tiles.get_mut(&draw.key) else {
                continue;
            };
            if tile.triangle_waters.is_empty() || tile.shores.as_ref().is_some_and(|(strides, _)| *strides == draw.strides) {
                continue;
            }
            let quadrants = draw.strides.iter().enumerate().filter_map(|(quadrant, stride)| {
                let n = STRIDES.iter().position(|s| s == stride)?;
                let (all, waters) = (&terrain::index_lists()[n], &tile.triangle_waters[n]);
                let (per, count) = (all.len() / 4, waters.len() / 4);
                Some((&all[quadrant * per..(quadrant + 1) * per], &waters[quadrant * count..(quadrant + 1) * count]))
            });
            let split = terrain::split_triangles(&quadrants.collect::<Vec<_>>());
            let indices = self.queue.buffer(&self.device, "shore indices", bytemuck::cast_slice(&split.indices), wgpu::BufferUsages::INDEX);
            let shores = Shores { indices, open: split.open, land: split.land, end: split.indices.len() as u32 };
            if let Some((_, old)) = tile.shores.replace((draw.strides, shores)) {
                self.queue.destroy(&old.indices);
            }
        }
    }

    /// Where the terrain's tiles and the pavement's chunks drawn are from
    /// the camera, and the roads and the land on them.
    fn place_tiles(&mut self, view: &View) {
        for draw in &view.terrain {
            let Some(tile) = self.tiles.get(&draw.key) else { continue };
            // The roads the bind group has, which are the draw's unless
            // their table has gone since.
            let roads = draw.roads.filter(|roads| tile.roads == Some(roads.key));
            let uniform = TileUniform {
                offset: (tile.origin - view.camera_pos).as_vec3().extend(0.0).to_array(),
                road_place: roads.map_or([1.0, 1.0, 0.0, 0.0], |roads| roads.place),
                road_metres: roads.map_or([1.0; 4], |roads| [roads.metres[0], roads.metres[1], roads.metres[2], 0.0]),
                land: self.land.place(draw.land),
            };
            self.slots.set(tile.slot, bytemuck::bytes_of(&uniform));
        }
        for draw in &view.pavement {
            let Some(level) = self.pavement.get(&draw.key) else { continue };
            let Some(chunk) = level.chunks.get(draw.chunk) else { continue };
            let below = level.below;
            let field = chunk.field.and_then(|key| self.pavement.get(&key)?.field.as_ref());
            let roads = draw.roads.filter(|roads| chunk.roads == Some(roads.key));
            let [east, north] = chunk.grid_per_metre;
            let uniform = PavementUniform {
                tile: TileUniform {
                    offset: (chunk.origin - view.camera_pos).as_vec3().extend(below).to_array(),
                    road_place: roads.map_or([1.0, 1.0, 0.0, 0.0], |roads| roads.place),
                    road_metres: roads.map_or([1.0; 4], |roads| [roads.metres[0], roads.metres[1], roads.metres[2], 0.0]),
                    land: [1.0, 0.0, 0.0, 0.0],
                },
                grid_east: [east[0], east[1], east[2], 0.0],
                grid_north: [north[0], north[1], north[2], 0.0],
                // The airport's far field, whether what is drawn is its far
                // mesh or hands over to it, and whether there is one.
                field_origin: field.map_or([0.0; 4], |f| (f.origin - view.camera_pos).as_vec3().extend(f.grid[2]).to_array()),
                field_east: field.map_or([0.0; 4], |f| [f.east[0], f.east[1], f.east[2], f.grid[0]]),
                field_north: field.map_or([0.0; 4], |f| [f.north[0], f.north[1], f.north[2], f.grid[1]]),
                field_size: [
                    field.map_or(0.0, |f| f.grid[3]),
                    field.map_or(0.0, |f| f.grid[4]),
                    if draw.far || level.field.is_some() { 1.0 } else { 0.0 },
                    if field.is_some() { 1.0 } else { 0.0 },
                ],
            };
            self.slots.set(chunk.slot, bytemuck::bytes_of(&uniform));
        }
        self.slots.write(&self.queue);
    }

    /// The quadrants of the terrain's tiles of one kind (`Quadrants`).
    /// Whether any of the terrain drawn has open water: the triangles
    /// `draw_terrain` draws for `Quadrants::Open`.
    fn open_water_drawn(&self, view: &View) -> bool {
        view.terrain.iter().filter_map(|draw| Some((draw, self.tiles.get(&draw.key)?))).any(|(draw, tile)| {
            match tile.shores.as_ref().filter(|(strides, _)| *strides == draw.strides) {
                Some((_, shores)) => shores.open > 0,
                None => (0..4).any(|quadrant| tile.water[quadrant].all && STRIDES.contains(&draw.strides[quadrant])),
            }
        })
    }

    fn draw_terrain(&self, pass: &mut wgpu::RenderPass, view: &View, kind: Quadrants) -> Drawn {
        let mut drawn = Drawn::default();
        for draw in &view.terrain {
            let Some(tile) = self.tiles.get(&draw.key) else {
                continue;
            };
            // A tile partly water: its triangles sorted, three draws.
            let shores = tile.shores.as_ref().filter(|(strides, _)| *strides == draw.strides).map(|(_, shores)| shores);
            let drawn_here = |quadrant: usize| match kind {
                Quadrants::Land => !tile.water[quadrant].all,
                Quadrants::Open => tile.water[quadrant].all,
                Quadrants::Shore => false,
                Quadrants::All => true,
            };
            if shores.is_none() && !(0..4).any(drawn_here) {
                continue;
            }
            pass.set_bind_group(1, &tile.bind_group, &[]);
            pass.set_vertex_buffer(0, tile.vertices.slice(..));
            if let Some(shores) = shores {
                // The land's triangles as land, the open water's as
                // water, the shore's as both.
                let range = match kind {
                    Quadrants::Land => shores.open..shores.land,
                    Quadrants::Open => 0..shores.open,
                    Quadrants::Shore => shores.land..shores.end,
                    Quadrants::All => 0..shores.end,
                };
                if !range.is_empty() {
                    pass.set_index_buffer(shores.indices.slice(..), wgpu::IndexFormat::Uint32);
                    drawn.triangles += (range.end - range.start) as u64 / 3;
                    pass.draw_indexed(range, 0, 0..1);
                    drawn.draw_calls += 1;
                }
                continue;
            }
            for (quadrant, stride) in draw.strides.iter().enumerate() {
                let Some(n) = STRIDES.iter().position(|s| s == stride) else {
                    continue;
                };
                if !drawn_here(quadrant) {
                    continue;
                }
                let (indices, per_quadrant) = &self.tile_indices[n];
                let start = quadrant as u32 * per_quadrant;
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(start..start + per_quadrant, 0, 0..1);
                drawn.draw_calls += 1;
                drawn.triangles += *per_quadrant as u64 / 3;
            }
        }
        drawn
    }

    /// Each run of a chunk's squares in one draw, each square's pavement
    /// and then its paint over it: a square's paint lies on its own
    /// pavement, the triangles of the lattice it is cut into being the
    /// square's (`landmark_paving`). A paint's blur that reaches over a
    /// square's edge is drawn under the next square's pavement where that
    /// is drawn after it: a pixel at most, where paint crosses the edge.
    /// Or, `depth_only`, those it says to draw for their depth before the
    /// terrain (`Draw::PavementDepth`): the pavement alone. A fringe
    /// covers no pixel whole, and paint none that its pavement does not.
    fn draw_pavement(&self, pass: &mut wgpu::RenderPass, view: &View, depth_only: bool, apart: Option<&Pipelines>) -> Drawn {
        let mut drawn = Drawn::default();
        let chunks: Vec<(&crate::pavement::Draw, &PavedChunk, &PavementRuns)> = view
            .pavement
            .iter()
            .zip(&self.pavement_runs)
            .filter(|(draw, _)| !depth_only || draw.depth)
            .filter_map(|(draw, runs)| Some((draw, self.pavement.get(&draw.key)?.chunks.get(draw.chunk)?, runs)))
            .collect();
        // The skirts first, so that none covers the paint beside it.
        let lists: &[fn(&PavedChunk) -> &Vec<u32>] = if depth_only { &[|c| &c.body] } else { &[|c| &c.skirts, |c| &c.all] };
        // Whose pipeline is set, by `draw` first.
        let mut set = Draw::Pavement;
        for ((n, list), &(draw, chunk, runs)) in lists.iter().enumerate().flat_map(|list| chunks.iter().map(move |chunk| (list, chunk))) {
            let of = list(chunk);
            let whole = [(of[draw.squares[0]]..of[draw.squares[1]], Draw::Pavement)];
            // The skirts, which reach lower than their squares, as `Pavement`.
            let runs = if apart.is_some() && n > 0 { &runs[..] } else { &whole };
            for (k, (range, by)) in runs.iter().filter(|(range, _)| !range.is_empty()).enumerate() {
                if let Some(pipelines) = apart.filter(|_| set != *by) {
                    pass.set_pipeline(pipelines.of(*by));
                    set = *by;
                }
                if k == 0 {
                    pass.set_bind_group(1, &chunk.bind_group, &[]);
                    pass.set_vertex_buffer(0, chunk.vertices.slice(..));
                    pass.set_index_buffer(chunk.indices.slice(..), wgpu::IndexFormat::Uint32);
                }
                drawn.triangles += range.len() as u64 / 3;
                pass.draw_indexed(range.clone(), 0, 0..1);
                drawn.draw_calls += 1;
            }
        }
        drawn
    }

    /// Whether the pavement no shadow may lie on is drawn apart: not
    /// where it is counted or shows its paint's cover, and not at night,
    /// which has no shadows and a shader of its own.
    fn shades_pavement_apart(&self, pipelines: &Pipelines) -> bool {
        std::ptr::eq(pipelines, &self.pipelines)
            && self.paint_cover == PaintShown::Lit
            && !matches!(self.tuning.light, Daylight::Night | Daylight::Dark)
            && [Draw::PavementClear, Draw::PavementSharp].iter().all(|draw| pipelines.pipelines.contains_key(draw))
    }

    /// Each pavement draw in runs, by which draw shades them as `Pavement`
    /// would with the least work (`shadow::Lit`): square by square, and
    /// those near and not clear whole part by part.
    fn find_pavement_runs(&self, view: &View, lit: &shadow::Lit) -> Vec<PavementRuns> {
        view
            .pavement
            .iter()
            .map(|draw| {
                let mut runs = PavementRuns::default();
                let Some(chunk) = self.pavement.get(&draw.key).and_then(|level| level.chunks.get(draw.chunk)) else { return runs };
                let offset = (chunk.origin - view.camera_pos).as_vec3();
                let vertical = chunk.origin.normalize().as_vec3();
                let by = |ground: &shadow::Bounds| match lit.shadows(&ground.from_camera(offset, vertical, view.ground.up)) {
                    shadow::Shadows::None => Draw::PavementClear,
                    shadow::Shadows::Sharp => Draw::PavementSharp,
                    shadow::Shadows::Soft => Draw::Pavement,
                };
                // A few triangles are drawn with those before them where
                // those are drawn with no less: another draw costs more.
                let work = |by: Draw| [Draw::PavementClear, Draw::PavementSharp, Draw::Pavement].iter().position(|draw| *draw == by);
                let mut add = |range: std::ops::Range<u32>, by: Draw| match runs.last_mut() {
                    _ if range.is_empty() => {}
                    Some((last, was)) if last.end == range.start && (*was == by || (range.len() < 3 * FEW_PAVED && work(*was) > work(by))) => last.end = range.end,
                    _ => runs.push((range, by)),
                };
                for n in draw.squares[0]..draw.squares[1] {
                    if chunk.all[n] == chunk.all[n + 1] {
                        continue;
                    }
                    let whole = by(&chunk.squares[n]);
                    if whole == Draw::PavementClear || chunk.parts[n].is_empty() || lit.far(offset + chunk.squares[n].centre, chunk.squares[n].radius) {
                        add(chunk.all[n]..chunk.all[n + 1], whole);
                        continue;
                    }
                    let mut from = chunk.all[n];
                    for part in &chunk.parts[n] {
                        add(from..part.end, by(&part.about));
                        from = part.end;
                    }
                }
                runs
            })
            .collect()
    }

    /// How many of a landmark's indices, from its first, are of bodies that
    /// `Draw::LandmarkLarge` draws: those at least `BODY_PIXELS` across where
    /// the landmark is farthest from the camera, so that all of a body is
    /// drawn in one way.
    fn large_indices(&self, landmark: &Landmark, view: &View) -> u32 {
        if !hybrid() {
            return 0;
        }
        let far = (landmark.origin - view.camera_pos + landmark.bounds.0.as_dvec3()).length() + f64::from(landmark.bounds.1);
        let pixel = 2.0 * f64::from(view.fov_y * 0.5).tan() / f64::from(self.picture.1);
        let least = (f64::from(BODY_PIXELS) * pixel * far) as f32;
        landmark.bodies.iter().rfind(|body| body.0 >= least).map_or(0, |body| body.1)
    }

    /// The landmarks drawn one by one: their `large` bodies, or the rest.
    fn draw_landmarks(&self, pass: &mut wgpu::RenderPass, view: &View, large: bool) -> Drawn {
        let mut drawn = Drawn::default();
        for key in &view.landmarks {
            let Some(landmark) = self.landmarks.get(key).filter(|landmark| !self.is_batched(*key, landmark)) else { continue };
            let (first, count) = (self.landmark_arena.held[key].indices.0, landmark.casting.first);
            let split = self.large_indices(landmark, view);
            let (first, count) = if large { (first, split) } else { (first + split, count - split) };
            if count == 0 {
                continue;
            }
            pass.set_bind_group(1, &landmark.bind_group, &[]);
            pass.set_vertex_buffer(0, self.landmark_arena.vertices.slice(..));
            pass.set_index_buffer(self.landmark_arena.indices.slice(..), wgpu::IndexFormat::Uint32);
            let instances = if let Some(placed) = &landmark.placed {
                pass.set_vertex_buffer(1, placed.buffer.slice(INSTANCE_PREFIX as u64 * INSTANCE_BYTES..));
                placed.count
            } else {
                pass.set_vertex_buffer(1, self.identity_placements.slice(..));
                1
            };
            pass.draw_indexed(first..first + count, 0, 0..instances);
            drawn.draw_calls += 1;
            drawn.triangles += u64::from(instances) * u64::from(count) / 3;
        }
        drawn
    }

    /// Whether a landmark is drawn together with the others of its kind.
    fn is_batched(&self, key: u64, landmark: &Landmark) -> bool {
        landmark.batched && !self.landmark_lamps.contains_key(&(key >> 8))
    }

    /// The placed landmarks of the view drawn together (`Draw::Placed`):
    /// those with nothing of their own to draw them by, their uniform's
    /// offset the same as their tile's in the arena.
    fn prepare_placed(&mut self, view: &View) {
        let (plants, others) = view.landmarks.iter().filter(|key| self.landmarks.get(key).is_some_and(|l| self.is_batched(**key, l))).partition(|key| self.landmarks[key].placed.as_ref().unwrap().prototypes[0].plants);
        self.placed[VEGETATION].seen = Some((view.camera_pos, view.camera_rot, (view.fov_y * 0.5).tan()));
        self.prepare_batch(view, plants, VEGETATION);
        self.prepare_batch(view, others, OTHERS);
    }

    fn prepare_batch(&mut self, view: &View, keys: Vec<u64>, which: usize) {
        let eye = crate::cull::Eye::new(view.camera_pos, view.camera_rot, view.fov_y, self.picture);
        // The angle of a pixel of the detail that levels are chosen for.
        let judged = eye.pixel / self.landmarks_detail;
        let hybrid = hybrid();
        let chosen = (which == VEGETATION).then_some((eye, self.landmarks_detail, hybrid));
        if keys == self.placed[which].keys && chosen == self.placed[which].chosen {
            return;
        }
        // Each prototype in each of its shapes, in each again for its large
        // trees (`Draw::PlantsLarge`), then for its nearest (`Placed::near`)
        // and last for its farthest (`Draw::PlantsFar`); the prototypes in the order of their first.
        use crate::thin::Drawn;
        let mut prototypes: Vec<(std::sync::Arc<Prototype>, Vec<PlacedShape>)> = Vec::new();
        // The runs of plants in sight: how near, the prototype and the shape
        // of it, the landmark, the placements, and how thinned out.
        let mut plants: Vec<(f32, usize, usize, u64, std::ops::Range<u32>, Part)> = Vec::new();
        for key in &keys {
            let landmark = &self.landmarks[key];
            let placed = landmark.placed.as_ref().unwrap();
            // Where each of its prototypes is among all, once one is drawn.
            let mut places = [None; 16];
            let mut place = |which: usize, prototypes: &mut Vec<(std::sync::Arc<Prototype>, Vec<PlacedShape>)>| {
                *places[which].get_or_insert_with(|| {
                    let prototype = &placed.prototypes[which];
                    prototypes.iter().position(|(p, _)| p.like == prototype.like).unwrap_or_else(|| {
                        prototypes.push((prototype.clone(), (0..2 * prototype.shapes.len() + 2).map(|_| PlacedShape::default()).collect()));
                        prototypes.len() - 1
                    })
                })
            };
            if which == OTHERS {
                let n = place(0, &mut prototypes);
                prototypes[n].1[0].whole(*key, 0..placed.count, &placed.records);
                continue;
            }
            let offset = (landmark.origin - eye.camera).as_vec3();
            // The view grows a sphere by a share of its distance
            // (`Eye::sees`), a twentieth of the radius at most.
            if !eye.sees(offset + landmark.bounds.0, 1.05 * landmark.bounds.1) {
                continue;
            }
            let up = landmark.origin.normalize().as_vec3();
            for (group, &Stretch { ref range, prototype: which, across, tall }) in landmark.caster_groups.iter().zip(&placed.runs) {
                let centre = offset + group.centre;
                let near = (centre.length() - group.radius - crate::cull::STEP_OFF).max(1.0);
                if !eye.sees(centre, group.radius) {
                    continue;
                }
                let (start, end) = (range.start, range.end);
                let prototype = &placed.prototypes[which];
                let thin = if prototype.crown {
                    let down = (centre.dot(up).abs() / centre.length().max(1.0)).min(1.0);
                    match crate::thin::drawn((end - start) as usize, 2.0 * across / (near * judged), tall, down, placed.near_crown, placed.halved) {
                        Drawn::Whole => None,
                        Drawn::Thinned(thin) => Some(thin),
                        Drawn::Gone => continue,
                    }
                } else {
                    None
                };
                let n = place(which, &mut prototypes);
                let coarsest = |across: f32, near: f32| prototype.shapes.iter().rposition(|shape| shape.error * across <= SHAPE_ERROR * near * judged).unwrap_or(0);
                // A thinned tree is a few pixels wide.
                let shape = if thin.is_some() { prototype.shapes.len() - 1 } else { coarsest(across, near) };
                let large = |across: f32, far: f32| hybrid && 2.0 * across >= PLANT_PIXELS * far * eye.pixel;
                if thin.is_some() || shape + 1 == prototype.shapes.len() && 2.0 * across < FAR_PLANT * near * eye.pixel {
                    let far = 2 * prototype.shapes.len() + 1;
                    plants.push((near, n, far, *key, start..end, thin.map_or(Part::Whole, Part::Thinned)));
                    continue;
                }
                if shape + 1 == prototype.shapes.len() && !large(across, near) {
                    plants.push((near, n, shape, *key, start..end, Part::Whole));
                    continue;
                }
                // Near, each tree by itself: a run holds small trees beside
                // large ones, and some behind the camera.
                let mut parts = [0u32; 2 * SHAPES + 1];
                for (i, record) in placed.records[start as usize..end as usize].iter().enumerate() {
                    let [x, y, tall] = record.scale;
                    let middle = offset + Vec3::from(record.translation) + 0.5 * tall * up;
                    let around = x.max(y).hypot(0.5 * tall);
                    if eye.sees(middle, around) {
                        let near = (middle.length() - around - crate::cull::STEP_OFF).max(1.0);
                        // A little before the shader raises its first bump.
                        let bumpy = hybrid && prototype.near.is_some() && 2.0 * x > 0.95 * NEAR_PLANT * middle.length() * eye.pixel;
                        let part = if bumpy { 2 * prototype.shapes.len() } else { coarsest(x.max(y), near) + if large(x.min(y), middle.length()) { prototype.shapes.len() } else { 0 } };
                        parts[part] |= 1 << i;
                    }
                }
                for (shape, part) in parts.into_iter().enumerate().filter(|(_, part)| *part != 0) {
                    plants.push((near, n, shape, *key, start..end, Part::Some(part)));
                }
            }
        }
        // The nearest first, and the finest shapes before the coarser, which
        // are farther: a wood then hides most of its own trees before they
        // are shaded.
        plants.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, n, shape, key, range, part) in &plants {
            let (shape, held) = (&mut prototypes[*n].1[*shape], &self.landmarks[key].placed.as_ref().unwrap().records);
            match part {
                Part::Whole => shape.whole(*key, range.clone(), held),
                Part::Thinned(thin) => shape.thinned(*key, range.clone(), held, thin),
                Part::Some(trees) => shape.some(*key, range.clone(), held, *trees),
            }
        }
        let mut drawn: Vec<(usize, std::sync::Arc<Prototype>, PlacedShape)> = prototypes.into_iter().flat_map(|(prototype, shapes)| shapes.into_iter().enumerate().map(move |(n, drawn)| (n, prototype.clone(), drawn))).filter(|(_, _, drawn)| !drawn.records.is_empty()).collect();
        drawn.sort_by_key(|(n, prototype, _)| (*n != 2 * prototype.shapes.len(), *n));
        let batch = &mut self.placed[which];
        let bytes = drawn.iter().map(|(_, _, drawn)| drawn.records.len() as u64).sum::<u64>() * INSTANCE_BYTES;
        if bytes > 0 && batch.instances.as_ref().is_none_or(|b| b.size() < bytes) {
            if let Some(instances) = &batch.instances {
                self.queue.destroy(instances);
            }
            batch.instances = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("placed landmark instances"),
                size: bytes.next_power_of_two(),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
                mapped_at_creation: false,
            }));
        }
        batch.keys = keys;
        batch.chosen = chosen;
        batch.placed.clear();
        batch.runs.clear();
        let mut at = 0;
        for (n, prototype, drawn) in drawn {
            let shapes = &prototype.shapes;
            let bumpy = prototype.near.as_ref().filter(|_| n == 2 * shapes.len());
            let far = n == 2 * shapes.len() + 1;
            let level = if bumpy.is_some() { 0 } else if far { shapes.len() - 1 } else { n % shapes.len() };
            let shape = &shapes[level];
            let draw = if far {
                Draw::PlantsFar
            } else if n >= shapes.len() {
                Draw::PlantsLarge
            } else if prototype.plants {
                Draw::Plants
            } else {
                Draw::Placed
            };
            let first = self.landmark_arena.held.get(&prototype.key).map_or(0, |held| held.indices.0);
            let instances = drawn.records.len() as u32;
            self.queue.write_buffer(batch.instances.as_ref().unwrap(), u64::from(at) * INSTANCE_BYTES, bytemuck::cast_slice(&drawn.records));
            // A trunk is too thin for one sample.
            let end = if draw == Draw::PlantsLarge { shape.trunk } else { shape.indices.end };
            let crown = bumpy.cloned().unwrap_or(shape.indices.start..end);
            batch.placed.push(PlacedDraw { indices: first + crown.start..first + crown.end, at, instances, draw, shape: level });
            if end < shape.indices.end {
                batch.placed.push(PlacedDraw { indices: first + end..first + shape.indices.end, at, instances, draw: Draw::Plants, shape: level });
            }
            batch.runs.extend(drawn.runs);
            at += instances;
        }
    }

    fn draw_placed(&self, pass: &mut wgpu::RenderPass, wanted: Draw) -> Drawn {
        let mut drawn = Drawn::default();
        if !self.placed.iter().flat_map(|batch| &batch.placed).any(|draw| draw.draw == wanted) {
            return drawn;
        }
        let arena = &self.landmark_arena;
        pass.set_bind_group(1, &arena.bind_group, &[]);
        pass.set_vertex_buffer(0, arena.vertices.slice(..));
        pass.set_index_buffer(arena.indices.slice(..), wgpu::IndexFormat::Uint32);
        for (batch, draw) in self.placed.iter().flat_map(|batch| batch.placed.iter().map(move |draw| (batch, draw))).filter(|(_, draw)| draw.draw == wanted) {
            pass.set_vertex_buffer(1, batch.instances.as_ref().unwrap().slice(u64::from(draw.at) * INSTANCE_BYTES..));
            pass.draw_indexed(draw.indices.clone(), 0, 0..draw.instances);
            drawn.draw_calls += 1;
            drawn.triangles += u64::from(draw.instances) * draw.indices.len() as u64 / 3;
        }
        drawn
    }

    /// How near the camera the sun may light anything the frame draws, m:
    /// infinite if it lights nothing. No surface nearer takes a shadow, and
    /// a cascade whose place is all nearer is left empty.
    fn sunlit_from(&self, view: &View) -> f32 {
        if sunless(sun_elevation(view), view.ground.altitude, view.ground.radius) {
            return f32::INFINITY;
        }
        let nearest = view.ground_sunlit;
        // What flies in a fight, and the smoke, may be anywhere.
        if view.fight.is_some() || nearest <= 0.0 {
            return 0.0;
        }
        let sunlight = view.sunlight();
        let up = view.ground.up;
        let nearest = nearest.min(sunlight.nearest_in_ball((view.aircraft_pos - view.camera_pos).as_vec3() + view.aircraft_rot * self.aircraft.bounds.0, self.aircraft.bounds.1));
        let nearest = view.landmarks.iter().filter_map(|key| self.landmarks.get(key)).fold(nearest, |nearest, landmark| {
            let offset = (landmark.origin - view.camera_pos).as_vec3();
            if sunlight.nearest_in_ball(offset + landmark.bounds.0, landmark.bounds.1) >= nearest {
                return nearest;
            }
            let vertical = landmark.origin.normalize().as_vec3();
            landmark.merged_groups.groups.iter().fold(nearest, |nearest, group| {
                nearest.min(sunlight.nearest_of(&group.from_camera(offset, vertical, up)))
            })
        });
        view.bridges.iter().filter_map(|key| self.bridges.held.get(key)).fold(nearest, |nearest, held| {
            let offset = (held.origin - view.camera_pos).as_vec3();
            if sunlight.nearest_in_ball(offset + held.centre, held.around) >= nearest {
                return nearest;
            }
            held.cells.iter().filter(|cell| cell.count > 0).fold(nearest, |nearest, cell| nearest.min(sunlight.nearest_of(&cell.whole.from_camera(offset, cell.up, up))))
        })
    }

    fn prepare_casters(&mut self, view: &View, cascades: &[shadow::Cascade; shadow::CASCADES], floors: &[f32; shadow::CASCADES], sunlit_from: f32) {
        let pixel = crate::cull::Eye::new(view.camera_pos, view.camera_rot, view.fov_y, self.picture).pixel / self.landmarks_detail;
        let sight = shadow::Sight::new(view.sun.direction, view.camera_rot, (view.fov_y * 0.5).tan(), self.picture.0 as f32 / self.picture.1 as f32);
        for (layer, cascade) in cascades.iter().enumerate() {
            // With the sun down where the cascade shades, nothing casts.
            let lit = f64::from(sunlit_from) <= shadow::shaded_to(cascade) && shadow::sunlit(cascade, view.ground.up, view.ground.altitude, view.ground.radius + view.ground.height.max(MIN_HEIGHT), view.sun.direction, view.sun.radius);
            let texel = cascade.texel as f32;
            let reaches = |centre: Vec3, radius: f32| {
                shadow::casts_into(cascade, centre, radius + 4.0 * texel)
                    && sight.sees_shadow(cascade, centre, radius, f32::INFINITY)
            };
            // Those that either pass can draw, and where each is.
            let cast: Vec<(&u64, &Landmark, Vec3)> = view.cascaded[layer].iter().filter(|_| lit).filter_map(|key| {
                let landmark = self.landmarks.get(key)?;
                let offset = (landmark.origin - view.camera_pos).as_vec3();
                reaches(offset + landmark.bounds.0, landmark.bounds.1).then_some((key, landmark, offset))
            }).collect();
            // What each of the two passes draws: what casts whole, and faintly.
            // With the shape that each run casts with.
            let mut placed: [Vec<(u64, usize, usize, std::ops::Range<u32>)>; 2] = Default::default();
            let mut keys: [Vec<u64>; 2] = Default::default();
            // GONE in parts.wgsl and WHOLE in landmark_shadow.wgsl.
            let covered = |group: &CasterGroup| [group.widest >= 0.999 * texel, group.thinnest < texel && group.widest >= texel / 16.0];
            for &(key, landmark, offset) in &cast {
                let vertical = landmark.origin.normalize().as_vec3();
                let casts = |group: &CasterGroup| reaches(offset + group.centre, group.radius) && shadow::top(offset, group.centre, group.radius, group.high, vertical, view.ground.up) > floors[layer];
                let Some(instances) = landmark.placed.as_ref().filter(|_| !landmark.turbine) else {
                    let mut seen = [false; 2];
                    for group in &landmark.caster_groups {
                        let more = std::array::from_fn(|mode| covered(group)[mode] && !seen[mode]);
                        if more != [false; 2] && casts(group) {
                            seen = std::array::from_fn(|mode| seen[mode] || more[mode]);
                        }
                        if seen == [true; 2] { break; }
                    }
                    match &landmark.placed {
                        // The whole project shares one prototype. Only resolved
                        // silhouettes cast; issue at most one draw per cascade.
                        Some(instances) if seen[0] => placed[0].push((*key, 0, 0, 0..instances.count)),
                        Some(_) => {}
                        None => (0..2).filter(|&mode| seen[mode]).for_each(|mode| keys[mode].push(*key)),
                    }
                    continue;
                };
                for (group, run) in landmark.caster_groups.iter().zip(&instances.runs) {
                    let covered = covered(group);
                    if covered == [false; 2] || !casts(group) { continue; }
                    let prototype = &instances.prototypes[run.prototype];
                    let near = ((offset + group.centre).length() - group.radius - crate::cull::STEP_OFF).max(1.0);
                    if prototype.crown && crate::thin::gone(2.0 * run.across / (near * pixel), instances.near_crown) { continue; }
                    let (start, end) = (run.range.start, run.range.end);
                    let shape = prototype.shapes.iter().rposition(|shape| shape.error * run.across <= CASTER_ERROR[usize::from(layer >= SPARSE_FROM)] * texel).unwrap_or(0);
                    for (placed, _) in placed.iter_mut().zip(covered).filter(|(_, covered)| *covered) {
                        // Coalesce adjacent runs without changing draw order.
                        if let Some((_, _, _, range)) = placed.last_mut().filter(|(k, p, s, r)| k == key && *p == run.prototype && *s == shape && r.end == start) {
                            range.end = end;
                        } else {
                            placed.push((*key, run.prototype, shape, start..end));
                        }
                    }
                }
            }
            for (((mode, batch), placed), keys) in self.caster_batches[layer].iter_mut().enumerate().zip(placed).zip(keys) {
                // The runs of each prototype in one shape one after another, each
                // prototype's in the order they came, the prototypes in
                // the order of their first.
                let mut prototypes: Vec<(std::sync::Arc<Prototype>, usize, Vec<(u64, std::ops::Range<u32>)>)> = Vec::new();
                for (key, prototype, shape, range) in placed {
                    let prototype = &self.landmarks[&key].placed.as_ref().unwrap().prototypes[prototype];
                    match prototypes.iter_mut().find(|(p, s, _)| p.like == prototype.like && *s == shape) {
                        Some((_, _, runs)) => runs.push((key, range)),
                        None => prototypes.push((prototype.clone(), shape, vec![(key, range)])),
                    }
                }
                let runs: Vec<(u64, std::ops::Range<u32>)> = prototypes.iter().flat_map(|(_, _, runs)| runs.iter().cloned()).collect();
                let shapes = prototypes.iter().map(|(prototype, shape, _)| (prototype.like, *shape));
                if batch.runs != runs || !batch.placed.iter().map(|(prototype, shape, ..)| (prototype.like, *shape)).eq(shapes) {
                    batch.placed.clear();
                    let mut at = 0u32;
                    for (prototype, shape, runs) in &prototypes {
                        let count: u32 = runs.iter().map(|(key, range)| self.landmarks[key].placed.as_ref().unwrap().casting(range, layer).len() as u32).sum();
                        batch.placed.push((prototype.clone(), *shape, at, count));
                        at += count;
                    }
                    let bytes = u64::from(at) * INSTANCE_BYTES;
                    if bytes > 0 {
                        if batch.instances.as_ref().is_none_or(|b| b.size() < bytes) {
                            if let Some(instances) = &batch.instances {
                                self.queue.destroy(instances);
                            }
                            batch.instances = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                                label: Some("landmark cascade instances"),
                                size: bytes.next_multiple_of(65536),
                                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
                                mapped_at_creation: false,
                            }));
                        }
                        let encoder = self.copying.get_or_insert_with(|| self.device.create_command_encoder(&Default::default()));
                        let mut to = 0;
                        for (key, range) in &runs {
                            let placed = self.landmarks[key].placed.as_ref().unwrap();
                            let (from, range) = (&placed.buffer, placed.casting(range, layer));
                            let size = u64::from(range.end - range.start) * INSTANCE_BYTES;
                            encoder.copy_buffer_to_buffer(from, (INSTANCE_PREFIX as u64 + u64::from(range.start)) * INSTANCE_BYTES, batch.instances.as_ref().unwrap(), to, size);
                            to += size;
                        }
                    }
                    batch.runs = runs;
                }
                if batch.keys == keys { continue; }
                batch.keys = keys;
                // Each one's indices of parts that the map has whole, and the
                // others. The faint ones are multiplied into a map of few
                // bits, whose rounding their order changes: they keep the
                // landmark's own.
                let split = |key: &u64| {
                    let casting = &self.landmarks[key].casting;
                    let own = self.landmark_arena.held[key].indices.0;
                    let first = own + casting.first;
                    if mode == 1 {
                        return (own..own, own..first);
                    }
                    let whole = if layer < crate::bridges::WHOLE_CASCADES { first + casting.whole(texel) } else { first };
                    (first..whole, whole..first + casting.count())
                };
                let (whole, rest): (Vec<_>, Vec<_>) = batch.keys.iter().map(split).unzip();
                let count = |runs: &[std::ops::Range<u32>]| runs.iter().map(|run| run.len() as u32).sum::<u32>();
                batch.first = 0;
                batch.whole = count(&whole);
                batch.count = batch.whole + count(&rest);
                if let [whole] = &whole[..] {
                    batch.first = whole.start;
                } else if batch.count > 0 {
                    let bytes = u64::from(batch.count) * 4;
                    if batch.packed.as_ref().is_none_or(|b| b.size() < bytes) {
                        if let Some(packed) = &batch.packed {
                            self.queue.destroy(packed);
                        }
                        batch.packed = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("landmark cascade indices"),
                            size: bytes.next_multiple_of(4096),
                            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::INDEX,
                            mapped_at_creation: false,
                        }));
                    }
                    let runs = [whole, rest].concat();
                    copy_runs(&self.device, &mut self.copying, &self.landmark_arena.indices, &runs, batch.packed.as_ref().unwrap(), 0);
                }
            }
        }
    }

    /// How high the landmarks drawn into the cascades reach
    /// (`prepare_casters`).
    fn caster_heights(&self, view: &View, heights: &mut shadow::Heights) {
        // Each once, however many cascades draw it: whole, or some of its
        // runs of instances.
        let batches = || self.caster_batches.iter().flatten();
        let whole = batches().flat_map(|batch| &batch.keys).map(|&key| (key, 0, usize::MAX));
        let runs = batches().flat_map(|batch| &batch.runs).map(|(key, range)| {
            let held = &self.landmarks[key].placed.as_ref().unwrap().runs;
            (*key, held.partition_point(|run| run.range.end <= range.start), held.partition_point(|run| run.range.start < range.end))
        });
        let mut casters: Vec<(u64, usize, usize)> = whole.chain(runs).collect();
        casters.sort_unstable();
        // Where cascades draw runs in common, those once.
        casters.dedup_by(|next, held| {
            let common = next.0 == held.0 && next.1 <= held.2;
            if common {
                held.2 = held.2.max(next.2);
            }
            common
        });
        for (key, first, end) in casters {
            let landmark = &self.landmarks[&key];
            let offset = (landmark.origin - view.camera_pos).as_vec3();
            let vertical = landmark.origin.normalize().as_vec3();
            for group in landmark.merged_groups.runs(first, end) {
                heights.add(&group.from_camera(offset, vertical, view.ground.up));
            }
        }
    }

    /// Whether a cascade's pass draws nothing (`draw_casters`,
    /// `draw_bridge_casters`, `Tuning::leaves_out`).
    fn cascade_empty(&self, layer: u32) -> bool {
        let landmarks = self.caster_batches[layer as usize].iter().all(|batch| batch.count == 0 && batch.placed.is_empty());
        let bridges = self.bridges.casters.get(layer as usize).is_none_or(|casters| casters.ranges.is_empty());
        let left_out = [Draw::LandmarkWholeShadow, Draw::LandmarkShadow, Draw::TreesShadow, Draw::LandmarkFaint, Draw::BuildingsFrontShadow, Draw::BuildingsShadow, Draw::BridgesShadow].iter().all(|&d| self.tuning.leaves_out(d));
        left_out || (landmarks && bridges)
    }

    fn draw_casters(&self, pass: &mut wgpu::RenderPass, layer: u32, draw: Draw) -> Drawn {
        if self.bridges.casters[layer as usize].full {
            return Drawn::default();
        }
        let batch = &self.caster_batches[layer as usize][usize::from(draw == Draw::LandmarkFaint)];
        let mine = |prototype: &Prototype| match draw {
            Draw::LandmarkWholeShadow => false,
            Draw::LandmarkFaint => true,
            _ => prototype.crown == (draw == Draw::TreesShadow),
        };
        let merged = match draw {
            Draw::LandmarkWholeShadow => 0..batch.whole,
            Draw::TreesShadow => 0..0,
            _ => batch.whole..batch.count,
        };
        if merged.is_empty() && !batch.placed.iter().any(|(prototype, ..)| mine(prototype)) { return Drawn::default(); }
        let arena = &self.landmark_arena;
        pass.set_bind_group(1, &arena.bind_group, &[]);
        pass.set_vertex_buffer(0, arena.vertices.slice(..));
        // The cascade, the same for every instance (a stride of 0).
        pass.set_vertex_buffer(2, self.cascade_numbers.slice(u64::from(layer) * 4..));
        let mut drawn = Drawn::default();
        if !merged.is_empty() {
            let indices = if batch.keys.len() == 1 { &arena.indices } else { batch.packed.as_ref().unwrap() };
            pass.set_vertex_buffer(1, self.identity_placements.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(batch.first + merged.start..batch.first + merged.end, 0, 0..1);
            drawn = Drawn { draw_calls: 1, triangles: merged.len() as u64 / 3 };
        }
        for &(ref prototype, shape, at, instances) in batch.placed.iter().filter(|(prototype, ..)| mine(prototype)) {
            pass.set_vertex_buffer(1, batch.instances.as_ref().unwrap().slice(u64::from(at) * INSTANCE_BYTES..));
            pass.set_index_buffer(arena.indices.slice(..), wgpu::IndexFormat::Uint32);
            let first = self.landmark_arena.held[&prototype.key].indices.0;
            let indices = prototype.shapes[shape].indices.clone();
            pass.draw_indexed(first + indices.start..first + indices.end, 0, 0..instances);
            drawn.draw_calls += 1;
            drawn.triangles += indices.len() as u64 * u64::from(instances) / 3;
        }
        drawn
    }

    /// For each cascade that bridges cast into, the tiles whose shadows
    /// can reach the part of the view in it (`Bridges::casters`). Their
    /// ranges are copied together when they change, so that each cascade
    /// stays one draw. `floors`: `shadow::shades_above` of each. `heights` is
    /// given how high they reach.
    fn prepare_bridge_casters(&mut self, view: &View, cascades: &[shadow::Cascade; shadow::CASCADES], floors: &[f32; shadow::CASCADES], heights: &mut shadow::Heights, sunlit_from: f32) {
        let b = &mut self.bridges;
        let elevation = view.sun.direction.dot(view.ground.up).asin();
        let sight = shadow::Sight::new(view.sun.direction, view.camera_rot, (view.fov_y * 0.5).tan(), self.picture.0 as f32 / self.picture.1 as f32);
        // Whether each cell of each tile casts into any.
        let mut cells: Vec<Vec<bool>> = vec![Vec::new(); b.casting.len()];
        for (layer, casters) in b.casters.iter_mut().enumerate() {
            let cascade = &cascades[layer];
            // Those with nothing thinner than a texel, and the others
            // (`Casters::ranges`).
            let mut kinds: [Vec<std::ops::Range<u32>>; 2] = Default::default();
            let mut tiles = Vec::new();
            let mut casting: Vec<crate::covers::Casting> = Vec::new();
            // The tiles chosen for this cascade (`View::bridge_cascaded`).
            let cast: ids::KeySet<u64> = view.bridge_cascaded[layer].iter().copied().collect();
            // With the sun down where the cascade shades, nothing casts.
            if f64::from(sunlit_from) <= shadow::shaded_to(cascade) && shadow::sunlit(cascade, view.ground.up, view.ground.altitude, view.ground.radius + view.ground.height.max(MIN_HEIGHT), view.sun.direction, view.sun.radius) {
                // Of the tiles chosen for the cascade
                // (`View::bridge_cascaded`), a tile casts into it if it is
                // within the cascade's cube, or near enough for its shadow to reach
                // it: as far as its tallest thing (`Mesh::tallest`:
                // `TALLEST` for decks, a tile of buildings its tallest's)
                // throws a shadow at this sun. Of those, only the tiles
                // whose shadows reach the view are drawn, and not those
                // all where a finer cascade serves alone
                // (`shadow::needs`). A tile of buildings is judged cell by
                // cell, and of each cell only the buildings at least
                // `CUT_TEXELS` across in every way are drawn
                // (`Cell::bands`, thickest first): a part thinner than a
                // texel across the sunlight is left out of the map's
                // depth anyway (`widened` in parts.wgsl, `WHOLE` in
                // landmark_shadow.wgsl).
                let mut add = |held: &crate::bridges::Held, whole: bool, range: std::ops::Range<u32>| {
                    if range.is_empty() {
                        return;
                    }
                    if tiles.last() != Some(&held.made) {
                        tiles.push(held.made);
                    }
                    let ranges = &mut kinds[usize::from(!whole)];
                    match ranges.last_mut().filter(|r| r.end == range.start) {
                        Some(last) => last.end = range.end,
                        None => ranges.push(range),
                    }
                };
                for (i, key) in b.casting.iter().enumerate().filter(|(_, key)| cast.contains(key)) {
                    let held = &b.held[key];
                    let (tile, end) = (held.indices.0, held.indices.0 + held.indices.1);
                    if end == tile {
                        continue;
                    }
                    let offset = (held.origin - view.camera_pos).as_vec3();
                    let length = shadow::shadow_length(held.tallest, elevation);
                    let needs = |centre: Vec3, radius: f32| shadow::needs(cascades, layer, offset + centre, radius, length, &sight);
                    let high = |cell: &crate::bridges::Cell| cell.whole.reaches_above(floors[layer], offset, cell.up, view.ground.up);
                    if !needs(held.centre, held.around) || !held.cells.iter().any(high) {
                        continue;
                    }
                    let casts = &mut cells[i];
                    casts.resize(held.cells.len(), false);
                    if held.cells.len() < 2 {
                        casts.fill(true);
                        add(held, false, tile..end);
                        casting.push(crate::covers::Casting { offset, tile, centre: held.centre, radius: held.radius, up: Vec3::ZERO, tall: &[], ranges: [tile..tile, tile..end] });
                        continue;
                    }
                    for (n, cell) in held.cells.iter().enumerate() {
                        // Houses cast only into the finer cascades
                        // (`HOUSE_CASCADES`).
                        if cell.count == 0 || (layer >= crate::bridges::HOUSE_CASCADES && cell.thickest <= crate::HOUSE_THICKNESS) || !needs(cell.centre, cell.radius) || !high(cell) {
                            continue;
                        }
                        casts[n] = true;
                        let from = tile + cell.offset;
                        let (count, whole) = cell.cast(cascade.texel, crate::bridges::CUT_TEXELS[layer]);
                        let whole = if layer < crate::bridges::WHOLE_CASCADES { whole } else { 0 };
                        add(held, true, from..from + whole);
                        add(held, false, from + whole..from + count);
                        casting.push(crate::covers::Casting { offset, tile, centre: cell.centre, radius: cell.radius, up: cell.up, tall: held.tall.get(n).map_or(&[], |tall| tall), ranges: [from..from + whole, from + whole..from + count] });
                    }
                }
            }
            (casters.open, casters.full) = if layer < crate::covers::OPEN_CASCADES {
                crate::covers::open(&casting, &crate::covers::Map::new(cascade.light, self.tuning.cascade_size), self.read_cascades[layer], layer < crate::covers::COVERED_CASCADES)
            } else {
                (None, false)
            };
            casters.whole = kinds[0].len();
            let ranges = kinds.concat();
            if casters.tiles == tiles && casters.ranges == ranges {
                continue;
            }
            casters.tiles = tiles;
            casters.ranges = ranges;
            if casters.ranges.len() < 2 {
                continue;
            }
            let count: u32 = casters.ranges.iter().map(|r| r.len() as u32).sum();
            let bytes = u64::from(count) * 4;
            if casters.packed.as_ref().is_none_or(|p| p.size() < bytes) {
                if let Some(packed) = &casters.packed {
                    self.queue.destroy(packed);
                }
                casters.packed = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("bridge cascade indices"),
                    size: bytes.next_multiple_of(65536),
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::INDEX,
                    mapped_at_creation: false,
                }));
            }
            copy_runs(&self.device, &mut self.copying, &b.indices, &casters.ranges, casters.packed.as_ref().unwrap(), 0);
        }
        for (key, casts) in b.casting.iter().zip(&cells) {
            let held = &b.held[key];
            let offset = (held.origin - view.camera_pos).as_vec3();
            for cell in held.cells.iter().zip(casts).filter(|(_, casts)| **casts).map(|(cell, _)| cell) {
                // Near enough for it to matter where in the cell they are.
                let far = heights.far(offset + cell.centre, cell.radius);
                for lump in if far { std::slice::from_ref(&cell.whole) } else { &cell.lumps[..] } {
                    heights.add(&lump.from_camera(offset, cell.up, view.ground.up));
                }
            }
        }
    }

    /// The buildings with nothing thinner than a texel, or the bridges and
    /// the other buildings, drawn into one cascade of the shadow maps: the
    /// tiles chosen for it (`prepare_bridge_casters`).
    fn draw_bridge_casters(&self, pass: &mut wgpu::RenderPass, layer: u32, draw: Draw) -> Drawn {
        let b = &self.bridges;
        let Some(casters) = b.casters.get(layer as usize) else {
            return Drawn::default();
        };
        let indices = |ranges: &[std::ops::Range<u32>]| ranges.iter().map(|r| r.len() as u32).sum::<u32>();
        if let Some(open) = &casters.open {
            let ranges = &open[match draw {
                Draw::BuildingsFrontShadow => 0,
                Draw::BuildingsShadow => 1,
                _ => 2,
            }];
            if ranges.is_empty() {
                return Drawn::default();
            }
            pass.set_bind_group(1, &b.bind_group, &[]);
            pass.set_vertex_buffer(0, b.vertices.slice(..));
            pass.set_index_buffer(b.indices.slice(..), wgpu::IndexFormat::Uint32);
            ranges.iter().for_each(|range| pass.draw_indexed(range.clone(), 0, layer..layer + 1));
            return Drawn { draw_calls: ranges.len() as u32, triangles: u64::from(indices(ranges)) / 3 };
        }
        // Packed, the ones after the others.
        let (first, last) = casters.ranges.split_at(casters.whole);
        let (before, ranges) = match draw {
            Draw::BuildingsFrontShadow => return Drawn::default(),
            Draw::BuildingsShadow => (0, first),
            _ => (indices(first), last),
        };
        let (buffer, range) = match (ranges, &casters.ranges[..]) {
            ([], _) => return Drawn::default(),
            (_, [range]) => (&b.indices, range.clone()),
            _ => (casters.packed.as_ref().unwrap(), before..before + indices(ranges)),
        };
        pass.set_bind_group(1, &b.bind_group, &[]);
        pass.set_vertex_buffer(0, b.vertices.slice(..));
        pass.set_index_buffer(buffer.slice(..), wgpu::IndexFormat::Uint32);
        let triangles = range.len() as u64 / 3;
        pass.draw_indexed(range, 0, layer..layer + 1);
        Drawn { draw_calls: 1, triangles }
    }

    /// The tiles of decks drawn (`pack`).
    fn draw_bridges(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        let b = &self.bridges;
        if b.drawn.count == 0 {
            return Drawn::default();
        }
        pass.set_bind_group(1, &b.bind_group, &[]);
        pass.set_vertex_buffer(0, b.vertices.slice(..));
        pass.set_index_buffer(b.drawn.buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..b.drawn.count, 0, 0..1);
        Drawn { draw_calls: 1, triangles: b.drawn.count as u64 / 3 }
    }

    /// The buildings drawn one way (`Split`), or nothing where none is.
    fn draw_buildings(&self, pass: &mut wgpu::RenderPass, section: Section) -> Drawn {
        let b = &self.bridges;
        let section = &b.split.sections[section as usize];
        if section.indices == 0 {
            return Drawn::default();
        }
        pass.set_bind_group(1, &b.bind_group, &[]);
        pass.set_vertex_buffer(0, b.vertices.slice(..));
        pass.set_index_buffer(b.split.buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(section.range.clone(), 0, 0..1);
        Drawn { draw_calls: 1, triangles: section.indices as u64 / 3 }
    }

    /// As `draw_buildings`; with none, a triangle that covers nothing. The
    /// GPU's driver finishes a pipeline the first time it draws with it,
    /// which in flight was a frame of 30 to 60 ms on an RTX 3060 as the
    /// first building grew large; so it draws with it from the start.
    fn draw_buildings_always(&self, pass: &mut wgpu::RenderPass, section: Section) -> Drawn {
        if self.bridges.split.sections[section as usize].indices > 0 {
            return self.draw_buildings(pass, section);
        }
        pass.set_bind_group(1, &self.bridges.bind_group, &[]);
        pass.set_vertex_buffer(0, self.bridges.vertices.slice(..));
        pass.set_index_buffer(self.no_triangle.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..3, 0, 0..1);
        Drawn { draw_calls: 1, triangles: 0 }
    }

    fn draw_aircraft(&self, pass: &mut wgpu::RenderPass, indices: std::ops::Range<u32>) -> Drawn {
        pass.set_bind_group(1, &self.aircraft.bind_group, &[]);
        pass.set_vertex_buffer(0, self.aircraft.vertices.slice(..));
        pass.set_index_buffer(self.aircraft.indices.slice(..), wgpu::IndexFormat::Uint32);
        let triangles = indices.len() as u64 / 3;
        pass.draw_indexed(indices, 0, 0..1);
        Drawn { draw_calls: 1, triangles }
    }

    /// The flyers in the picture, but for their propellers' blades: a disc
    /// each stands for an enemy's (`combat::Look::Disc`).
    fn draw_flyers(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        let Some(fight) = self.fight.as_ref().filter(|f| !f.seen.is_empty()) else { return Drawn::default() };
        pass.set_vertex_buffer(0, self.aircraft.vertices.slice(..));
        pass.set_index_buffer(self.aircraft.indices.slice(..), wgpu::IndexFormat::Uint32);
        for &n in &fight.seen {
            pass.set_bind_group(1, &fight.flyers[n].1, &[]);
            pass.draw_indexed(0..self.aircraft.body_count, 0, 0..1);
        }
        let n = fight.seen.len();
        Drawn { draw_calls: n as _, triangles: n as u64 * u64::from(self.aircraft.body_count) / 3 }
    }

    /// Each rotor's disc, an instance each (aircraft.wgsl, `ROTOR`).
    fn draw_rotors(&self, pass: &mut wgpu::RenderPass, hidden_by: bool) -> Drawn {
        const SEGMENTS: u32 = 48;
        pass.set_bind_group(1, &self.aircraft.bind_group, &[]);
        if hidden_by {
            // What the thin pass covers, which hides a disc behind it.
            pass.set_bind_group(2, &self.targets.lamps_group, &[]);
        }
        let rotors = self.aircraft.rotors.len() as u32;
        pass.draw(0..6 * SEGMENTS, 0..rotors);
        Drawn { draw_calls: 1, triangles: (2 * SEGMENTS * rotors) as u64 }
    }

    /// The draws a frame may ask for: those that wait for a fight once it
    /// has begun.
    fn draws(&self) -> Vec<Draw> {
        DRAWS.into_iter().filter(|draw| self.fight.is_some() || !(waits(*draw) && OF_COMBAT.contains(draw))).filter(|draw| self.rain.is_some() || !(waits(*draw) && OF_RAIN.contains(draw))).collect()
    }

    /// Begins making aside the pipelines of those of `draws` that waited,
    /// each for this light and for those it is drawn otherwise in.
    fn begin(&mut self, draws: &[Draw]) -> Making {
        let light = self.tuning.light;
        let wanted = draws.iter().copied().filter(|&draw| waits(draw)).flat_map(|draw| std::iter::once((draw, light.variant(draw))).chain(variants_beside(draw, light)));
        let mut making = Vec::new();
        for (draw, light) in wanted {
            self.made_since += 1;
            let (pipelines, aside) = make_aside(&self.device, &self.layouts, self.config.format, &self.shaders, draw, Tuning { light, ..self.tuning }, None);
            match pipelines {
                Ok(pipelines) => making.push((light, pipelines, crate::aside::spawn(aside))),
                Err(error) => self.fail(format!("the pipeline of {}: {error}", draw.name())),
            }
        }
        making
    }

    /// Keeps those of `making` that are made, and returns the rest.
    fn arrived(&mut self, making: Making) -> Making {
        let mut rest = Vec::new();
        for (light, made, mut aside) in making {
            match aside.take() {
                None => rest.push((light, made, aside)),
                Some(Ok(pipeline)) => {
                    for (draw, entry) in made_aside(made, pipeline) {
                        if self.tuning.light.variant(draw) == light {
                            self.pipelines.pipelines.insert(draw, entry);
                        } else {
                            self.spare.insert((draw, light), entry);
                        }
                    }
                }
                Some(Err(error)) => self.fail(format!("a pipeline made aside: {error}")),
            }
        }
        rest
    }

    /// Makes ready what a view's rain draws, as `prepare_fight` does.
    fn prepare_rain(&mut self, view: &View, view_proj: Mat4) {
        if !view.clouds.as_ref().is_some_and(crate::clouds::rains) {
            if let Some(rain) = &mut self.rain {
                (rain.drops, rain.clouds) = (0, false);
            }
            return;
        }
        if self.rain.is_none() {
            let making = self.begin(&OF_RAIN);
            self.rain = Some(RainDrawn { instances: instance_buffer(&self.device, 65536), drops: 0, clouds: false, making });
            self.counting.pipelines = None;
            self.note("it can rain".into());
        }
        let making = std::mem::take(&mut self.rain.as_mut().expect("made above").making);
        let making = self.arrived(making);
        let drops = view.rain.map_or_else(Vec::new, |rain| crate::rain::instances(&rain, view.camera_pos, view.ground.up, view.utc, view_proj, self.picture));
        let rain = self.rain.as_mut().expect("made above");
        rain.making = making;
        rain.clouds = [Draw::RainCells, Draw::RainMap, Draw::RainClouds, Draw::RainResolve].iter().all(|draw| self.pipelines.pipelines.contains_key(draw));
        rain.drops = drops.len() as u32;
        put(&self.device, &self.queue, &mut rain.instances, bytemuck::cast_slice(&drops));
    }

    /// Two triangles for each drop.
    fn draw_rain(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        let Some(rain) = self.rain.as_ref().filter(|rain| rain.drops > 0) else { return Drawn::default() };
        pass.set_bind_group(0, &self.layouts.empty, &[]);
        pass.set_bind_group(1, &self.targets.tonemap_group, &[]);
        pass.set_vertex_buffer(0, rain.instances.slice(..));
        pass.draw(0..6, 0..rain.drops);
        Drawn { draw_calls: 1, triangles: 2 * u64::from(rain.drops) }
    }

    /// Makes ready what a view's fight draws: at the first, its meshes,
    /// and its pipelines if they waited for it (`make_aside`); then each
    /// frame's instances. Whether there is a fight, and the rectangle its
    /// effects fall in, if any do.
    fn prepare_fight(&mut self, view: &View, model: Mat4, view_proj: Mat4) -> (bool, Option<[f32; 4]>) {
        let Some(shown) = &view.fight else {
            if let Some(fight) = &mut self.fight {
                (fight.balloons, fight.targets, fight.sprites) = (0, 0, 0);
                fight.seen.clear();
            }
            return (false, None);
        };
        if self.fight.is_none() {
            let making = self.begin(&OF_COMBAT);
            self.fight = Some(FightDrawn::new(&self.device, &self.queue, making));
            self.counting.pipelines = None;
            self.note("Air Combat begins".into());
        }
        let making = std::mem::take(&mut self.fight.as_mut().expect("made above").making);
        let making = self.arrived(making);
        let fight = self.fight.as_mut().expect("made above");
        fight.making = making;
        // The flyers' nodes, to the axes of the view's own aircraft, which
        // the shader takes them from (`Frame::model`).
        let (aircraft, own) = (&self.aircraft, model.inverse());
        fight.seen.clear();
        for (n, flyer) in shown.flyers.iter().enumerate() {
            if n == fight.flyers.len() {
                let buffer = self.queue.buffer(&self.device, "flyer", bytemuck::bytes_of(&aircraft.liveries[usize::from(flyer.enemy)]), wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
                let entries = [wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }];
                let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("flyer"), layout: &self.layouts.aircraft_group, entries: &entries });
                fight.flyers.push((buffer, group, flyer.enemy));
            }
            let (buffer, _, enemy) = &mut fight.flyers[n];
            if std::mem::replace(enemy, flyer.enemy) != flyer.enemy {
                self.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&aircraft.liveries[usize::from(flyer.enemy)]));
            }
            let place = Mat4::from_rotation_translation(flyer.rot, (flyer.pos - view.camera_pos).as_vec3());
            if crate::combat::in_picture(view_proj, place.transform_point3(aircraft.bounds.0), aircraft.bounds.1) {
                let nodes: Vec<[[f32; 4]; 4]> = flyer.nodes.iter().take(aircraft.node_count).map(|node| (own * place * *node).to_cols_array_2d()).collect();
                self.queue.write_buffer(buffer, 0, bytemuck::cast_slice(&nodes));
                fight.seen.push(n);
            }
        }
        let (targets, balloons) = crate::combat::target_instances(shown, view.camera_pos);
        let (sprites, rect) = crate::combat::sprite_instances(shown, view.camera_pos, view_proj, self.picture);
        (fight.balloons, fight.targets, fight.sprites) = (balloons, targets.len() as u32, sprites.len() as u32);
        put(&self.device, &self.queue, &mut fight.target_instances, bytemuck::cast_slice(&targets));
        put(&self.device, &self.queue, &mut fight.sprite_instances, bytemuck::cast_slice(&sprites));
        (true, (!sprites.is_empty()).then_some(rect))
    }

    /// Nothing more is drawn: `failure`.
    fn fail(&self, message: String) {
        self.failure.lock().expect("the failure is only set").get_or_insert(Failure { kind: FailureKind::Error, message });
    }

    /// The balloons, then the zeppelins.
    fn draw_targets(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        let Some(fight) = self.fight.as_ref().filter(|f| f.targets > 0) else { return Drawn::default() };
        pass.set_vertex_buffer(0, fight.vertices.slice(..));
        pass.set_vertex_buffer(1, fight.target_instances.slice(..));
        pass.set_index_buffer(fight.indices.slice(..), wgpu::IndexFormat::Uint32);
        [(fight.balloon.clone(), 0..fight.balloons), (fight.zeppelin.clone(), fight.balloons..fight.targets)].into_iter().filter(|(_, instances)| !instances.is_empty()).fold(Drawn::default(), |drawn, (mesh, instances)| {
            let triangles = u64::from(mesh.end - mesh.start) / 3 * instances.len() as u64;
            pass.draw_indexed(mesh, 0, instances);
            Drawn { draw_calls: drawn.draw_calls + 1, triangles: drawn.triangles + triangles }
        })
    }

    /// Two triangles for each tracer, flash and puff.
    fn draw_effects(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        let Some(fight) = self.fight.as_ref().filter(|f| f.sprites > 0) else { return Drawn::default() };
        pass.set_bind_group(1, &self.targets.lamps_group, &[]);
        pass.set_vertex_buffer(0, fight.sprite_instances.slice(..));
        pass.draw(0..6, 0..fight.sprites);
        Drawn { draw_calls: 1, triangles: 2 * u64::from(fight.sprites) }
    }

    /// The roadway lights of the landmark numbered `landmark` in the list
    /// of landmarks: they light its deck.
    pub fn set_landmark_lamps(&mut self, landmark: u64, lamps: crate::landmark::Lamps) {
        self.landmark_lamps.insert(landmark, lamps);
    }

    /// The luminance of a lit window, cd/m², in the regional buildings
    /// about the landmark numbered `landmark` in the list of landmarks:
    /// its hospital windows have it (`WARD`, landmark.wgsl).
    pub fn set_landmark_window(&mut self, landmark: u64, luminance: f32) {
        self.landmark_windows.insert(landmark, luminance);
    }

    /// Puts this frame's lights in their buffer, growing it if they do
    /// not fit.
    fn write_lamps(&mut self, lamps: &[Lamp]) {
        let needed = (lamps.len() * size_of::<LampVertex>()) as u64;
        if needed > self.lamps.size() {
            self.queue.destroy(&std::mem::replace(&mut self.lamps, lamp_buffer(&self.device, lamps.len().next_power_of_two())));
        }
        let vertices: Vec<LampVertex> = lamps.iter().map(lamp_vertex).collect();
        if !vertices.is_empty() {
            self.queue.write_buffer(&self.lamps, 0, bytemuck::cast_slice(&vertices));
        }
        self.lamp_count = lamps.len() as u32;
    }

    /// Two triangles for each light drawn as a point.
    fn draw_lamps(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        if self.lamp_count == 0 {
            return Drawn::default();
        }
        pass.set_vertex_buffer(0, self.lamps.slice(..));
        pass.draw(0..6, 0..self.lamp_count);
        Drawn {
            draw_calls: 1,
            triangles: 2 * self.lamp_count as u64,
        }
    }

    /// Two triangles for each star.
    fn draw_stars(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        pass.set_vertex_buffer(0, self.stars.slice(..));
        pass.draw(0..6, 0..self.star_count);
        Drawn {
            draw_calls: 1,
            triangles: 2 * self.star_count as u64,
        }
    }

    /// One triangle that covers the target.
    fn draw_triangle(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        pass.draw(0..3, 0..1);
        Drawn {
            draw_calls: 1,
            triangles: 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A landmark's parts of every shape, a triangle each: those that a map
    /// is said to have whole are whole by the rule of `widened`
    /// (parts.wgsl) from any side, and each triangle casts once.
    #[test]
    fn a_landmarks_part_taken_as_whole_is_as_wide_as_a_texel_from_every_side() {
        let sizes: Vec<f32> = (0..9).map(|n| 0.02 * 10f32.powf(n as f32 / 2.5)).collect();
        let mut vertices: Vec<crate::landmark::Vertex> = Vec::new();
        for (n, &x) in sizes.iter().enumerate() {
            for &y in &sizes {
                for &z in &sizes {
                    // Turned each its own way, some with a slanted section.
                    let turn = glam::Quat::from_euler(glam::EulerRot::ZYX, 0.7 * n as f32, 3.1 * y, 5.3 * z);
                    let slant = [0.0, 0.4, 1.2][vertices.len() / 3 % 3];
                    let part = crate::landmark::Vertex { reach_right: (turn * Vec3::X * x).into(), reach_up: (turn * Vec3::new(slant * y, y, 0.0)).into(), place: [1.0, 1.0, z], ..Zeroable::zeroed() };
                    vertices.extend([part; 3]);
                }
            }
        }
        let indices: Vec<u32> = (0..vertices.len() as u32).collect();
        let (order, bands) = casting_order(&vertices, &indices);
        let casting = Casting { first: indices.len() as u32, bands };
        assert_eq!(casting.count(), casting.first);
        let mut held = order.clone();
        held.sort_unstable();
        assert_eq!(held, indices);

        let cover = |v: &crate::landmark::Vertex, sight: Vec3, texel: f32| {
            let (right, up) = (Vec3::from(v.reach_right), Vec3::from(v.reach_up));
            let axis = up.cross(right).normalize();
            let thin = axis.cross(sight).normalize();
            let long = sight.cross(thin);
            let section = |way: Vec3| right.dot(way).abs() + up.dot(way).abs();
            let (thick, across, along) = (section(thin), section(long), v.place[2] * axis.dot(long).abs());
            let widen = (0.5 * texel / thick).max(1.0);
            let lengthen = ((0.5 * texel - along) / across).max(1.0);
            (along + across) / (along + lengthen * across) / widen
        };
        let sights: Vec<Vec3> = (0..64).map(|n| (2.4 * n as f32, 1.0 - (n as f32 + 0.5) / 32.0)).map(|(turn, z)| (turn.cos() * (1.0 - z * z).sqrt(), turn.sin() * (1.0 - z * z).sqrt(), z).into()).collect();
        let mut taken = 0;
        for texel in [0.024, 0.146, 0.878, 5.27, 23.4] {
            let whole = casting.whole(texel) as usize;
            for &index in order[..whole].iter().step_by(3) {
                taken += 1;
                for &sight in &sights {
                    let part = &vertices[index as usize];
                    assert!(cover(part, sight, texel) > 0.999, "{part:?} at {texel} m along {sight}");
                }
            }
            // And no part is left out that is that wide.
            assert!(order[whole..].iter().step_by(3).all(|&i| half_thickness(&vertices[i as usize]) < 0.5 * texel));
        }
        assert!(taken > 1000, "{taken}");
    }

    /// A canvas wider or higher than a texture may be keeps its shape.
    #[test]
    fn a_canvas_fits_the_device() {
        assert_eq!(fitted((1280, 800), 8192), (1280, 800));
        assert_eq!(fitted((8192, 1), 8192), (8192, 1));
        assert_eq!(fitted((11520, 2160), 8192), (8192, 1536));
        assert_eq!(fitted((2160, 11520), 8192), (1536, 8192));
        assert_eq!(fitted((0, 0), 8192), (1, 1));
    }

    /// The statistics of a pipeline are between the lines with its name,
    /// though all the cores make the pipelines.
    #[test]
    fn pipelines_are_reported_one_at_a_time() {
        let said = std::sync::Mutex::new(Vec::new());
        let say = |line: &str| said.lock().unwrap().push(line.to_string());
        let (threads, each) = (8, 20);
        let start = std::sync::Barrier::new(threads);
        std::thread::scope(|scope| {
            for thread in 0..threads {
                let (say, start) = (&say, &start);
                scope.spawn(move || {
                    start.wait();
                    for n in 0..each {
                        let name = format!("{thread} | {n}");
                        reported(&name, say, || {
                            say(&format!("vertex {name}"));
                            std::thread::yield_now();
                            say(&format!("pixel {name}"));
                        });
                    }
                });
            }
        });
        let said = said.into_inner().unwrap();
        assert_eq!(said.len(), threads * each * 4);
        for lines in said.chunks(4) {
            let name = lines[0].strip_prefix("ezfs pipeline: ").expect("a pipeline's first line");
            assert_eq!(lines[1..], [format!("vertex {name}"), format!("pixel {name}"), format!("ezfs pipeline made: {name}")]);
        }
    }

    /// The draws of Air Combat have the same shaders in every light: in the
    /// dark their pipelines differ in their pass alone.
    #[test]
    fn a_fight_goes_on_as_the_light_changes() {
        for draw in OF_COMBAT {
            let defined = Daylight::ALL.map(|light| draw_defines(draw, false, PaintShown::Lit, Tuning { light, ..Tuning::default() }));
            assert!(defined.iter().all(|defines| *defines == defined[0]), "{draw:?}: {defined:?}");
        }
    }

    /// Where `sunless` leaves the shadows out, no point in view has any
    /// of the sun's disc above its horizon, from the ground to 40 km; and
    /// it does so at night, not at sunrise.
    #[test]
    fn no_point_in_view_is_sunlit_where_the_shadows_are_left_out() {
        let radius = 6.371e6;
        let arc = |height: f64| (radius / (radius + height)).acos();
        for altitude in [0.0, 2.0, 300.0, 3000.0, 12_000.0, 20_000.0, 40_000.0] {
            // The highest sun it leaves them out for, to a thousandth of a
            // degree.
            let last = (0..90_000).map(|n| -(n as f64 / 1000.0).to_radians()).find(|&e| sunless(e, altitude, radius)).expect("a night");
            for height in [0.0, 100.0, 1000.0, 4000.0, 8849.0, altitude] {
                // The furthest such a point is seen, towards the sun.
                let round = arc(altitude) + arc(height);
                assert!(last + round + 0.2725_f64.to_radians() < -arc(height), "a point {height} m up is sunlit, seen from {altitude} m");
            }
            assert!(!sunless(0.0, altitude, radius));
        }
        assert!(sunless(-7.0_f64.to_radians(), 300.0, radius), "nautical twilight near the ground");
        // Two points 40 km up see each other over two arcs of 6.4 degrees.
        assert!(sunless(-20.0_f64.to_radians(), 40_000.0, radius), "night at 40 km");
    }

    /// A run rejected by the shadow bounds must not contain a caster
    /// that could shade the camera view. Exercise all five cascades,
    /// nonuniform scale, rotation and runs crossing the final partial run.
    #[test]
    fn placed_runs_keep_every_shadow_that_can_reach_the_view() {
        let prototype = [CasterGroup { centre: Vec3::new(0., 0., 0.5), radius: 1., high: 1.5, low: -0.5, thinnest: 0.1, widest: 2. }];
        let placements: Vec<_> = (0..259).map(|i| crate::landmark::Placement {
            translation: [((i % 17) as f32 - 8.) * 100., (i / 17) as f32 * 70., -300.],
            ordinal: i,
            rotation: glam::Quat::from_rotation_y(i as f32 * 0.37).to_array(),
            scale: [2., 3., 12.],
        }).collect();
        let runs = placed_caster_groups(&placements, &prototype, Vec3::Z);
        assert_eq!(runs.len(), placements.len().div_ceil(PLACED_RUN));
        for sun in [Vec3::new(0.7, 0.3, 0.6).normalize(), Vec3::new(-0.8, 0.1, 0.1).normalize()] {
            for cascade in shadow::cascades(glam::DVec3::new(6378137., 0., 0.), sun) {
                let visible = |centre, radius| shadow::casts_into(&cascade, centre, radius + 4. * cascade.texel as f32)
                    && shadow::Sight::new(sun, glam::Quat::IDENTITY, 0.7, 16. / 9.).sees_shadow(&cascade, centre, radius, f32::INFINITY);
                for (i, p) in placements.iter().enumerate() {
                    let centre = Vec3::from(p.translation) + glam::Quat::from_array(p.rotation) * (Vec3::from(p.scale) * prototype[0].centre);
                    let run = &runs[i / PLACED_RUN];
                    assert!((centre - run.centre).length() + 12. <= run.radius + 0.001);
                    assert!(!visible(centre, 12.) || visible(run.centre, run.radius));
                }
            }
        }
    }

    /// Merged groups hold every group whole, and reach as high.
    #[test]
    fn merged_groups_hold_every_group() {
        let part = |i: usize, n: usize| ((i * n) % 97) as f32 * 8.0 - 388.0;
        let groups: Vec<_> = (0..500)
            .map(|i| CasterGroup { centre: Vec3::new(part(i, 5), part(i, 11), part(i, 29)), radius: 1.0 + (i % 40) as f32, high: part(i, 31), low: part(i, 31) - 1.0, thinnest: 0.1, widest: 2.0 })
            .collect();
        let merged = merged_groups(&groups);
        assert!(merged.len() < groups.len());
        for g in &groups {
            assert!(merged.iter().any(|m| (m.centre - g.centre).length() + g.radius <= m.radius + 0.001 && m.high >= g.high));
        }
    }

    /// The accounting at the iPhone's canvas (1170 by 2097, three device
    /// pixels to a CSS pixel), the gallery's 1280 by 720 and the user's
    /// Mac (3024 by 1726), each at the scale the fidelity would start
    /// at and at the canvas's size: printed with `--nocapture`.
    #[test]
    fn the_memory_of_three_canvases() {
        use crate::memory::{Group, sum, table};
        let canvases = [("iPhone", (1170, 2097), 3.0), ("gallery", (1280, 720), 1.0), ("Mac", (3024, 1726), 2.0)];
        for (name, canvas, ratio) in canvases {
            let start = crate::scale::bounds(canvas, ratio).start;
            for (scale, samples, clouded) in [(1.0, SceneSamples::Hybrid, true), (start, SceneSamples::Hybrid, true), (start, SceneSamples::One, true), (start, SceneSamples::Four, true)] {
                let items = account(canvas, scale, samples.tuning(Tuning::default()), clouded);
                println!("{name} {}x{} at {scale}, samples {}, clouds:\n{}", canvas.0, canvas.1, samples.name(), table(&items));
            }
        }
        // The picture's targets go with its pixels: at the hybrid's, 148
        // bytes a pixel and 32 more with clouds; with one sample, under 70.
        let per_pixel = |samples: SceneSamples, clouded: bool| {
            let items = account((2000, 2000), 1.0, samples.tuning(Tuning::default()), clouded);
            (sum(&items, Some(Group::Picture)) + sum(&items, Some(Group::Clouds))) as f64 / 4e6
        };
        let hybrid = per_pixel(SceneSamples::Hybrid, false);
        assert!((147.0..149.0).contains(&hybrid), "{hybrid}");
        // The clouds' and their history's 16 bytes each, and the march's
        // a block of 64 pixels.
        assert!((per_pixel(SceneSamples::Hybrid, true) - hybrid - 32.25).abs() < 0.01);
        let one = per_pixel(SceneSamples::One, false);
        assert!(one < 70.0, "{one}");
        // What does not go with the pixels: the cascades are most of it.
        let fixed = account((1, 1), 1.0, Tuning::default(), false);
        assert_eq!(sum(&fixed, Some(Group::Shadows)), 2048 * 2048 * (5 * 2 + 6) + 512 * 512 * 4 + 256 * 512 * 8);
    }

    /// What `account` counts of the picture's targets is what the
    /// renderer makes: both come of `TARGETS` and `Scene`; the scene a
    /// tuning would set is the one the statics hold for the default
    /// (the statics are not set here: other tests read them).
    #[test]
    fn the_default_tuning_s_scene_is_the_scene_held() {
        assert_eq!(Scene::now(), Scene::of(Tuning::default()));
    }

    /// The shaders as they are in the repository.
    fn shaders() -> Shaders {
        let mut shaders = Shaders::default();
        let files: [(&str, &str); 43] = [
            ("common", include_str!("../shaders/common.wgsl")),
            ("clouds", include_str!("../shaders/clouds.wgsl")),
            ("cloud_weather", include_str!("../shaders/cloud_weather.wgsl")),
            ("rain_along", include_str!("../shaders/rain_along.wgsl")),
            ("rain_map", include_str!("../shaders/rain_map.wgsl")),
            ("cloud_march", include_str!("../shaders/cloud_march.wgsl")),
            ("cloud_resolve", include_str!("../shaders/cloud_resolve.wgsl")),
            ("composite", include_str!("../shaders/composite.wgsl")),
            ("atmosphere", include_str!("../shaders/atmosphere.wgsl")),
            ("lut", include_str!("../shaders/lut.wgsl")),
            ("noise", include_str!("../shaders/noise.wgsl")),
            ("transmittance", include_str!("../shaders/transmittance.wgsl")),
            ("multiple_scattering", include_str!("../shaders/multiple_scattering.wgsl")),
            ("irradiance", include_str!("../shaders/irradiance.wgsl")),
            ("waves", include_str!("../shaders/waves.wgsl")),
            ("water", include_str!("../shaders/water.wgsl")),
            ("water_sky", include_str!("../shaders/water_sky.wgsl")),
            ("water_pass", include_str!("../shaders/water_pass.wgsl")),
            ("hybrid", include_str!("../shaders/hybrid.wgsl")),
            ("water_reflectance", include_str!("../shaders/water_reflectance.wgsl")),
            ("sky_view", include_str!("../shaders/sky_view.wgsl")),
            ("aerial_perspective", include_str!("../shaders/aerial_perspective.wgsl")),
            ("sun_shadow", include_str!("../shaders/sun_shadow.wgsl")),
            ("aircraft_shadow", include_str!("../shaders/aircraft_shadow.wgsl")),
            ("rotor_decal", include_str!("../shaders/rotor_decal.wgsl")),
            ("world", include_str!("../shaders/world.wgsl")),
            ("traffic", include_str!("../shaders/traffic.wgsl")),
            ("roads", include_str!("../shaders/roads.wgsl")),
            ("terrain", include_str!("../shaders/terrain.wgsl")),
            ("pavement", include_str!("../shaders/pavement.wgsl")),
            ("aircraft", include_str!("../shaders/aircraft.wgsl")),
            ("targets", include_str!("../shaders/targets.wgsl")),
            ("effects", include_str!("../shaders/effects.wgsl")),
            ("materials", include_str!("../shaders/materials.wgsl")),
            ("parts", include_str!("../shaders/parts.wgsl")),
            ("landmark", include_str!("../shaders/landmark.wgsl")),
            ("landmark_shadow", include_str!("../shaders/landmark_shadow.wgsl")),
            ("lights", include_str!("../shaders/lights.wgsl")),
            ("glare", include_str!("../shaders/glare.wgsl")),
            ("stars", include_str!("../shaders/stars.wgsl")),
            ("meter", include_str!("../shaders/meter.wgsl")),
            ("tonemap", include_str!("../shaders/tonemap.wgsl")),
            ("rain", include_str!("../shaders/rain.wgsl")),
        ];
        assert_eq!(files.map(|(name, _)| name), crate::SHADERS);
        for (name, source) in files {
            shaders.insert(name, source.into());
        }
        shaders
    }

    /// Every variant of the shaders is valid WGSL. The browser tests draw
    /// with them, which takes minutes; this takes none.
    #[test]
    fn the_shaders_are_valid_in_every_variant() {
        let shaders = shaders();
        for counting in [false, true] {
            for draw in DRAWS {
                match source(&shaders, draw, &defines(counting)) {
                    // What `shake` keeps is valid too.
                    Ok((shaken, _)) => validate(draw.name(), &shaken).map(|_| ()).unwrap_or_else(|e| panic!("counting {counting}, shaken: {e}")),
                    Err(e) => panic!("counting {counting}: {e}"),
                }
            }
        }
    }

    /// No shader of a draw has a variable that the Deck's driver puts in
    /// scratch memory. It does so with one of more than 256 bytes that is
    /// indexed by a value (Mesa, `ac_nir_lower_indirect_derefs` in
    /// src/amd/common/nir/ac_nir.c), and then sets that memory aside for
    /// every group of fragments, also where the shader does not reach the
    /// variable: fewer groups run at a time. The size alone is checked.
    /// Read a buffer or a uniform where its value is used.
    #[test]
    fn no_draw_needs_scratch_memory() {
        const SCRATCH: u32 = 256;
        let shaders = shaders();
        let mut failed = std::collections::BTreeSet::new();
        for draw in DRAWS {
            for light in [&[][..], &["DAY"], &["NIGHT"]] {
                let source = source(&shaders, draw, light).unwrap().0;
                let module = validate(draw.name(), &source).unwrap();
                let functions = module.functions.iter().map(|(_, f)| f).chain(module.entry_points.iter().map(|e| &e.function));
                for function in functions {
                    for (_, variable) in function.local_variables.iter() {
                        let size = module.types[variable.ty].inner.size(module.to_ctx());
                        if size > SCRATCH {
                            failed.insert(format!("{}: {} in {} has {size} bytes", draw.name(), variable.name.as_deref().unwrap_or("?"), function.name.as_deref().unwrap_or("?")));
                        }
                    }
                }
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// Every draw of triangles passes few enough vectors for the Deck's driver
    /// to drop those nobody sees (`CULLED_VECTORS`). A lamp is one square, which
    /// is nearly always seen.
    #[test]
    fn every_draw_s_unseen_triangles_can_be_dropped() {
        let shaders = shaders();
        let mut failed = std::collections::BTreeSet::new();
        for draw in DRAWS.into_iter().filter(|draw| !matches!(draw, Draw::Lights)) {
            for light in [&[][..], &["DAY"], &["NIGHT"]] {
                let module = validate(draw.name(), &source(&shaders, draw, light).unwrap().0).unwrap();
                for entry in module.entry_points.iter().filter(|e| e.stage == naga::ShaderStage::Vertex) {
                    let naga::TypeInner::Struct { members, .. } = &module.types[entry.function.result.as_ref().unwrap().ty].inner else { continue };
                    let numbers = |flat: bool| -> usize {
                        let passed = members.iter().filter(|m| matches!(m.binding, Some(naga::Binding::Location { interpolation, .. }) if (interpolation == Some(naga::Interpolation::Flat)) == flat));
                        passed.map(|m| module.types[m.ty].inner.size(module.to_ctx()) as usize / 4).sum()
                    };
                    let vectors = numbers(false).div_ceil(4) + numbers(true).div_ceil(4);
                    if vectors > CULLED_VECTORS {
                        failed.insert(format!("{} passes {vectors} vectors", draw.name()));
                    }
                }
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// Whether naga writes member `index` of struct `ty` for Metal as a
    /// packed vector (`packed_float3`): a three-component vector whose
    /// next member, or the struct's end, is less than 16 bytes after it.
    fn packed_member(module: &naga::Module, ty: naga::Handle<naga::Type>, index: usize) -> bool {
        match &module.types[ty].inner {
            naga::TypeInner::Struct { members, span } => {
                let member = &members[index];
                let next = members.get(index + 1).map_or(*span, |m| m.offset);
                matches!(module.types[member.ty].inner, naga::TypeInner::Vector { size: naga::VectorSize::Tri, .. }) && next - member.offset < 16
            }
            _ => false,
        }
    }

    /// Whether a value of type `ty` holds a packed vector anywhere.
    fn holds_packed(module: &naga::Module, ty: naga::Handle<naga::Type>) -> bool {
        match &module.types[ty].inner {
            naga::TypeInner::Struct { members, .. } => {
                (0..members.len()).any(|i| packed_member(module, ty, i) || holds_packed(module, members[i].ty))
            }
            naga::TypeInner::Array { base, .. } | naga::TypeInner::BindingArray { base, .. } => holds_packed(module, *base),
            _ => false,
        }
    }

    /// The module-scope constants that hold a packed vector. naga writes
    /// such a constant for Metal as `constant S c = S {metal::float3(..),
    /// ..};`, and a packed vector made from a `float3` is no constant
    /// expression to Apple's compiler: it refuses the stage with "cannot
    /// have global constructors (llvm.global_ctors)". Firefox on a Mac
    /// then has no pipeline. Put a three-component member where 16 bytes
    /// follow it: before a `vec4f`, or last.
    fn packed_constants(module: &naga::Module) -> Vec<String> {
        module
            .constants
            .iter()
            .filter(|(_, c)| holds_packed(module, c.ty))
            .map(|(_, c)| format!("the constant {} holds a packed three-component member, which Metal cannot make at compile time", c.name.as_deref().unwrap_or("?")))
            .collect()
    }

    /// The bit casts (`bitcast<vec3u>(v)`) of a packed vector
    /// (`packed_member`). naga writes the cast as `as_type<uint3>` of the
    /// packed vector, which Metal refuses: the two are "of different
    /// size". Firefox on a Mac then has no pipeline. Cast each component
    /// instead.
    fn packed_casts(module: &naga::Module, info: &naga::valid::ModuleInfo) -> Vec<String> {
        use naga::{Expression as E, TypeInner as T};
        let packed = |ty: naga::Handle<naga::Type>, index: u32| packed_member(module, ty, index as usize);
        let mut found = Vec::new();
        let functions = module.functions.iter().map(|(h, f)| (f, &info[h]));
        let entries = module.entry_points.iter().enumerate().map(|(i, e)| (&e.function, info.get_entry_point(i)));
        for (function, types) in functions.chain(entries) {
            // The struct a member is read from, by value or through a
            // pointer.
            let structure = |base: naga::Handle<naga::Expression>| match types[base].ty {
                naga::proc::TypeResolution::Handle(h) => match module.types[h].inner {
                    T::Pointer { base, .. } => Some(base),
                    _ => Some(h),
                },
                naga::proc::TypeResolution::Value(T::Pointer { base, .. }) => Some(base),
                _ => None,
            };
            for (_, expression) in function.expressions.iter() {
                let E::As { expr, convert: None, .. } = *expression else { continue };
                let mut operand = expr;
                if let E::Load { pointer } = function.expressions[operand] {
                    operand = pointer;
                }
                if let E::AccessIndex { base, index } = function.expressions[operand] {
                    if structure(base).is_some_and(|ty| packed(ty, index)) {
                        let name = function.name.as_deref().unwrap_or("?");
                        found.push(format!("in {name}, a bit cast of a packed three-component member, which Metal refuses"));
                    }
                }
            }
        }
        found
    }

    /// Every draw's shaders translate to Metal's shading language, as
    /// Firefox on a Mac translates them: naga's MSL back end with the
    /// options of wgpu-hal's Metal device (`load_shader` in
    /// wgpu-hal/src/metal/device.rs at gfx-rs/wgpu 4fe54b02, which
    /// Firefox 162 builds), for each Metal language version of an Apple
    /// silicon Mac. Chrome compiles the shaders with Tint instead: no
    /// browser test reaches this back end.
    ///
    /// Apple's Metal compiler, which reads the MSL text, is not on this
    /// machine. Of what it refuses, two faults are known and checked here
    /// (`packed_casts`, `packed_constants`). Not checked: the vertex pulling and the
    /// bindings, which need the pipeline's layouts. naga here is the
    /// crate's release; Firefox builds a later commit of the same line.
    /// With `--test_env=MSL_DUMP=<dir>`, each stage's MSL is written to
    /// that directory.
    #[test]
    fn the_shaders_translate_to_metal_as_firefox_translates_them() {
        use naga::back::msl;
        let shaders = shaders();
        let checks = naga::proc::BoundsCheckPolicies {
            index: naga::proc::BoundsCheckPolicy::Restrict,
            buffer: naga::proc::BoundsCheckPolicy::Restrict,
            image_load: naga::proc::BoundsCheckPolicy::Restrict,
            binding_array: naga::proc::BoundsCheckPolicy::Unchecked,
        };
        let mut failed = Vec::new();
        for draw in DRAWS {
            let (shaken, _) = source(&shaders, draw, &defines(false)).unwrap();
            let module = validate(draw.name(), &shaken).unwrap();
            let info = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::SHADER_FLOAT16_IN_FLOAT32 | naga::valid::Capabilities::MULTISAMPLED_SHADING,
            )
            .validate(&module)
            .unwrap();
            failed.extend(packed_casts(&module, &info).into_iter().chain(packed_constants(&module)).map(|at| format!("{}: {at}", draw.name())));
            for entry in &module.entry_points {
                // Metal 2.3 is macOS 11's, the first on Apple silicon;
                // 4.0 is macOS 26's.
                for lang_version in [(2, 3), (4, 0)] {
                    let options = msl::Options {
                        lang_version,
                        per_entry_point_map: Default::default(),
                        inline_samplers: Default::default(),
                        spirv_cross_compatibility: false,
                        fake_missing_bindings: true,
                        bounds_check_policies: checks,
                        zero_initialize_workgroup_memory: true,
                        force_loop_bounding: true,
                        task_dispatch_limits: None,
                        mesh_shader_primitive_indices_clamp: false,
                        emit_int_div_checks: true,
                        ray_query_initialization_tracking: false,
                    };
                    let pipeline = msl::PipelineOptions {
                        entry_point: Some((entry.stage, entry.name.clone())),
                        allow_and_force_point_size: false,
                        vertex_pulling_transform: false,
                        vertex_buffer_mappings: Vec::new(),
                        binding_array_length_map: Default::default(),
                    };
                    match msl::write_string(&module, &info, &options, &pipeline) {
                        Err(e) => failed.push(format!("{} {} MSL {lang_version:?}: {e:?}", draw.name(), entry.name)),
                        Ok((text, _)) => {
                            if let (Some(dir), (4, 0)) = (std::env::var_os("MSL_DUMP"), lang_version) {
                                let dir = std::path::PathBuf::from(dir);
                                std::fs::create_dir_all(&dir).unwrap();
                                std::fs::write(dir.join(format!("{} {}.metal", draw.name(), entry.name)), text).unwrap();
                            }
                        }
                    }
                }
            }
        }
        assert!(failed.is_empty(), "naga cannot write these for Metal:\n{}", failed.join("\n"));
    }

    /// No draw uses the noise yet, so it is checked by itself: it stands
    /// alone, and in front of any draw's shader it names nothing they do.
    #[test]
    fn the_noise_is_valid_alone_and_with_every_draw() {
        let shaders = shaders();
        let noise = shaders.get("noise").unwrap();
        validate("noise", noise).unwrap();
        // A draw that lists it already is checked with it as it is.
        for draw in DRAWS.into_iter().filter(|draw| !draw.sources().contains(&"noise")) {
            let rest: Vec<&str> = draw.sources().iter().map(|name| shaders.get(name).unwrap()).collect();
            let with = preprocess(&format!("{noise}\n{}", rest.join("\n")), &defines(false)).unwrap();
            validate(draw.name(), &with).unwrap();
        }
    }

    /// The uniforms are laid out as WGSL lays them out.
    /// Every draw's pipeline within WebGPU's default limits, which is all
    /// the renderer asks a device for (`Renderer::new`): what binds and
    /// what passes between stages, what a pass's targets take a sample,
    /// how large a uniform and a texture are.
    #[test]
    fn every_pipeline_is_within_webgpu_s_default_limits() {
        let limits = wgpu::Limits::defaults();
        let shaders = shaders();
        for &draw in &DRAWS {
            for stage in [wgpu::ShaderStages::VERTEX, wgpu::ShaderStages::FRAGMENT] {
                let (mut textures, mut samplers, mut uniforms, mut storage) = (0, 0, 0, 0);
                for &group in layout_groups(draw) {
                    for entry in group_entries(group).iter().filter(|e| e.visibility.contains(stage)) {
                        match entry.ty {
                            wgpu::BindingType::Texture { .. } => textures += 1,
                            wgpu::BindingType::Sampler(_) => samplers += 1,
                            wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, .. } => uniforms += 1,
                            wgpu::BindingType::Buffer { .. } => storage += 1,
                            _ => {}
                        }
                    }
                }
                let what = format!("{draw:?} in its {stage:?} stage");
                assert!(textures <= limits.max_sampled_textures_per_shader_stage, "{what}: {textures} textures");
                assert!(samplers <= limits.max_samplers_per_shader_stage, "{what}: {samplers} samplers");
                assert!(uniforms <= limits.max_uniform_buffers_per_shader_stage, "{what}: {uniforms} uniforms");
                assert!(storage <= limits.max_storage_buffers_per_shader_stage, "{what}: {storage} storage buffers");
            }
            assert!(layout_groups(draw).len() as u32 <= limits.max_bind_groups);
            // What the vertex shader passes to the fragment shader.
            let module = naga::front::wgsl::parse_str(&source(&shaders, draw, &[]).unwrap().0).unwrap();
            for entry in module.entry_points.iter().filter(|e| e.stage == naga::ShaderStage::Vertex) {
                let locations = match entry.function.result.as_ref().map(|r| &module.types[r.ty].inner) {
                    Some(naga::TypeInner::Struct { members, .. }) => {
                        members.iter().filter(|m| matches!(m.binding, Some(naga::Binding::Location { .. }))).count()
                    }
                    _ => 0,
                };
                assert!(locations as u32 <= limits.max_inter_stage_shader_variables, "{draw:?}: {locations} variables between stages");
            }
        }
        // A pass's colours, a sample of each.
        let surface = wgpu::TextureFormat::Bgra8Unorm;
        for pass in &PASSES {
            let bytes: u32 = pass.colors.iter().map(|&t| target_format(t, surface).0.target_pixel_byte_cost().unwrap_or(0)).sum();
            assert!(bytes <= limits.max_color_attachment_bytes_per_sample, "{}: {bytes} bytes a sample", pass.name);
            assert!(pass.colors.len() as u32 <= limits.max_color_attachments);
        }
        // The textures, at the largest picture the page may ask for.
        for desc in &TARGETS {
            let (w, h) = target_size(desc.target, 8192, 8192);
            assert!(w.max(h) <= limits.max_texture_dimension_2d, "{}: {w}x{h}", desc.label);
            assert!(desc.layers <= limits.max_texture_array_layers);
        }
        assert!(CLOUD_LOW.max(CLOUD_HIGH) <= limits.max_texture_dimension_3d);
        // The uniforms.
        for (name, size) in [
            ("frame", size_of::<FrameUniform>()),
            ("atmosphere", size_of::<AtmosphereUniform>()),
            ("aircraft", size_of::<AircraftUniform>()),
            ("cascades", size_of::<CascadesUniform>()),
            ("rotors", size_of::<RotorsUniform>()),
            ("clouds", size_of::<crate::clouds::Uniform>()),
            ("water", size_of::<crate::water::Uniform>()),
            ("waves", size_of::<crate::waves::Uniform>()),
            ("landmark", size_of::<crate::landmark::Uniform>()),
        ] {
            assert!(size as u64 <= limits.max_uniform_buffer_binding_size as u64, "the {name} uniform: {size} bytes");
        }
    }

    /// A setting of the tuning that changes a draw's shader changes the
    /// key its pipelines are made again by (`pipeline_key`,
    /// `Renderer::set_tuning`): each field of the tuning changed once,
    /// and as many as there are, so that a field added is tried too.
    /// The shader's sizes of a house are the renderer's.
    #[test]
    fn the_houses_sizes_are_the_shaders() {
        let wgsl = include_str!("../shaders/landmark.wgsl");
        let value = |name: &str| -> f32 {
            let line = wgsl.lines().find(|l| l.starts_with(&format!("const {name} = "))).unwrap_or_else(|| panic!("{name} in landmark.wgsl"));
            line.trim_end_matches(';').rsplit(' ').next().unwrap().parse().unwrap()
        };
        assert_eq!(value("HOUSE_THICKNESS"), crate::HOUSE_THICKNESS);
        assert_eq!(value("HOUSE"), crate::HOUSE);
        assert_eq!(value("HOUSE_DETAIL"), crate::HOUSE_DETAIL);
        assert_eq!(value("HOUSE_CHEAP"), crate::HOUSE_CHEAP);
    }

    #[test]
    fn the_far_city_is_calmed_by_day_alone() {
        let calm = |degrees: f64| far_calm(degrees.to_radians());
        assert_eq!([calm(90.0), calm(0.0), calm(-6.0), calm(-40.0)], [1.0, 1.0, 0.0, 0.0]);
        // The pass writes the mark that the shader reads.
        assert_eq!(FAR_MARK.a, 1.0 / 1024.0);
        assert!(include_str!("../shaders/hybrid.wgsl").contains("const FAR_MARK = 1.0 / 1024.0;"));
        // Through twilight there is no step that shows: a tenth of a degree
        // of the sun is 24 seconds or more to an eye that stands still.
        let steps: Vec<f64> = (0..=60).map(|n| calm(-f64::from(n) / 10.0)).collect();
        assert!(steps.windows(2).all(|w| w[0] >= w[1] && w[0] - w[1] < 0.03), "{steps:?}");
    }

    #[test]
    fn every_setting_that_changes_a_shader_changes_the_pipeline_key() {
        let base = Tuning::default();
        let shaders = shaders();
        let changed: Vec<(&str, Tuning)> = vec![
            ("coverage", Tuning { coverage: !base.coverage, ..base }),
            ("samples", Tuning { samples: 1, ..base }),
            ("cloud_half_steps", Tuning { cloud_half_steps: !base.cloud_half_steps, ..base }),
            ("no_cloud_history", Tuning { no_cloud_history: !base.no_cloud_history, ..base }),
            ("cloud_truth", Tuning { cloud_truth: !base.cloud_truth, ..base }),
            ("haze_truth", Tuning { haze_truth: !base.haze_truth, ..base }),
            ("no_cloud_resolve", Tuning { no_cloud_resolve: !base.no_cloud_resolve, ..base }),
            ("no_cloud_weather", Tuning { no_cloud_weather: !base.no_cloud_weather, ..base }),
            ("narrow", Tuning { narrow: 1, ..base }),
            ("hybrid", Tuning { hybrid: !base.hybrid, ..base }),
            ("no_edges", Tuning { no_edges: !base.no_edges, ..base }),
            ("solid_buildings", Tuning { solid_buildings: !base.solid_buildings, ..base }),
            ("houses_full", Tuning { houses_full: !base.houses_full, ..base }),
            ("depth_first", Tuning { depth_first: !base.depth_first, ..base }),
            ("depth_timed", Tuning { depth_timed: !base.depth_timed, ..base }),
            ("large_pixels", Tuning { large_pixels: 8, ..base }),
            ("city_room", Tuning { city_room: 8, ..base }),
            ("far_thin", Tuning { far_thin: !base.far_thin, ..base }),
            ("far_crawl", Tuning { far_crawl: !base.far_crawl, ..base }),
            ("no_sky_view", Tuning { no_sky_view: !base.no_sky_view, ..base }),
            ("no_aerial_table", Tuning { no_aerial_table: !base.no_aerial_table, ..base }),
            ("no_sun_shadow", Tuning { no_sun_shadow: !base.no_sun_shadow, ..base }),
            ("prepass", Tuning { prepass: Some(true), ..base }),
            ("roads_off", Tuning { roads_off: !base.roads_off, ..base }),
            ("far_roads", Tuning { far_roads: !base.far_roads, ..base }),
            ("roads_far", Tuning { roads_far: 20, ..base }),
            ("roads_skip", Tuning { roads_skip: !base.roads_skip, ..base }),
            ("terrain_flat", Tuning { terrain_flat: !base.terrain_flat, ..base }),
            ("water_flat", Tuning { water_flat: !base.water_flat, ..base }),
            ("no_shadows", Tuning { no_shadows: !base.no_shadows, ..base }),
            ("no_aerial", Tuning { no_aerial: !base.no_aerial, ..base }),
            ("no_pavement", Tuning { no_pavement: !base.no_pavement, ..base }),
            ("no_landmarks", Tuning { no_landmarks: !base.no_landmarks, ..base }),
            ("no_decks", Tuning { no_decks: !base.no_decks, ..base }),
            ("no_lights", Tuning { no_lights: !base.no_lights, ..base }),
            ("no_waves", Tuning { no_waves: !base.no_waves, ..base }),
            ("pavement_flat", Tuning { pavement_flat: !base.pavement_flat, ..base }),
            ("pavement_no_paint", Tuning { pavement_no_paint: !base.pavement_no_paint, ..base }),
            ("no_mottle", Tuning { no_mottle: !base.no_mottle, ..base }),
            ("no_spot", Tuning { no_spot: !base.no_spot, ..base }),
            ("spot_once", Tuning { spot_once: !base.spot_once, ..base }),
            ("no_hill_shadow", Tuning { no_hill_shadow: !base.no_hill_shadow, ..base }),
            ("no_aircraft_shadow", Tuning { no_aircraft_shadow: !base.no_aircraft_shadow, ..base }),
            ("no_landmark_shadow", Tuning { no_landmark_shadow: !base.no_landmark_shadow, ..base }),
            ("no_cloud_shadow", Tuning { no_cloud_shadow: !base.no_cloud_shadow, ..base }),
            ("roads_matt", Tuning { roads_matt: !base.roads_matt, ..base }),
            ("mirror_samples", Tuning { mirror_samples: 4, ..base }),
            ("mirror_even", Tuning { mirror_even: !base.mirror_even, ..base }),
            ("no_foam", Tuning { no_foam: !base.no_foam, ..base }),
            ("water_no_clouds", Tuning { water_no_clouds: !base.water_no_clouds, ..base }),
            ("mirror_unshadowed", Tuning { mirror_unshadowed: !base.mirror_unshadowed, ..base }),
            ("water_no_glitter", Tuning { water_no_glitter: !base.water_no_glitter, ..base }),
            ("water_no_body", Tuning { water_no_body: !base.water_no_body, ..base }),
            ("foam_unread", Tuning { foam_unread: !base.foam_unread, ..base }),
            ("water_fixed_fetch", Tuning { water_fixed_fetch: !base.water_fixed_fetch, ..base }),
            ("water_fixed_reflectance", Tuning { water_fixed_reflectance: !base.water_fixed_reflectance, ..base }),
            ("water_no_seen", Tuning { water_no_seen: !base.water_no_seen, ..base }),
            ("water_no_shadows", Tuning { water_no_shadows: !base.water_no_shadows, ..base }),
            ("live_probe", Tuning { live_probe: 15, ..base }),
            ("foam_fixed", Tuning { foam_fixed: !base.foam_fixed, ..base }),
            ("foam_unlit", Tuning { foam_unlit: !base.foam_unlit, ..base }),
            ("foam_linear", Tuning { foam_linear: !base.foam_linear, ..base }),
            ("wave_bands", Tuning { wave_bands: 3, ..base }),
            ("wave_corners", Tuning { wave_corners: 1, ..base }),
            ("wave_reads_off", Tuning { wave_reads_off: !base.wave_reads_off, ..base }),
            ("no_land_points", Tuning { no_land_points: !base.no_land_points, ..base }),
            ("no_pools", Tuning { no_pools: !base.no_pools, ..base }),
            ("no_windows", Tuning { no_windows: !base.no_windows, ..base }),
            ("no_traffic", Tuning { no_traffic: !base.no_traffic, ..base }),
            ("sky_all_round", Tuning { sky_all_round: !base.sky_all_round, ..base }),
            ("near_roads", Tuning { near_roads: !base.near_roads, ..base }),
            ("linear_picture", Tuning { linear_picture: !base.linear_picture, ..base }),
            ("traffic_part", Tuning { traffic_part: 1, ..base }),
            ("light", Tuning { light: Daylight::Night, ..base }),
            ("no_dark", Tuning { no_dark: !base.no_dark, ..base }),
            ("no_day", Tuning { no_day: !base.no_day, ..base }),
            ("spare_late", Tuning { spare_late: !base.spare_late, ..base }),
            ("no_terrain", Tuning { no_terrain: !base.no_terrain, ..base }),
            ("no_buildings", Tuning { no_buildings: !base.no_buildings, ..base }),
            ("no_casters", Tuning { no_casters: !base.no_casters, ..base }),
            ("no_rotor_discs", Tuning { no_rotor_discs: !base.no_rotor_discs, ..base }),
            ("rotor_shadow_off", Tuning { rotor_shadow_off: !base.rotor_shadow_off, ..base }),
            ("no_glare", Tuning { no_glare: !base.no_glare, ..base }),
            ("no_tables", Tuning { no_tables: !base.no_tables, ..base }),
            ("no_meter", Tuning { no_meter: !base.no_meter, ..base }),
            ("anisotropy", Tuning { anisotropy: 4, ..base }),
            // The maps' size is a uniform's, and the start's alone.
            ("cascade_size", Tuning { cascade_size: 1024, ..base }),
            ("water_counts", Tuning { water_counts: !base.water_counts, ..base }),
            ("water_counts_second", Tuning { water_counts_second: !base.water_counts_second, ..base }),
            ("water_no_terrain_shadow", Tuning { water_no_terrain_shadow: !base.water_no_terrain_shadow, ..base }),
            ("water_no_aircraft_shadow", Tuning { water_no_aircraft_shadow: !base.water_no_aircraft_shadow, ..base }),
            ("water_no_landmark_shadow", Tuning { water_no_landmark_shadow: !base.water_no_landmark_shadow, ..base }),
            ("water_no_cloud_shadow", Tuning { water_no_cloud_shadow: !base.water_no_cloud_shadow, ..base }),
        ];
        let fields = format!("{base:?}").matches(": ").count();
        assert_eq!(changed.len(), fields, "a field of the tuning with no change tried here");
        let defines = |draw: Draw, tuning: Tuning| -> Vec<&'static str> {
            draw_defines(draw, false, PaintShown::Lit, tuning).into_iter().chain(draw.own_defines().iter().copied()).collect()
        };
        let text = |draw: Draw, tuning: Tuning| joined(&shaders, draw, &defines(draw, tuning)).ok();
        let shader = |draw: Draw, tuning: Tuning| source(&shaders, draw, &draw_defines(draw, false, PaintShown::Lit, tuning)).ok().map(|s| s.0);
        let before: Vec<(Option<String>, Option<String>)> = DRAWS.iter().map(|&draw| (text(draw, base), shader(draw, base))).collect();
        // A shader is made of its text alone. Only a draw whose text a
        // tuning changes has its shader made, which costs a hundred times
        // the text.
        let differs = |tuning: Tuning| DRAWS.iter().zip(&before).any(|(&draw, (text_before, shader_before))| text(draw, tuning) != *text_before && shader(draw, tuning) != *shader_before);
        // The tunings share the cores.
        let cores = std::thread::available_parallelism().map_or(8, |n| n.get());
        let differing: Vec<(&str, Tuning)> = std::thread::scope(|scope| {
            let threads: Vec<_> = changed
                .chunks(changed.len().div_ceil(cores))
                .map(|chunk| scope.spawn(|| chunk.iter().filter(|(_, tuning)| differs(*tuning)).copied().collect::<Vec<_>>()))
                .collect();
            threads.into_iter().flat_map(|thread| thread.join().expect("a tuning's shaders")).collect()
        });
        for (name, tuning) in differing {
            assert_ne!(pipeline_key(tuning), pipeline_key(base), "{name} changes a shader and not the pipelines' key");
        }
        // And what changes the passes rather than a shader.
        for (name, tuning) in [("depth_first", Tuning { depth_first: true, ..base }), ("depth_timed", Tuning { depth_timed: true, ..base })] {
            assert_ne!(pipeline_key(tuning), pipeline_key(base), "{name} changes the passes and not the pipelines' key");
        }
        // And the one that was forgotten.
        for bit in 0..PROBED.len() {
            assert_ne!(pipeline_key(Tuning { live_probe: 1 << bit, ..base }), pipeline_key(base));
        }
    }

    #[test]
    fn the_uniforms_are_the_size_wgsl_makes_them() {
        let module = naga::front::wgsl::parse_str(&source(&shaders(), Draw::Shore, &[]).unwrap().0).unwrap();
        let size = |name: &str| {
            let (_, ty) = module.types.iter().find(|(_, ty)| ty.name.as_deref() == Some(name)).expect(name);
            match ty.inner {
                naga::TypeInner::Struct { span, .. } => span as usize,
                _ => panic!("{name} is a struct"),
            }
        };
        assert_eq!(size("Frame"), size_of::<FrameUniform>());
        assert_eq!(size("Atmosphere"), size_of::<AtmosphereUniform>());
        assert_eq!(size("Water"), size_of::<crate::water::Uniform>());
        let module = naga::front::wgsl::parse_str(&source(&shaders(), Draw::Landmark, &[]).unwrap().0).unwrap();
        let size = |name: &str| {
            let (_, ty) = module.types.iter().find(|(_, ty)| ty.name.as_deref() == Some(name)).expect(name);
            match ty.inner {
                naga::TypeInner::Struct { span, .. } => span as usize,
                _ => panic!("{name} is a struct"),
            }
        };
        assert_eq!(size("Landmark"), size_of::<crate::landmark::Uniform>());
        let module = naga::front::wgsl::parse_str(&source(&shaders(), Draw::Terrain, &[]).unwrap().0).unwrap();
        let size = |name: &str| {
            let (_, ty) = module.types.iter().find(|(_, ty)| ty.name.as_deref() == Some(name)).unwrap();
            ty.inner.size(module.to_ctx()) as usize
        };
        assert_eq!(size("Tile"), size_of::<TileUniform>());
        let module = naga::front::wgsl::parse_str(&source(&shaders(), Draw::Pavement, &[]).unwrap().0).unwrap();
        let (_, ty) = module.types.iter().find(|(_, ty)| ty.name.as_deref() == Some("Chunk")).unwrap();
        assert_eq!(ty.inner.size(module.to_ctx()) as usize, size_of::<PavementUniform>());
        assert_eq!(size("RoadStyles") as u64, ROAD_STYLES_BYTES);
        // The whole of it within what every WebGPU device binds.
        assert!(size_of::<crate::water::Uniform>() <= 65536);
    }

    /// A pass is charged every sample of every target it writes.
    #[test]
    fn a_pass_writes_all_of_its_targets() {
        let surface = wgpu::TextureFormat::Bgra8Unorm;
        let mut stats: Vec<PassStats> = frame_passes(false).map(|pass| pass_stats(pass, surface, 1280, 720)).collect();
        let pixels = 1280 * 720;
        let names: Vec<&str> = stats.iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            [
                "sky view",
                "aerial perspective",
                "cloud weather",
                "rain cells",
                "rain map",
                "sun shadow",
                "aircraft shadow",
                "rotor shadow",
                "shadow cascade 0",
                "shadow cascade 1",
                "shadow cascade 2",
                "shadow cascade 3",
                "shadow cascade 4",
                "sea state",
                "scene solid",
                "scene thin",
                "scene jumps",
                "scene edges",
                "scene compose",
                "scene lights",
                "rotor disc",
                "glare splat",
                "glare 1",
                "glare 2",
                "glare 3",
                "glare 4",
                "glare 5",
                "glare 6",
                "glare sum",
                "clouds",
                "cloud resolve",
                "meter cells",
                "meter",
                "tonemap"
            ]
        );
        assert_eq!(stats[0].pixels, 192 * 108);
        assert_eq!(stats[0].bytes_written, 192 * 108 * 8);
        // Two targets of a row of 32 slices of 32 by 32.
        assert_eq!(stats[1].bytes_written, 2 * 1024 * 32 * 8);
        // Four samples of 16-bit float colour and of 32-bit depth, and
        // the colour resolved to one.
        // The weather map: four 16-bit floats.
        assert_eq!(stats[2].bytes_written, 512 * 512 * 8);
        // The rain about the camera, and its map: the same in three thirds.
        assert_eq!(stats[3].bytes_written, 192 * 48 * 8);
        assert_eq!(stats[4].bytes_written, 192 * 144 * 8);
        // The two levels of the heightfield's shadows; the aircraft's
        // shadow map, depth alone.
        assert_eq!(stats[5].bytes_written, 256 * 512 * 8);
        assert_eq!((stats[6].pixels, stats[6].bytes_written), (512 * 512, 512 * 512 * 4));
        // The rotors' cover, a layer of the cascades' cover: a byte.
        assert_eq!((stats[7].pixels, stats[7].bytes_written), (2048 * 2048, 2048 * 2048));
        // Each cascade one layer of 2048 by 2048: 16-bit depth and the
        // cover's byte.
        for cascade in &stats[8..13] {
            assert_eq!((cascade.pixels, cascade.bytes_written), (2048 * 2048, 2048 * 2048 * 3));
        }
        // The sea's state (`sea_split`): its slopes in four 16-bit
        // floats, its whitecaps' share in one, and the solid pass's depth.
        let sea = stats.remove(13);
        assert_eq!((sea.name, sea.pixels, sea.bytes_written), ("sea state", pixels, pixels * (8 + 2 + 4)));
        // Where the solid surfaces' edges are: a byte.
        let jumps = stats.remove(15);
        assert_eq!((jumps.name, jumps.pixels, jumps.bytes_written), ("scene jumps", pixels, pixels));
        // The hybrid scene: the solid surfaces with one sample of
        // colour, distance and depth; what is thin with four, resolved.
        assert_eq!((stats[13].name, stats[13].pixels, stats[13].samples), ("scene solid", pixels, 1));
        assert_eq!(stats[13].bytes_written, pixels * (8 + 8 + 4));
        assert_eq!((stats[14].name, stats[14].pixels, stats[14].samples), ("scene thin", pixels, 4));
        assert_eq!(stats[14].bytes_written, pixels * (4 * 8 + 4 * 4 + 4 * 8 + 8 + 8));
        // The rotors' discs, one sample of four bytes.
        assert_eq!((stats[18].name, stats[18].pixels, stats[18].bytes_written), ("rotor disc", pixels, pixels * 4));
        let stats = &stats[8..];
        // The glare's pyramid, half the size each way and half again at
        // each level, the splat in four 16-bit floats and the rest in
        // 32-bit; its sum at half the size.
        // Over a field half as wide again as the picture (`GLARE_FIELD`).
        for (k, glare) in stats[11..18].iter().enumerate() {
            let (w, h) = (1280 * 3 / (4 << k), 720 * 3 / (4 << k));
            let bytes = if k == 0 { 8 } else { 16 };
            assert_eq!((glare.pixels, glare.bytes_written), (w * h, w * h * bytes), "{}", glare.name);
        }
        assert_eq!((stats[18].pixels, stats[18].bytes_written), (pixels / 4, pixels / 4 * 8));
        // The clouds marched at an eighth of the size each way, then kept
        // at the full size: their light and their depth.
        assert_eq!((stats[19].pixels, stats[19].bytes_written), (pixels / 64, pixels / 64 * 16));
        assert_eq!((stats[20].pixels, stats[20].bytes_written), (pixels, pixels * 16));
        // The meter's 48 by 27 cells and a row for the veil, two 32-bit
        // floats each, then its two pixels.
        assert_eq!((stats[21].pixels, stats[21].bytes_written), (48 * 28, 48 * 28 * 8));
        assert_eq!((stats[22].pixels, stats[22].bytes_written), (2, 8));
        assert_eq!((stats[23].pixels, stats[23].samples), (pixels, 1));
        assert_eq!(stats[23].bytes_written, pixels * 4);
    }

    /// The build prepares counted shaders for these alone: each way of
    /// drawing the scene counts the pass that draws the terrain.
    #[test]
    fn the_counted_draws_that_fill_their_target_are_perf_s() {
        let filling: Vec<&str> = PASSES
            .iter()
            .filter(|p| COUNTED_PASSES.contains(&p.name))
            .flat_map(|p| p.draws.iter())
            .filter(|d| d.fills_its_target())
            .map(|d| d.name())
            .collect();
        // The same as `perf::FILLING_DRAWS`, which leaves them out of the
        // scene's overdraw.
        assert_eq!(filling, ["depth prime"]);
    }

    #[test]
    fn each_way_s_counted_pass_is_prepared() {
        // Each way's pass that draws the ground, and the hybrid's passes
        // of what is thin and of the lights after it.
        // The depth-first solid pass is the solid pass by name, after the
        // thin one (`depth_first`).
        let mut drawing: Vec<&str> = Vec::new();
        for pass in PASSES.iter().filter(|p| p.when == When::Always && [Draw::Terrain, Draw::Aircraft, Draw::Lights].iter().any(|d| p.draws.contains(d))) {
            if !drawing.contains(&pass.name) {
                drawing.push(pass.name);
            }
        }
        assert_eq!(drawing, COUNTED_PASSES);
    }

    #[test]
    fn pass_times_are_the_differences_of_timestamps() {
        // The scene from 1,000,000 to 3,500,000 ns; then a pass whose
        // clock ran backwards.
        let timestamps: Vec<u8> = [1_000_000u64, 3_500_000, 9, 8].iter().flat_map(|t| t.to_le_bytes()).collect();
        assert_eq!(pass_times(&timestamps, 1.0), [Some(2.5), None]);
        assert_eq!(pass_times(&timestamps, 2.0), [Some(5.0), None]);
        // From the first stamp to the last, whatever lies between.
        let overlapping: Vec<u8> = [0u64, 7_000_000, 1_000_000, 9_000_000].iter().flat_map(|t| t.to_le_bytes()).collect();
        assert_eq!(pass_times(&overlapping, 1.0), [Some(7.0), Some(8.0)]);
        assert_eq!(frame_time(&overlapping, &[true, true], 1.0), Some(9.0));
        // A pass left out stamps nothing: from the first that ran.
        let left_out: Vec<u8> = [0u64, 0, 1_000_000, 3_000_000, 2_000_000, 4_000_000].iter().flat_map(|t| t.to_le_bytes()).collect();
        assert_eq!(frame_time(&left_out, &[false, true, true], 1.0), Some(3.0));
    }

    #[test]
    fn the_meter_reads_what_it_wrote() {
        assert_eq!(meter_reading(0, 0), -24.0);
        assert_eq!(meter_reading(255, 0), 24.0);
        // 10 cd/m², log2 3.32: (3.32 + 24) / 48 * 255 = 145.16.
        let v = (10f64.log2() + 24.0) / 48.0 * 255.0;
        let read = meter_reading(v.floor() as u8, ((v - v.floor()) * 255.0).round() as u8);
        assert!((read - 10f64.log2()).abs() < 0.001);
    }

    #[test]
    fn half_floats_are_written() {
        for value in [0.0f32, 1.0, -2.0, 0.25, 65504.0, 1234.5, -0.001, 2f32.powi(-24), 3.3] {
            let back = half(f32_to_half(value));
            assert!((back - value).abs() <= value.abs() / 1024.0 + 1e-9, "{value} {back}");
        }
        assert_eq!(f32_to_half(1e6), 0x7c00);
    }

    /// The aircraft's shadow map holds the sphere it is made for, depth
    /// running away from the sun.
    #[test]
    fn the_shadow_map_holds_the_aircraft() {
        let sun = Vec3::new(0.3, 0.4, 0.866).normalize();
        let centre = Vec3::new(5.0, -2.0, 1.0);
        let m = light_view_proj(sun, centre, 6.0);
        let at = |p: Vec3| m.project_point3(p);
        assert!(at(centre).truncate().length() < 1e-5);
        assert!((at(centre).z - 0.5).abs() < 1e-5);
        assert!(at(centre + sun * 6.0).z < at(centre).z);
        let side = sun.any_orthonormal_vector();
        assert!((at(centre + side * 6.0).truncate().length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn half_floats_are_read() {
        // From the table of examples in IEEE 754-2008 binary16.
        assert_eq!(half(0x0000), 0.0);
        assert_eq!(half(0x3c00), 1.0);
        assert_eq!(half(0x3400), 0.25);
        assert_eq!(half(0xc000), -2.0);
        assert_eq!(half(0x7bff), 65504.0);
        assert_eq!(half(0x0001), 2f32.powi(-24));
        assert_eq!(half(0x7c00), f32::INFINITY);
        assert!(half(0x7e00).is_nan());
    }

    /// Each pass that lays the far buildings over what is behind them by
    /// their cover draws the sky first: a far building against the sky
    /// laid over the cleared target came out as a dark streak on the
    /// horizon.
    #[test]
    fn the_far_buildings_are_laid_over_the_sky() {
        let passes: Vec<&Pass> = PASSES.iter().filter(|p| p.draws.contains(&Draw::BuildingsSolid)).collect();
        assert_eq!(passes.len(), 3);
        for pass in passes {
            let at = |draw: Draw| pass.draws.iter().position(|d| *d == draw).unwrap_or_else(|| panic!("{} draws no {draw:?}", pass.name));
            assert!(at(Draw::Sky) < at(Draw::BuildingsSolid), "{}: {:?}", pass.name, pass.draws);
        }
    }

    /// The far buildings, which are blended and write their depth, discard
    /// no fragment: with both, an M1 Pro drew them before each other
    /// differently in every frame. What is too thin is left out by `vs`.
    #[test]
    fn the_far_buildings_discard_nothing() {
        for draw in [Draw::BuildingsSolid, Draw::SolidUnder] {
            for light in [&[][..], &["DAY"], &["NIGHT"]] {
                let source = source(&shaders(), draw, light).unwrap().0;
                assert!(!source.contains("discard"), "{} {light:?}", draw.name());
            }
        }
    }

    /// The draws of the counted pass each have a channel, and its
    /// picture is one that `mean_counts` reads.
    #[test]
    fn the_counted_pass_can_be_counted() {
        // The hybrid scene's two, the solid surfaces' and what is thin's.
        let passes: Vec<&Pass> = counted_passes(false).collect();
        assert_eq!(passes.iter().map(|p| p.name).collect::<Vec<_>>(), ["scene solid", "scene thin", "scene lights"]);
        for pass in passes {
            // Counted in rounds of four draws: `Renderer::count`.
            assert!(!pass.draws.is_empty());
            let resolve = TARGETS.iter().find(|desc| Some(&desc.target) == pass.resolve.first().or(pass.colors.first())).expect("a target to read");
            assert!(resolve.read, "{}", pass.name);
            assert_eq!(resolve.format, HDR_FORMAT);
        }
        // The thin pass's draws after the solid pass's rounds.
        let solid = pass_of(Draw::Terrain);
        assert_eq!(counted_slot(pass_of(Draw::Aircraft), Draw::DepthPrime, false), Some(count_slots(solid)));
        assert_eq!(texel_bytes(HDR_FORMAT), COUNT_PIXEL_BYTES as u64);
    }

    #[test]
    fn counts_are_averaged_over_the_picture() {
        // Three pixels by two, in rows padded to 256 bytes. The first
        // draw shaded every pixel once, the second half of one pixel's
        // samples, the third the top row twice.
        let (width, height) = (3, 2);
        assert_eq!(count_row_bytes(width), 256);
        assert_eq!(count_row_bytes(1280), 10240);
        let mut picture = vec![0xffu8; 512];
        let (one, half, two, zero) = (0x3c00u16, 0x3800u16, 0x4000u16, 0u16);
        for y in 0..height {
            for x in 0..width {
                let pixel = [one, if (x, y) == (1, 1) { half } else { zero }, if y == 0 { two } else { zero }, zero];
                let at = (y * 256 + x * 8) as usize;
                for (channel, value) in pixel.iter().enumerate() {
                    picture[at + 2 * channel..at + 2 * channel + 2].copy_from_slice(&value.to_le_bytes());
                }
            }
        }
        assert_eq!(mean_counts(&picture, width, height), [1.0, 0.5 / 6.0, 1.0, 0.0]);
    }

    /// What a start makes of the shaders, for each light, in the default
    /// scene: each pipeline's source after `#if`, and what `shake` keeps
    /// of it, how many sources are distinct, and their bytes. Printed
    /// with `--nocapture`.
    #[test]
    fn what_a_start_compiles() {
        let shaders = shaders();
        for light in Daylight::ALL {
            let tuning = Tuning { light, ..Tuning::default() };
            let mut distinct: HashMap<String, Vec<&str>> = HashMap::new();
            let (mut total, mut total_whole) = (0, 0);
            let mut made = 0;
            for &draw in &DRAWS {
                if !PASSES.iter().any(|pass| drawn_now(pass, light == Daylight::Dark) && pass.draws.contains(&draw)) {
                    continue;
                }
                let defined = draw_defines(draw, false, PaintShown::Lit, tuning);
                let parts: Vec<&str> = draw.sources().iter().map(|part| shaders.get(part).unwrap()).collect();
                let all: Vec<&str> = defined.iter().chain(draw.own_defines()).copied().collect();
                let whole = preprocess(&parts.join("\n"), &all).unwrap();
                let (source, _) = source(&shaders, draw, &defined).unwrap();
                let code = |s: &str| s.lines().filter(|l| !l.trim().is_empty()).map(|l| l.trim().len() + 1).sum::<usize>();
                println!("{:>28} {:>7} bytes, {:>7} shaken; {:>7} and {:>6} of code, lines and indents aside", draw.name(), whole.len(), source.len(), code(&whole), code(&source));
                total_whole += whole.len();
                total += source.len();
                made += 1;
                distinct.entry(source).or_default().push(draw.name());
            }
            let distinct_bytes: usize = distinct.keys().map(String::len).sum();
            println!("{}: {made} pipelines of {}, {} distinct sources; {total_whole} bytes before shaking, {total} after, {distinct_bytes} distinct", light.name(), DRAWS.len(), distinct.len());
            // Keep only shader code reachable from an entry point.
            assert!(total * 3 < total_whole, "{total} of {total_whole} bytes kept");
            for names in distinct.values().filter(|n| n.len() > 1) {
                println!("  one source: {names:?}");
            }
        }
    }

    /// The projection puts the near plane at depth 1 and the horizon just
    /// above 0, still told apart from what is a metre behind it.
    #[test]
    fn depth_is_reversed_and_holds_at_the_horizon() {
        let projection = perspective(1.0, 1.5, NEAR);
        let depth = |distance: f32| {
            let clip = projection * glam::Vec4::new(0.0, 0.0, -distance, 1.0);
            assert_eq!(clip.w, distance);
            clip.z / clip.w
        };
        assert_eq!(depth(NEAR), 1.0);
        // The horizon from 12 km up is 390 km away.
        assert!(depth(390_000.0) > depth(390_001.0));
        assert!(depth(390_001.0) > 0.0);
    }
}
