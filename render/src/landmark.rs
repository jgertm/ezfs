//! Landmarks on the GPU: structures that stand out of the terrain, as
//! meshes made by a generator (`landmark::mesh` has the file; the page
//! turns it into this).
//!
//! # Thin things
//!
//! A light pole is 0.25 m thick and a barrier 0.8 m high: under a pixel
//! from a few hundred metres, and from 20 km so is the whole bridge. A
//! triangle thinner than a pixel is drawn where it happens to cover a
//! sample and not where it does not, which shimmers as the camera
//! moves. So every vertex carries the cross-section it is part of: where
//! it is in it (`place`), how far the cross-section reaches either way
//! (`reach_right`, `reach_up`) and half the length of the part along
//! its axis. The vertex shader (`landmark.wgsl`) works out how many
//! pixels thick the part is as seen; if that is less than one it widens
//! the cross-section, across the line of sight only, to one pixel, and
//! the fragment is drawn that much fainter: what a pixel gets is the
//! share of it the part really covers. A part under a sixteenth of a
//! pixel thick is faded out over the next halving, and gone
//! (`landmark::index::GONE`): from there a level of detail may leave it
//! out. Nothing pops and nothing aliases; a far bridge is a faint line.
//!
//! The draw blends, and comes after the sky so that there is something
//! behind it to blend with. It still writes depth: one thin part behind
//! another loses the far one where they cross, which is a part of a
//! pixel of a part of a pixel.

use bytemuck::{Pod, Zeroable};
use glam::DVec3;
use wgpu::util::DeviceExt;

/// One mipmapped image shared by every billboard face. The mesh files
/// carry only their UVs and are independent of the artwork.
pub(crate) fn billboard_art(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(wgpu::TextureView, wgpu::Sampler), String> {
    let png = include_bytes!("../artwork/billboard.png");
    let error = |e: png::DecodingError| format!("billboard artwork: {e}");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(error)?;
    let mut pixels = vec![0; reader.output_buffer_size().ok_or("billboard image is too large")?];
    let info = reader.next_frame(&mut pixels).map_err(error)?;
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return Err("billboard image must be RGB or RGBA".into()),
    };
    let (width, height) = (info.width, info.height);
    if !width.is_power_of_two() || !height.is_power_of_two() {
        return Err("billboard image dimensions must be powers of two".into());
    }
    let mut data: Vec<[u8; 4]> = pixels[..info.buffer_size()].chunks_exact(channels)
        .map(|rgb| [rgb[0], rgb[1], rgb[2], 255])
        .collect();
    let mips = width.max(height).ilog2() + 1;
    let (mut w, mut h, mut start) = (width as usize, height as usize, 0);
    // The artwork's small mip chain is averaged in linear light.
    let linear: [f32; 256] = std::array::from_fn(|i| {
        let s = i as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    });
    for _ in 1..mips {
        let next = data.len();
        for y in (0..h).step_by(2) {
            for x in (0..w).step_by(2) {
                let x1 = (x + 1).min(w - 1);
                let y1 = (y + 1).min(h - 1);
                let samples = [y * w + x, y * w + x1, y1 * w + x, y1 * w + x1];
                let channel = |c| {
                    let l = samples.iter().map(|i| linear[data[start + i][c] as usize]).sum::<f32>() * 0.25;
                    let s = if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
                    (s * 255.0).round() as u8
                };
                data.push([channel(0), channel(1), channel(2), 255]);
            }
        }
        (w, h, start) = ((w / 2).max(1), (h / 2).max(1), next);
    }
    let texture = device.create_texture_with_data(queue, &wgpu::TextureDescriptor {
        label: Some("billboard artwork"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    }, wgpu::util::TextureDataOrder::MipMajor, bytemuck::cast_slice(&data));
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("billboard artwork"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: 4,
        ..Default::default()
    });
    Ok((texture.create_view(&wgpu::TextureViewDescriptor::default()), sampler))
}

/// The most lines a landmark's road surfaces may have painted on them.
/// Mirrored in landmark.wgsl.
pub const MAX_LINES: usize = 16;

