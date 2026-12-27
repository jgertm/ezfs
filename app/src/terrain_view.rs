//! Terrain on screen: turning tiles into meshes, and choosing which tiles
//! to draw.


use glam::DVec3;
use render::terrain::{GRID, STRIDES, TerrainVertex, VERTICES, grid_vertex, skirt_vertex};
use render::{PreparedTile, TileDraw, TileMesh};
use sim::geodesy::{self, Geodetic, WGS84};
use terrain::{Geoid, Presence, Tile, TileId, Tiles};

/// A tile's key in the renderer.
pub fn key(id: TileId) -> u64 {
    (id.level as u64) << 56 | (id.x as u64) << 28 | id.y as u64
}

/// The tile of a key.
pub fn tile(key: u64) -> TileId {
    TileId {
        level: (key >> 56) as u8,
        x: (key >> 28 & 0xfff_ffff) as u32,
        y: (key & 0xfff_ffff) as u32,
    }
}

/// A sphere that holds a tile's whole mesh.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub centre: DVec3,
    pub radius: f64,
    /// The same for each quarter of the tile: south-west, south-east,
    /// north-west, north-east.
    pub quadrants: [Quadrant; 4],
    /// How far its samples stray from its parent's surface at most, m:
    /// what it adds to its parent (`Quadtree::node`). Infinite if the
    /// parent was not loaded when it was meshed.
    pub beyond_parent: f64,
}

/// A quarter of a tile: a sphere that holds it, and what is lost by
/// drawing it with fewer triangles.
#[derive(Clone, Copy, Debug)]
pub struct Quadrant {
    pub centre: DVec3,
    pub radius: f64,
    /// For each of `STRIDES`, how far the surface drawn at that stride
    /// strays from the tile's samples at most, m; a sample of water less
    /// the tile's step as cut (`errors`). A shore is thinned as
    /// any ground is: the water is drawn from the tile's surface, at
    /// every sample, whatever the triangles (`render::gpu::surface_levels`).
    pub errors: [f32; STRIDES.len()],
    /// Whether its samples' water differs: a shore, for the counts
    /// (`tally`).
    pub shore: bool,
    /// Its highest sample above sea level, m.
    pub highest: f64,
    /// Its lowest sample above the ellipsoid, m: `ground`.
    pub lowest: f64,
    /// How far its samples stray from the parent tile's surface at most,
    /// m; infinite if the parent was not loaded when it was meshed.
    pub beyond_parent: f64,
}

/// What drawing a quadrant at each stride loses. `i0` and `j0` are the
/// quadrant's south-west sample.
///
/// What a sample of water strays by up to the tile's step as cut
/// (`Tile::cut_step_metres`) is the rounding of the water's level to the
/// step, not a shape: the sea's level follows the geoid, a centimetre or
/// so a kilometre, and held to millimetres it is a staircase of the step.
/// The water's shader draws its surface on the sphere of its level
/// whatever the triangles under it (`water_surface`, water.wgsl), so the
/// staircase is not drawn, and counting it kept every quarter of the bay
/// under a low camera at full detail: 33,792 more triangles within a
/// kilometre of San Francisco's final, each shaded as water, 3 ms of an
/// RTX 3060's frame at 1920 by 1080. The step is the cut's, not a
/// carve's finer one: a carve leaves the water as cut. Each sample is
/// let off by its own water, so that a road's embankment carved out of
/// the water does not count the staircase of the water about it. Dry
/// samples are counted to the millimetre: pavement is laid on the
/// finest ground.
fn errors(tile: &Tile, heights: &[f64], i0: usize, j0: usize) -> [f32; STRIDES.len()] {
    let half = (GRID - 1) / 2;
    let rounding = tile.cut_step_metres();
    // What each sample is let off, m, row by row from the tile's south-west.
    let off: Vec<f64> = tile.water.iter().map(|&w| if w == u8::MAX { rounding } else { 0.0 }).collect();
    STRIDES.map(|stride| {
        if stride == 1 {
            return 0.0;
        }
        // How far across a cell of this stride each of its samples is.
        let across: Vec<f64> = (0..=stride).map(|d| d as f64 / stride as f64).collect();
        // The cell's south and north edges under each of its columns.
        let (mut south, mut north) = (vec![0.0; stride + 1], vec![0.0; stride + 1]);
        let mut worst = 0.0f64;
        for j in (j0..j0 + half).step_by(stride) {
            for i in (i0..i0 + half).step_by(stride) {
                let corner = |di: usize, dj: usize| heights[grid_vertex(i + di * stride, j + dj * stride)];
                let (sw, se, nw, ne) = (corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1));
                for (di, &u) in across.iter().enumerate() {
                    south[di] = sw * (1.0 - u) + se * u;
                    north[di] = nw * (1.0 - u) + ne * u;
                }
                for (dj, &v) in across.iter().enumerate() {
                    let samples = &heights[grid_vertex(i, j + dj)..][..=stride];
                    let offs = &off[(j + dj) * GRID + i..][..=stride];
                    for (((sample, off), south), north) in samples.iter().zip(offs).zip(&south).zip(&north) {
                        let flat = south * (1.0 - v) + north * v;
                        worst = worst.max((sample - flat).abs() - off);
                    }
                }
            }
        }
        worst as f32
    })
}

/// Metres on the ground between a tile's samples, north to south.
fn spacing(id: TileId) -> f64 {
    id.size().to_radians() * WGS84.a / (GRID - 1) as f64
}

