//! The bridges of the map on the GPU: many tiles of many decks
//! (`landmark::bridges`), drawn in one draw.
//!
//! A landmark is a draw of its own (`landmark`), with its lines in a
//! uniform. Sixteen thousand decks in a few hundred tiles cannot be:
//! the frame has a budget of draws. So every tile's vertices go into
//! one buffer, an arena, at a place of their own, and its indices into
//! a second, already counted from that place; the indices of the tiles
//! to draw are copied together, on the GPU, into a third whenever that
//! set changes, and drawn at once.
//!
//! The vertices are a landmark's (`landmark::Vertex`), each about its
//! tile's origin. What differs from deck to deck a vertex finds through
//! its `material`: the low eight bits are the material, the rest the
//! deck's slot in a table of decks (`Part`), which says which tile it
//! is in, which lines are painted on it and where it fades out with its
//! road. Each frame the tiles' origins relative to the camera are
//! written into a table of their own: positions stay in f32 about an
//! origin near them, as a landmark's do. `landmark_batch.wgsl` reads
//! the tables.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use glam::DVec3;

use crate::landmark::{Line, Vertex};

/// A tile of decks as the renderer takes it.
pub struct Mesh {
    pub origin: DVec3,
    /// Each vertex's `material` holds its deck's index in `parts` above
    /// its eighth bit; the renderer counts it on to the deck's slot.
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub parts: Vec<Part>,
    /// The height of its tallest thing above the ground, m: how far its
    /// shadow is followed beyond a cascade's cube (`TALLEST` for decks).
    pub tallest: f32,
    /// Whether it is a tile of buildings, drawn before the terrain
    /// (`gpu::Draw::Buildings`), rather than of decks, drawn over it.
    /// Every face of it is then of the buildings' one material
    /// (`BUILDING_WALL`), the only one that their shaders draw, and no
    /// face of a tile of decks is.
    pub buildings: bool,
    /// How many of `indices` are in each cell of the tile, in order
    /// (`CELLS`): a tile of buildings is judged cell by cell for what of
    /// it is drawn opaque or large (`gpu::Renderer::opaque_buildings`).
    /// Empty for decks: the renderer makes theirs as they arrive
    /// (`deck_cells`), for the shadows' casters alone.
    pub cells: Vec<u32>,
}

/// The cascades of the shadow maps a cell's houses cast into, its
/// buildings no thicker than `crate::HOUSE_THICKNESS`: all but the
/// coarsest, to 5.4 km. The fourth takes them from tiles of level 13 or
/// finer (`app::bridges::CAST_TEXELS`), as they are drawn there: a block's
/// shadow lies about a block that is itself in sight. In the coarsest map
/// a house is less than a texel across, and only a coarser level's blocks
/// would stand in for it: a row of houses, their gardens and the street
/// between them as one, its shadow a dark patch. A
/// tile of blocks casts into the coarsest map by its far casters, its
/// buildings thicker than a house merged apart from the houses
/// (`building::lod::far`), under a key of their own.
pub const HOUSE_CASCADES: usize = 4;

/// How many cells a tile of decks is cut into (`deck_cells`): 64, so
/// that a long bridge in a coarse tile casts into a fine cascade only
/// by the part of it near the camera.
pub const DECK_CELLS: usize = 64;

/// A tile of decks' `count` indices as cells: `DECK_CELLS` runs of
/// whole triangles, in their order. A deck is made along its path, so
/// a run of its triangles is a short length of it. The order is kept:
/// decks drawn in another order resolve ties of depth otherwise, and
/// pixels change. Returns each cell's count of indices: the decks'
/// `Mesh::cells`, made as they arrive.
pub fn deck_cells(count: usize) -> Vec<u32> {
    let triangles = count / 3;
    let per = triangles.div_ceil(DECK_CELLS).max(1) * 3;
    (0..count).step_by(per).map(|start| (count - start).min(per) as u32).collect()
}

/// The least half thickness, in texels of each cascade, of a building
/// drawn into the cascade (`Cell::bands`): half a texel in the four
/// finest; twice that in the coarsest, whose casters are within two
/// texels of the buildings' shapes (`app::bridges::CAST_TEXELS`).
pub const CUT_TEXELS: [f64; crate::shadow::CASCADES] = [0.5, 0.5, 0.5, 0.5, 1.0];

