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
use wgpu::util::DeviceExt;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::shader::{FragmentCost, fragment_cost, preprocess};
use crate::terrain::{self, STRIDES, TerrainVertex};
use crate::{DrawStats, PassStats, Shaders, Stats, TileMesh, View};

/// How many boxes stand in for the aircraft when it casts its shadow, and
/// how many nodes and materials a model may have. They size the arrays of
/// `Frame` in common.wgsl and `Aircraft` in aircraft.wgsl.
const MAX_BOXES: usize = 24;
const MAX_NODES: usize = 64;
const MAX_MATERIALS: usize = 32;
const SAMPLES: u32 = 4;
/// The scene's colour: linear light times the camera's exposure, which
/// has no upper bound. See `exposed` in common.wgsl.
const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The camera is never treated as closer to the ground than this, m.
const MIN_HEIGHT: f64 = 0.1;
/// Ground pattern coordinates wrap at this distance, m, so that fine
/// detail keeps its precision far from the origin. The pattern jumps
/// when the camera crosses a multiple of it.
const PATTERN_PERIOD: f64 = 65_536.0;
/// Nothing closer to the camera than this is drawn, m. There is no far
/// limit.
const NEAR: f32 = 0.2;

/// How depth is kept. `fs_out` in common.wgsl says why there are two ways.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Depth {
    /// From the projection: 1 at the near plane, falling to 0 at
    /// infinity. WebGPU.
    Reversed,
    /// Written by the fragment shader as the logarithm of distance: 0 at
    /// the camera, 1 at the farthest. WebGL2.
    Logarithmic,
}

impl Depth {
    /// What the depth target is cleared to: the farthest there is.
    fn farthest(self) -> f32 {
        match self {
            Depth::Reversed => 0.0,
            Depth::Logarithmic => 1.0,
        }
    }

    /// The test that passes what is closer than what is there.
    fn closer(self) -> wgpu::CompareFunction {
        match self {
            Depth::Reversed => wgpu::CompareFunction::Greater,
            Depth::Logarithmic => wgpu::CompareFunction::Less,
        }
    }

    /// The test that the farthest depth passes only where nothing has
    /// been drawn.
    fn untouched(self) -> wgpu::CompareFunction {
        match self {
            Depth::Reversed => wgpu::CompareFunction::GreaterEqual,
            Depth::Logarithmic => wgpu::CompareFunction::LessEqual,
        }
    }
}

/// The names that are defined when the shaders are preprocessed
/// (`shader::preprocess`):
///
/// - `LOG_DEPTH`: fragments write their depth, for `Depth::Logarithmic`.
/// - `ENCODE_SRGB`: the surface's format stores what it is given, so the
///   last pass encodes colours for the display itself.
/// - `COUNT`: every fragment of the scene writes 1 instead of its colour,
///   for counting how much is shaded (`Counting`).
fn defines(depth: Depth, surface: wgpu::TextureFormat, counting: bool) -> Vec<&'static str> {
    let log_depth = (depth == Depth::Logarithmic).then_some("LOG_DEPTH");
    let encode_srgb = (!surface.is_srgb()).then_some("ENCODE_SRGB");
    let count = counting.then_some("COUNT");
    log_depth.into_iter().chain(encode_srgb).chain(count).collect()
}

/// Something a pass draws into.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    /// The scene's colour and depth, multisampled.
    SceneColor,
    SceneDepth,
    /// The scene's colour with its samples averaged.
    Scene,
    /// The canvas. The browser owns it, so it is not among `TARGETS`.
    Surface,
}

/// A render target the renderer owns. All are the size of the surface.
struct TargetDesc {
    target: Target,
    label: &'static str,
    format: wgpu::TextureFormat,
    samples: u32,
    /// Whether a later pass reads it as a texture.
    read: bool,
}

const TARGETS: [TargetDesc; 3] = [
    TargetDesc {
        target: Target::SceneColor,
        label: "scene colour",
        format: HDR_FORMAT,
        samples: SAMPLES,
        read: false,
    },
    TargetDesc {
        target: Target::SceneDepth,
        label: "scene depth",
        format: DEPTH_FORMAT,
        samples: SAMPLES,
        read: false,
    },
    TargetDesc {
        target: Target::Scene,
        label: "scene",
        format: HDR_FORMAT,
        samples: 1,
        read: true,
    },
];

/// A target's format and sample count. The surface's format is the
/// browser's choice.
fn target_format(target: Target, surface: wgpu::TextureFormat) -> (wgpu::TextureFormat, u32) {
    TARGETS
        .iter()
        .find(|desc| desc.target == target)
        .map_or((surface, 1), |desc| (desc.format, desc.samples))
}

/// The bytes one sample of a format takes.
fn texel_bytes(format: wgpu::TextureFormat) -> u64 {
    let texel = format.block_copy_size(Some(wgpu::TextureAspect::DepthOnly));
    texel.or(format.block_copy_size(None)).unwrap_or(0) as u64
}

/// One kind of thing a pass draws.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Draw {
    Terrain,
    Aircraft,
    /// The sky, where nothing else was drawn.
    Sky,
    /// The scene, through the tone curve.
    Tonemap,
}

impl Draw {
    fn name(self) -> &'static str {
        match self {
            Draw::Terrain => "terrain",
            Draw::Aircraft => "aircraft",
            Draw::Sky => "sky",
            Draw::Tonemap => "tonemap",
        }
    }

    /// Whether the draw shades every pixel of its target exactly once
    /// whatever the scene: a triangle over the whole of it that nothing
    /// can hide.
    fn fills_its_target(self) -> bool {
        self == Draw::Tonemap
    }
}