/// `mesh` of each tile with its parent, as the renderer takes it, in their order: each on a
/// thread of its own, where the platform has threads.
pub fn meshes(tiles: &[(&Tile, Option<&Tile>)], geoid: &Geoid) -> Vec<(TileMesh, PreparedTile, Bounds)> {
    let mesh = |tile, parent| {
        let (mesh, bounds) = mesh(tile, geoid, parent);
        let prepared = PreparedTile::new(&mesh);
        (mesh, prepared, bounds)
    };
    #[cfg(not(target_arch = "wasm32"))]
    if tiles.len() > 1 {
        let mesh = &mesh;
        return std::thread::scope(|scope| {
            let threads: Vec<_> = tiles.iter().map(|&(tile, parent)| scope.spawn(move || mesh(tile, parent))).collect();
            threads.into_iter().map(|thread| thread.join().expect("a tile's mesh")).collect()
        });
    }
    tiles.iter().map(|&(tile, parent)| mesh(tile, parent)).collect()
}

/// Builds a tile's mesh: its samples placed on the earth, with normals,
/// and a skirt hanging from its edges; and how far it strays from its
/// `parent`'s surface, if that is loaded.
pub fn mesh(tile: &Tile, geoid: &Geoid, parent: Option<&Tile>) -> (TileMesh, Bounds) {
    mesh_over(tile, &SeaLevel::under(tile.id, geoid), parent)
}

/// Sea level at each sample of a tile, taken out of the geoid: what
/// `mesh_over` needs of it, on another thread (`meshing.rs`).
pub struct SeaLevel {
    /// For each parallel of the samples, the one of `lines` that it is
    /// between, and how far past its southern row, 0 to 1.
    parallels: Vec<(usize, f64)>,
    /// Sea level under each meridian on two rows of the geoid's grid that
    /// are next to each other, the southern first, m.
    lines: Vec<Vec<(f64, f64)>>,
}

impl SeaLevel {
    pub fn under(id: TileId, geoid: &Geoid) -> SeaLevel {
        let columns: Vec<(usize, f64)> = (0..GRID).map(|i| geoid.column(id.sample_position(i, 0).1)).collect();
        let rows: Vec<(usize, f64)> = (0..GRID).map(|j| geoid.row(id.sample_position(0, j).0)).collect();
        let mut distinct: Vec<usize> = rows.iter().map(|row| row.0).collect();
        distinct.dedup();
        let line = |&row: &usize| columns.iter().map(|&column| (geoid.on_row(column, row), geoid.on_row(column, row + 1))).collect();
        let place = |row: usize| distinct.iter().position(|&r| r == row).expect("one of them");
        SeaLevel { parallels: rows.iter().map(|&(row, past)| (place(row), past)).collect(), lines: distinct.iter().map(line).collect() }
    }
}