/// Cells along a side of a tile of buildings: 4, so that a cell's
/// farthest point from a camera a few kilometres off is within a third
/// or so of its nearest (a level-14 tile's cells are 600 m across), and
/// a building near the camera is not judged as at the tile's far side.
pub const CELLS: usize = 4;

/// How a tile of buildings' parts are grouped into cells: by where they
/// are, `CELLS` by `CELLS` of the tile, each cell's other buildings
/// first, then its houses (`crate::HOUSE_THICKNESS` thick or less),
/// apart: a cell of houses alone is drawn cheaply where they are small
/// (`gpu::Draw::BuildingsCheap`).
pub const CELL_GROUPS: usize = 2 * CELLS * CELLS;

/// A deck: its lines, at most `landmark::MAX_LINES`, and the pixel
/// sizes, m, where it begins to fade with the road it carries and where
/// it is gone.
pub struct Part {
    pub lines: Vec<Line>,
    pub fade: [f32; 2],
    /// A building's (`building`): its look and its kind packed as
    /// `Building::packed`; zeros for a deck.
    pub building: Building,
}

/// What the shader knows of a building, beside its fade: none for a deck.
/// What it is made of is `building::look`'s, which the page unpacks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Building {
    /// Its walls' reflectance (a curtain wall's glass's tint) and its
    /// roof's, linear RGB.
    pub wall: [f32; 3],
    pub roof: [f32; 3],
    /// Its walls' form (`building::look::Form::code`): punched, strip,
    /// curtain or panel; whether its ground floor is a shop's, glass most
    /// of its storey; whether its roof is a steep roof's material,
    /// shingle or tile, however its level draws it.
    pub form: u32,
    pub storefront: bool,
    pub pitched: bool,
    /// Which way what lies on its roof is laid out, in 32nds of a quarter
    /// turn from east (`building::tile::turned`).
    pub turned: u32,
    /// Whether its level roof has rows of skylights, as a shed's.
    pub skylights: bool,
    /// How much of a bay and of a storey is glass.
    pub across: f32,
    pub along: f32,
    pub kind: u32,
    pub storey: f32,
    /// From 0 to 1, by `noise` of its place: which windows are lit.
    pub look: f32,
    /// The luminance of a lit window at night, cd/m².
    pub window: f32,
}

impl Building {
    /// Three words for the shader (`BridgePart::lines` x, y and w): the
    /// walls' colour in 255ths, red lowest, with the form in the next two
    /// bits, then a bit for a shop's ground floor and one for a steep
    /// roof's material; the roof's colour likewise, with the turn of what
    /// lies on it in the next five and a bit for skylights; and the kind plus one
    /// in the low four bits (0 for a deck), the glass across a bay and
    /// along a storey in 255ths in the next eight each, the storey in
    /// decimetres in the last twelve.
    pub fn words(&self) -> [u32; 3] {
        if self.storey <= 0.0 {
            return [0; 3];
        }
        let byte = |a: f32| (a.clamp(0.0, 1.0) * 255.0).round() as u32;
        let rgb = |c: [f32; 3]| byte(c[0]) | byte(c[1]) << 8 | byte(c[2]) << 16;
        [
            rgb(self.wall) | (self.form & 3) << 24 | u32::from(self.storefront) << 26 | u32::from(self.pitched) << 27,
            rgb(self.roof) | (self.turned & 31) << 24 | u32::from(self.skylights) << 29,
            (self.kind + 1).min(15) | byte(self.across) << 4 | byte(self.along) << 12 | ((self.storey * 10.0).round() as u32).min(4095) << 20,
        ]
    }
}

/// Mirrors `BridgePart` in landmark_batch.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct PartUniform {
    /// The first line, how many, and the tile's slot.
    pub lines: [u32; 4],
    pub fade: [f32; 4],
}

/// Mirrors `PaintedLine` in materials.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct LineUniform {
    pub place: [f32; 4],
    pub paint: [f32; 4],
}

/// Ranges handed out of a run of slots: first fit, freed ranges joined
/// to their neighbours.
#[derive(Default)]
pub(crate) struct Ranges {
    /// Free ranges by start: (start, length).
    free: Vec<(u32, u32)>,
    pub capacity: u32,
    /// Maximum number of slots in one device buffer. Zero means unlimited.
    /// Apply both WebGPU limits when the entire storage buffer is bound: maxBufferSize and maxStorageBufferBindingSize.
    pub most: u32,
}