/// A render pass: what it draws, in order, and into what.
struct Pass {
    name: &'static str,
    color: Target,
    /// Where the colour's samples are averaged into, if it has several.
    resolve: Option<Target>,
    depth: Option<Target>,
    draws: &'static [Draw],
}

/// The frame. Shadow maps, the atmosphere's tables and post effects are
/// passes to come.
const PASSES: [Pass; 2] = [
    // The world in linear light. Opaque surfaces first, the sky last, so
    // that hidden fragments are rejected by depth before they are shaded.
    Pass {
        name: "scene",
        color: Target::SceneColor,
        resolve: Some(Target::Scene),
        depth: Some(Target::SceneDepth),
        draws: &[Draw::Terrain, Draw::Aircraft, Draw::Sky],
    },
    // The scene as the display shows it.
    Pass {
        name: "tonemap",
        color: Target::Surface,
        resolve: None,
        depth: None,
        draws: &[Draw::Tonemap],
    },
];

/// The pass a draw belongs to.
fn pass_of(draw: Draw) -> &'static Pass {
    PASSES
        .iter()
        .find(|pass| pass.draws.contains(&draw))
        .expect("every draw is in a pass")
}

/// What a pass writes, before anything is drawn: the size of its colour
/// target, and the bytes of every sample of every target it writes,
/// each written once. All targets are `width` by `height`.
fn pass_stats(pass: &Pass, surface: wgpu::TextureFormat, width: u32, height: u32) -> PassStats {
    let pixels = width as u64 * height as u64;
    let bytes = |target: Target| {
        let (format, samples) = target_format(target, surface);
        pixels * samples as u64 * texel_bytes(format)
    };
    let written = [Some(pass.color), pass.resolve, pass.depth];
    PassStats {
        name: pass.name,
        pixels,
        samples: target_format(pass.color, surface).1,
        bytes_written: written.into_iter().flatten().map(bytes).sum(),
        ..PassStats::default()
    }
}

/// Mirrors `Frame` in common.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    inv_model: [[f32; 4]; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    cam_forward: [f32; 4],
    sun_dir: [f32; 4],
    up: [f32; 4],
    sphere: [f32; 4],
    ground_east: [f32; 4],
    ground_north: [f32; 4],
    ground_camera: [f32; 4],
    runway_axes: [f32; 4],
    runway_size: [f32; 4],
    exposure: [f32; 4],
    counts: [u32; 4],
    boxes: [[[f32; 4]; 2]; MAX_BOXES],
}

/// Mirrors `Aircraft` in aircraft.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct AircraftUniform {
    /// Each node's own axes to the model's. Rewritten every frame.
    nodes: [[[f32; 4]; 4]; MAX_NODES],
    /// Base colour, then metallic and roughness.
    materials: [[[f32; 4]; 2]; MAX_MATERIALS],
}

/// A corner of the aircraft's mesh, in the axes of the node it belongs to.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ModelVertex {
    position: [f32; 3],
    normal: [f32; 3],
    /// Indices into the uniform's `nodes` and `materials`.
    node: u16,
    material: u16,
}

/// Right-handed perspective projection looking down -z, with no far
/// plane and depth reversed: `near` away it is 1, and it falls as
/// near / distance towards 0 at infinity. w is the distance in front of
/// the camera.
///
/// Both ways of keeping depth use it. With `Depth::Logarithmic` the
/// fragment shader replaces the depth, and the projection only clips at
/// the near plane.
fn perspective(fov_y: f32, aspect: f32, near: f32) -> Mat4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    Mat4::from_cols_array_2d(&[
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, 0.0, -1.0],
        [0.0, 0.0, near, 0.0],
    ])
}

fn frame_uniform(view: &View, aspect: f32, boxes: &[model::Aabb]) -> FrameUniform {
    let tan = (view.fov_y / 2.0).tan();
    let model = Mat4::from_rotation_translation(
        view.aircraft_rot,
        (view.aircraft_pos - view.camera_pos).as_vec3(),
    );
    let projection = perspective(view.fov_y, aspect, NEAR);
    let mut packed = [[[0.0; 4]; 2]; MAX_BOXES];
    for (slot, b) in packed.iter_mut().zip(boxes) {
        *slot = [b.center().extend(0.0).to_array(), b.half().extend(0.0).to_array()];
    }
    // The ground sphere, in the terms the shader's intersection needs.
    // Worked out in f64: the quantities differ by many orders of magnitude.
    let ground = &view.ground;
    let height = ground.height.max(MIN_HEIGHT);
    let reach = ground.radius + height;
    let horizon_squared = height * (2.0 * ground.radius + height);
    let wrapped = ground.camera.rem_euclid(DVec2::splat(PATTERN_PERIOD));
    let (sin, cos) = ground.runway.heading.sin_cos();

    FrameUniform {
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
        runway_axes: [cos as f32, -sin as f32, sin as f32, cos as f32],
        runway_size: [
            (ground.runway.width / 2.0) as f32,
            (ground.runway.length / 2.0) as f32,
            0.0,
            0.0,
        ],
        view_proj: (projection * Mat4::from_quat(view.camera_rot.conjugate())).to_cols_array_2d(),
        model: model.to_cols_array_2d(),
        inv_model: model.inverse().to_cols_array_2d(),
        cam_right: (view.camera_rot * Vec3::X * tan * aspect).extend(0.0).to_array(),
        cam_up: (view.camera_rot * Vec3::Y * tan).extend(0.0).to_array(),
        cam_forward: (view.camera_rot * Vec3::NEG_Z).extend(0.0).to_array(),
        sun_dir: view.sun_dir.normalize().extend(0.0).to_array(),
        exposure: [crate::exposure(view.ev100), 0.0, 0.0, 0.0],
        counts: [boxes.len().min(MAX_BOXES) as u32, 0, 0, 0],
        boxes: packed,
    }
}