/// `mesh` over its `sea`.
pub fn mesh_over(tile: &Tile, sea: &SeaLevel, parent: Option<&Tile>) -> (TileMesh, Bounds) {
    let id = tile.id;
    // Each sample's height, m.
    let heights: Vec<f64> = tile.heights.iter().map(|&h| h as f64 * terrain::UNIT).collect();
    // The samples are on a grid of parallels and meridians: what is a
    // parallel's and what is a meridian's is worked out once for each,
    // not for every sample (`Ellipsoid::on_graticule`).
    let parallels: Vec<(f64, (f64, f64), f64)> = (0..GRID)
        .map(|j| {
            let lat = id.sample_position(0, j).0;
            (lat, lat.to_radians().sin_cos(), WGS84.normal_radius(lat.to_radians()))
        })
        .collect();
    let meridians: Vec<(f64, (f64, f64))> = (0..GRID)
        .map(|i| {
            let lon = id.sample_position(i, 0).1;
            (lon, lon.to_radians().sin_cos())
        })
        .collect();
    // Each sample's stray from the parent's surface, m. Where a
    // meridian and a parallel are in the parent likewise.
    let beyond: Option<Vec<f64>> = parent.map(|parent| {
        let columns: Vec<(usize, f64)> = meridians.iter().map(|m| terrain::along(parent, parent.id.west(), m.0)).collect();
        let rows: Vec<(usize, f64)> = parallels.iter().map(|p| terrain::along(parent, parent.id.south(), p.0)).collect();
        (0..GRID * GRID).map(|n| (heights[n] - terrain::height_at(parent, columns[n % GRID], rows[n / GRID])).abs()).collect()
    });
    let position = |i: usize, j: usize| WGS84.on_graticule(parallels[j].1, parallels[j].2, meridians[i].1, heights[grid_vertex(i, j)]);
    let positions: Vec<DVec3> = (0..GRID * GRID).map(|n| position(n % GRID, n / GRID)).collect();
    let origin = positions[grid_vertex(GRID / 2, GRID / 2)];
    let mut vertices = vec![TerrainVertex::new([0.0; 3], [0.0; 3], 0.0, 0.0); VERTICES];
    for j in 0..GRID {
        let (line, past) = sea.parallels[j];
        let sea = &sea.lines[line];
        for i in 0..GRID {
            let at = |i: usize, j: usize| positions[grid_vertex(i, j)];
            // East across north is up. At an edge there is no sample
            // beyond, so the slope is taken from one side only.
            let east = at((i + 1).min(GRID - 1), j) - at(i.saturating_sub(1), j);
            let north = at(i, (j + 1).min(GRID - 1)) - at(i, j.saturating_sub(1));
            let normal = east.cross(north).normalize_or_zero().as_vec3();
            vertices[grid_vertex(i, j)] = TerrainVertex::new(
                (at(i, j) - origin).as_vec3().to_array(),
                normal.to_array(),
                tile.cover_at(i, j) as f32,
                (heights[grid_vertex(i, j)] - (sea[i].0 * (1.0 - past) + sea[i].1 * past)) as f32,
            );
        }
    }

    // The skirt: each edge vertex again, lower by a couple of samples'
    // width, which is more than neighbouring levels of detail differ by.
    let drop = 2.0 * spacing(id);
    // The tile's edges, then the lines between its quadrants, which may
    // be drawn at different strides: `render::terrain::skirt_vertex`.
    let edges: [fn(usize) -> (usize, usize); 6] = [
        |n| (n, 0),
        |n| (n, GRID - 1),
        |n| (0, n),
        |n| (GRID - 1, n),
        |n| (n, GRID / 2),
        |n| (GRID / 2, n),
    ];
    for (edge, at) in edges.into_iter().enumerate() {
        for n in 0..GRID {
            let (i, j) = at(n);
            let top = vertices[grid_vertex(i, j)];
            let down = -positions[grid_vertex(i, j)].normalize();
            let lowered = positions[grid_vertex(i, j)] + down * drop - origin;
            vertices[skirt_vertex(edge, n)] = TerrainVertex {
                position: lowered.as_vec3().to_array(),
                ..top
            };
        }
    }

    // The farthest is the farthest by the square of its distance too:
    // one root for all of them.
    let farthest = |from: DVec3, samples: &mut dyn Iterator<Item = usize>| samples.map(|n| positions[n].distance_squared(from)).fold(0.0, f64::max).sqrt();
    let radius = farthest(origin, &mut (0..GRID * GRID)) + drop;
    let half = (GRID - 1) / 2;
    let quadrants = [(0, 0), (half, 0), (0, half), (half, half)].map(|(i0, j0)| {
        let samples = || (j0..=j0 + half).flat_map(move |j| (i0..=i0 + half).map(move |i| grid_vertex(i, j)));
        let centre = positions[grid_vertex(i0 + half / 2, j0 + half / 2)];
        let radius = farthest(centre, &mut samples()) + drop;
        let highest = samples().map(|n| f64::from(vertices[n].height)).fold(f64::NEG_INFINITY, f64::max);
        let lowest = samples().map(|n| heights[n]).fold(f64::INFINITY, f64::min);
        let beyond_parent = beyond.as_ref().map_or(f64::INFINITY, |b| samples().map(|n| b[n]).fold(0.0, f64::max));
        Quadrant {
            centre,
            radius,
            errors: errors(tile, &heights, i0, j0),
            shore: {
                let mut water = (j0..=j0 + half).flat_map(|j| (i0..=i0 + half).map(move |i| tile.water[j * GRID + i]));
                let first = water.next();
                water.any(|w| Some(w) != first)
            },
            highest,
            lowest,
            beyond_parent,
        }
    });
    (
        TileMesh { origin, vertices },
        Bounds {
            centre: origin,
            radius,
            quadrants,
            beyond_parent: quadrants.iter().map(|q| q.beyond_parent).fold(0.0, f64::max),
        },
    )
}

pub use scene::Eye;

/// How far the waves move the water's surface down from its level at
/// most, m, and a margin over it: the sea's state as drawn
/// (render/src/waves.rs) stays well inside this.
const WAVES_BELOW: f64 = 10.0;

/// The ground drawn this frame, as the landmarks' horizon takes it
/// (`scene::Ground`): each quarter of a tile drawn, how near the eye it
/// comes and how low its surface as drawn goes. A triangle is no lower
/// than its lowest corner, which is a sample, but for the sag of its
/// chord under the earth's curve (an edge's square over eight times the
/// earth's radius): the quarter's lowest sample less that and the
/// waves.
pub fn ground(draws: &[render::TileDraw], bounds: &ids::KeyMap<TileId, Bounds>, eye: DVec3) -> scene::Ground {
    scene::Ground::new(eye, draws.iter().flat_map(|draw| {
        let id = tile(draw.key);
        let b = bounds.get(&id);
        draw.strides.iter().enumerate().filter_map(move |(n, &stride)| {
            let q = b?.quadrants.get(n)?;
            (stride > 0).then_some(())?;
            let spacing = id.size().to_radians() * WGS84.a / (GRID - 1) as f64;
            let edge = std::f64::consts::SQRT_2 * stride as f64 * spacing;
            let sag = edge * edge / (8.0 * WGS84.a * (1.0 - WGS84.f));
            let low = q.lowest - sag - WAVES_BELOW;
            Some(((q.centre.distance(eye) - q.radius).max(0.0), low))
        })
    }))
}

