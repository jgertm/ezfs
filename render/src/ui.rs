//! A platform-independent GPU overlay. Scene capture is below all UI; the
//! pause blur is made once per opening and never reads a previous UI frame.
use wgpu::util::DeviceExt;

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Vertex {
    position: [f32; 2],
    color: [f32; 4],
}

#[derive(Default)]
pub struct Frame {
    vertices: Vec<Vertex>,
    images: Vec<(u64, [f32; 4])>,
    pub paused: bool,
    pub size: (u32, u32),
}
impl Frame {
    pub fn new(size: (u32, u32), paused: bool) -> Self {
        Self {
            size,
            paused,
            ..Self::default()
        }
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let point = |x, y| Vertex {
            position: [
                2.0 * x / self.size.0 as f32 - 1.0,
                1.0 - 2.0 * y / self.size.1 as f32,
            ],
            color,
        };
        self.vertices.extend([
            point(x, y),
            point(x + w, y),
            point(x, y + h),
            point(x, y + h),
            point(x + w, y),
            point(x + w, y + h),
        ]);
    }
    pub fn image(&mut self, key: u64, rect: [f32; 4]) {
        self.images.push((key, rect));
    }

    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: [f32; 4]) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy).max(0.001);
        let (nx, ny) = (-dy * width / length / 2.0, dx * width / length / 2.0);
        let vertex = |x: f32, y: f32| Vertex {
            position: [
                2.0 * x / self.size.0 as f32 - 1.0,
                1.0 - 2.0 * y / self.size.1 as f32,
            ],
            color,
        };
        let points = [
            vertex(a[0] + nx, a[1] + ny),
            vertex(b[0] + nx, b[1] + ny),
            vertex(a[0] - nx, a[1] - ny),
            vertex(b[0] - nx, b[1] - ny),
        ];
        self.vertices.extend([
            points[0], points[1], points[2], points[2], points[1], points[3],
        ]);
    }
    /// Compact live Aircraft Actions panel. The caller adapts shared session
    /// rows to (label, value, enabled); pause screens always take precedence.
    pub fn actions(&mut self, rows: &[(&str, &str, bool)], selected: usize) {
        if self.paused || rows.is_empty() {
            return;
        }
        let scale = (self.size.1 as f32 / 800.0).clamp(0.65, 1.5);
        let (x, y, width, line) = (24.0 * scale, 66.0 * scale, 370.0 * scale, 30.0 * scale);
        self.rect(
            x,
            y,
            width,
            (rows.len() as f32 + 2.0) * line,
            [0.02, 0.04, 0.07, 0.82],
        );
        self.text(
            x + 16.0 * scale,
            y + 14.0 * scale,
            10.0 * scale,
            "AIRCRAFT ACTIONS",
            [0.58, 0.67, 0.75, 1.0],
        );
        for (i, (label, value, enabled)) in rows.iter().enumerate() {
            let at = y + (i as f32 + 1.5) * line;
            if i == selected {
                self.rect(
                    x + 6.0 * scale,
                    at - 7.0 * scale,
                    width - 12.0 * scale,
                    line - 2.0 * scale,
                    [0.4, 0.56, 0.68, 0.24],
                );
            }
            self.text(
                x + 16.0 * scale,
                at,
                11.0 * scale,
                label,
                if *enabled {
                    [0.91, 0.94, 0.97, 1.0]
                } else {
                    [0.4, 0.46, 0.52, 1.0]
                },
            );
            self.text(
                x + width - (16.0 + value.chars().count() as f32 * 9.0) * scale,
                at,
                10.0 * scale,
                value,
                [1.0, 0.73, 0.34, 1.0],
            );
        }
    }
    pub fn text(&mut self, x: f32, y: f32, size: f32, text: &str, color: [f32; 4]) {
        let pixel = size / 7.0;
        let mut at = x;
        for c in text.chars() {
            let rows = glyph(c.to_ascii_uppercase());
            for (j, row) in rows.into_iter().enumerate() {
                for i in 0..5 {
                    if row & (1 << (4 - i)) != 0 {
                        self.rect(
                            at + i as f32 * pixel,
                            y + j as f32 * pixel,
                            pixel,
                            pixel,
                            color,
                        );
                    }
                }
            }
            at += 6.0 * pixel;
        }
    }
}
// Original compact 5 x 7 lettering. No platform font or rasterizer dependency.
fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 25, 21, 19, 19, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 27, 17],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        '.' => [0, 0, 0, 0, 0, 6, 6],
        ',' => [0, 0, 0, 0, 6, 6, 4],
        ':' => [0, 6, 6, 0, 6, 6, 0],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        '/' => [1, 2, 2, 4, 8, 8, 16],
        '%' => [25, 25, 2, 4, 8, 19, 19],
        '(' => [2, 4, 8, 8, 8, 4, 2],
        ')' => [8, 4, 2, 2, 2, 4, 8],
        '&' => [12, 18, 20, 8, 21, 18, 13],
        '?' => [14, 17, 1, 2, 4, 0, 4],
        '=' => [0, 0, 31, 0, 31, 0, 0],
        '>' => [16, 8, 4, 2, 4, 8, 16],
        '<' => [1, 2, 4, 8, 4, 2, 1],
        '\'' => [4, 4, 8, 0, 0, 0, 0],
        '"' => [10, 10, 0, 0, 0, 0, 0],
        '©' => [14, 17, 23, 21, 23, 17, 14],
        '°' => [6, 9, 9, 6, 0, 0, 0],
        '·' => [0, 0, 0, 4, 0, 0, 0],
        '−' | '–' => [0, 0, 0, 31, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        ' ' => [0; 7],
        _ => [31, 17, 1, 2, 4, 0, 4],
    }
}
pub(crate) struct Overlay {
    pipeline: wgpu::RenderPipeline,
    image_pipeline: wgpu::RenderPipeline,
    images: std::collections::HashMap<u64, wgpu::BindGroup>,
    background: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    scene: Option<(
        wgpu::TextureView,
        wgpu::BindGroup,
        wgpu::TextureView,
        wgpu::BindGroup,
        (u32, u32),
    )>,
    pub(crate) frozen: bool,
    pub frame: Frame,
}
impl Overlay {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shared UI"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("UI scene"),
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
        let bg_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("UI background"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let ui_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("UI"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![0=>Float32x2,1=>Float32x4];
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: 24,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        })];
        let make = |entry: &str, ui: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(if ui { &ui_layout } else { &bg_layout }),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(if ui { "text_vertex" } else { "screen" }),
                    compilation_options: Default::default(),
                    buffers: if ui { &buffers } else { &[] },
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: ui.then_some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let image_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("UI image"),
            layout: Some(&bg_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("text_vertex"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("image_pixel"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline: make("ink", true),
            image_pipeline,
            images: Default::default(),
            background: make("copy_scene", false),
            blur: make("blur_scene", false),
            layout,
            scene: None,
            frozen: false,
            frame: Frame::default(),
        }
    }
    pub fn image(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: u64,
        size: (u32, u32),
        rgba: &[u8],
    ) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("UI thumbnail"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.0 * 4),
                rows_per_image: Some(size.1),
            },
            texture.size(),
        );
        let view = texture.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("UI thumbnail"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        self.images.insert(key, group);
    }
    pub fn scene(
        &mut self,
        device: &wgpu::Device,
        size: (u32, u32),
        format: wgpu::TextureFormat,
    ) -> wgpu::TextureView {
        if self.scene.as_ref().is_none_or(|s| s.4 != size) {
            let texture = || {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("UI scene capture"),
                        size: wgpu::Extent3d {
                            width: size.0,
                            height: size.1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            let group = |view: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &self.layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    }],
                })
            };
            let (scene, blurred) = (texture(), texture());
            self.scene = Some((
                scene.clone(),
                group(&scene),
                blurred.clone(),
                group(&blurred),
                size,
            ));
            self.frozen = false;
        }
        self.scene.as_ref().unwrap().0.clone()
    }
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
    ) {
        let Some((_, scene, blurred, frozen, _)) = &self.scene else {
            return;
        };
        let background = |encoder: &mut wgpu::CommandEncoder,
                          target,
                          pipeline: &wgpu::RenderPipeline,
                          group: &wgpu::BindGroup| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("UI backdrop"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        };
        if self.frame.paused && !self.frozen {
            background(encoder, blurred, &self.blur, scene);
        }
        background(
            encoder,
            output,
            &self.background,
            if self.frame.paused { frozen } else { scene },
        );
        self.frozen = self.frame.paused;
        if !self.frame.vertices.is_empty() {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("UI text"),
                contents: bytemuck::cast_slice(&self.frame.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("UI"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: output,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..self.frame.vertices.len() as u32, 0..1);
        }
        for (key, [x, y, w, h]) in &self.frame.images {
            let Some(group) = self.images.get(key) else {
                continue;
            };
            let v = |x: f32, y: f32, u: f32, v: f32| Vertex {
                position: [
                    2.0 * x / self.frame.size.0 as f32 - 1.0,
                    1.0 - 2.0 * y / self.frame.size.1 as f32,
                ],
                color: [u, v, 0.0, 1.0],
            };
            let vertices = [
                v(*x, *y, 0.0, 0.0),
                v(x + w, *y, 1.0, 0.0),
                v(*x, y + h, 0.0, 1.0),
                v(*x, y + h, 0.0, 1.0),
                v(x + w, *y, 1.0, 0.0),
                v(x + w, y + h, 1.0, 1.0),
            ];
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("UI image rectangle"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("UI thumbnail"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: output,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.image_pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..1);
        }
    }
}
const SHADER: &str = r#"
struct Text { @builtin(position) position: vec4f, @location(0) color: vec4f }
@vertex fn text_vertex(@location(0) at: vec2f, @location(1) color: vec4f) -> Text { return Text(vec4f(at,0,1),color); }
@fragment fn image_pixel(in: Text) -> @location(0) vec4f { return read(vec2i(in.color.xy*vec2f(textureDimensions(scene)))); }
@fragment fn ink(in: Text) -> @location(0) vec4f { return in.color; }
@group(0) @binding(0) var scene: texture_2d<f32>;
@vertex fn screen(@builtin(vertex_index) i: u32)->@builtin(position) vec4f { let p=array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3)); return vec4f(p[i],0,1); }
fn read(at: vec2i)->vec4f { return textureLoad(scene,clamp(at,vec2i(0),vec2i(textureDimensions(scene))-1),0); }
@fragment fn copy_scene(@builtin(position) at: vec4f)->@location(0) vec4f { return read(vec2i(at.xy)); }
@fragment fn blur_scene(@builtin(position) at: vec4f)->@location(0) vec4f {
 var color=vec4f(0); var weight=0.0;
 for(var y=-4;y<=4;y++) { for(var x=-4;x<=4;x++) { let w=exp(-f32(x*x+y*y)/8.0); color+=w*read(vec2i(at.xy)+vec2i(x,y)*2); weight+=w; } }
 return color/weight;
}
"#;

#[cfg(all(test, feature = "naga"))]
mod tests {
    #[test]
    fn shared_overlay_shader_validates() {
        let module = naga::front::wgsl::parse_str(super::SHADER).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }
}
