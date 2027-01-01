//! The bridges of the map on the GPU: many tiles of many decks
//! (`landmark::bridges`), drawn in one draw.
//!
//! A landmark is a draw of its own (`landmark`), with its lines in a
//! uniform. Sixteen thousand decks in a few hundred tiles cannot be:
//! the frame has a budget of draws. So every tile's vertices go into
//! one buffer, an arena, at a place of their own, and its indices into
//! a second, already counted from that place; the indices of the tiles
//! to draw are copied together, on the GPU, into a third whenever that
//! set changes, and drawn at once. Of each cell of a tile only the
//! triangles with any cover are copied: most of a far deck is thinner
//! than the sixteenth of a pixel at which the shader gives it none, or
//! gone with its road. A tile has their indices ready for a few
//! distances (`far_lists`).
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

use crate::shadow::Bounds;

use bytemuck::{Pod, Zeroable};
use glam::DVec3;

use crate::covers::Tall;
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
    /// Every face of it is then of the buildings' one material, the only one that their shaders draw, and no
    /// face of a tile of decks is.
    pub buildings: bool,
    /// How many of `indices` are in each cell of the tile, in order
    /// (`CELLS`): a tile of buildings is judged cell by cell for what of
    /// it is drawn opaque or large (`gpu::Renderer::opaque_buildings`).
    /// Empty for decks: the renderer makes theirs as they arrive
    /// (`deck_cells`), for the shadows' casters alone.
    pub cells: Vec<u32>,
    /// Its tall buildings, which hide others from the shadow maps.
    pub tall: Vec<Tall>,
}

/// A tile with what `gpu::Renderer::upload_bridges` works out of it: made
/// on another thread where there is one, as a tile of a town takes a
/// Steam Deck tens of milliseconds.
pub struct Prepared {
    pub(crate) origin: DVec3,
    pub(crate) vertices: Vec<Vertex>,
    /// Cell by cell, each cell's in the order of its bands.
    pub indices: Vec<u32>,
    pub parts: Vec<Part>,
    pub(crate) tallest: f32,
    pub(crate) buildings: bool,
    /// `Held`'s.
    pub(crate) centre: glam::Vec3,
    pub(crate) radius: f32,
    pub(crate) around: f32,
    pub(crate) cells: Vec<Cell>,
    pub(crate) far: Vec<Far>,
    pub(crate) tall: Vec<CellTall>,
}