/// The stride to draw quadrant `n` at, or 0 if none of it can be seen
/// (out of the view, or all of it over the horizon: `Horizon::hides`,
/// which a coarse tile's quadrant, hundreds of kilometres across, is
/// where its sphere is not): the coarsest that neither spreads samples
/// too far apart on screen nor is needed to hold the shape of the ground.
fn stride(view: &scene::View, horizon: Option<&Horizon>, id: TileId, n: usize, quadrant: &Quadrant, finer_ground: bool) -> usize {
    let sphere = scene::Volume::sphere(quadrant.centre, quadrant.radius);
    if !view.sees(&sphere) || horizon.is_some_and(|horizon| horizon.hides(id, n, quadrant.highest)) {
        return 0;
    }
    let scale = view.pixels_per_metre(&sphere);
    let coarsest = |fits: &dyn Fn(usize) -> bool| (0..STRIDES.len()).rev().find(|&n| fits(n)).map_or(1, |n| STRIDES[n]);
    let seen = scale * obliquity(view, quadrant.centre, quadrant.radius);
    let by_spacing = coarsest(&|n| spacing(id) * STRIDES[n] as f64 * seen <= SHARP_ENOUGH);
    let by_shape = coarsest(&|n| quadrant.errors[n] as f64 * scale <= FLAT_ENOUGH);
    // A quarter of finer ground under a set's leaf (`tiler fine`) that
    // adds nothing a pixel can show to the leaf is drawn on the leaf's
    // own lattice, every second sample, as the leaf would draw it: its
    // samples there are on the leaf's triangles.
    let as_parent = if finer_ground && quadrant.beyond_parent * scale <= FLAT_ENOUGH { 2 } else { 1 };
    by_spacing.max(by_shape).max(as_parent)
}

/// Samples closer together on screen than this, in pixels, are detail
/// enough; a tile coarser than that is replaced by its children. Within
/// a tile, a quarter is drawn at a stride whose vertices are that far
/// apart as the square they make is seen: a square of ground seen
/// edge-on is as wide as one faced but only a sliver high, and is a few
/// pixels of picture when the root of its area on screen is
/// (`obliquity`). The tile itself is chosen as if faced, so that its
/// samples, whose normals and water the ground is shaded with at any
/// stride (`render::gpu::surface_levels`), are as fine as before.
const SHARP_ENOUGH: f64 = 4.0;

/// The most a square of ground seen edge-on is let grow across, as a
/// share of the spacing a faced square has: the coarsest drawn is eight
/// times the faced one's.
const LEAST_OBLIQUITY: f64 = 1.0 / 8.0;

/// What a length of ground near a sphere is on screen for its spacing,
/// against one faced square on: the root of the sine of how steeply it
/// is seen, which is how a square's side goes with the root of its area
/// on screen; at least `LEAST_OBLIQUITY`. Seen from the eye's height over
/// the sphere's middle at the distance of its nearest point, the
/// steepest any of it is seen, so that nothing in it is made coarser
/// than its own view allows. Only spacing goes by it: the ground's shape
/// is a height, seen whole however the ground is seen, and is held to
/// `FLAT_ENOUGH` as it was.
fn obliquity(view: &scene::View, centre: DVec3, radius: f64) -> f64 {
    let up = centre.normalize();
    let height = (view.eye - centre).dot(up).abs();
    let nearest = (view.eye.distance(centre) - radius).max(1.0);
    (height / nearest).min(1.0).sqrt().max(LEAST_OBLIQUITY)
}

// A surface drawn within `FLAT_ENOUGH` pixels of where its samples put
// it is close enough; a quadrant is thinned as far as that allows.
use scene::FLAT_ENOUGH;

/// The most tiles to ask for ahead of the ones above them arriving.
const MOST_AHEAD: usize = 256;

/// How far the ground may be from the ellipsoid, m, when guessing where a
/// tile is: Everest and the Dead Sea shore are both within it.
const RELIEF: f64 = 9000.0;

/// A sphere that holds a tile whatever its heights turn out to be.
fn whereabouts(id: TileId) -> (DVec3, f64) {
    let corner = |east: f64, north: f64| {
        geodesy::to_ecef(Geodetic::from_degrees(
            id.south() + north * id.size(),
            id.west() + east * id.size(),
            0.0,
        ))
    };
    let centre = corner(0.5, 0.5);
    let radius = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
        .into_iter()
        .map(|(east, north)| corner(east, north).distance(centre))
        .fold(0.0, f64::max);
    (centre, radius + RELIEF)
}

/// A sphere that holds all a tile's mesh can be, whatever its heights
/// turn out to be: `whereabouts`, which holds its ground from the lowest
/// to the highest there is anywhere (`RELIEF`), and the skirt that hangs
/// two samples' spacing under its edges (`mesh`), and a metre for the
/// ellipsoid's curving away from the sphere through its corners. The
/// farthest a lat-lon tile's surface is from its middle is at a corner:
/// along each edge the distance grows towards its ends.
fn anywhere(id: TileId) -> (DVec3, f64) {
    let (centre, radius) = whereabouts(id);
    (centre, radius + 2.0 * spacing(id) + 1.0)
}

/// The most tiles to draw in one frame.
pub const MOST_TILES: usize = 96;

/// What to draw this frame, and what would be needed to draw it better.
#[derive(Default)]
pub struct Selection {
    pub draws: Vec<TileDraw>,
    /// Tiles in use this frame, drawn or not: these and their meshes
    /// should be kept.
    pub used: Vec<TileId>,
    /// Tiles that would be drawn if they were loaded, most wanted first.
    /// Some may turn out not to exist, where the index has not said yet.
    pub fetch: Vec<TileId>,
    /// Tiles that are loaded and would be drawn if they had a mesh.
    pub mesh: Vec<TileId>,
}