/// Checks WGSL before it reaches the GPU, so a bad shader is an error
/// message instead of a lost device. Returns the shader as naga read it.
fn validate(name: &str, source: &str) -> Result<naga::Module, String> {
    let module = naga::front::wgsl::parse_str(source)
        .map_err(|e| format!("{name}: {}", e.emit_to_string(source)))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|e| format!("{name}: {}", e.emit_to_string(source)))?;
    Ok(module)
}

/// One pipeline for each `Draw`, and the size of each one's fragment
/// shader.
struct Pipelines {
    terrain: wgpu::RenderPipeline,
    aircraft: wgpu::RenderPipeline,
    sky: wgpu::RenderPipeline,
    tonemap: wgpu::RenderPipeline,
    costs: Costs,
}

/// The size of the fragment shader of each `Draw`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Costs {
    terrain: FragmentCost,
    aircraft: FragmentCost,
    sky: FragmentCost,
    tonemap: FragmentCost,
}

impl Costs {
    fn of(&self, draw: Draw) -> FragmentCost {
        match draw {
            Draw::Terrain => self.terrain,
            Draw::Aircraft => self.aircraft,
            Draw::Sky => self.sky,
            Draw::Tonemap => self.tonemap,
        }
    }
}

impl Pipelines {
    fn of(&self, draw: Draw) -> &wgpu::RenderPipeline {
        match draw {
            Draw::Terrain => &self.terrain,
            Draw::Aircraft => &self.aircraft,
            Draw::Sky => &self.sky,
            Draw::Tonemap => &self.tonemap,
        }
    }
}

/// Pipeline layouts: one with the frame's uniform alone, one with a
/// terrain tile's as well, one with the aircraft's, and one with the
/// scene as a texture.
struct Layouts {
    frame: wgpu::PipelineLayout,
    tile: wgpu::PipelineLayout,
    tile_group: wgpu::BindGroupLayout,
    aircraft: wgpu::PipelineLayout,
    aircraft_group: wgpu::BindGroupLayout,
    tonemap: wgpu::PipelineLayout,
    tonemap_group: wgpu::BindGroupLayout,
}

/// The WGSL of each `Draw`, ready for the GPU.
struct Sources {
    sky: String,
    terrain: String,
    aircraft: String,
    tonemap: String,
    costs: Costs,
}

/// Assembles, preprocesses, checks and sizes up the shaders.
fn sources(shaders: &Shaders, defines: &[&str]) -> Result<Sources, String> {
    let source = |name: &str, parts: &[&str]| {
        let source = preprocess(&parts.join("\n"), defines).map_err(|e| format!("{name}: {e}"))?;
        let module = validate(name, &source)?;
        let cost = fragment_cost(&module).ok_or_else(|| format!("{name}: no fragment shader"))?;
        Ok::<_, String>((source, cost))
    };
    let (sky, sky_cost) = source("world.wgsl", &[&shaders.common, &shaders.world])?;
    let (terrain, terrain_cost) = source("terrain.wgsl", &[&shaders.common, &shaders.terrain])?;
    let (aircraft, aircraft_cost) = source("aircraft.wgsl", &[&shaders.common, &shaders.aircraft])?;
    let (tonemap, tonemap_cost) = source("tonemap.wgsl", &[&shaders.tonemap])?;
    Ok(Sources {
        sky,
        terrain,
        aircraft,
        tonemap,
        costs: Costs {
            terrain: terrain_cost,
            aircraft: aircraft_cost,
            sky: sky_cost,
            tonemap: tonemap_cost,
        },
    })
}

/// What a draw does with its pass's depth target.
#[derive(Clone, Copy)]
enum DepthUse {
    /// An opaque surface: drawn where it is the closest so far.
    Surface,
    /// Drawn at the farthest depth, where nothing else has been.
    Behind,
}

/// The pipelines that draw the frame or, with `counting`, the ones that
/// count how much of it is shaded: the same in everything but what a
/// fragment writes and how it is blended. See `Counting`.
fn pipelines(
    device: &wgpu::Device,
    layouts: &Layouts,
    surface: wgpu::TextureFormat,
    depth: Depth,
    shaders: &Shaders,
    counting: bool,
) -> Result<Pipelines, String> {
    let Sources {
        sky: sky_source,
        terrain: terrain_source,
        aircraft: aircraft_source,
        tonemap: tonemap_source,
        costs,
    } = sources(shaders, &defines(depth, surface, counting))?;
    // Counting adds what is drawn to what is there, in the channels the
    // blend constant picks.
    let blend = counting.then_some(wgpu::BlendState {
        color: COUNT_BLEND,
        alpha: COUNT_BLEND,
    });

    // A draw's pipeline takes its targets' formats from the pass it is in.
    let pipeline = |draw: Draw,
                    label,
                    layout: &wgpu::PipelineLayout,
                    source: String,
                    buffers: &[Option<wgpu::VertexBufferLayout>],
                    depth_use: Option<DepthUse>,
                    cull_mode| {
        let pass = pass_of(draw);
        let (format, count) = target_format(pass.color, surface);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let depth_stencil = pass.depth.zip(depth_use).map(|(target, depth_use)| {
            let (write, compare) = match depth_use {
                DepthUse::Surface => (true, depth.closer()),
                DepthUse::Behind => (false, depth.untouched()),
            };
            wgpu::DepthStencilState {
                format: target_format(target, surface).0,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias: Default::default(),
            }
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers,
            },
            primitive: wgpu::PrimitiveState {
                cull_mode,
                ..Default::default()
            },
            depth_stencil,
            multisample: wgpu::MultisampleState {
                count,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    };

    let vertex_layout = wgpu::VertexBufferLayout {
        array_stride: size_of::<ModelVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint16x2],
    };
    let terrain_layout = wgpu::VertexBufferLayout {
        array_stride: size_of::<TerrainVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 2 => Float32],
    };
    Ok(Pipelines {
        // Not culled: a skirt faces whichever way its edge does.
        terrain: pipeline(
            Draw::Terrain,
            "terrain",
            &layouts.tile,
            terrain_source,
            &[Some(terrain_layout)],
            Some(DepthUse::Surface),
            None,
        ),
        // The model's surfaces are closed and seen from outside only.
        aircraft: pipeline(
            Draw::Aircraft,
            "aircraft",
            &layouts.aircraft,
            aircraft_source,
            &[Some(vertex_layout)],
            Some(DepthUse::Surface),
            Some(wgpu::Face::Back),
        ),
        sky: pipeline(Draw::Sky, "sky", &layouts.frame, sky_source, &[], Some(DepthUse::Behind), None),
        tonemap: pipeline(Draw::Tonemap, "tonemap", &layouts.tonemap, tonemap_source, &[], None, None),
        costs,
    })
}