impl Ranges {
    /// An empty run that may grow to `most` slots.
    pub fn limited(most: u32) -> Ranges {
        Ranges { most, ..Default::default() }
    }

    /// A range of `n`, growing the run if it must: the new capacity is
    /// then larger, and what is held must be moved to a buffer as large.
    /// None if it cannot grow so far (`most`): nothing is changed.
    pub fn take(&mut self, n: u32) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        if let Some(i) = self.free.iter().position(|&(_, length)| length >= n) {
            let (start, length) = self.free[i];
            if length == n {
                self.free.remove(i);
            } else {
                self.free[i] = (start + n, length - n);
            }
            return Some(start);
        }
        // Grown by a quarter or as much as asked, whichever is more: the
        // slack is memory held; a free range at the end is taken into the
        // new one.
        let tail = self.free.last().filter(|&&(start, length)| start + length == self.capacity).copied();
        let start = tail.map_or(self.capacity, |(start, _)| start);
        if self.most > 0 && start as u64 + n as u64 > self.most as u64 {
            return None;
        }
        if tail.is_some() {
            self.free.pop();
        }
        let mut grown = (self.capacity + self.capacity / 4).max(start + n).max(1024);
        if self.most > 0 {
            grown = grown.min(self.most);
        }
        if grown > start + n {
            self.free.push((start + n, grown - start - n));
        }
        self.capacity = grown;
        Some(start)
    }

    pub fn give(&mut self, start: u32, n: u32) {
        if n == 0 {
            return;
        }
        let at = self.free.partition_point(|&(s, _)| s < start);
        self.free.insert(at, (start, n));
        // Join with the next and the one before.
        if at + 1 < self.free.len() && self.free[at].0 + self.free[at].1 == self.free[at + 1].0 {
            self.free[at].1 += self.free[at + 1].1;
            self.free.remove(at + 1);
        }
        if at > 0 && self.free[at - 1].0 + self.free[at - 1].1 == self.free[at].0 {
            self.free[at - 1].1 += self.free[at].1;
            self.free.remove(at);
        }
    }
}

/// A tile in the arenas.
pub(crate) struct Held {
    pub origin: DVec3,
    /// A sphere about its vertices: the middle, from `origin`, and the
    /// radius, m. What casts into which cascade of the shadow maps.
    pub centre: glam::Vec3,
    pub radius: f32,
    pub vertices: (u32, u32),
    pub indices: (u32, u32),
    pub parts: (u32, u32),
    pub lines: (u32, u32),
    pub tile: u32,
    /// `Mesh::tallest`, `Mesh::buildings`.
    pub tallest: f32,
    pub buildings: bool,
    /// Its cells (`Mesh::cells`), each judged apart.
    pub cells: Vec<Cell>,
}

/// A cell of a tile of buildings as held: where its indices begin in the
/// tile's, from their start, and how many; a sphere about it, its middle
/// from the tile's origin, and its highest point along up there, m from
/// the origin; and its triangles, the thickest buildings' first, in
/// bands (`bands`). No bands for decks.
#[derive(Clone, Debug)]
pub struct Cell {
    pub offset: u32,
    pub count: u32,
    pub centre: glam::Vec3,
    pub radius: f32,
    pub high: f32,
    pub bands: Vec<Band>,
    /// The thickest building in it, as its tile measures one (its fade's
    /// start over eight, `building::lod::fade`).
    pub thickest: f32,
}

/// The first `indices` of a tile of buildings' triangles: those of the
/// buildings no part of which is less than `thinnest` across, m, as half
/// its plan's extents and half its height measure it (what the vertex
/// shader widens a thing thinner than a pixel by, `widened` in
/// parts.wgsl), and the least pixel, m, at which any of them begins to
/// fade (`landmark_fade`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub indices: u32,
    pub thinnest: f32,
    pub fade_start: f32,
}

/// The half thicknesses, m, the bands of a tile of buildings begin at.
const BANDS: [f32; 10] = [64.0, 32.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.25, 0.0];