/// The quadtree as the scene's traversal walks it: a tile's children
/// replace it quarter by quarter, and it is refined while its samples
/// are more than `SHARP_ENOUGH` pixels apart, which is an error of a
/// quarter of their spacing at the `FLAT_ENOUGH` of a pixel everything
/// else is held to (a power of two, so the comparison is the same to the
/// last bit). Until a tile is meshed its bounds are not known: it is
/// wanted where its parent is drawn if anywhere it could be is in view
/// (`anywhere`) or where the heightfield is (`shadowed`); its whereabouts are known from its address, which is
/// what tiles below it are asked for ahead by.
struct Quadtree<'a> {
    tiles: &'a Tiles,
    bounds: &'a ids::KeyMap<TileId, Bounds>,
    /// Where the heights the terrain's shadows are worked out from may
    /// be taken, a point and how far from it: they are taken from the
    /// finest tiles loaded there, drawn or not (`heightfield`).
    shadowed: (DVec3, f64),
    view: &'a scene::View,
    horizon: Option<Horizon>,
}

impl scene::Tree for Quadtree<'_> {
    type Id = TileId;
    type Draw = TileDraw;

    fn roots(&self, out: &mut Vec<TileId>) {
        out.extend(self.tiles.index.entry_tiles());
    }

    fn node(&self, id: TileId) -> scene::Node {
        // Until it is meshed, a tile is wherever its address allows:
        // wanted only if that is in view, or where the terrain's shadows
        // are taken from (`shadowed`), whatever is in view.
        let volume = match self.bounds.get(&id) {
            Some(b) => Some(scene::Volume::sphere(b.centre, b.radius)),
            None => {
                let (centre, radius) = anywhere(id);
                let (around, reach) = self.shadowed;
                (centre.distance(around) - radius > reach).then(|| scene::Volume::sphere(centre, radius))
            }
        };
        // A tile with finer ground under it (`tiler fine`,
        // `TileSet::finer`) is replaced by it only as far out as that
        // differs from it by a pixel: outside its carve the finer ground is this tile's
        // own triangles, and drawing it there costs four times the
        // triangles for nothing (Palo Alto's final at night, 145,000).
        // Until all of its children are meshed, as any tile.
        let children = id.children();
        let error = if children.iter().any(|&c| self.tiles.index.is_finer(c)) && !self.tiles.index.is_finer(id) {
            let present: Vec<TileId> = children.iter().copied().filter(|c| self.tiles.index.presence(*c) != Presence::Absent).collect();
            let known: Vec<f64> = present.iter().filter_map(|c| self.bounds.get(c).map(|b| b.beyond_parent)).collect();
            if !present.is_empty() && known.len() == present.len() && known.iter().all(|e| e.is_finite()) {
                known.iter().copied().fold(0.0, f64::max)
            } else {
                spacing(id) * (FLAT_ENOUGH / SHARP_ENOUGH)
            }
        } else {
            spacing(id) * (FLAT_ENOUGH / SHARP_ENOUGH)
        };
        scene::Node {
            volume,
            error,
            thickness: f64::INFINITY,
            refine: scene::Refine::ReplaceEach,
            levels: 1,
        }
    }

    fn children(&self, id: TileId, out: &mut Vec<TileId>) {
        out.extend(id.children());
    }

    fn status(&self, id: TileId, _level: usize) -> scene::Status {
        // Finer ground (`TileSet::finer`) that is within a pixel of the
        // tile above it there is as good as absent: that tile's quarter is
        // drawn.
        if let Some(b) = self.bounds.get(&id)
            && self.tiles.index.is_finer(id)
            && b.beyond_parent * self.view.pixels_per_metre(&scene::Volume::sphere(b.centre, b.radius)) <= FLAT_ENOUGH
        {
            return scene::Status::Absent;
        }
        if self.bounds.contains_key(&id) {
            scene::Status::Ready
        } else if self.tiles.index.presence(id) == Presence::Absent {
            scene::Status::Absent
        } else if self.tiles.is_loaded(id) {
            scene::Status::Preparing
        } else {
            scene::Status::Missing
        }
    }

    fn presumed(&self, id: TileId) -> Option<scene::Volume> {
        let (centre, radius) = whereabouts(id);
        Some(scene::Volume::sphere(centre, radius))
    }

    fn draw(&self, id: TileId, _level: usize, parts: u64) -> Option<TileDraw> {
        let bounds = &self.bounds[&id];
        let finer_ground = self.tiles.index.is_finer(id);
        let strides: [usize; 4] = std::array::from_fn(|quadrant| if parts & 1 << quadrant != 0 { stride(self.view, self.horizon.as_ref(), id, quadrant, &bounds.quadrants[quadrant], finer_ground) } else { 0 });
        (strides != [0; 4]).then(|| TileDraw {
            key: key(id),
            strides,
            // Chosen by the page: roads.rs, land.rs.
            roads: None,
            land: None,
        })
    }
}

/// Chooses the tiles to draw: from the top of the quadtree, each tile is
/// replaced by its children wherever its samples would be too far apart
/// on screen and the children are ready. Coarse tiles are fetched and
/// meshed first: they cover the most, and finer ones cannot be drawn
/// without them.
/// At most `most` tiles are drawn, and never more than `MOST_TILES`: a
/// device's memory may allow fewer (`render::memory::tile_cap`).
pub fn select(tiles: &Tiles, bounds: &ids::KeyMap<TileId, Bounds>, eye: &Eye, shadowed: (DVec3, f64), most: usize) -> Selection {
    let view = eye.view();
    let tree = Quadtree { tiles, bounds, shadowed, view: &view, horizon: view.horizon.map(Horizon::new) };
    let chosen = scene::traverse(&tree, &view, FLAT_ENOUGH, scene::Limits { draws: most.min(MOST_TILES), ahead: MOST_AHEAD });
    Selection {
        draws: chosen.draws,
        used: chosen.kept,
        fetch: chosen.fetch.into_iter().map(|w| w.id).collect(),
        mesh: chosen.prepare.into_iter().map(|w| w.id).collect(),
    }
}

