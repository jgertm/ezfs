//! The wgpu side: device, render targets, pipelines and the per-frame
//! draw.
//!
//! A frame is the passes of `PASSES`, in order, each drawing into the
//! targets of `TARGETS` that it names. To add a pass, add its targets and
//! its draws to those two lists and a function that issues the draws.

use bytemuck::{Pod, Zeroable};
use glam::{DVec2, Mat4, Vec3};
use wgpu::util::DeviceExt;

use std::collections::HashMap;

use crate::shader::preprocess;
use crate::terrain::{self, STRIDES, TerrainVertex};
use crate::{PassStats, Shaders, Stats, TileMesh, View};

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
fn defines(depth: Depth, surface: wgpu::TextureFormat) -> Vec<&'static str> {
    let log_depth = (depth == Depth::Logarithmic).then_some("LOG_DEPTH");
    let encode_srgb = (!surface.is_srgb()).then_some("ENCODE_SRGB");
    log_depth.into_iter().chain(encode_srgb).collect()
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
/// message instead of a lost device.
fn validate(name: &str, source: &str) -> Result<(), String> {
    let module = naga::front::wgsl::parse_str(source)
        .map_err(|e| format!("{name}: {}", e.emit_to_string(source)))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|e| format!("{name}: {}", e.emit_to_string(source)))?;
    Ok(())
}

/// One pipeline for each `Draw`.
struct Pipelines {
    terrain: wgpu::RenderPipeline,
    aircraft: wgpu::RenderPipeline,
    sky: wgpu::RenderPipeline,
    tonemap: wgpu::RenderPipeline,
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
}

/// Assembles, preprocesses and checks the shaders.
fn sources(shaders: &Shaders, defines: &[&str]) -> Result<Sources, String> {
    let source = |name: &str, parts: &[&str]| {
        let source = preprocess(&parts.join("\n"), defines).map_err(|e| format!("{name}: {e}"))?;
        validate(name, &source)?;
        Ok::<_, String>(source)
    };
    Ok(Sources {
        sky: source("world.wgsl", &[&shaders.common, &shaders.world])?,
        terrain: source("terrain.wgsl", &[&shaders.common, &shaders.terrain])?,
        aircraft: source("aircraft.wgsl", &[&shaders.common, &shaders.aircraft])?,
        tonemap: source("tonemap.wgsl", &[&shaders.tonemap])?,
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

fn pipelines(
    device: &wgpu::Device,
    layouts: &Layouts,
    surface: wgpu::TextureFormat,
    depth: Depth,
    shaders: &Shaders,
) -> Result<Pipelines, String> {
    let Sources {
        sky: sky_source,
        terrain: terrain_source,
        aircraft: aircraft_source,
        tonemap: tonemap_source,
    } = sources(shaders, &defines(depth, surface))?;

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
                targets: &[Some(format.into())],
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
    })
}

/// The render targets of `TARGETS`, sized to the surface.
struct Targets {
    views: Vec<(Target, wgpu::TextureView)>,
    /// The scene as the tonemap pass reads it.
    tonemap_group: wgpu::BindGroup,
    /// What the targets take on the GPU.
    bytes: u64,
}

impl Targets {
    fn view(&self, target: Target) -> &wgpu::TextureView {
        let found = self.views.iter().find(|(held, _)| *held == target);
        &found.expect("the target is one of TARGETS").1
    }
}

fn targets(device: &wgpu::Device, layouts: &Layouts, config: &wgpu::SurfaceConfiguration) -> Targets {
    let views: Vec<_> = TARGETS
        .iter()
        .map(|desc| {
            let read = if desc.read {
                wgpu::TextureUsages::TEXTURE_BINDING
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
            (desc.target, texture.create_view(&Default::default()))
        })
        .collect();
    let bytes = TARGETS
        .iter()
        .map(|desc| {
            let texel = desc.format.block_copy_size(Some(wgpu::TextureAspect::DepthOnly));
            let texel = texel.or(desc.format.block_copy_size(None)).unwrap_or(0);
            config.width as u64 * config.height as u64 * desc.samples as u64 * texel as u64
        })
        .sum();
    let scene = &views.iter().find(|(target, _)| *target == Target::Scene).expect("a target").1;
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
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits,
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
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

        let pipelines = pipelines(&device, &layouts, config.format, depth, shaders)?;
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
        self.pipelines = pipelines(&self.device, &self.layouts, self.config.format, self.depth, shaders)?;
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
            tiles_held: self.tiles.len() as u32,
            target_bytes: self.targets.bytes,
            vertex_bytes: self.aircraft.vertex_bytes + self.tiles.len() as u64 * tile_vertex_bytes,
            index_bytes: self.aircraft.index_bytes + self.tile_index_bytes,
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

        let surface = frame.texture.create_view(&Default::default());
        let target = |target: Target| match target {
            Target::Surface => &surface,
            held => self.targets.view(held),
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        for desc in &PASSES {
            // A colour target with several samples is only there to be
            // resolved, and depth only serves the pass that wrote it, so
            // neither is kept.
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(desc.name),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target(desc.color),
                    depth_slice: None,
                    resolve_target: desc.resolve.map(target),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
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
                // Where a pass's GPU time will be measured from.
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut drawn = PassStats {
                name: desc.name,
                ..PassStats::default()
            };
            for draw in desc.draws {
                let Drawn { draw_calls, triangles } = match draw {
                    Draw::Terrain => self.draw_terrain(&mut pass, view),
                    Draw::Aircraft => self.draw_aircraft(&mut pass),
                    Draw::Sky => self.draw_sky(&mut pass),
                    Draw::Tonemap => self.draw_tonemap(&mut pass),
                };
                drawn.draw_calls += draw_calls;
                drawn.triangles += triangles;
            }
            stats.passes.push(drawn);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        stats
    }

    fn draw_terrain(&self, pass: &mut wgpu::RenderPass, view: &View) -> Drawn {
        let mut drawn = Drawn::default();
        pass.set_pipeline(&self.pipelines.terrain);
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
        pass.set_pipeline(&self.pipelines.aircraft);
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
        pass.set_pipeline(&self.pipelines.sky);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
        Drawn {
            draw_calls: 1,
            triangles: 1,
        }
    }

    /// One triangle that covers the screen.
    fn draw_tonemap(&self, pass: &mut wgpu::RenderPass) -> Drawn {
        pass.set_pipeline(&self.pipelines.tonemap);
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
                if let Err(e) = sources(&shaders, &defines(depth, surface)) {
                    panic!("{depth:?}, {surface:?}: {e}");
                }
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
