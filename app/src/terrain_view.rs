//! Terrain on screen: turning tiles into meshes, and choosing which tiles
//! to draw.

use std::collections::HashMap;

use glam::DVec3;
use render::terrain::{GRID, STRIDES, TerrainVertex, VERTICES, grid_vertex, skirt_vertex};
use render::{TileDraw, TileMesh};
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
}

/// A quarter of a tile: a sphere that holds it, and what is lost by
/// drawing it with fewer triangles.
#[derive(Clone, Copy, Debug)]
pub struct Quadrant {
    pub centre: DVec3,
    pub radius: f64,
    /// For each of `STRIDES`, how far the surface drawn at that stride
    /// strays from the tile's samples at most, m. Infinite where a shore
    /// would be smeared: water is coloured by vertex.
    pub errors: [f32; STRIDES.len()],
}

/// What drawing a quadrant at each stride loses. `i0` and `j0` are the
/// quadrant's south-west sample.
fn errors(tile: &Tile, i0: usize, j0: usize) -> [f32; STRIDES.len()] {
    let half = (GRID - 1) / 2;
    STRIDES.map(|stride| {
        if stride == 1 {
            return 0.0;
        }
        let mut worst = 0.0f64;
        for j in (j0..j0 + half).step_by(stride) {
            for i in (i0..i0 + half).step_by(stride) {
                let corner = |di, dj| tile.at(i + di * stride, j + dj * stride);
                let (sw, se, nw, ne) = (corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1));
                let wet = tile.water_at(i, j);
                for dj in 0..=stride {
                    for di in 0..=stride {
                        if tile.water_at(i + di, j + dj) != wet {
                            return f32::INFINITY;
                        }
                        let (u, v) = (di as f64 / stride as f64, dj as f64 / stride as f64);
                        let flat = (sw * (1.0 - u) + se * u) * (1.0 - v) + (nw * (1.0 - u) + ne * u) * v;
                        worst = worst.max((tile.at(i + di, j + dj) - flat).abs());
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

/// Builds a tile's mesh: its samples placed on the earth, with normals,
/// and a skirt hanging from its edges.
pub fn mesh(tile: &Tile, geoid: &Geoid) -> (TileMesh, Bounds) {
    let id = tile.id;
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
                tile.water_at(i, j) as f32,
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
        Quadrant {
            centre,
            radius,
            errors: errors(tile, i0, j0),
        }
    });
    (
        TileMesh { origin, vertices },
        Bounds {
            centre: origin,
            radius,
            quadrants,
        },
    )
}

pub use scene::Eye;

/// The stride to draw a quadrant at, or 0 if none of it can be seen:
/// the coarsest that neither spreads samples too far apart on screen nor
/// is needed to hold the shape of the ground.
fn stride(view: &scene::View, id: TileId, quadrant: &Quadrant) -> usize {
    let sphere = scene::Volume::sphere(quadrant.centre, quadrant.radius);
    if !view.sees(&sphere) {
        return 0;
    }
    let scale = view.pixels_per_metre(&sphere);
    let coarsest = |fits: &dyn Fn(usize) -> bool| (0..STRIDES.len()).rev().find(|&n| fits(n)).map_or(1, |n| STRIDES[n]);
    let by_spacing = coarsest(&|n| spacing(id) * STRIDES[n] as f64 * scale <= SHARP_ENOUGH);
    let by_shape = coarsest(&|n| quadrant.errors[n] as f64 * scale <= FLAT_ENOUGH);
    by_spacing.max(by_shape)
}

/// Samples closer together on screen than this, in pixels, are detail
/// enough; a tile coarser than that is replaced by its children.
const SHARP_ENOUGH: f64 = 4.0;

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
const MOST_TILES: usize = 96;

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
    bounds: &'a HashMap<TileId, Bounds>,
    /// Where the heights the terrain's shadows are worked out from may
    /// be taken, a point and how far from it: they are taken from the
    /// finest tiles loaded there, drawn or not (`heightfield`).
    shadowed: (DVec3, f64),
    view: &'a scene::View,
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
        scene::Node {
            volume,
            error: spacing(id) * (FLAT_ENOUGH / SHARP_ENOUGH),
            thickness: f64::INFINITY,
            refine: scene::Refine::ReplaceEach,
            levels: 1,
        }
    }

    fn children(&self, id: TileId, out: &mut Vec<TileId>) {
        out.extend(id.children());
    }

    fn status(&self, id: TileId, _level: usize) -> scene::Status {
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
        let strides: [usize; 4] = std::array::from_fn(|quadrant| if parts & 1 << quadrant != 0 { stride(self.view, id, &bounds.quadrants[quadrant]) } else { 0 });
        (strides != [0; 4]).then(|| TileDraw {
            key: key(id),
            strides,
            // Chosen by the page: roads.rs.
            roads: None,
        })
    }
}

/// Chooses the tiles to draw: from the top of the quadtree, each tile is
/// replaced by its children wherever its samples would be too far apart
/// on screen and the children are ready. Coarse tiles are fetched and
/// meshed first: they cover the most, and finer ones cannot be drawn
/// without them.
pub fn select(tiles: &Tiles, bounds: &HashMap<TileId, Bounds>, eye: &Eye, shadowed: (DVec3, f64)) -> Selection {
    let view = eye.view();
    let tree = Quadtree { tiles, bounds, shadowed, view: &view };
    let chosen = scene::traverse(&tree, &view, FLAT_ENOUGH, scene::Limits { draws: MOST_TILES, ahead: MOST_AHEAD });
    Selection {
        draws: chosen.draws,
        used: chosen.kept,
        fetch: chosen.fetch.into_iter().map(|w| w.id).collect(),
        mesh: chosen.prepare.into_iter().map(|w| w.id).collect(),
    }
}