/// The render targets of `TARGETS`, sized to the surface.
struct Targets {
    views: Vec<(Target, wgpu::Texture, wgpu::TextureView)>,
    /// The scene as the tonemap pass reads it.
    tonemap_group: wgpu::BindGroup,
    /// What the targets take on the GPU.
    bytes: u64,
}

impl Targets {
    fn view(&self, target: Target) -> &wgpu::TextureView {
        let found = self.views.iter().find(|(held, _, _)| *held == target);
        &found.expect("the target is one of TARGETS").2
    }

    fn texture(&self, target: Target) -> &wgpu::Texture {
        let found = self.views.iter().find(|(held, _, _)| *held == target);
        &found.expect("the target is one of TARGETS").1
    }
}

fn targets(device: &wgpu::Device, layouts: &Layouts, config: &wgpu::SurfaceConfiguration) -> Targets {
    let views: Vec<_> = TARGETS
        .iter()
        .map(|desc| {
            // What a pass reads can also be copied out, for `Counting`.
            let read = if desc.read {
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC
            } else {
                wgpu::TextureUsages::empty()
            };
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(desc.label),
                size: wgpu::Extent3d {
                    width: config.width,
                    height: config.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: desc.samples,
                dimension: wgpu::TextureDimension::D2,
                format: desc.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | read,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            (desc.target, texture, view)
        })
        .collect();
    let bytes = TARGETS
        .iter()
        .map(|desc| config.width as u64 * config.height as u64 * desc.samples as u64 * texel_bytes(desc.format))
        .sum();
    let scene = &views.iter().find(|(target, _, _)| *target == Target::Scene).expect("a target").2;
    Targets {
        tonemap_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tonemap"),
            layout: &layouts.tonemap_group,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(scene),
            }],
        }),
        views,
        bytes,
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
    /// The commands that write it must have been submitted.
    fn start(buffer: wgpu::Buffer) -> Readback {
        let state = Arc::new(AtomicU8::new(WAITING));
        buffer.map_async(wgpu::MapMode::Read, .., {
            let state = state.clone();
            move |result| state.store(if result.is_ok() { MAPPED } else { FAILED }, Ordering::Release)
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
    /// Two timestamps for each of `PASSES`: its start, then its end.
    queries: wgpu::QuerySet,
    /// Where the timestamps are written when a frame's passes are done.
    resolved: wgpu::Buffer,
    /// Buffers to copy them into for reading back, and those on their
    /// way, oldest first.
    free: Vec<wgpu::Buffer>,
    reading: VecDeque<Readback>,
    /// Nanoseconds per unit of the timestamps.
    period: f32,
}

/// The bytes of a frame's timestamps.
const TIMESTAMP_BYTES: u64 = (2 * PASSES.len() * size_of::<u64>()) as u64;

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
                count: 2 * PASSES.len() as u32,
            }),
            resolved: buffer("pass times", wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            free: (0..TIMED_AT_ONCE)
                .map(|_| buffer("pass times read", wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ))
                .collect(),
            reading: VecDeque::new(),
            period: queue.get_timestamp_period(),
        }
    }

    /// The pass times of the latest frame whose timestamps have arrived
    /// since this was last called, if any did.
    fn arrived(&mut self) -> Option<(Vec<Option<f64>>, Option<f64>)> {
        let mut latest = None;
        while let Some(front) = self.reading.front() {
            match front.poll() {
                Read::Waiting => break,
                Read::Done(bytes) => {
                    latest = Some((pass_times(&bytes, self.period), frame_time(&bytes, self.period)));
                    self.free.extend(self.reading.pop_front().map(|read| read.buffer));
                }
                // The buffer is not used again: one frame fewer is timed
                // at once.
                Read::Failed => drop(self.reading.pop_front()),
            }
        }
        latest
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
/// last, ms, from the same timestamps. This, not the sum of the pass
/// times, is what the frame cost the GPU: a GPU that puts off a pass's
/// work until it has seen the whole frame, as Apple's do, stamps the
/// passes so that they overlap, and their sum counts that work twice.
fn frame_time(timestamps: &[u8], period: f32) -> Option<f64> {
    let tick = |bytes: &[u8]| u64::from_le_bytes(bytes.try_into().expect("eight bytes"));
    let first = tick(timestamps.first_chunk::<8>()?);
    let last = tick(timestamps.last_chunk::<8>()?);
    Some(last.checked_sub(first)? as f64 * period as f64 / 1e6)
}

/// Counts how much of the picture each draw of the world shades, by
/// drawing it once more in a way that can be added up.
///
/// The draws of the scene's pass are issued as in any frame, with the
/// same depth test, into the same targets. But every fragment writes 1
/// (`COUNT` in common.wgsl), and it is added to what is there, in a
/// channel of its own for each draw: the blend constant picks the
/// channel. After the pass, a pixel's red is how many times the first
/// draw shaded it, its green the second's, and so on, each the average
/// of the pixel's samples. The picture is read back, and the mean of a
/// channel is how many times over the whole target that draw shaded.
///
/// What it counts is samples that passed the depth test when they were
/// drawn, so surfaces hidden by what was drawn before them cost
/// nothing, as on a GPU that tests depth before shading. It does not see
/// that a GPU runs the shader once for every triangle that touches a
/// pixel, which makes many small triangles cost more than this says.
///
/// WebGPU only: on WebGL2 the scene's format cannot be relied on to be
/// read back.
struct Counting {
    /// Built when shading is first counted, and again after the shaders
    /// change.
    pipelines: Option<Pipelines>,
    /// Whether the next frame is to be counted.
    asked: bool,
    /// The counts on their way back, with the size of the picture.
    reading: Option<(Readback, u32, u32)>,
}

/// What a fragment writes when counting, 1, times the blend constant,
/// added to what is there.
const COUNT_BLEND: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Constant,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
};

