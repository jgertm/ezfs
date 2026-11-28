//! Terrain on screen: turning tiles into meshes, and choosing which tiles
//! to draw.

use std::collections::HashMap;

use glam::{DQuat, DVec3};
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

/// What a camera sees, for deciding what to draw.
pub struct Eye {
    pub position: DVec3,
    pub rotation: DQuat,
    /// Vertical field of view, rad.
    pub fov_y: f64,
    pub aspect: f64,
    /// Height of the picture, pixels.
    pub pixels: f64,
}

impl Eye {
    /// Whether any of a sphere could be in the picture: in front of each
    /// side of the view's pyramid, and not hidden by the curve of the
    /// earth.
    pub fn sees(&self, centre: DVec3, radius: f64) -> bool {
        let to_centre = self.rotation.conjugate() * (centre - self.position);
        let half_y = self.fov_y / 2.0;
        let half_x = (half_y.tan() * self.aspect).atan();
        // Inward normals of the left, right, bottom and top sides, in
        // camera axes: x right, y up, looking down -z.
        let sides = [
            DVec3::new(half_x.cos(), 0.0, -half_x.sin()),
            DVec3::new(-half_x.cos(), 0.0, -half_x.sin()),
            DVec3::new(0.0, half_y.cos(), -half_y.sin()),
            DVec3::new(0.0, -half_y.cos(), -half_y.sin()),
        ];
        if sides.iter().any(|side| side.dot(to_centre) < -radius) {
            return false;
        }
        // Over the horizon: farther than the eye's horizon plus the
        // distance from which the top of the sphere could peek over it.
        // The earth is taken at its smallest radius, to err on the side
        // of drawing.
        let earth = WGS84.a * (1.0 - WGS84.f);
        let reach = |from_centre: f64| (from_centre * from_centre - earth * earth).max(0.0).sqrt();
        let top = centre.length() + radius;
        to_centre.length() - radius <= reach(self.position.length()) + reach(top)
    }

    /// How many pixels a metre covers at the nearest point of a sphere.
    fn pixels_per_metre(&self, centre: DVec3, radius: f64) -> f64 {
        let distance = (centre.distance(self.position) - radius).max(1.0);
        let focal = self.pixels / (2.0 * (self.fov_y / 2.0).tan());
        focal / distance
    }

    /// The stride to draw a quadrant at, or 0 if none of it can be seen:
    /// the coarsest that neither spreads samples too far apart on screen
    /// nor is needed to hold the shape of the ground.
    fn stride(&self, id: TileId, quadrant: &Quadrant) -> usize {
        if !self.sees(quadrant.centre, quadrant.radius) {
            return 0;
        }
        let scale = self.pixels_per_metre(quadrant.centre, quadrant.radius);
        let coarsest = |fits: &dyn Fn(usize) -> bool| {
            (0..STRIDES.len()).rev().find(|&n| fits(n)).map_or(1, |n| STRIDES[n])
        };
        let by_spacing = coarsest(&|n| spacing(id) * STRIDES[n] as f64 * scale <= SHARP_ENOUGH);
        let by_shape = coarsest(&|n| quadrant.errors[n] as f64 * scale <= FLAT_ENOUGH);
        by_spacing.max(by_shape)
    }
}

/// Samples closer together on screen than this, in pixels, are detail
/// enough; a tile coarser than that is replaced by its children.
const SHARP_ENOUGH: f64 = 4.0;

/// A surface drawn within this many pixels of where its samples put it
/// is close enough; a quadrant is thinned as far as that allows.
const FLAT_ENOUGH: f64 = 1.0;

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

struct Selecting<'a> {
    tiles: &'a Tiles,
    bounds: &'a HashMap<TileId, Bounds>,
    eye: &'a Eye,
    out: Selection,
}

impl Selecting<'_> {
    /// Whether a tile can be drawn: loaded, and meshed.
    fn ready(&self, id: TileId) -> bool {
        self.bounds.contains_key(&id)
    }

    /// Notes that a tile is wanted but cannot be drawn yet.
    fn want(&mut self, id: TileId) {
        if self.tiles.is_loaded(id) {
            self.out.mesh.push(id);
        } else {
            self.out.fetch.push(id);
        }
        self.ahead(id);
    }

    /// Asks for the tiles below `id` that will be wanted once it can be
    /// drawn, without waiting for it. Which they are is judged from where
    /// the tile is, since what is in it is not known yet. Fetching one
    /// level only after the level above has arrived would cost a round
    /// trip to the server per level, a dozen from the whole earth down to
    /// the ground under the aircraft. A tile the index cannot yet say
    /// exists is asked for all the same: that fetches the pages of the
    /// index that will say, ahead of need like the tiles.
    fn ahead(&mut self, id: TileId) {
        let (centre, radius) = whereabouts(id);
        if !self.eye.sees(centre, radius)
            || spacing(id) * self.eye.pixels_per_metre(centre, radius) <= SHARP_ENOUGH
        {
            return;
        }
        for child in id.children() {
            if self.tiles.index.presence(child) == Presence::Absent || self.out.fetch.len() >= MOST_AHEAD {
                continue;
            }
            if self.tiles.is_loaded(child) {
                self.out.used.push(child);
            } else {
                self.out.fetch.push(child);
            }
            self.ahead(child);
        }
    }

    /// Draws a ready tile, or its children where they are sharper and
    /// ready too.
    fn visit(&mut self, id: TileId) {
        let bounds = self.bounds[&id];
        self.out.used.push(id);
        if !self.eye.sees(bounds.centre, bounds.radius) {
            return;
        }
        let pixels = spacing(id) * self.eye.pixels_per_metre(bounds.centre, bounds.radius);
        let refine = pixels > SHARP_ENOUGH && self.out.draws.len() < MOST_TILES;
        // A quadrant is drawn here unless a child takes it over.
        let mut here = [true; 4];
        if refine {
            for (quadrant, child) in id.children().into_iter().enumerate() {
                if self.tiles.index.presence(child) == Presence::Absent {
                    continue;
                }
                if self.ready(child) {
                    here[quadrant] = false;
                    self.visit(child);
                } else {
                    self.want(child);
                }
            }
        }
        let strides: [usize; 4] = std::array::from_fn(|quadrant| {
            if here[quadrant] {
                self.eye.stride(id, &bounds.quadrants[quadrant])
            } else {
                0
            }
        });
        if strides != [0; 4] {
            self.out.draws.push(TileDraw {
                key: key(id),
                strides,
                // Chosen by the page: roads.rs.
                roads: None,
            });
        }
    }
}

/// Chooses the tiles to draw: from the top of the quadtree, each tile is
/// replaced by its children wherever its samples would be too far apart
/// on screen and the children are ready.
pub fn select(tiles: &Tiles, bounds: &HashMap<TileId, Bounds>, eye: &Eye) -> Selection {
    let mut selecting = Selecting {
        tiles,
        bounds,
        eye,
        out: Selection::default(),
    };
    for id in tiles.index.entry_tiles() {
        if selecting.ready(id) {
            selecting.visit(id);
        } else {
            selecting.want(id);
        }
    }
    // Coarse tiles first: they cover the most, and finer ones cannot be
    // drawn without them.
    let mut out = selecting.out;
    out.fetch.sort_by_key(|id| id.level);
    out.mesh.sort_by_key(|id| id.level);
    out
}