impl Prepared {
    pub fn new(mesh: Mesh) -> Prepared {
        use glam::Vec3;
        let Mesh { origin, vertices, indices, parts, tallest, buildings, cells, tall } = mesh;
        let mut tall: std::collections::HashMap<u32, Tall> = tall.into_iter().map(|tall| (tall.part, tall)).collect();
        // A sphere about the box of its vertices.
        let (low, high) = vertices.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), v| {
            let p = Vec3::from_array(v.position);
            (l.min(p), h.max(p))
        });
        let (centre, radius) = if vertices.is_empty() { (Vec3::ZERO, 0.0) } else { ((low + high) / 2.0, (high - low).length() / 2.0) };
        // The least half of anything in it a pixel may be wider than,
        // across its cross-section or along it, and the least pixel any
        // part of it begins to fade at (`Held::thinnest`, `fade_start`).
        // Each cell's triangles (`Mesh::cells`), the thickest buildings'
        // first, with its bands, sphere and highest point.
        // A tile of decks is given its cells here (`bridges::deck_cells`),
        // with no bands. A tile with no cells is one cell, of the tile's
        // own sphere.
        let cell_counts = if buildings { cells } else { deck_cells(indices.len()) };
        let mut sorted = Vec::with_capacity(indices.len());
        let mut held_cells = Vec::with_capacity(cell_counts.len());
        let mut cells_tall = Vec::with_capacity(cell_counts.len());
        let mut at = 0usize;
        let thinnest = if buildings { thinnest(&vertices, parts.len(), 0) } else { Vec::new() };
        for &count in &cell_counts {
            let slice = &indices[at..(at + count as usize).min(indices.len())];
            at += slice.len();
            let points: Vec<Vec3> = slice.iter().map(|&i| Vec3::from_array(vertices[(i) as usize].position)).collect();
            let (low, high_corner) = points.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
            let (middle, radius) = if points.is_empty() { (Vec3::ZERO, 0.0) } else { ((low + high_corner) / 2.0, (high_corner - low).length() / 2.0) };
            let up = (origin + middle.as_dvec3()).normalize();
            let offset = sorted.len() as u32;
            let bands = if buildings {
                let (s, b) = bands(&thinnest, &vertices, slice, &parts, 0, 0);
                sorted.extend(s);
                b
            } else {
                sorted.extend_from_slice(slice);
                Vec::new()
            };
            let thickest = if !buildings { f32::INFINITY } else { slice.iter().map(|&i| parts.get(((vertices[(i) as usize].material >> 8)) as usize).map_or(f32::INFINITY, |p| p.fade[0] / 8.0)).fold(0.0, f32::max) };
            let lumps = lumps(&points, up.as_vec3());
            held_cells.push(Cell { offset, count: slice.len() as u32, centre: middle, radius, up: up.as_vec3(), whole: whole(middle, radius, &lumps), lumps, bands, thickest });
            cells_tall.push(standing(&vertices, &sorted, offset, &mut tall));
        }
        sorted.extend_from_slice(&indices[at..]);
        if held_cells.is_empty() {
            let lumps = vec![Bounds { centre, radius, low: f32::NEG_INFINITY, high: f32::INFINITY }];
            held_cells.push(Cell { offset: 0, count: indices.len() as u32, centre, radius, up: origin.normalize().as_vec3(), whole: whole(centre, radius, &lumps), lumps, bands: Vec::new(), thickest: f32::INFINITY });
        }
        let around = held_cells.iter().map(|c| (c.centre - centre).length() + c.radius).fold(radius, f32::max);
        Prepared { origin, vertices, indices: sorted, parts, tallest, buildings, centre, radius, around, cells: held_cells, far: Vec::new(), tall: cells_tall }
    }

    /// A tile of decks, with what tells which of it is seen from far off
    /// (`Cell::seen`): after its indices, those of each of `far_lists` whose
    /// length differs enough, cell by cell.
    pub fn decks(mesh: Mesh, drawn: std::ops::Range<f32>) -> Prepared {
        let mut tile = Prepared::new(mesh);
        if tile.cells.len() < 2 {
            return tile;
        }
        let own: Vec<std::ops::Range<usize>> = tile.cells.iter().map(|cell| cell.offset as usize..(cell.offset + cell.count) as usize).collect();
        let gone = own.iter().map(|own| {
            tile.indices[own.clone()].iter().map(|&i| tile.parts[(tile.vertices[i as usize].material >> 8) as usize].fade[1]).fold(0.0, f32::max)
        });
        let mut far: Vec<Far> = gone.map(|gone| Far { gone, lists: Vec::new() }).collect();
        let own = &tile.indices[..tile.cells.iter().map(|cell| cell.count as usize).sum()];
        let mut lists = Vec::new();
        for (pixel, kept) in far_lists(&tile.vertices, own, drawn.start..drawn.end.min(far.iter().map(|far| far.gone).fold(0.0, f32::max))) {
            for (cell, far) in tile.cells.iter().zip(&mut far) {
                let of = |n: u32| kept.partition_point(|&triangle| 3 * triangle < n) as u32 * 3;
                let (from, to) = (of(cell.offset), of(cell.offset + cell.count));
                far.lists.push(FarList { pixel, offset: (own.len() + lists.len()) as u32 + from, count: to - from });
            }
            lists.extend(kept.iter().flat_map(|&n| own[3 * n as usize..][..3].iter().copied()));
        }
        tile.indices.extend(lists);
        tile.far = far;
        tile
    }
}

/// The tall buildings among a cell's indices, which are the tile's from
/// `offset` on, taken out of `tall`: those whose triangles are together.
fn standing(vertices: &[Vertex], sorted: &[u32], offset: u32, tall: &mut std::collections::HashMap<u32, Tall>) -> CellTall {
    if tall.is_empty() {
        return Vec::new();
    }
    let mut runs: Vec<(u32, std::ops::Range<u32>)> = Vec::new();
    for (n, triangle) in sorted[offset as usize..].chunks_exact(3).enumerate() {
        let (part, at) = (vertices[triangle[0] as usize].material >> 8, offset + 3 * n as u32);
        match runs.last_mut().filter(|run| run.0 == part) {
            Some(run) => run.1.end = at + 3,
            None => runs.push((part, at..at + 3)),
        }
    }
    let mut seen = std::collections::HashMap::new();
    runs.iter().for_each(|run| *seen.entry(run.0).or_insert(0) += 1);
    runs.into_iter().filter(|run| seen[&run.0] == 1).filter_map(|(part, range)| Some((range, tall.remove(&part)?))).collect()
}

/// The share of a pixel's width under which nothing of a part is drawn: its
/// cover is zero (`GONE` in common.wgsl, `coverage` in parts.wgsl).
const GONE: f32 = 0.0625;

/// The most, m, that the part of a vertex is across from any side
/// (`half_thickness` in parts.wgsl, twice). Infinite for what is no part,
/// which is drawn whole.
fn widest(vertex: &Vertex) -> f32 {
    let (right, up) = (glam::Vec3::from(vertex.reach_right), glam::Vec3::from(vertex.reach_up));
    let half = (right + up).length().max((right - up).length());
    if half > 0.0 { 2.0 * half } else { f32::INFINITY }
}

