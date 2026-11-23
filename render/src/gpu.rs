//! The wgpu side: device, pipelines and the per-frame draw.

use bytemuck::{Pod, Zeroable};
use glam::{DVec2, Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::mesh::{Vertex, mesh};
use crate::{Cuboid, Shaders, View};

const MAX_CUBOIDS: usize = 24;
const SAMPLES: u32 = 4;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The camera is never treated as closer to the ground than this, m.
const MIN_HEIGHT: f64 = 0.1;
/// Ground pattern coordinates wrap at this distance, m, so that fine
/// detail keeps its precision far from the origin. The pattern jumps
/// when the camera crosses a multiple of it.
const PATTERN_PERIOD: f64 = 65_536.0;
const NEAR: f32 = 0.2;
const FAR: f32 = 2000.0;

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
    counts: [u32; 4],
    cuboids: [[[f32; 4]; 2]; MAX_CUBOIDS],
}

/// Right-handed perspective projection looking down -z, depth 0..1.
fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    let depth = far / (near - far);
    Mat4::from_cols_array_2d(&[
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, depth, -1.0],
        [0.0, 0.0, near * depth, 0.0],
    ])
}

fn frame_uniform(view: &View, aspect: f32, cuboids: &[Cuboid], encode_srgb: bool) -> FrameUniform {
    let tan = (view.fov_y / 2.0).tan();
    let model = Mat4::from_rotation_translation(
        view.aircraft_rot,
        (view.aircraft_pos - view.camera_pos).as_vec3(),
    );
    let projection = perspective(view.fov_y, aspect, NEAR, FAR);
    let mut packed = [[[0.0; 4]; 2]; MAX_CUBOIDS];
    for (slot, c) in packed.iter_mut().zip(cuboids) {
        *slot = [c.center.extend(0.0).to_array(), c.half.extend(0.0).to_array()];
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
        counts: [cuboids.len().min(MAX_CUBOIDS) as u32, encode_srgb as u32, 0, 0],
        cuboids: packed,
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

struct Pipelines {
    world: wgpu::RenderPipeline,
    aircraft: wgpu::RenderPipeline,
}

fn pipelines(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    shaders: &Shaders,
) -> Result<Pipelines, String> {
    let world_source = format!("{}\n{}", shaders.common, shaders.world);
    let aircraft_source = format!("{}\n{}", shaders.common, shaders.aircraft);
    validate("world.wgsl", &world_source)?;
    validate("aircraft.wgsl", &aircraft_source)?;

    let module = |label, source: String| {
        device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        })
    };
    let pipeline = |label,
                    module: &wgpu::ShaderModule,
                    buffers: &[Option<wgpu::VertexBufferLayout>],
                    depth_test: bool,
                    cull_mode| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers,
            },
            primitive: wgpu::PrimitiveState {
                cull_mode,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(depth_test),
                depth_compare: Some(if depth_test {
                    wgpu::CompareFunction::Less
                } else {
                    wgpu::CompareFunction::Always
                }),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLES,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        })
    };

    let vertex_layout = wgpu::VertexBufferLayout {
        array_stride: size_of::<Vertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3],
    };
    Ok(Pipelines {
        world: pipeline("world", &module("world", world_source), &[], false, None),
        aircraft: pipeline(
            "aircraft",
            &module("aircraft", aircraft_source),
            &[Some(vertex_layout)],
            true,
            Some(wgpu::Face::Back),
        ),
    })
}

/// Multisampled colour and depth targets, sized to the surface.
struct Targets {
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
}

fn targets(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) -> Targets {
    let texture = |label, format| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: config.width,
                    height: config.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: SAMPLES,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    Targets {
        color: texture("color", config.format),
        depth: texture("depth", DEPTH_FORMAT),
    }
}

fn vertex_buffer(device: &wgpu::Device, cuboids: &[Cuboid]) -> (wgpu::Buffer, u32) {
    let vertices = mesh(cuboids);
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("aircraft"),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    (buffer, vertices.len() as u32)
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    backend: wgpu::Backend,
    config: wgpu::SurfaceConfiguration,
    layout: wgpu::PipelineLayout,
    bind_group: wgpu::BindGroup,
    frame_buffer: wgpu::Buffer,
    pipelines: Pipelines,
    targets: Targets,
    cuboids: Vec<Cuboid>,
    vertices: wgpu::Buffer,
    vertex_count: u32,
}

impl Renderer {
    pub async fn new(
        target: wgpu::SurfaceTarget<'static>,
        width: u32,
        height: u32,
        shaders: &Shaders,
        cuboids: &[Cuboid],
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
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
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
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("frame"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });

        let pipelines = pipelines(&device, &layout, config.format, shaders)?;
        let targets = targets(&device, &config);
        let (vertices, vertex_count) = vertex_buffer(&device, cuboids);
        Ok(Renderer {
            surface,
            device,
            queue,
            backend: adapter.get_info().backend,
            config,
            layout,
            bind_group,
            frame_buffer,
            pipelines,
            targets,
            cuboids: cuboids.to_vec(),
            vertices,
            vertex_count,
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
        self.targets = targets(&self.device, &self.config);
    }

    /// Swaps in new shaders. On error the current ones stay in use.
    pub fn set_shaders(&mut self, shaders: &Shaders) -> Result<(), String> {
        self.pipelines = pipelines(&self.device, &self.layout, self.config.format, shaders)?;
        Ok(())
    }

    /// Replaces the aircraft's shape.
    pub fn set_cuboids(&mut self, cuboids: &[Cuboid]) {
        (self.vertices, self.vertex_count) = vertex_buffer(&self.device, cuboids);
        self.cuboids = cuboids.to_vec();
    }

    pub fn render(&mut self, view: &View) {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            _ => return,
        };
        let aspect = self.config.width as f32 / self.config.height as f32;
        let uniform = frame_uniform(view, aspect, &self.cuboids, !self.config.format.is_srgb());
        self.queue
            .write_buffer(&self.frame_buffer, 0, bytemuck::bytes_of(&uniform));

        let resolved = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.targets.color,
                    depth_slice: None,
                    resolve_target: Some(&resolved),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.targets.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.pipelines.world);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.pipelines.aircraft);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.draw(0..self.vertex_count, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
    }
}