/// The most roadway lights a landmark's deck is lit by: `MAX_LAMPS` in
/// parts.wgsl.
pub const MAX_LAMPS: usize = 96;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    /// Relative to the mesh's origin, m.
    pub position: [f32; 3],
    /// How far its cross-section reaches from its middle either way, m.
    pub reach_right: [f32; 3],
    pub reach_up: [f32; 3],
    /// Where the vertex is in the cross-section, each from -1 to 1 of
    /// the two reaches; then half the part's length along its axis, m.
    pub place: [f32; 3],
    /// The surface normal, then how much of the sky the vertex sees,
    /// each scaled to 127.
    pub normal_light: [i8; 4],
    /// Texture coordinates: along and across, m.
    pub texture: [f32; 2],
    /// One of the shared materials, materials.wgsl.
    pub material: u32,
}

impl Vertex {
    #[allow(clippy::too_many_arguments)]
    pub fn new(position: [f32; 3], reach_right: [f32; 3], reach_up: [f32; 3], place: [f32; 3], normal: [f32; 3], light: f32, texture: [f32; 2], material: u32) -> Vertex {
        let byte = |v: f32| (v.clamp(-1.0, 1.0) * 127.0).round() as i8;
        Vertex {
            position,
            reach_right,
            reach_up,
            place,
            normal_light: [byte(normal[0]), byte(normal[1]), byte(normal[2]), byte(light)],
            texture,
            material,
        }
    }
}

/// The reflectance of white and of yellow traffic paint as it is on a
/// road, linear RGB: materials.wgsl says where the numbers are from.
pub const WHITE_PAINT: [f32; 3] = [0.6, 0.6, 0.6];
pub const YELLOW_PAINT: [f32; 3] = [0.55, 0.38, 0.03];
/// A rail's worn head, as the roads have it (`ROAD_RAIL`, roads.wgsl).
pub const RAIL_PAINT: [f32; 3] = [0.5, 0.48, 0.45];

/// A line painted along a road surface, in its texture coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Its middle across the surface and half its width, m.
    pub offset: f32,
    pub half_width: f32,
    /// For a broken line, the length of a cycle and of a stripe and
    /// where along the surface a stripe begins, m; a cycle of 0 for a
    /// solid one.
    pub cycle: f32,
    pub stripe: f32,
    pub phase: f32,
    /// Its paint's reflectance, linear RGB.
    pub color: [f32; 3],
}

/// Instance-rate attributes. A zero scale is reserved for the original
/// draw, whose vertex inputs pass through untouched.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Placement {
    pub translation: [f32; 3],
    pub ordinal: u32,
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

/// A landmark at one level of detail.
pub struct Mesh {
    pub placements: Vec<Placement>,
    pub origin: DVec3,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// At most `MAX_LINES`.
    pub lines: Vec<Line>,
    /// Whether it is an airport's: its thick parts are closed bodies that
    /// stand on the ground (`gpu::Draw::LandmarkLarge`).
    pub airport: bool,
}

/// What `gpu::Renderer::trees_seen` found.
#[derive(Clone, Copy, Debug, Default)]
pub struct TreesSeen {
    /// The placements of all the landmarks held, trees or not.
    pub held: u64,
    /// The trees and low plants drawn.
    pub drawn: u64,
    /// Those that stand in the picture and are a pixel wide or wider.
    pub in_sight: u64,
    /// Those of them that were not drawn.
    pub missing: u64,
    /// The most that a shape drawn was from the finest, in pixels of the
    /// detail that levels are chosen for.
    pub error: f32,
}

/// What the crown of a near tree looks like (`foliage`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leaves {
    /// Lumps, as of a broad tree.
    Lumps,
    /// So many layers of branches that droop, as of a fir.
    Layers(u8),
    /// As the finest shape has them.
    Fronds,
}

/// A shape of a kind of tree 1 m high, whose crown is 1 m in radius.
pub struct TreeShape {
    pub vertices: Vec<Vertex>,
    /// The crown's, then the trunk's.
    pub indices: Vec<u32>,
    /// How far it is from the finest, as a share of a placement's `scale`
    /// across.
    pub error: f32,
}