/// The triangles, by their numbers and in their order, that have any cover
/// where a pixel is so many m wide or wider: a list for each pixel at which
/// `FEWER` of the list before are left, of the pixels that what it is of is
/// drawn at, the nearest first.
/// What a list leaves out the vertex shader gives no cover.
fn far_lists(vertices: &[Vertex], indices: &[u32], drawn: std::ops::Range<f32>) -> Vec<(f32, Vec<u32>)> {
    // The pixel at which each is gone. A little to spare for the shader's
    // rounding.
    let gone: Vec<f32> = indices.chunks_exact(3).map(|t| t.iter().map(|&i| widest(&vertices[i as usize])).fold(0.0, f32::max) / (0.999 * GONE)).collect();
    let mut sorted = gone.clone();
    sorted.sort_by(f32::total_cmp);
    let mut lists: Vec<(f32, Vec<u32>)> = Vec::new();
    let mut before = gone.len();
    for (n, pixel) in sorted.iter().enumerate().filter(|(n, pixel)| drawn.contains(*pixel) && sorted.get(n + 1) != Some(pixel)) {
        let left = gone.len() - n - 1;
        if left as f32 <= FEWER * before as f32 {
            before = left;
            lists.push((*pixel, (0..gone.len() as u32).filter(|&n| gone[n as usize] > *pixel).collect()));
        }
    }
    lists
}

/// The lists together are then a few times as long as the first at most, and
/// what is drawn is not many more than it could be. Chosen.
const FEWER: f32 = 0.7;

/// A cell's indices in one of the lists of what has any cover where a pixel is
/// `pixel` m or more: from the start of the tile's.
#[derive(Clone, Copy, Debug)]
pub struct FarList {
    pub pixel: f32,
    pub offset: u32,
    pub count: u32,
}

/// Bounds of all of a cell, as its `lumps` are.
fn whole(centre: glam::Vec3, radius: f32, lumps: &[Bounds]) -> Bounds {
    Bounds { centre, radius, low: lumps.iter().map(|l| l.low).fold(f32::INFINITY, f32::min), high: lumps.iter().map(|l| l.high).fold(f32::NEG_INFINITY, f32::max) }
}

/// The bounds of the triangles whose corners are `points`, lump by lump, from
/// the tile's origin along `up`: a coarse tile's run of decks may go from one
/// end of it to the other, over hills and flat land, and a cell of buildings
/// from an airport's apron to the towers beyond the road.
fn lumps(points: &[glam::Vec3], up: glam::Vec3) -> Vec<Bounds> {
    let triangles = points.chunks_exact(3).collect();
    crate::shadow::lumps(triangles, |t| (t[0] + t[1] + t[2]) / 3.0).into_iter().map(|held| Bounds::about(held.into_iter().flatten().copied(), up)).collect()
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

/// The cascades, from the finest, whose buildings with nothing thinner than a
/// texel have a draw of their own (`Casters::whole`). A building covers little
/// of a coarser map, which gains nothing, and more ranges cost the CPU.
pub const WHOLE_CASCADES: usize = 3;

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
    /// Whether its ground floor is an arcade (`building::look::Wall`).
    pub arcade: bool,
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
    /// The block that the level above merges it in, if one.
    pub far: Option<Block>,
}

/// How far a tile's buildings are drawn as the blocks that they are merged
/// in a level up (`Renderer::ease_buildings`): the share, and the parent
/// tile's scale of its windows' light over their own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eased {
    pub share: f32,
    pub windows: f32,
}

impl Eased {
    /// One number for the shader (parts.wgsl, `landmark_eased`): the scale
    /// in whole 256ths, and the share as what is left.
    pub(crate) fn word(self) -> f32 {
        (self.windows.clamp(0.0, 31.0) * 256.0).round() + 0.99 * self.share.clamp(0.0, 1.0)
    }
}

/// A block as the buildings merged in it know it: its kind, its walls and its roof,
/// indices into the shader's `LOOK_WALLS` and `LOOK_ROOFS`, and its look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub kind: u32,
    pub wall: u8,
    pub roof: u8,
    pub look: f32,
}

/// How many bits of `BridgePart::lines` z are the tile's slot; the rest are
/// the block's (`Building::block_word`).
pub const SLOT_BITS: u32 = 15;

impl Building {
    /// The block's word, over the tile's slot: its walls plus one in six
    /// bits (0 for no block), its roof in four, its look in four and its
    /// kind in three.
    pub fn block_word(&self) -> u32 {
        self.far.map_or(0, |b| ((b.wall as u32 + 1 & 63) | (b.roof as u32 & 15) << 6 | ((b.look * 15.0).round() as u32 & 15) << 10 | (b.kind & 7) << 14) << SLOT_BITS)
    }