/// The tiles a frame draws, for the ground under a light.
pub struct Drawn(std::collections::BTreeSet<TileId>);

impl Drawn {
    pub fn new(draws: &[TileDraw]) -> Drawn {
        Drawn(draws.iter().map(|draw| tile(draw.key)).collect())
    }

    /// The height of the finest tile drawn at a place, m above the
    /// ellipsoid. None where none is.
    pub fn height(&self, tiles: &Tiles, lat: f64, lon: f64) -> Option<f64> {
        let finest = self.0.iter().map(|id| id.level).max()?;
        let at = TileId::containing(finest, lat, lon);
        let id = (0..=finest).rev().map(|level| at.ancestor(level)).find(|id| self.0.contains(id))?;
        Some(terrain::Surface::height(&**tiles.get(id)?, lat, lon))
    }

    /// A number that is another for other tiles.
    pub fn version(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.0.hash(&mut hasher);
        hasher.finish()
    }
}

/// Where the terrain's triangles drawn are, for a scene's record
/// (`perf::Counts::terrain`): by tile level and stride (`L13 s04`), by
/// how far the nearest of each quadrant is from the eye (`d 3-10 km`),
/// and those whose quadrant holds a shore (`shore`, `Quadrant::shore`).
pub fn tally(draws: &[render::TileDraw], bounds: &ids::KeyMap<TileId, Bounds>, eye: DVec3) -> std::collections::BTreeMap<String, u64> {
    static PER_QUADRANT: std::sync::OnceLock<Vec<u64>> = std::sync::OnceLock::new();
    let per_quadrant = PER_QUADRANT.get_or_init(|| STRIDES.iter().map(|&s| render::terrain::indices(s).len() as u64 / 12).collect());
    let mut out = std::collections::BTreeMap::new();
    let horizon = Horizon::new(eye);
    for draw in draws {
        let id = tile(draw.key);
        for (n, &stride) in draw.strides.iter().enumerate() {
            let Some(k) = STRIDES.iter().position(|&s| s == stride) else { continue };
            let triangles = per_quadrant[k];
            *out.entry(format!("L{:02} s{:02}", id.level, stride)).or_insert(0) += triangles;
            if let Some(b) = bounds.get(&id) {
                let q = &b.quadrants[n];
                let near = (q.centre.distance(eye) - q.radius).max(0.0) / 1000.0;
                let band = [(1.0, "d 0-1 km"), (3.0, "d 1-3 km"), (10.0, "d 3-10 km"), (30.0, "d 10-30 km"), (100.0, "d 30-100 km")].iter().find(|(top, _)| near < *top).map_or("d 100+ km", |(_, name)| name);
                *out.entry(band.to_string()).or_insert(0) += triangles;
                if q.shore {
                    *out.entry("shore".to_string()).or_insert(0) += triangles;
                }
                if horizon.hides(id, n, q.highest) {
                    *out.entry("beyond the horizon".to_string()).or_insert(0) += triangles;
                }
            }
        }
    }
    out
}

/// The highest the geoid is above the ellipsoid anywhere, m: EGM2008's
/// greatest undulation, +85.8 m (in New Guinea; Pavlis and others, "The
/// development and evaluation of the Earth Gravitational Model 2008",
/// Journal of Geophysical Research 117, 2012, section 7).
const GEOID_HIGHEST: f64 = 85.8;

/// The horizon of an eye on a sphere of the ellipsoid's major axis, which
/// puts it furthest.
pub struct Horizon {
    eye: geodesy::Geodetic,
    sin: f64,
    cos: f64,
    tan: f64,
    /// The angle at the earth's centre from the eye to it.
    angle: f64,
}

impl Horizon {
    pub fn new(eye: DVec3) -> Horizon {
        let eye = geodesy::from_ecef(eye);
        Horizon { eye, sin: eye.lat.sin(), cos: eye.lat.cos(), tan: eye.lat.tan(), angle: Horizon::from_height(eye.height) }
    }

    /// The angle at the earth's centre from a point `height` m up to its
    /// horizon.
    fn from_height(height: f64) -> f64 {
        let r = WGS84.a;
        (r / (r + height.max(0.0))).clamp(-1.0, 1.0).acos()
    }