/// A kind of tree (`gpu::Renderer::upload_trees`).
pub struct TreeKind {
    /// The finest first.
    pub shapes: Vec<TreeShape>,
    pub leaves: Leaves,
}

/// A tile of trees.
pub struct Trees {
    pub origin: DVec3,
    pub placements: Vec<Placement>,
    /// Which kind the placements are of, and how many after each other.
    pub stands: Vec<(usize, u32)>,
    /// How many times the trees were halved in number for this level: which
    /// are left is `thin`'s order.
    pub halved: u8,
    /// Whether they stand as a closed wood, whose trees far off are fewer
    /// and wider (`thin::CLOSED_CROWN`).
    pub closed: bool,
}

/// Mirrors `Landmark` in landmark.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Uniform {
    /// The mesh's origin relative to the camera, then how many lines.
    pub offset: [f32; 4],
    /// Each line: offset, half width, cycle, stripe; then phase and colour.
    pub lines: [[[f32; 4]; 2]; MAX_LINES],
    /// Its roadway lights: each the middle of its head from the mesh's
    /// origin, m, and its lumens; then how many, and their white.
    pub lamps: [[f32; 4]; MAX_LAMPS],
    pub lamp_info: [f32; 4],
    /// The line the heads are sorted along (`lamp_order`).
    pub lamp_axis: [f32; 4],
    /// x: a lit window's luminance, cd/m², in the regional buildings of
    /// the block under the landmark (`building::rules::WINDOW_LUMINANCE`
    /// of a civic building times the block's window scale); 0 if unknown.
    pub window: [f32; 4],
}

/// A landmark's roadway lights as the renderer takes them: where each
/// head is (ECEF) and its lumens, and their white, linear sRGB of
/// luminance 1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lamps {
    pub heads: Vec<(glam::DVec3, f32)>,
    pub colour: glam::Vec3,
}

pub(crate) fn uniform(lines: &[Line], lamps: Option<&Lamps>, window: f32, origin: glam::DVec3) -> Uniform {
    let mut uniform = Uniform::zeroed();
    uniform.window[0] = window;
    uniform.offset[3] = lines.len().min(MAX_LINES) as f32;
    for (slot, line) in uniform.lines.iter_mut().zip(lines) {
        *slot = [[line.offset, line.half_width, line.cycle, line.stripe], [line.phase, line.color[0], line.color[1], line.color[2]]];
    }
    if let Some(lamps) = lamps {
        let heads: Vec<(glam::Vec3, f32)> = lamps.heads.iter().take(MAX_LAMPS).map(|(at, lumens)| ((*at - origin).as_vec3(), *lumens)).collect();
        let (axis, sorted) = lamp_order(&heads);
        for (slot, (at, lumens)) in uniform.lamps.iter_mut().zip(&sorted) {
            *slot = at.extend(*lumens).to_array();
        }
        uniform.lamp_info = [heads.len() as f32, lamps.colour.x, lamps.colour.y, lamps.colour.z];
        uniform.lamp_axis = axis.extend(0.0).to_array();
    }
    uniform
}

/// Sort lamp heads by their projection onto an approximate longest axis. Return the axis and sorted heads.
/// Find the farthest head from the first head, then the farthest head from that endpoint.
/// The shader can restrict its search along this axis. Projection cannot increase the distance between two heads.
fn lamp_order(heads: &[(glam::Vec3, f32)]) -> (glam::Vec3, Vec<(glam::Vec3, f32)>) {
    let farthest = |from: glam::Vec3| heads.iter().map(|h| h.0).max_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from))).unwrap_or(from);
    let Some(first) = heads.first() else { return (glam::Vec3::ZERO, Vec::new()) };
    let a = farthest(first.0);
    let b = farthest(a);
    let axis = (b - a).normalize_or_zero();
    let mut sorted = heads.to_vec();
    sorted.sort_by(|p, q| p.0.dot(axis).total_cmp(&q.0.dot(axis)));
    (axis, sorted)
}