/// The least half-thickness of each of a tile's `parts` parts, m, over
/// its vertices: once for the tile, for the bands of each of its cells.
pub fn thinnest(vertices: &[crate::landmark::Vertex], parts: usize, first_part: u32) -> Vec<f32> {
    let thickness = |v: &crate::landmark::Vertex| {
        let right = glam::Vec3::from_array(v.reach_right).length();
        let up = glam::Vec3::from_array(v.reach_up).length();
        if right == 0.0 && up == 0.0 { f32::INFINITY } else { right.min(up).min(v.place[2]) }
    };
    let mut thinnest = vec![f32::INFINITY; parts];
    for v in vertices {
        if let Some(t) = thinnest.get_mut(((v.material >> 8) - first_part) as usize) {
            *t = t.min(thickness(v));
        }
    }
    thinnest
}

/// A cell of a tile of buildings' indices sorted by how thick the
/// building of each triangle is, the thickest first, and its bands
/// (`Band`). `vertices` are the tile's as uploaded, their parts counted
/// from `first_part` and each as thick as `thinnest` says; `indices`
/// count from `first_vertex`.
pub fn bands(thinnest: &[f32], vertices: &[crate::landmark::Vertex], indices: &[u32], parts: &[Part], first_part: u32, first_vertex: u32) -> (Vec<u32>, Vec<Band>) {
    let part_of_vertex = |v: &crate::landmark::Vertex| ((v.material >> 8) - first_part) as usize;
    // Each triangle with its building's thickness and where its fade
    // begins, read once, and its place among the triangles: sorted by
    // the thickness, the thickest first, and by its place among those
    // as thick, which is the order a stable sort leaves.
    let mut triangles: Vec<(f32, u32, f32, [u32; 3])> = indices
        .chunks_exact(3)
        .enumerate()
        .map(|(n, t)| {
            let part = part_of_vertex(&vertices[(t[0] - first_vertex) as usize]);
            (thinnest[part], n as u32, parts[part].fade[0], [t[0], t[1], t[2]])
        })
        .collect();
    triangles.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    // The least fade of the first triangles, up to each.
    let mut least = f32::INFINITY;
    let fades: Vec<f32> = triangles
        .iter()
        .map(|t| {
            least = least.min(t.2);
            least
        })
        .collect();
    let mut bands = Vec::new();
    for at_least in BANDS {
        let count = triangles.iter().take_while(|t| t.0 >= at_least).count();
        let fade_start = if count == 0 { f32::INFINITY } else { fades[count - 1] };
        bands.push(Band { indices: 3 * count as u32, thinnest: at_least, fade_start });
    }
    (triangles.iter().flat_map(|t| t.3).collect(), bands)
}

/// `bands` as it was first written, to hold the above to.
#[cfg(test)]
fn bands_plainly(vertices: &[crate::landmark::Vertex], indices: &[u32], parts: &[Part], first_part: u32, first_vertex: u32) -> (Vec<u32>, Vec<Band>) {
    let thickness = |v: &crate::landmark::Vertex| {
        let right = glam::Vec3::from_array(v.reach_right).length();
        let up = glam::Vec3::from_array(v.reach_up).length();
        if right == 0.0 && up == 0.0 { f32::INFINITY } else { right.min(up).min(v.place[2]) }
    };
    let part_of_vertex = |v: &crate::landmark::Vertex| ((v.material >> 8) - first_part) as usize;
    let mut thinnest = vec![f32::INFINITY; parts.len()];
    for v in vertices {
        if let Some(t) = thinnest.get_mut(part_of_vertex(v)) {
            *t = t.min(thickness(v));
        }
    }
    let part_of = |i: u32| part_of_vertex(&vertices[(i - first_vertex) as usize]);
    let mut triangles: Vec<[u32; 3]> = indices.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
    triangles.sort_by(|a, b| thinnest[part_of(b[0])].total_cmp(&thinnest[part_of(a[0])]));
    let mut bands = Vec::new();
    for at_least in BANDS {
        let count = triangles.iter().take_while(|t| thinnest[part_of(t[0])] >= at_least).count();
        let fade_start = triangles[..count].iter().map(|t| parts[part_of(t[0])].fade[0]).fold(f32::INFINITY, f32::min);
        bands.push(Band { indices: 3 * count as u32, thinnest: at_least, fade_start });
    }
    (triangles.concat(), bands)
}

/// The height of the tallest deck whose shadow is followed beyond a
/// cascade's cube, m: chosen, a viaduct over a freeway's ramps. Its
/// shadow is at most 50 times as long, the sun a degree up.
pub const TALLEST: f32 = 30.0;