/// The channel that each draw of the counted pass is counted in, as a
/// blend constant.
const COUNT_CHANNELS: [wgpu::Color; 4] = [
    wgpu::Color { r: 1.0, g: 0.0, b: 0.0, a: 0.0 },
    wgpu::Color { r: 0.0, g: 1.0, b: 0.0, a: 0.0 },
    wgpu::Color { r: 0.0, g: 0.0, b: 1.0, a: 0.0 },
    wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 },
];

/// The pass whose shading is counted: the one that draws the world. It
/// has at most as many draws as there are channels, and resolves into a
/// target of `HDR_FORMAT` that can be read.
fn counted_pass() -> &'static Pass {
    pass_of(Draw::Terrain)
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

/// The aircraft's model on the GPU.
struct Aircraft {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    /// The size of the vertex and of the index buffer, bytes.
    vertex_bytes: u64,
    index_bytes: u64,
    /// Node transforms and materials: `AircraftUniform`.
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    node_count: usize,
    /// The boxes that cast its shadow, in the model's axes.
    boxes: Vec<model::Aabb>,
}

/// Puts a model's triangles in one vertex and one index buffer, each
/// corner tagged with its node and its material, so the whole aircraft is
/// one draw whatever its parts are doing.
fn aircraft(
    device: &wgpu::Device,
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
    let (mut vertices, mut indices) = (Vec::new(), Vec::<u32>::new());
    for (node, mesh) in model.nodes.iter().enumerate().filter_map(|(i, n)| Some((i, n.mesh?))) {
        for primitive in &model.meshes[mesh].primitives {
            let first = vertices.len() as u32;
            indices.extend(primitive.indices.iter().map(|i| first + i));
            vertices.extend(primitive.positions.iter().zip(&primitive.normals).map(|(p, n)| ModelVertex {
                position: p.to_array(),
                normal: n.to_array(),
                node: node as u16,
                material: primitive.material as u16,
            }));
        }
    }
    let mut uniform = AircraftUniform::zeroed();
    for (slot, material) in uniform.materials.iter_mut().zip(&model.materials) {
        *slot = [material.base_color, [material.metallic, material.roughness, 0.0, 0.0]];
    }
    let buffer = |label, contents: &[u8], usage| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents,
            usage,
        })
    };
    let uniform = buffer(
        "aircraft",
        bytemuck::bytes_of(&uniform),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    Ok(Aircraft {
        vertices: buffer("aircraft vertices", bytemuck::cast_slice(&vertices), wgpu::BufferUsages::VERTEX),
        indices: buffer("aircraft indices", bytemuck::cast_slice(&indices), wgpu::BufferUsages::INDEX),
        index_count: indices.len() as u32,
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
        node_count: model.nodes.len(),
        boxes: model::cover(model, MAX_BOXES),
    })
}

/// A terrain tile on the GPU.
struct Tile {
    origin: glam::DVec3,
    vertices: wgpu::Buffer,
    /// Where the tile is relative to the camera, rewritten every frame it
    /// is drawn.
    offset: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    backend: wgpu::Backend,
    depth: Depth,
    config: wgpu::SurfaceConfiguration,
    layouts: Layouts,
    tiles: HashMap<u64, Tile>,
    /// Index buffers for each of `STRIDES`, with the number of indices in
    /// one quadrant.
    tile_indices: Vec<(wgpu::Buffer, u32)>,
    /// The size of those buffers together, bytes.
    tile_index_bytes: u64,
    bind_group: wgpu::BindGroup,
    frame_buffer: wgpu::Buffer,
    pipelines: Pipelines,
    targets: Targets,
    aircraft: Aircraft,
    /// The shaders in use, for building the counting pipelines.
    shaders: Shaders,
    /// None where the GPU's clock cannot be read.
    timing: Option<Timing>,
    counting: Counting,
}