    /// Whether every point of quadrant `n` of tile `id`, none higher than
    /// `highest` above sea level, is hidden from the eye by the earth's
    /// curve: whether the angle at the earth's centre between the eye and
    /// the nearest point of the quadrant is more than the eye's horizon
    /// angle and the quadrant's highest point's together.
    pub fn hides(&self, id: TileId, n: usize, highest: f64) -> bool {
        let e = &self.eye;
        let half = id.size() / 2.0;
        let south = (id.south() + if n >= 2 { half } else { 0.0 }).to_radians();
        let west = (id.west() + if n % 2 == 1 { half } else { 0.0 }).to_radians();
        let (north, east) = (south + half.to_radians(), west + half.to_radians());
        let angle_to = |lat: f64, lon: f64| {
            let d = (self.sin * lat.sin() + self.cos * lat.cos() * (lon - e.lon).cos()).clamp(-1.0, 1.0);
            d.acos()
        };
        // The nearest point of the rectangle: on the eye's meridian if that
        // crosses it, else on its nearer edge meridian, at the point of that
        // meridian nearest the eye, atan(tan(lat) / cos(dlon)), held to it;
        // beyond a quarter turn of longitude, the end towards the eye's pole.
        use std::f64::consts::{PI, TAU};
        let width = east - west;
        let past = (e.lon - west).rem_euclid(TAU);
        let nearest = if past <= width {
            angle_to(e.lat.clamp(south, north), e.lon)
        } else {
            let (dlon, lon) = if past - width < TAU - past { (past - width, east) } else { (TAU - past, west) };
            let lat = if dlon < PI / 2.0 { (self.tan / dlon.cos()).atan() } else if e.lat > 0.0 { north } else { south };
            angle_to(lat.clamp(south, north), lon)
        };
        nearest > self.angle + Horizon::from_height(highest + GEOID_HIGHEST) + 1e-4
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// The mesh worked out sample by sample, each from the tile, the
    /// parent and the geoid as their own functions give them: what
    /// `mesh` must give, to the bit.
    mod plain {
        use super::super::*;
        use terrain::Surface;

    fn errors(tile: &Tile, i0: usize, j0: usize) -> [f32; STRIDES.len()] {
        let half = (GRID - 1) / 2;
        let off = |i: usize, j: usize| if tile.water[j * GRID + i] == u8::MAX { tile.cut_step_metres() } else { 0.0 };
        STRIDES.map(|stride| {
            if stride == 1 {
                return 0.0;
            }
            let mut worst = 0.0f64;
            for j in (j0..j0 + half).step_by(stride) {
                for i in (i0..i0 + half).step_by(stride) {
                    let corner = |di, dj| tile.at(i + di * stride, j + dj * stride);
                    let (sw, se, nw, ne) = (corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1));
                    for dj in 0..=stride {
                        for di in 0..=stride {
                            let (u, v) = (di as f64 / stride as f64, dj as f64 / stride as f64);
                            let flat = (sw * (1.0 - u) + se * u) * (1.0 - v) + (nw * (1.0 - u) + ne * u) * v;
                            worst = worst.max((tile.at(i + di, j + dj) - flat).abs() - off(i + di, j + dj));
                        }
                    }
                }
            }
            worst as f32
        })
    }

    pub fn mesh(tile: &Tile, geoid: &Geoid, parent: Option<&Tile>) -> (TileMesh, Bounds) {
        let id = tile.id;
        // Each sample's stray from the parent's surface, m.
        let beyond: Option<Vec<f64>> = parent.map(|parent| {
            (0..GRID * GRID)
                .map(|n| {
                    let (lat, lon) = id.sample_position(n % GRID, n / GRID);
                    (tile.heights[n] as f64 * terrain::UNIT - parent.height(lat, lon)).abs()
                })
                .collect()
        });
        // The samples are on a grid of parallels and meridians: what is a
        // parallel's and what is a meridian's is worked out once for each,
        // not for every sample (`Ellipsoid::on_graticule`).
        let parallels: Vec<(f64, (f64, f64), f64)> = (0..GRID)
            .map(|j| {
                let lat = id.sample_position(0, j).0;
                (lat, lat.to_radians().sin_cos(), WGS84.normal_radius(lat.to_radians()))
            })
            .collect();
        let meridians: Vec<(f64, (f64, f64))> = (0..GRID)
            .map(|i| {
                let lon = id.sample_position(i, 0).1;
                (lon, lon.to_radians().sin_cos())
            })
            .collect();
        let position = |i: usize, j: usize| WGS84.on_graticule(parallels[j].1, parallels[j].2, meridians[i].1, tile.at(i, j));
        let positions: Vec<DVec3> = (0..GRID * GRID).map(|n| position(n % GRID, n / GRID)).collect();
        let origin = positions[grid_vertex(GRID / 2, GRID / 2)];

        let mut vertices = vec![TerrainVertex::new([0.0; 3], [0.0; 3], 0.0, 0.0); VERTICES];
        for j in 0..GRID {
            for i in 0..GRID {
                let at = |i: usize, j: usize| positions[grid_vertex(i, j)];
                // East across north is up. At an edge there is no sample
                // beyond, so the slope is taken from one side only.
                let east = at((i + 1).min(GRID - 1), j) - at(i.saturating_sub(1), j);
                let north = at(i, (j + 1).min(GRID - 1)) - at(i, j.saturating_sub(1));
                let normal = east.cross(north).normalize_or_zero().as_vec3();
                let (lat, lon) = (parallels[j].0, meridians[i].0);
                vertices[grid_vertex(i, j)] = TerrainVertex::new(
                    (at(i, j) - origin).as_vec3().to_array(),
                    normal.to_array(),
                    tile.cover_at(i, j) as f32,
                    (tile.at(i, j) - geoid.height(lat, lon)) as f32,
                );
            }
        }

        // The skirt: each edge vertex again, lower by a couple of samples'
        // width, which is more than neighbouring levels of detail differ by.
        let drop = 2.0 * spacing(id);
        // The tile's edges, then the lines between its quadrants, which may
        // be drawn at different strides: `render::terrain::skirt_vertex`.
        let edges: [fn(usize) -> (usize, usize); 6] = [
            |n| (n, 0),
            |n| (n, GRID - 1),
            |n| (0, n),
            |n| (GRID - 1, n),
            |n| (n, GRID / 2),
            |n| (GRID / 2, n),
        ];
        for (edge, at) in edges.into_iter().enumerate() {
            for n in 0..GRID {
                let (i, j) = at(n);
                let top = vertices[grid_vertex(i, j)];
                let down = -positions[grid_vertex(i, j)].normalize();
                let lowered = positions[grid_vertex(i, j)] + down * drop - origin;
                vertices[skirt_vertex(edge, n)] = TerrainVertex {
                    position: lowered.as_vec3().to_array(),
                    ..top
                };
            }
        }

        let radius = positions
            .iter()
            .map(|p| p.distance(origin))
            .fold(0.0, f64::max)
            + drop;
        let half = (GRID - 1) / 2;
        let quadrants = [(0, 0), (half, 0), (0, half), (half, half)].map(|(i0, j0)| {
            let centre = positions[grid_vertex(i0 + half / 2, j0 + half / 2)];
            let radius = (j0..=j0 + half)
                .flat_map(|j| (i0..=i0 + half).map(move |i| grid_vertex(i, j)))
                .map(|n| positions[n].distance(centre))
                .fold(0.0, f64::max)
                + drop;
            let highest = (j0..=j0 + half).flat_map(|j| (i0..=i0 + half).map(move |i| (i, j))).map(|(i, j)| f64::from((tile.at(i, j) - geoid.height(parallels[j].0, meridians[i].0)) as f32)).fold(f64::NEG_INFINITY, f64::max);
            let lowest = (j0..=j0 + half).flat_map(|j| (i0..=i0 + half).map(move |i| (i, j))).map(|(i, j)| tile.at(i, j)).fold(f64::INFINITY, f64::min);
            let beyond_parent = beyond.as_ref().map_or(f64::INFINITY, |b| {
                (j0..=j0 + half).flat_map(|j| (i0..=i0 + half).map(move |i| b[j * GRID + i])).fold(0.0, f64::max)
            });
            Quadrant {
                centre,
                radius,
                errors: errors(tile, i0, j0),
                shore: {
                    let mut water = (j0..=j0 + half).flat_map(|j| (i0..=i0 + half).map(move |i| tile.water[j * GRID + i]));
                    let first = water.next();
                    water.any(|w| Some(w) != first)
                },
                highest,
                lowest,
                beyond_parent,
            }
        });
        (
            TileMesh { origin, vertices },
            Bounds {
                centre: origin,
                radius,
                quadrants,
                beyond_parent: quadrants.iter().map(|q| q.beyond_parent).fold(0.0, f64::max),
            },
        )
    }
    }