/// Tiles' indices copied together, in order: nearest the camera first,
/// when the set last changed, so that each cascade of the shadow maps
/// draws a run from the beginning (`gpu::draw_bridge_casters`).
pub(crate) struct Run {
    pub buffer: wgpu::Buffer,
    pub count: u32,
    pub keys: Vec<u64>,
    /// Where each of them ends in `buffer`, indices.
    pub ends: Vec<u32>,
    /// How many of `keys` are tiles of decks, which come first, and
    /// where in `buffer` the buildings' begin, indices (`gpu::pack`).
    pub decks: usize,
    pub split: u32,
    /// A number new each time `buffer` is filled or cleared, unique among
    /// all runs (`made`).
    pub made: u64,
}

/// A number not given before, for `Run::made`.
pub(crate) fn made() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The tiles of the run for the shadow maps whose shadows can reach the
/// view in one cascade (`gpu::Renderer::prepare_bridge_casters`).
#[derive(Default)]
pub(crate) struct Casters {
    /// The run's `made` when they were chosen.
    pub made: u64,
    /// Their ranges in the run's `buffer`, indices, adjacent ones joined.
    pub ranges: Vec<std::ops::Range<u32>>,
    /// The ranges copied together, when there is more than one.
    pub packed: Option<wgpu::Buffer>,
}

/// The buildings drawn, as the scene draws them: every tile's opaque
/// triangles, then the rest (`gpu::Renderer::split_buildings`).
pub(crate) struct Split {
    pub buffer: wgpu::Buffer,
    /// Where the large buildings end (`gpu::Draw::BuildingsLarge`), then
    /// the rest of the opaque ones, then all.
    pub large: u32,
    pub opaque: u32,
    /// Where the rest ends and the houses drawn cheaply begin
    /// (`gpu::Draw::BuildingsCheap`), to `far`; then the far cells drawn
    /// with one sample (`gpu::Draw::BuildingsSolid`), to `count`.
    pub cheap: u32,
    pub far: u32,
    pub count: u32,
    /// Each tile in it, and how many of its indices are large and how
    /// many opaque.
    pub tiles: Vec<(u64, Vec<(u32, u32)>)>,
}