impl Renderer {
    pub async fn new(
        target: wgpu::SurfaceTarget<'static>,
        width: u32,
        height: u32,
        shaders: &Shaders,
        model: &model::Model,
    ) -> Result<Renderer, String> {
        // WebGPU where the browser has it, WebGL2 otherwise.
        let instance = wgpu::util::new_instance_with_webgpu_detection(
            wgpu::InstanceDescriptor::new_without_display_handle(),
        )
        .await;
        let surface = instance.create_surface(target).map_err(|e| e.to_string())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        // WebGPU is the path the renderer is made for; WebGL2 is kept
        // going where that is cheap. They differ in how depth is kept and
        // in what the device can be asked for: all that the adapter has
        // on WebGPU, what WebGL2 guarantees otherwise.
        let backend = adapter.get_info().backend;
        let (depth, required_limits) = match backend {
            wgpu::Backend::Gl => (
                Depth::Logarithmic,
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
            ),
            _ => (Depth::Reversed, adapter.limits()),
        };
        // WebGPU guarantees the scene's format as a multisampled target.
        // WebGL2 has it only with an extension, without which there is no
        // drawing in linear light.
        let hdr = adapter.get_texture_format_features(HDR_FORMAT);
        if !hdr.allowed_usages.contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
            || !hdr.flags.contains(
                wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                    | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
            )
        {
            return Err(
                "This browser cannot draw to floating-point textures, which the simulator needs. \
                 It has no WebGPU, and its WebGL2 lacks EXT_color_buffer_float."
                    .into(),
            );
        }
        // Pass times are measured where they can be, and done without
        // elsewhere: see `Timing`.
        let required_features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features,
                required_limits,
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        let timing = (!required_features.is_empty()).then(|| Timing::new(&device, &queue));
        let config = surface
            .get_default_config(&adapter, width.max(1), height.max(1))
            .ok_or("the surface is not supported by this adapter")?;
        surface.configure(&device, &config);

        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &bind_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: frame_buffer.as_entire_binding(),
            }],
        });
        // A terrain tile's uniform and the aircraft's are both read by the
        // vertex shader alone.
        let vertex_group = |label| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            })
        };
        let tile_group = vertex_group("tile");
        let aircraft_group = vertex_group("aircraft");
        // The tonemap pass reads the scene texel for texel, unfiltered.
        let tonemap_group = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tonemap"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let layouts = Layouts {
            frame: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("frame"),
                bind_group_layouts: &[Some(&bind_layout)],
                immediate_size: 0,
            }),
            tile: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("tile"),
                bind_group_layouts: &[Some(&bind_layout), Some(&tile_group)],
                immediate_size: 0,
            }),
            tile_group,
            aircraft: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("aircraft"),
                bind_group_layouts: &[Some(&bind_layout), Some(&aircraft_group)],
                immediate_size: 0,
            }),
            aircraft_group,
            tonemap: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("tonemap"),
                bind_group_layouts: &[Some(&tonemap_group)],
                immediate_size: 0,
            }),
            tonemap_group,
        };
        let mut tile_index_bytes = 0;
        let tile_indices = STRIDES
            .iter()
            .map(|&stride| {
                let indices = terrain::indices(stride);
                tile_index_bytes += size_of_val(indices.as_slice()) as u64;
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("tile indices"),
                    contents: bytemuck::cast_slice(&indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                (buffer, indices.len() as u32 / 4)
            })
            .collect();

        let pipelines = pipelines(&device, &layouts, config.format, depth, shaders, false)?;
        let targets = targets(&device, &layouts, &config);
        let aircraft = aircraft(&device, &layouts.aircraft_group, model)?;
        Ok(Renderer {
            surface,
            device,
            queue,
            backend,
            depth,
            config,
            layouts,
            tiles: HashMap::new(),
            tile_indices,
            tile_index_bytes,
            bind_group,
            frame_buffer,
            pipelines,
            targets,
            aircraft,
            shaders: shaders.clone(),
            timing,
            counting: Counting {
                pipelines: None,
                asked: false,
                reading: None,
            },
        })
    }

    /// The graphics API in use, for display.
    pub fn backend(&self) -> &'static str {
        match self.backend {
            wgpu::Backend::BrowserWebGpu => "WebGPU",
            wgpu::Backend::Gl => "WebGL2",
            other => other.to_str(),
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.device, &self.config);
        self.targets = targets(&self.device, &self.layouts, &self.config);
    }

    /// Swaps in new shaders. On error the current ones stay in use.
    pub fn set_shaders(&mut self, shaders: &Shaders) -> Result<(), String> {
        self.pipelines = pipelines(&self.device, &self.layouts, self.config.format, self.depth, shaders, false)?;
        self.shaders = shaders.clone();
        self.counting.pipelines = None;
        Ok(())
    }

    /// Whether the GPU time of each pass is measured: `PassStats::gpu_ms`.
    pub fn times_passes(&self) -> bool {
        self.timing.is_some()
    }

    /// Whether `count_fragments` can be asked for.
    pub fn counts_fragments(&self) -> bool {
        self.backend == wgpu::Backend::BrowserWebGpu
    }

    /// Asks for a count of how much of the picture each draw shades. The
    /// next frame is counted as it is drawn, and the count is in the
    /// `Stats` of the frame it arrives in, a few frames on:
    /// `DrawStats::coverage`. Counting draws the world a second time, so
    /// it is for a scene that stands still, not for every frame.
    pub fn count_fragments(&mut self) -> Result<(), String> {
        if !self.counts_fragments() {
            return Err("shading is counted on WebGPU only".into());
        }
        if self.counting.pipelines.is_none() {
            let (format, depth) = (self.config.format, self.depth);
            self.counting.pipelines =
                Some(pipelines(&self.device, &self.layouts, format, depth, &self.shaders, true)?);
        }
        self.counting.asked = true;
        Ok(())
    }

    /// Replaces the aircraft's model. On error the current one stays.
    pub fn set_model(&mut self, model: &model::Model) -> Result<(), String> {
        self.aircraft = aircraft(&self.device, &self.layouts.aircraft_group, model)?;
        Ok(())
    }

    /// Puts a terrain tile's mesh on the GPU under `key`.
    pub fn upload_tile(&mut self, key: u64, mesh: &TileMesh) {
        assert_eq!(mesh.vertices.len(), terrain::VERTICES, "a tile mesh has a fixed shape");
        let vertices = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("tile"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let offset = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tile offset"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tile"),
            layout: &self.layouts.tile_group,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: offset.as_entire_binding(),
            }],
        });
        self.tiles.insert(
            key,
            Tile {
                origin: mesh.origin,
                vertices,
                offset,
                bind_group,
            },
        );
    }

    pub fn drop_tile(&mut self, key: u64) {
        self.tiles.remove(&key);
    }

    pub fn has_tile(&self, key: u64) -> bool {
        self.tiles.contains_key(&key)
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    /// Draws a frame and reports the work it took. Nothing is drawn, and
    /// no passes are reported, when the surface is not ready.
    pub fn render(&mut self, view: &View) -> Stats {
        let tile_vertex_bytes = (terrain::VERTICES * size_of::<TerrainVertex>()) as u64;
        let mut stats = Stats {
            passes: Vec::new(),
            draws: Vec::new(),
            tiles_held: self.tiles.len() as u32,
            target_bytes: self.targets.bytes,
            vertex_bytes: self.aircraft.vertex_bytes + self.tiles.len() as u64 * tile_vertex_bytes,
            index_bytes: self.aircraft.index_bytes + self.tile_index_bytes,
            gpu_frame_ms: None,
        };
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return stats;
            }
            _ => return stats,
        };
        let aspect = self.config.width as f32 / self.config.height as f32;
        let uniform = frame_uniform(view, aspect, &self.aircraft.boxes);
        self.queue
            .write_buffer(&self.frame_buffer, 0, bytemuck::bytes_of(&uniform));
        // Where each part of the aircraft is. A view made for another model
        // leaves the nodes it does not cover where they were drawn.
        let nodes: Vec<[[f32; 4]; 4]> = (0..self.aircraft.node_count)
            .map(|i| view.aircraft_nodes.get(i).copied().unwrap_or(Mat4::IDENTITY).to_cols_array_2d())
            .collect();
        self.queue
            .write_buffer(&self.aircraft.uniform, 0, bytemuck::cast_slice(&nodes));

        // What the GPU has sent back since the last frame, and whether
        // there is room to measure this one.
        let times = self.timing.as_mut().and_then(Timing::arrived);
        stats.gpu_frame_ms = times.as_ref().and_then(|(_, frame)| *frame);
        let counts = self.counts_arrived();
        let timed = self.timing.as_mut().and_then(|timing| timing.free.pop());
        let counted = self.counting.asked && self.counting.reading.is_none();

        let surface = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        // The count comes first: the frame's own passes then draw over it.
        let count_buffer = counted.then(|| self.count(&mut encoder, &surface, view));
        for (i, desc) in PASSES.iter().enumerate() {
            let timestamps = self.timing.as_ref().filter(|_| timed.is_some()).map(|timing| {
                wgpu::RenderPassTimestampWrites {
                    query_set: &timing.queries,
                    beginning_of_pass_write_index: Some(2 * i as u32),
                    end_of_pass_write_index: Some(2 * i as u32 + 1),
                }
            });
            let mut pass = self.begin_pass(&mut encoder, &surface, desc, wgpu::Color::BLACK, timestamps);
            let mut drawn = PassStats {
                gpu_ms: times.as_ref().and_then(|(passes, _)| passes[i]),
                ..pass_stats(desc, self.config.format, self.config.width, self.config.height)
            };
            for &draw in desc.draws {
                let Drawn { draw_calls, triangles } = self.draw(&mut pass, &self.pipelines, draw, view);
                drawn.draw_calls += draw_calls;
                drawn.triangles += triangles;
                // A count is of the draws of the counted pass, in order.
                let channel = desc.draws.iter().position(|d| *d == draw).filter(|_| desc.name == counted_pass().name);
                stats.draws.push(DrawStats {
                    name: draw.name(),
                    pass: desc.name,
                    cost: self.pipelines.costs.of(draw),
                    coverage: if draw.fills_its_target() {
                        Some(1.0)
                    } else {
                        counts.zip(channel).map(|(counts, channel)| counts[channel])
                    },
                });
            }
            stats.passes.push(drawn);
        }
        if let (Some(timing), Some(buffer)) = (&self.timing, &timed) {
            encoder.resolve_query_set(&timing.queries, 0..2 * PASSES.len() as u32, &timing.resolved, 0);
            encoder.copy_buffer_to_buffer(&timing.resolved, 0, buffer, 0, TIMESTAMP_BYTES);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);

        // Ask for what was measured, now that the commands are with the GPU.
        if let (Some(timing), Some(buffer)) = (&mut self.timing, timed) {
            timing.reading.push_back(Readback::start(buffer));
        }
        if let Some(buffer) = count_buffer {
            self.counting.asked = false;
            self.counting.reading = Some((Readback::start(buffer), self.config.width, self.config.height));
        }
        stats
    }

    /// Begins a pass of `PASSES`, with its targets cleared.
    fn begin_pass<'e>(
        &self,
        encoder: &'e mut wgpu::CommandEncoder,
        surface: &wgpu::TextureView,
        desc: &Pass,
        clear: wgpu::Color,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites>,
    ) -> wgpu::RenderPass<'e> {
        let target = |target: Target| match target {
            Target::Surface => surface,
            held => self.targets.view(held),
        };
        // A colour target with several samples is only there to be
        // resolved, and depth only serves the pass that wrote it, so
        // neither is kept.
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(desc.name),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target(desc.color),
                depth_slice: None,
                resolve_target: desc.resolve.map(target),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: match desc.resolve {
                        Some(_) => wgpu::StoreOp::Discard,
                        None => wgpu::StoreOp::Store,
                    },
                },
            })],
            depth_stencil_attachment: desc.depth.map(|depth| wgpu::RenderPassDepthStencilAttachment {
                view: target(depth),
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(self.depth.farthest()),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    /// Draws the counted pass so that its shading adds up, and copies
    /// the result into a new buffer, which is returned to be read once
    /// the commands are submitted. See `Counting`.
    fn count(&self, encoder: &mut wgpu::CommandEncoder, surface: &wgpu::TextureView, view: &View) -> wgpu::Buffer {
        let desc = counted_pass();
        let pipelines = self.counting.pipelines.as_ref().expect("built when the count was asked for");
        let mut pass = self.begin_pass(encoder, surface, desc, wgpu::Color::TRANSPARENT, None);
        for (&draw, channel) in desc.draws.iter().zip(COUNT_CHANNELS) {
            pass.set_blend_constant(channel);
            self.draw(&mut pass, pipelines, draw, view);
        }
        drop(pass);

        let (width, height) = (self.config.width, self.config.height);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("counts"),
            size: count_row_bytes(width) as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let counts = self.targets.texture(desc.resolve.expect("the counted pass is resolved"));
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
    }

    /// The count that has arrived since this was last called, if one
    /// did: for each channel of `COUNT_CHANNELS`, how many times over
    /// the target its draw shaded.
    fn counts_arrived(&mut self) -> Option<[f64; 4]> {
        let (read, width, height) = self.counting.reading.as_ref()?;
        let counts = match read.poll() {
            Read::Waiting => return None,
            Read::Done(picture) => Some(mean_counts(&picture, *width, *height)),
            Read::Failed => None,
        };
        self.counting.reading = None;
        counts
    }

    /// Issues one of a pass's draws with the pipeline `pipelines` has
    /// for it.
    fn draw(&self, pass: &mut wgpu::RenderPass, pipelines: &Pipelines, draw: Draw, view: &View) -> Drawn {
        pass.set_pipeline(pipelines.of(draw));
        match draw {
            Draw::Terrain => self.draw_terrain(pass, view),
            Draw::Aircraft => self.draw_aircraft(pass),
            Draw::Sky => self.draw_sky(pass),
            Draw::Tonemap => self.draw_tonemap(pass),
        }
    }

    fn draw_terrain(&self, pass: &mut wgpu::RenderPass, view: &View) -> Drawn {
        let mut drawn = Drawn::default();
        pass.set_bind_group(0, &self.bind_group, &[]);
        for draw in &view.terrain {
            let Some(tile) = self.tiles.get(&draw.key) else {
                continue;
            };
            let offset = (tile.origin - view.camera_pos).as_vec3().extend(0.0);
            self.queue
                .write_buffer(&tile.offset, 0, bytemuck::bytes_of(&offset.to_array()));
            pass.set_bind_group(1, &tile.bind_group, &[]);
            pass.set_vertex_buffer(0, tile.vertices.slice(..));
            for (quadrant, stride) in draw.strides.iter().enumerate() {
                let Some(n) = STRIDES.iter().position(|s| s == stride) else {
                    continue;
                };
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

    fn draw_aircraft(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_bind_group(1, &self.aircraft.bind_group, &[]);
        pass.set_vertex_buffer(0, self.aircraft.vertices.slice(..));
        pass.set_index_buffer(self.aircraft.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.aircraft.index_count, 0, 0..1);
        Drawn {
            draw_calls: 1,
            triangles: self.aircraft.index_count as u64 / 3,
        }
    }

    /// One triangle that covers the screen.
    fn draw_sky(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
        Drawn {
            draw_calls: 1,
            triangles: 1,
        }
    }

    /// One triangle that covers the screen.
    fn draw_tonemap(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        pass.set_bind_group(0, &self.targets.tonemap_group, &[]);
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

    /// Every variant of the shaders is valid WGSL. The browser tests draw
    /// with them, which takes minutes; this takes none.
    #[test]
    fn the_shaders_are_valid_in_every_variant() {
        let shaders = Shaders {
            common: include_str!("../shaders/common.wgsl").into(),
            world: include_str!("../shaders/world.wgsl").into(),
            terrain: include_str!("../shaders/terrain.wgsl").into(),
            aircraft: include_str!("../shaders/aircraft.wgsl").into(),
            tonemap: include_str!("../shaders/tonemap.wgsl").into(),
        };
        for depth in [Depth::Reversed, Depth::Logarithmic] {
            for surface in [wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
                for counting in [false, true] {
                    if let Err(e) = sources(&shaders, &defines(depth, surface, counting)) {
                        panic!("{depth:?}, {surface:?}, counting {counting}: {e}");
                    }
                }
            }
        }
    }

    /// A pass is charged every sample of every target it writes.
    #[test]
    fn a_pass_writes_all_of_its_targets() {
        let surface = wgpu::TextureFormat::Bgra8Unorm;
        let stats: Vec<PassStats> = PASSES.iter().map(|pass| pass_stats(pass, surface, 1280, 720)).collect();
        let pixels = 1280 * 720;
        // Four samples of 16-bit float colour and of 32-bit depth, and
        // the colour resolved to one.
        assert_eq!((stats[0].name, stats[0].pixels, stats[0].samples), ("scene", pixels, 4));
        assert_eq!(stats[0].bytes_written, pixels * (4 * 8 + 4 * 4 + 8));
        assert_eq!((stats[1].name, stats[1].pixels, stats[1].samples), ("tonemap", pixels, 1));
        assert_eq!(stats[1].bytes_written, pixels * 4);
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
        assert_eq!(frame_time(&overlapping, 1.0), Some(9.0));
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

    /// The draws of the counted pass each have a channel, and its
    /// picture is one that `mean_counts` reads.
    #[test]
    fn the_counted_pass_can_be_counted() {
        let pass = counted_pass();
        assert!(pass.draws.len() <= COUNT_CHANNELS.len());
        let resolve = TARGETS.iter().find(|desc| Some(desc.target) == pass.resolve).expect("a resolve target");
        assert!(resolve.read);
        assert_eq!(resolve.format, HDR_FORMAT);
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