    /// Three words for the shader (`BridgePart::lines` x, y and w): the
    /// walls' colour in 255ths, red lowest, with the form in the next two
    /// bits, then a bit for a shop's ground floor, one for a steep
    /// roof's material and one for an arcade; the roof's colour likewise, with the turn of what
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
            rgb(self.wall) | (self.form & 3) << 24 | u32::from(self.storefront) << 26 | u32::from(self.pitched) << 27 | u32::from(self.arcade) << 28,
            rgb(self.roof) | (self.turned & 31) << 24 | u32::from(self.skylights) << 29,
            (self.kind + 1).min(15) | byte(self.across) << 4 | byte(self.along) << 12 | ((self.storey * 10.0).round() as u32).min(4095) << 20,
        ]
    }
}

/// Mirrors `BridgePart` in landmark_batch.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct PartUniform {
    /// The first line, how many, and the tile's slot with a building's
    /// block over it (`Building::block_word`).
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

    /// This empty run with `capacity` slots from the start.
    pub fn with(mut self, capacity: u32) -> Ranges {
        self.capacity = capacity;
        self.give(0, capacity);
        self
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
        if !self.fits(n) {
            return None;
        }
        let start = self.end();
        if start < self.capacity {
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

    /// Whether `take` would give a range of `n`.
    fn fits(&self, n: u32) -> bool {
        n == 0 || self.most == 0 || self.free.iter().any(|&(_, length)| length >= n) || u64::from(self.end()) + u64::from(n) <= u64::from(self.most)
    }

    /// Where a range starts that the run must grow for: in the free range
    /// at the end, if there is one.
    fn end(&self) -> u32 {
        self.free.last().filter(|&&(start, length)| start + length == self.capacity).map_or(self.capacity, |&(start, _)| start)
    }

    /// The share of the run that is free: 0 of an empty one.
    pub fn spare(&self) -> f64 {
        self.free.iter().map(|&(_, n)| n as f64).sum::<f64>() / self.capacity.max(1) as f64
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

/// A range of each run, of as many slots as `counts` says. None, and no
/// run changed, if one of them has no room: a run that had grown for a
/// tile that another refused would say it is larger than its buffer.
pub(crate) fn take_all<const N: usize>(ranges: &mut [Ranges; N], counts: [u32; N]) -> Option<[u32; N]> {
    let fit = ranges.iter().zip(counts).all(|(run, n)| run.fits(n));
    fit.then(|| std::array::from_fn(|n| ranges[n].take(counts[n]).expect("it fits")))
}

/// A tile in the arenas.
pub(crate) struct Held {
    /// A number of its own, unlike any tile's held before it (`made`).
    pub made: u64,
    pub origin: DVec3,
    /// A sphere about its vertices: the middle, from `origin`, and the
    /// radius, m. What casts into which cascade of the shadow maps.
    pub centre: glam::Vec3,
    pub radius: f32,
    /// The radius of a sphere about the same middle that holds its cells'
    /// spheres, m.
    pub around: f32,
    pub vertices: (u32, u32),
    pub indices: (u32, u32),
    pub parts: (u32, u32),
    pub lines: (u32, u32),
    pub tile: u32,
    /// How much its buildings have the colours of the blocks that they are
    /// merged in a level up (`Renderer::ease_buildings`).
    pub eased: crate::bridges::Eased,
    /// `Mesh::tallest`, `Mesh::buildings`.
    pub tallest: f32,
    pub buildings: bool,
    /// Its cells (`Mesh::cells`), each judged apart.
    pub cells: Vec<Cell>,
    /// Of each cell of a tile of decks of more than one.
    pub far: Vec<Far>,
    /// Of each cell of a tile of buildings (`standing`).
    pub tall: Vec<CellTall>,
}

/// A cell's tall buildings, each with its indices in the tile's, in order.
pub type CellTall = Vec<(std::ops::Range<u32>, Tall)>;

/// A cell of a tile of buildings as held: where its indices begin in the
/// tile's, from their start, and how many; a sphere about it, its middle
/// from the tile's origin; how high it reaches, lump by lump; and its
/// triangles, the thickest buildings' first, in bands (`bands`). No bands
/// for decks.
#[derive(Clone, Debug)]
pub struct Cell {
    pub offset: u32,
    pub count: u32,
    pub centre: glam::Vec3,
    pub radius: f32,
    /// The vertical at its middle, along which `lumps` are measured.
    pub up: glam::Vec3,
    pub lumps: Vec<Bounds>,
    /// Bounds of all of them. Every frame asks for those of every cell.
    pub whole: Bounds,
    pub bands: Vec<Band>,
    /// The thickest building in it, as its tile measures one (its fade's
    /// start over eight, `building::lod::fade`).
    pub thickest: f32,
}

/// What of a cell of decks is drawn far off: its indices (`far_lists`), the
/// nearest first, and the pixel, m, at which the last of its decks is gone
/// with its road (`Part::fade`). Apart from the cell, because every frame
/// reads those of all the buildings.
#[derive(Clone, Debug)]
pub struct Far {
    pub lists: Vec<FarList>,
    pub gone: f32,
}

/// The least that the shader takes the slope of a line of sight to be
/// (`landmark_fade`'s argument in landmark.wgsl).
const LEAST_LEVEL: f32 = 0.01;

impl Cell {
    /// Which of the tile's indices draw all of a cell of decks that has any
    /// cover, as the vertex shader has it, from within `off` m of a camera the
    /// tile's origin is `offset` from, where a pixel is `pixel` rad.
    pub fn seen(&self, far: &Far, offset: glam::Vec3, off: f32, pixel: f32) -> std::ops::Range<u32> {
        let middle = offset + self.centre;
        let near = middle.length() - self.radius - off;
        if near <= 0.0 {
            return self.offset..self.offset + self.count;
        }
        // The steepest that any of it is seen at, the vertical turning by its
        // radius over the earth's across it.
        let level = (middle.dot(self.up).abs() + self.radius + off) / near + 1e-3;
        if 0.999 * pixel * near >= far.gone * level.clamp(LEAST_LEVEL, 1.0).sqrt() {
            return 0..0;
        }
        match far.lists.iter().rfind(|list| list.pixel <= pixel * near) {
            Some(list) => list.offset..list.offset + list.count,
            None => self.offset..self.offset + self.count,
        }
    }

    /// How many of its first indices a map of texels of `texel` m draws, with
    /// those less than `cut` texels thick across left out (`CUT_TEXELS`), and
    /// how many of these are of buildings that it has whole, wherever the sun
    /// is: nothing in them is widened or thinned out (`widened`, parts.wgsl).
    pub fn cast(&self, texel: f64, cut: f64) -> (u32, u32) {
        let least = (texel * cut) as f32;
        let drawn = self.bands.iter().find(|band| band.thinnest <= least).map_or(self.count, |band| band.indices);
        let whole = self.bands.iter().rev().find(|band| band.thinnest >= (0.5 * texel) as f32).map_or(0, |band| band.indices);
        (drawn, whole.min(drawn))
    }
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

/// The tiles of decks drawn, their indices copied together, the farthest
/// from the camera first, when the set last changed (`gpu::pack`): of each
/// cell what has any cover (`Cell::seen`).
pub(crate) struct Run {
    pub buffer: wgpu::Buffer,
    pub count: u32,
    pub keys: Vec<u64>,
    /// The ranges of `Bridges::indices` in it.
    pub ranges: Vec<std::ops::Range<u32>>,
    /// The camera, on the grid of `cull`, and the pixel, rad, that they were
    /// chosen for.
    pub chosen: (DVec3, f32),
}

/// A number not given before, for `Held::made`.
pub(crate) fn made() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The tiles whose shadows can reach the view in one cascade
/// (`gpu::Renderer::prepare_bridge_casters`).
#[derive(Default)]
pub(crate) struct Casters {
    /// `Held::made` of each tile with a range here.
    pub tiles: Vec<u64>,
    /// Their ranges in `Bridges::indices`, adjacent ones joined: those of
    /// buildings no part of which is thinner than a texel, then the others.
    pub ranges: Vec<std::ops::Range<u32>>,
    /// How many of the ranges are of such buildings.
    pub whole: usize,
    /// The ranges copied together, when there is more than one.
    pub packed: Option<wgpu::Buffer>,
    /// What is drawn instead, range by range, where some of it can be drawn
    /// for less (`covers::open`).
    pub open: Option<crate::covers::Open>,
    /// Whether the buildings drawn cover all of the map that is read: nothing
    /// else drawn into it changes it.
    pub full: bool,
}

/// How a cell of buildings is drawn: how many of its indices are large
/// buildings' and how many opaque ones', or one of `gpu::CHEAP_CELL` and
/// `gpu::FAR_CELL` twice (`gpu::Renderer::opaque_buildings`).
pub(crate) type CellDrawn = (u32, u32);

/// The buildings drawn, as the scene draws them, a range of `buffer` for
/// each way (`Section`). In a range each tile has a place of its own.
/// From frame to frame a few cells change how they are drawn, and only
/// their tiles are written again (`gpu::Renderer::split_buildings`): what a
/// tile leaves of its place is zeros, triangles of no size.
pub(crate) struct Split {
    pub buffer: wgpu::Buffer,
    /// By `Section`.
    pub sections: [Written; SECTIONS],
    /// Each tile in it, by its key, and how its cells are drawn.
    pub tiles: Vec<(u64, Vec<CellDrawn>)>,
    /// Where each tile of `tiles` is in each section.
    pub places: Vec<[Place; SECTIONS]>,
    /// The tiles' keys in the order of their places, the nearest first from
    /// where the camera was then.
    pub order: Vec<u64>,
    pub ordered: DVec3,
}

/// One way that buildings are drawn, and its place in `Split::sections`:
/// the large ones (`gpu::Draw::BuildingsLarge`), the rest of the opaque
/// ones, the rest, the houses drawn cheaply (`gpu::Draw::BuildingsCheap`),
/// and the far cells drawn with one sample (`gpu::Draw::BuildingsSolid`).
#[derive(Clone, Copy)]
pub(crate) enum Section {
    Large,
    Opaque,
    Rest,
    Cheap,
    Far,
}
pub(crate) const SECTIONS: usize = 5;

/// A section of `Split::buffer`, indices.
#[derive(Clone, Default)]
pub(crate) struct Written {
    /// What is drawn, places left empty among it.
    pub range: std::ops::Range<u32>,
    /// Where the room to put a tile that outgrows its place ends.
    pub room: u32,
    /// How many of the indices drawn are of buildings.
    pub indices: u32,
}

/// A tile's place in a section, indices: where it starts, how many are
/// written, and how many it can take.
#[derive(Clone, Copy, Default)]
pub(crate) struct Place {
    pub at: u32,
    pub count: u32,
    pub room: u32,
}

impl Split {
    pub fn new(device: &wgpu::Device) -> Split {
        Split {
            buffer: device.create_buffer(&wgpu::BufferDescriptor { label: Some("buildings drawn"), size: 4096, usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            sections: Default::default(),
            tiles: Vec::new(),
            places: Vec::new(),
            order: Vec::new(),
            ordered: DVec3::ZERO,
        }
    }

    /// Forgets what it holds: it is made again. Its counts too: a view
    /// without buildings has the same tiles as this, none, and makes
    /// nothing again.
    pub fn clear(&mut self) {
        self.tiles.clear();
        self.places.clear();
        self.order.clear();
        self.sections = Default::default();
    }
}

/// What a cell has in a section, of its own indices.
pub(crate) fn part(section: usize, cell: &Cell, drawn: CellDrawn) -> std::ops::Range<u32> {
    let whole = |is: bool| 0..if is { cell.count } else { 0 };
    let (large, opaque) = if drawn.0 >= crate::gpu::FAR_CELL { (0, 0) } else { drawn };
    match section {
        s if s == Section::Large as usize => 0..large,
        s if s == Section::Opaque as usize => large..opaque,
        s if s == Section::Rest as usize && drawn.0 < crate::gpu::FAR_CELL => opaque..cell.count,
        s if s == Section::Cheap as usize => whole(drawn.0 == crate::gpu::CHEAP_CELL),
        s if s == Section::Far as usize => whole(drawn.0 == crate::gpu::FAR_CELL),
        _ => 0..0,
    }
}

/// What a tile has in a section, ranges of `Bridges::indices`, cells
/// beside each other as one.
pub(crate) fn parts(section: usize, held: &Held, drawn: &[CellDrawn]) -> Vec<std::ops::Range<u32>> {
    let mut runs: Vec<std::ops::Range<u32>> = Vec::new();
    for (cell, &is) in held.cells.iter().zip(drawn) {
        let part = part(section, cell, is);
        if part.is_empty() {
            continue;
        }
        let from = held.indices.0 + cell.offset;
        match runs.last_mut().filter(|run| run.end == from + part.start) {
            Some(run) => run.end = from + part.end,
            None => runs.push(from + part.start..from + part.end),
        }
    }
    runs
}

impl Run {
    pub fn new(device: &wgpu::Device) -> Run {
        Run {
            buffer: device.create_buffer(&wgpu::BufferDescriptor { label: Some("bridges drawn"), size: 4096, usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            count: 0,
            keys: Vec::new(),
            ranges: Vec::new(),
            chosen: (DVec3::ZERO, 0.0),
        }
    }

    /// Forgets what it holds: it is made again.
    pub fn clear(&mut self) {
        self.keys.clear();
        self.ranges.clear();
        self.count = 0;
    }
}

/// What the renderer keeps of the bridges.
pub(crate) struct Bridges {
    pub vertices: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub parts: wgpu::Buffer,
    pub lines: wgpu::Buffer,
    pub tiles: wgpu::Buffer,
    /// What `tiles` holds: where each tile was from the camera when it was last
    /// drawn or cast a shadow, by its slot (`place`).
    pub places: Vec<[f32; 4]>,
    /// The tiles of decks drawn.
    pub drawn: Run,
    /// The buildings drawn, as the scene draws them (`Split`).
    pub split: Split,
    /// The tiles drawn this frame, in the order they are drawn, and those
    /// out of sight that cast shadows into it.
    pub casting: Vec<u64>,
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
    pub held: ids::KeyMap<u64, Held>,
    /// Tiles not put on the GPU because the arenas are as large as the
    /// device allows (`Ranges::most`), and not dropped since: wanted, and
    /// not drawn.
    pub refused: ids::KeySet<u64>,
}

impl Bridges {
    /// Writes where tiles are from the camera, by their slots: from the first
    /// to the last in one write, since each write has a cost of its own.
    pub fn place(&mut self, queue: &wgpu::Queue, slots: Vec<(u32, [f32; 4])>) {
        let Some((first, last)) = slots.iter().map(|&(slot, _)| (slot, slot)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else { return };
        if self.places.len() <= last as usize {
            self.places.resize(last as usize + 1, [0.0; 4]);
        }
        for (slot, place) in slots {
            self.places[slot as usize] = place;
        }
        queue.write_buffer(&self.tiles, u64::from(first) * 16, bytemuck::cast_slice(&self.places[first as usize..=last as usize]));
    }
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
mod whole_tests {
    use super::{Building, Mesh, Part, Prepared};
    use glam::Vec3;

    /// The share of a texel that a box covers, seen from the sun, by the
    /// rule of `widened` (parts.wgsl): 1 if it is drawn whole.
    fn cover(half: Vec3, sight: Vec3, texel: f32) -> f32 {
        let thin = Vec3::Z.cross(sight).normalize();
        let long = sight.cross(thin);
        let section = |way: Vec3| half.x * way.x.abs() + half.y * way.y.abs();
        let (thick, across, along) = (section(thin), section(long), half.z * long.z.abs());
        let widen = (0.5 * texel / thick).max(1.0);
        let lengthen = ((0.5 * texel - along) / across).max(1.0);
        (along + across) / (along + lengthen * across) / widen
    }

    #[test]
    fn a_building_taken_as_whole_is_as_wide_as_a_texel_from_every_side() {
        // Boxes from 0.1 m to 100 m across each way, a triangle each.
        let sizes: Vec<f32> = (0..13).map(|n| 0.1 * 10f32.powf(n as f32 / 4.0)).collect();
        let halves: Vec<Vec3> = sizes.iter().flat_map(|&x| sizes.iter().flat_map({ let sizes = &sizes; move |&y| sizes.iter().map(move |&z| Vec3::new(x, y, z)) })).collect();
        let vertices = halves.iter().enumerate().flat_map(|(part, half)| [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0]].map(|[x, y]| crate::landmark::Vertex {
            position: [half.x * x, half.y * y, half.z],
            place: [x, y, half.z],
            reach_right: [half.x, 0.0, 0.0],
            reach_up: [0.0, half.y, 0.0],
            material: (part as u32) << 8,
            ..bytemuck::Zeroable::zeroed()
        })).collect::<Vec<_>>();
        let parts = halves.iter().map(|_| Part { lines: Vec::new(), fade: [1.0, 2.0], building: Building::default() }).collect();
        let count = vertices.len() as u32;
        let tile = Prepared::new(Mesh { origin: glam::DVec3::X * 6.4e6, vertices, indices: (0..count).collect(), parts, tallest: 200.0, buildings: true, cells: vec![count], tall: Vec::new() });
        let mut taken = 0;
        for texel in [0.024, 0.146, 0.878, 5.27, 23.4] {
            // As many in all as without the choice, in every map.
            let cell = &tile.cells[0];
            for cut in super::CUT_TEXELS {
                let (drawn, whole) = cell.cast(f64::from(texel), cut);
                assert!(whole <= drawn && drawn <= cell.count, "{whole} of {drawn} at {texel} m, {cut}");
            }
            for &index in &tile.indices[..cell.cast(f64::from(texel), 0.5).1 as usize] {
                let half = halves[(index / 3) as usize];
                taken += 1;
                for n in 0..64 {
                    let (azimuth, elevation) = (n as f32 * 2.4, (n as f32 / 64.0) * 1.55 + 0.01);
                    let sight = -Vec3::new(azimuth.cos() * elevation.cos(), azimuth.sin() * elevation.cos(), elevation.sin());
                    assert!(cover(half, sight, texel) > 0.999, "{half} at {texel} m along {sight}");
                }
            }
        }
        assert!(taken > 10_000, "{taken}");
    }
}

#[cfg(test)]
mod arena_tests {
    use super::{Ranges, take_all};

    /// Whether a tile fits is what `take` finds, and a tile that one run
    /// refuses changes none.
    #[test]
    fn a_refused_tile_changes_no_run() {
        let runs = || [Ranges::limited(100_000), Ranges::limited(3000).with(1000), Ranges::limited(0)];
        let mut ranges = runs();
        assert_eq!(take_all(&mut ranges, [500, 900, 1]), Some([0, 0, 0]));
        let state = |ranges: &[Ranges; 3]| ranges.each_ref().map(|r| (r.capacity, r.free.clone()));
        let before = state(&ranges);
        // The first and the last would grow; the second cannot so far.
        assert_eq!(take_all(&mut ranges, [50_000, 2101, 50_000]), None);
        assert_eq!(state(&ranges), before);
        assert_eq!(take_all(&mut ranges, [50_000, 2100, 50_000]), Some([500, 900, 1]));

        // Every size asked of runs with ranges given back here and there.
        for n in 0..3200 {
            let mut run = Ranges::limited(3000).with(2000);
            run.take(1900);
            run.give(300, 700);
            run.give(1200, 100);
            assert_eq!(run.fits(n), run.take(n).is_some(), "{n}");
        }
    }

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

#[cfg(test)]
mod seen_tests {
    use super::*;
    use bytemuck::Zeroable;
    use glam::Vec3;

    /// The cover that the vertex shader gives a part's vertex, but for what it
    /// loses along its length: `coverage` in parts.wgsl times `landmark_fade`.
    fn cover(half: f32, pixel: f32, fade: [f32; 2], level: f32) -> f32 {
        let smooth = |from: f32, to: f32, x: f32| { let t = ((x - from) / (to - from)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) };
        let ground = pixel / level.max(LEAST_LEVEL).sqrt();
        smooth(GONE, 2.0 * GONE, 2.0 * half / pixel) * (1.0 - smooth(fade[0], fade[1], ground))
    }

    /// From near, far, high and low: what `Cell::seen` leaves out has no
    /// cover, and far off it leaves out most.
    #[test]
    fn what_is_left_out_of_a_cell_has_no_cover() {
        let origin = DVec3::new(0.0, 0.0, 6.37e6);
        // Rails and piers of nine widths beside each other, on two roads.
        let (mut vertices, mut indices) = (Vec::new(), Vec::new());
        for n in 0..300u32 {
            let half = 0.05 * 1.7f32.powi(n as i32 * 7 % 9);
            for corner in 0..3 {
                let mut v = Vertex::zeroed();
                v.position = [n as f32 * 2.0, corner as f32, 3.0];
                v.reach_right = [half, 0.0, 0.0];
                v.reach_up = [0.0, 0.0, 0.5 * half];
                v.place = [0.0, 0.0, 1.0];
                v.material = (n % 2) << 8 | 3;
                indices.push(vertices.len() as u32);
                vertices.push(v);
            }
        }
        let fades = [[4.0, 8.0], [20.0, 40.0]];
        let part = |fade| Part { lines: Vec::new(), fade, building: Building::default() };
        let before = indices.clone();
        let tile = Prepared::decks(Mesh { origin, vertices, indices, parts: fades.map(part).into(), tallest: 30.0, buildings: false, cells: Vec::new(), tall: Vec::new() }, 0.0..f32::INFINITY);
        assert_eq!(before, tile.indices[..before.len()], "near by it is as it was");
        let pixel = 1.5e-3;
        let (mut drawn, mut near) = (0, 0);
        for (n, (far, high)) in [10.0, 300.0, 3e3, 1e4, 3e4, 1e5].into_iter().flat_map(|far| [2.0, 100.0, 3e3].map(|high| (far, high))).enumerate() {
            let offset = -Vec3::new(-far, 0.5 * far, high);
            for (n, (cell, far)) in tile.cells.iter().zip(&tile.far).enumerate().map(|(cell_n, cell)| (n + cell_n, cell)) {
                let own = &tile.indices[cell.offset as usize..(cell.offset + cell.count) as usize];
                let range = cell.seen(far, offset, crate::cull::STEP_OFF, pixel);
                let seen = &tile.indices[range.start as usize..range.end as usize];
                drawn += seen.len();
                near += if n == 0 { own.len() - seen.len() } else { 0 };
                // In their order.
                let mut rest = own.iter();
                assert!(seen.iter().all(|i| rest.any(|own| own == i)));
                for &i in own.iter().filter(|i| !seen.contains(i)) {
                    let v = &tile.vertices[i as usize];
                    let at = offset + Vec3::from(v.position);
                    let half = Vec3::from(v.reach_right).length().hypot(Vec3::from(v.reach_up).length());
                    let level = (at.normalize().z).abs();
                    assert_eq!(cover(half, at.length() * pixel, fades[(v.material >> 8) as usize], level), 0.0, "{at} of half width {half}");
                }
            }
        }
        assert_eq!(near, 0, "all of it is drawn near by");
        assert!(2 * drawn < 18 * 900, "{drawn}");
    }
}