    fn load(id: TileId) -> Tile {
        let path = built::index().locate(id).unwrap_or_else(|| panic!("no tile {id:?}"));
        terrain::decode(&fs::read(&path).unwrap()).unwrap()
    }

    /// Tiles of every level about a few places, each with its parent
    /// if there is one: the Bay Area's city, bay, hills and sea, the
    /// equator at Greenwich, Antarctica, the date line and Everest.
    fn real() -> Vec<(Tile, Option<Tile>)> {
        let places = [(37.77, -122.42), (37.62, -122.38), (37.88, -121.91), (37.6, -122.9), (0.0, 0.0), (-80.0, 100.0), (60.0, -179.9), (27.99, 86.93)];
        let mut ids: Vec<TileId> = (3..=13).flat_map(|level| places.map(|(lat, lon)| TileId::containing(level, lat, lon))).collect();
        ids.sort_by_key(|id| key(*id));
        ids.dedup();
        let held = |id: TileId| built::index().locate(id).map(|_| load(id));
        let above = |id: TileId| (id.level > 0).then(|| TileId { level: id.level - 1, x: id.x / 2, y: id.y / 2 });
        ids.into_iter().filter_map(|id| Some((held(id)?, above(id).and_then(held)))).collect()
    }

    /// Every bit of a mesh and its bounds.
    fn bits((mesh, bounds): &(TileMesh, Bounds)) -> (Vec<u64>, Vec<([u32; 3], [i8; 4], u32)>) {
        let vector = |v: DVec3| v.to_array().map(f64::to_bits);
        let mut numbers: Vec<u64> = [vector(mesh.origin), vector(bounds.centre), [bounds.radius.to_bits(), bounds.beyond_parent.to_bits(), 0]].concat();
        for q in bounds.quadrants {
            numbers.extend(vector(q.centre));
            numbers.extend([q.radius, q.highest, q.lowest, q.beyond_parent].map(f64::to_bits));
            numbers.extend(q.errors.map(|e| e.to_bits() as u64));
            numbers.push(q.shore as u64);
        }
        (numbers, mesh.vertices.iter().map(|v| (v.position.map(f32::to_bits), v.normal_water, v.height.to_bits())).collect())
    }

    #[test]
    fn a_mesh_is_the_plain_one_to_the_bit() {
        let geoid = Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap();
        let tiles = real();
        assert!(tiles.len() > 40, "{} tiles", tiles.len());
        std::thread::scope(|scope| {
            for (tile, parent) in &tiles {
                let geoid = &geoid;
                scope.spawn(move || {
                    for parent in [parent.as_ref(), None] {
                        assert!(bits(&mesh(tile, geoid, parent)) == bits(&plain::mesh(tile, geoid, parent)), "{:?}, parent {}", tile.id, parent.is_some());
                    }
                });
            }
        });
    }
}