impl Split {
    pub fn new(device: &wgpu::Device) -> Split {
        Split {
            buffer: device.create_buffer(&wgpu::BufferDescriptor { label: Some("buildings drawn"), size: 4096, usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            large: 0,
            opaque: 0,
            cheap: 0,
            far: 0,
            count: 0,
            tiles: Vec::new(),
        }
    }

    /// Forgets what it holds: it is made again. Its counts too: a view
    /// without buildings has the same tiles as this, none, and makes
    /// nothing again.
    pub fn clear(&mut self) {
        self.tiles.clear();
        (self.large, self.opaque, self.cheap, self.far, self.count) = (0, 0, 0, 0, 0);
    }
}

impl Run {
    pub fn new(device: &wgpu::Device) -> Run {
        Run {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bridges drawn"),
                size: 4096,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            count: 0,
            keys: Vec::new(),
            ends: Vec::new(),
            decks: 0,
            split: 0,
            made: made(),
        }
    }

    /// Forgets what it holds: it is made again.
    pub fn clear(&mut self) {
        self.keys.clear();
        self.count = 0;
        self.decks = 0;
        self.split = 0;
        self.made = made();
    }
}

/// What the renderer keeps of the bridges.
pub(crate) struct Bridges {
    pub vertices: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub parts: wgpu::Buffer,
    pub lines: wgpu::Buffer,
    pub tiles: wgpu::Buffer,
    /// The tiles drawn, their indices copied together.
    pub drawn: Run,
    /// The buildings drawn, as the scene draws them (`Split`).
    pub split: Split,
    /// With tiles out of sight that cast shadows into it, those drawn and
    /// those together, for the shadow maps; none without (`drawn` then
    /// serves).
    pub casting: Option<Run>,
    /// For each cascade, the tiles that cast there, of those chosen for
    /// it (`View::bridge_cascaded`): a texel there is 2.4 cm to 23 m.
    /// Only a part at least a texel thick casts into a cascade: the
    /// landmarks' thinner parts cast a shadow as much fainter, a second
    /// draw a cascade the frame's budget has no room for. So the shadow
    /// of a building narrower than a texel fades out where the shader
    /// blends to the coarser cascade (`landmark_shadow`, common.wgsl).
    pub casters: [Casters; crate::shadow::CASCADES],
    pub bind_group: wgpu::BindGroup,
    pub ranges: [Ranges; 5],
    pub held: HashMap<u64, Held>,
    /// Tiles not put on the GPU because the arenas are as large as the
    /// device allows (`Ranges::most`), and not dropped since: wanted, and
    /// not drawn.
    pub refused: std::collections::HashSet<u64>,
}

/// Which of `Bridges::ranges` is which.
pub(crate) const VERTICES: usize = 0;
pub(crate) const INDICES: usize = 1;
pub(crate) const PARTS: usize = 2;
pub(crate) const LINES: usize = 3;
pub(crate) const TILES: usize = 4;

/// The bytes of one slot of each arena.
pub(crate) const SLOT_BYTES: [u64; 5] = [
    size_of::<Vertex>() as u64,
    4,
    size_of::<PartUniform>() as u64,
    size_of::<LineUniform>() as u64,
    16,
];

pub(crate) fn line_uniform(line: &Line) -> LineUniform {
    LineUniform {
        place: [line.offset, line.half_width, line.cycle, line.stripe],
        paint: [line.phase, line.color[0], line.color[1], line.color[2]],
    }
}

#[cfg(test)]
mod band_tests {
    use super::{bands, bands_plainly, Building, Part};
    use bytemuck::Zeroable;

    /// Buildings of many thicknesses, several of them equal, their
    /// triangles mixed: the order and the bands are those of the plain
    /// stable sort.
    #[test]
    fn the_bands_are_those_of_a_stable_sort_by_thickness() {
        let count = 97;
        let parts: Vec<Part> = (0..count)
            .map(|p| Part { lines: Vec::new(), fade: [((p * 37) % 11) as f32, 20.0], building: Building::default() })
            .collect();
        let (first_part, first_vertex) = (5, 1000);
        let mut vertices = Vec::new();
        for p in 0..count {
            for corner in 0..4 {
                let mut v = crate::landmark::Vertex::zeroed();
                // A deck's part has no reach; the others are from 0.2 m
                // to 8 m thick, one corner of each thinner than the rest.
                if p % 13 != 0 {
                    let thick = 0.2 * (1 << (p * 7 % 6)) as f32 + if corner == 2 { 0.0 } else { 0.5 };
                    v.reach_right = [thick, 0.0, 0.0];
                    v.reach_up = [0.0, thick + 1.0, 0.0];
                    v.place = [0.0, 0.0, thick + 2.0];
                }
                v.material = ((p as u32 + first_part) << 8) | 3;
                vertices.push(v);
            }
        }
        let mut indices = Vec::new();
        for n in 0..4 * count as u32 {
            let part = (n * 61) % count as u32;
            let at = first_vertex + 4 * part;
            indices.extend([at + n % 4, at + (n + 1) % 4, at + (n + 2) % 4]);
        }
        let made = bands(&super::thinnest(&vertices, parts.len(), first_part), &vertices, &indices, &parts, first_part, first_vertex);
        let plain = bands_plainly(&vertices, &indices, &parts, first_part, first_vertex);
        assert_eq!(made.0, plain.0);
        assert_eq!(made.1.len(), plain.1.len());
        for (a, b) in made.1.iter().zip(&plain.1) {
            assert_eq!((a.indices, a.thinnest, a.fade_start), (b.indices, b.thinnest, b.fade_start));
        }
        assert!(made.1.windows(2).any(|w| w[0].indices != w[1].indices), "one band holds everything");
    }
}

#[cfg(test)]
mod arena_tests {
    use super::Ranges;

    #[test]
    fn a_run_grows_no_further_than_the_device_allows() {
        let mut ranges = Ranges::limited(3000);
        assert_eq!(ranges.take(1000), Some(0));
        assert_eq!(ranges.take(1000), Some(1000));
        assert_eq!(ranges.take(900), Some(2000));
        assert_eq!(ranges.capacity, 2900);
        // Grown by a quarter it would be 3625: held to the limit.
        assert_eq!(ranges.take(50), Some(2900));
        assert_eq!(ranges.capacity, 3000);
        // A range past it is refused, and nothing changes.
        assert_eq!(ranges.take(200), None);
        assert_eq!(ranges.capacity, 3000);
        // What is given back is taken again.
        ranges.give(1000, 1000);
        assert_eq!(ranges.take(600), Some(1000));
        // First fit: the freed range before the end.
        assert_eq!(ranges.take(50), Some(1600));
    }
}
