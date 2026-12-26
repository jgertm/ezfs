//! A tile of trees, and the shapes of the trees.
//!
//! A tile has trees of all kinds. The file gives where each tree stands, how
//! large it is and its kind. The shape of each kind is made here (`shapes`),
//! so no file repeats it, and all tiles are drawn from the same few meshes.
//!
//! # Where a tree stands
//!
//! The trees of a wood stand on a lattice: one in each cell of about
//! `CELL` metres at most, at a place in the cell that the noise gives
//! (`Lattice::site`). The file then has one bit for each cell, not a place.
//! A mapped, measured or planted tree has its own place, to a 65,536th of
//! the tile.
//!
//! # The coarser levels
//!
//! A coarser level has a share of the trees of the tile: those that the
//! renderer has left over at that distance (`render/src/thin.rs`). `halved`
//! gives it, so that the renderer goes on from there.
//!
//! # The file
//!
//! `LMK4`, the size of the body when inflated (u32), and the body as raw
//! DEFLATE. All numbers are little-endian. A list has all its low bytes
//! before all its high bytes, because such lists deflate to less.
//!
//! | Bytes | What |
//! |---|---|
//! | 4, 4 | the tile: its row from the equator and its column from Greenwich, `TILES` to a degree, i32 |
//! | 4 | the height of the lowest root above the ellipsoid, m, f32 |
//! | 1 | how many times the trees were halved for this level |
//! | 1 | 1 where the trees stand as a closed wood |
//! | `Lattice::cells` / 8 | which cells of the lattice have a tree |
//! | 4 | the number of trees with a place of their own, u32 |
//! | 2, 2 | for each of those: its place east and north in the tile, u16 |
//! | 2 | for each of those: the radius of its crown, in 1/16 m, u16 |
//! | 1 | for each tree, first those of the lattice: its kind |
//! | 2 | its height, in 1/8 m, u16 |
//! | 2 | its root above the lowest, in 1/16 m, less the tree's before it, i16 |

use geodesy::Geodetic;
use glam::{DVec3, Quat, Vec3};

use crate::mesh::{Mesh, Placement, Vertex, material};
use crate::plan::Plan;

pub const MAGIC: [u8; 4] = *b"LMK4";

/// Tiles to a degree of latitude and of longitude: a tile is about 1.7 km
/// from south to north. A level is chosen at the nearest point of the
/// tile's box, so in a larger tile the far trees come at the level of the
/// near ones.
pub const TILES: f64 = 64.0;

/// Rows of the lattice in a tile: 13.2 m each.
const ROWS: u32 = 132;
/// About the side of a cell of the lattice, m.
pub const CELL: f64 = 111_320.0 / TILES / ROWS as f64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Kind {
    Broadleaf,
    /// Evergreen oaks and bay: low, wide and dark.
    LiveOak,
    /// Blue, valley and black oaks: wide and pale, on a clear trunk.
    Oak,
    Eucalyptus,
    /// Coast redwood: a narrow spire.
    Redwood,
    /// Douglas fir, and the true firs and spruces.
    Fir,
    /// Deodar and other cedars: a wide cone to the ground.
    Cedar,
    /// Pines: an uneven rounded top on a tall bare trunk.
    Pine,
    /// Monterey cypress: a flat, wide top.
    Cypress,
    Palm,
    /// A clump of columns, or of pads.
    Cactus,
    /// A rosette of blades: agaves, yuccas and aloes.
    Agave,
}

/// How a kind grows. The proportions are ESTIMATES, from the silhouettes and
/// the sizes that the USDA Forest Service gives (Burns and Honkala, "Silvics
/// of North America", Agriculture Handbook 654, 1990).
#[derive(Clone, Copy, Debug)]
pub struct Form {
    /// Height of a planted tree that is full grown, m.
    pub height: f64,
    /// The radius of the crown for each metre of height.
    pub spread: f64,
    /// Where the crown begins, as a share of the height.
    pub base: f32,
    /// How far a tree may lean, radians.
    lean: f32,
    /// The finish of its leaves (render/shaders/materials.wgsl).
    finish: u8,
    /// The outline of the crown: height from its foot to the top, and radius.
    outline: &'static [[f32; 2]],
    /// The outline that keeps its area with fewer rings.
    plain: &'static [[f32; 2]],
    /// How far the crown's shoulder stands to one side.
    aside: f32,
    /// The radius of the trunk at the ground, of the crown's radius.
    trunk: f32,
    pub leaves: Leaves,
}

/// What the crown of a near tree looks like (`render/src/foliage.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leaves {
    /// Lumps, as of a broad tree.
    Lumps,
    /// So many layers of branches that droop.
    Layers(u8),
    /// The shape has its fronds or blades already.
    Fronds,
}

const ROUND: &[[f32; 2]] = &[[0.0, 0.0], [0.35, 1.0], [0.76, 0.78], [1.0, 0.0]];
/// How far the leaves of a conifer's branches face up for each that they face
/// out. ESTIMATE.
const UPWARD: f32 = 0.9;

const CONE: &[[f32; 2]] = &[[0.0, 0.45], [0.10, 1.0], [1.0, 0.0]];

impl Kind {
    pub const ALL: [Kind; 12] = [Kind::Broadleaf, Kind::LiveOak, Kind::Oak, Kind::Eucalyptus, Kind::Redwood, Kind::Fir, Kind::Cedar, Kind::Pine, Kind::Cypress, Kind::Palm, Kind::Cactus, Kind::Agave];

    pub fn form(self) -> Form {
        let round = |height, spread, base, finish| Form { height, spread, base, lean: 0.05, finish, outline: ROUND, plain: &[], aside: 0.13, trunk: 0.05, leaves: Leaves::Lumps };
        let cone = |height, spread, base, finish, layers| Form { height, spread, base, lean: 0.025, finish, outline: CONE, plain: &[], aside: 0.0, trunk: 0.09, leaves: Leaves::Layers(layers) };
        match self {
            Kind::Broadleaf => round(10.0, 0.37, 0.28, material::LEAVES),
            Kind::LiveOak => Form { outline: &[[0.0, 0.0], [0.35, 1.0], [0.76, 0.90], [1.0, 0.0]], lean: 0.08, ..round(11.0, 0.55, 0.16, material::LIVE_OAK) },
            Kind::Oak => Form { outline: &[[0.0, 0.0], [0.40, 1.0], [0.78, 0.84], [1.0, 0.0]], lean: 0.08, ..round(13.0, 0.46, 0.28, material::PALE_OAK) },
            Kind::Eucalyptus => Form { aside: 0.30, ..round(24.0, 0.22, 0.42, material::EUCALYPTUS) },
            // A spire that is a little convex.
            Kind::Redwood => Form { trunk: 0.14, outline: &[[0.0, 0.42], [0.10, 1.0], [0.55, 0.66], [1.0, 0.0]], plain: &[[0.0, 0.9], [0.10, 1.13], [1.0, 0.0]], ..cone(27.0, 0.15, 0.20, material::REDWOOD, 9) },
            Kind::Fir => cone(24.0, 0.18, 0.12, material::FIR, 8),
            Kind::Cedar => cone(18.0, 0.27, 0.05, material::CEDAR, 7),
            Kind::Pine => Form { outline: &[[0.0, 0.0], [0.30, 0.92], [0.62, 1.0], [1.0, 0.0]], aside: 0.22, lean: 0.10, trunk: 0.06, ..round(20.0, 0.24, 0.40, material::PINE) },
            Kind::Cypress => Form { outline: &[[0.0, 0.0], [0.45, 0.80], [0.80, 1.0], [1.0, 0.0]], aside: 0.20, lean: 0.10, ..round(16.0, 0.40, 0.18, material::CYPRESS) },
            Kind::Palm => Form { outline: &[[0.0, 0.0], [0.38, 1.0], [0.76, 0.60], [1.0, 0.0]], trunk: 0.10, leaves: Leaves::Fronds, ..round(15.0, 0.22, 0.77, material::LIVE_OAK) },
            Kind::Cactus => Form { outline: &[[0.0, 0.0], [0.10, 1.0], [0.76, 0.95], [1.0, 0.0]], trunk: 0.0, lean: 0.0, leaves: Leaves::Fronds, ..round(3.0, 0.4, 0.0, material::EUCALYPTUS) },
            Kind::Agave => Form { outline: &[[0.0, 0.0], [0.60, 1.0], [0.76, 0.60], [1.0, 0.0]], trunk: 0.0, lean: 0.0, leaves: Leaves::Fronds, ..round(1.5, 0.6, 0.0, material::EUCALYPTUS) },
        }
    }

    /// The radius of the crown of a tree with no measured one: more or less
    /// than the kind's by a fifth, as `seed` says. A redwood or a fir that
    /// grows old grows up more than out.
    pub fn radius(self, height: f64, seed: u32) -> f64 {
        let form = self.form();
        let old = if matches!(form.leaves, Leaves::Layers(_)) { (form.height / height).sqrt().min(1.0) } else { 1.0 };
        height * form.spread * old * (0.82 + 0.36 * f64::from(seed >> 16 & 255) / 255.0)
    }
}

/// A shape of a kind: the crown, then the trunk if it has one.
pub struct Shape {
    pub mesh: Mesh,
    /// The most that the outline is from the finest's, of the radius.
    pub error: f32,
}

/// The shapes of a kind on a tree 1 m high whose crown is 1 m in radius, the
/// finest first.
pub fn shapes(kind: Kind) -> Vec<Shape> {
    let form = kind.form();
    let finest: Vec<[f32; 3]> = rings(&form, form.outline, form.aside);
    let star = match kind {
        Kind::Palm => Some((9, 0.5)),
        Kind::Cactus => Some((6, 0.4)),
        Kind::Agave => Some((9, 0.3)),
        _ => None,
    };
    let conical = matches!(form.leaves, Leaves::Layers(_));
    let sides = if conical { 7 } else { 8 };
    let mut fine = Mesh { origin: DVec3::ZERO, tolerance: 0.0, lines: Vec::new(), vertices: Vec::new(), indices: Vec::new() };
    match star {
        Some((points, inner)) => crown(&mut fine, &form, &finest, 2 * points, inner, 1.0, false),
        None => crown(&mut fine, &form, &finest, sides, 1.0, 1.0, conical),
    }
    if form.trunk > 0.0 {
        trunk(&mut fine, &form);
    }
    // The mean width of a polygon round a circle is its perimeter over pi. A
    // coarser crown is as wide in the mean as the finest.
    let width = |sides: u32| sides as f32 * (std::f32::consts::PI / sides as f32).sin();
    let coarse = |sides: u32, rings: &[[f32; 3]]| {
        let mut mesh = Mesh { vertices: Vec::new(), indices: Vec::new(), lines: Vec::new(), ..fine.clone() };
        crown(&mut mesh, &form, rings, sides, 1.0, width(if star.is_some() { 12 } else { fine_sides(conical) }) / width(sides), conical);
        mesh
    };
    let plain = if conical {
        rings(&form, if form.plain.is_empty() { &[[0.0, 0.75], [0.08, 0.98], [1.0, 0.0]] } else { form.plain }, 0.0)
    } else {
        // Two cones base to base, of the profile's area and middle.
        let (area, moment) = finest.windows(2).fold((0.0, 0.0), |(area, moment), pair| {
            let ([z0, r0, _], [z1, r1, _]) = (pair[0], pair[1]);
            (area + (z1 - z0) * (r0 + r1) / 2.0, moment + (z1 - z0) * (z0 * (2.0 * r0 + r1) + z1 * (r0 + 2.0 * r1)) / 6.0)
        });
        let high = 1.0 - form.base;
        let middle = (3.0 * moment / area - form.base - 1.0).clamp(form.base + 0.05 * high, 1.0 - 0.05 * high);
        vec![[form.base, 0.0, 0.0], [middle, 2.0 * area / high, form.aside / 2.0], [1.0, 0.0, 0.0]]
    };
    let mut out = vec![Shape { mesh: fine.clone(), error: 0.0 }];
    // A conifer a few pixels wide is one cone, of the same area.
    let cone = conical.then(|| {
        let area: f32 = plain.windows(2).map(|pair| (pair[1][0] - pair[0][0]) * (pair[0][1] + pair[1][1]) / 2.0).sum();
        vec![[form.base, 2.0 * area / (1.0 - form.base), 0.0], [1.0, 0.0, 0.0]]
    });
    for mesh in [coarse(5, &finest), coarse(4, &plain)].into_iter().chain(cone.map(|cone| coarse(4, &cone))) {
        let error = apart(&mesh, &fine, form.base);
        out.push(Shape { mesh, error });
    }
    out
}

fn fine_sides(conical: bool) -> u32 {
    if conical { 7 } else { 8 }
}

/// Height, radius and offset of each ring of a crown, up the whole tree.
fn rings(form: &Form, outline: &[[f32; 2]], aside: f32) -> Vec<[f32; 3]> {
    let last = outline.len() - 1;
    outline.iter().enumerate().map(|(n, &[z, r])| [form.base + (1.0 - form.base) * z, r, if n > 0 && n + 1 == last { aside } else { 0.0 }]).collect()
}

/// The rings as triangles round the trunk. The leaves face as those of a
/// round crown: `out` from the middle and up. `inner` is the reach of every
/// second corner, and `wider` what all radii are multiplied by.
fn crown(mesh: &mut Mesh, form: &Form, rings: &[[f32; 3]], sides: u32, inner: f32, wider: f32, conical: bool) {
    let first = mesh.vertices.len() as u32;
    let (foot, top) = (rings[0][0], rings[rings.len() - 1][0]);
    let widest = rings.iter().max_by(|a, b| a[1].total_cmp(&b[1])).map_or(foot, |ring| ring[0]);
    for (n, &[z, r, aside]) in rings.iter().enumerate() {
        let point = r == 0.0;
        // The ring beside a point says how thick the crown is there.
        let r = if point { rings[if n == 0 { 1 } else { n - 1 }][1] } else { r } * wider;
        let (out, up) = if conical {
            // The cone is steeper than its branches, whose leaves face up more
            // than out. The scale of the tree takes `spread` from it.
            if point { (0.3, UPWARD / form.spread as f32) } else { (1.0, UPWARD / form.spread as f32) }
        } else {
            let high = (if z >= widest { top - widest } else { widest - foot }).max(1e-3);
            let t = ((z - widest) / high).clamp(-1.0, 1.0);
            ((1.0 - t * t).sqrt(), t / high)
        };
        // Lower leaves have less sky. The least is an ESTIMATE.
        let light = 0.5 + 0.5 * ((z - foot) / (top - foot)).clamp(0.0, 1.0);
        for k in 0..sides {
            let (y, x) = (std::f32::consts::TAU * k as f32 / sides as f32).sin_cos();
            let (reach, shade) = if k % 2 == 1 && inner < 1.0 { (inner, 0.5) } else { (1.0, 1.0) };
            let uv = if point { [0.0; 2] } else { [x * reach, y * reach] };
            mesh.vertices.push(Vertex {
                position: Vec3::new(aside + r * uv[0], r * uv[1], z),
                uv,
                reach_right: Vec3::X * r,
                reach_up: Vec3::Y * r,
                reach: 0.5,
                normal: Vec3::new(x * out, y * out, up).normalize_or_zero(),
                light: light * shade,
                material: form.finish,
                texture: [0.0; 2],
            });
        }
    }
    for (n, pair) in rings.windows(2).enumerate() {
        let (here, next) = (first + n as u32 * sides, first + (n as u32 + 1) * sides);
        for a in 0..sides {
            let b = (a + 1) % sides;
            if pair[0][1] > 0.0 {
                mesh.indices.extend([here + a, here + b, next + b]);
            }
            if pair[1][1] > 0.0 {
                mesh.indices.extend([here + a, next + b, next + a]);
            }
        }
    }
}

fn trunk(mesh: &mut Mesh, form: &Form) {
    let first = mesh.vertices.len() as u32;
    for (z, r) in [(-0.02, form.trunk), (form.base + 0.12, 0.7 * form.trunk)] {
        for k in 0..4 {
            let (y, x) = (std::f32::consts::FRAC_PI_2 * k as f32).sin_cos();
            mesh.vertices.push(Vertex { position: Vec3::new(r * x, r * y, z), uv: [x, y], reach_right: Vec3::X * r, reach_up: Vec3::Y * r, reach: 0.05, normal: Vec3::new(x, y, 0.0), light: 0.6, material: material::BALLAST, texture: [0.0; 2] });
        }
    }
    for a in 0..4 {
        let b = (a + 1) % 4;
        mesh.indices.extend([first + a, first + b, first + 4 + b, first + a, first + 4 + b, first + 4 + a]);
    }
}

/// How far a crown reaches at a height towards a heading, m: the farthest of
/// its triangles' edges there.
fn reach(mesh: &Mesh, z: f32, heading: f32) -> f32 {
    let (y, x) = heading.sin_cos();
    let at = |p: Vec3| p.x * x + p.y * y;
    mesh.indices
        .chunks_exact(3)
        .filter(|t| mesh.vertices[t[0] as usize].material != material::BALLAST)
        .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
        .filter_map(|(a, b)| {
            let (a, b) = (mesh.vertices[a as usize].position, mesh.vertices[b as usize].position);
            let (low, high) = if a.z <= b.z { (a, b) } else { (b, a) };
            (low.z <= z && z <= high.z).then(|| at(low.lerp(high, (z - low.z) / (high.z - low.z).max(1e-6))).max(if low.z == high.z { at(low).max(at(high)) } else { f32::MIN }))
        })
        .fold(0.0, f32::max)
}

/// The most that the outlines of two crowns are apart, of the radius.
fn apart(one: &Mesh, other: &Mesh, base: f32) -> f32 {
    (0..=12)
        .flat_map(|i| (0..8).map(move |h| (base + (1.0 - base) * (0.01 + 0.98 * i as f32 / 12.0), h as f32 * std::f32::consts::TAU / 8.0)))
        .map(|(z, heading)| (reach(one, z, heading) - reach(other, z, heading)).abs())
        .fold(0.0, f32::max)
}

/// The lattice of a tile's woods.
#[derive(Clone, Copy, Debug)]
pub struct Lattice {
    tile: [i32; 2],
    columns: u32,
}

impl Lattice {
    pub fn of(tile: [i32; 2]) -> Lattice {
        let lat = (f64::from(tile[0]) + 0.5) / TILES;
        Lattice { tile, columns: (f64::from(ROWS) * lat.to_radians().cos()).round().max(1.0) as u32 }
    }

    pub fn cells(&self) -> u32 {
        ROWS * self.columns
    }

    /// Where the tree of a cell stands, degrees, and its seed.
    pub fn site(&self, cell: u32) -> (f64, f64, u32) {
        let (row, column) = (cell / self.columns, cell % self.columns);
        let seed = noise::xxh32(noise::VEGETATION.key().0, &[self.tile[0] as u32, self.tile[1] as u32, cell]);
        // Not to the edge of its cell, or two could stand at one place.
        let within = |bits: u32| 0.08 + 0.84 * f64::from(bits & 0xffff) / 65535.0;
        let lat = (f64::from(self.tile[0]) + (f64::from(row) + within(seed)) / f64::from(ROWS)) / TILES;
        let lon = (f64::from(self.tile[1]) + (f64::from(column) + within(seed >> 16)) / f64::from(self.columns)) / TILES;
        (lat, lon, noise::xxh32(noise::VEGETATION.key().0, &[seed]))
    }
}

/// The tile that a place is in.
pub fn tile(lat: f64, lon: f64) -> [i32; 2] {
    [lat, lon].map(|degrees| (degrees * TILES).floor() as i32)
}

/// The frame that a tile's trees are placed in.
pub fn plan(tile: [i32; 2]) -> Plan {
    Plan::at(Geodetic::from_degrees((f64::from(tile[0]) + 0.5) / TILES, (f64::from(tile[1]) + 0.5) / TILES, 0.0))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// The cell of the lattice.
    Cell(u32),
    /// Degrees, and the radius of the crown, m.
    Own { lat: f64, lon: f64, radius: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tree {
    pub place: Place,
    pub kind: Kind,
    /// m.
    pub height: f64,
    /// The root above the ellipsoid, m.
    pub ground: f64,
}

/// The trees of a tile.
#[derive(Clone, Debug, PartialEq)]
pub struct Trees {
    pub tile: [i32; 2],
    pub halved: u8,
    pub closed: bool,
    pub trees: Vec<Tree>,
}

/// So many trees of one kind, one after another among the placements.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    pub kind: Kind,
    pub count: u32,
}

/// Trees as they are drawn and struck.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Planted {
    pub origin: DVec3,
    pub placements: Vec<Placement>,
    pub stands: Vec<Stand>,
    pub closed: bool,
}

/// How many trees next to each other the renderer draws or thins together
/// (`render::thin::RUN`).
pub const RUN: usize = 32;

/// How far a place is into a tile, north or east, in 65,536ths of it.
fn within(degrees: f64, tile: i32) -> u16 {
    ((degrees * TILES - f64::from(tile)) * 65536.0).floor().clamp(0.0, 65535.0) as u16
}

fn planes<const N: usize>(values: &[[u8; N]], out: &mut Vec<u8>) {
    (0..N).for_each(|n| out.extend(values.iter().map(|v| v[n])));
}

impl Trees {
    /// The trees in the order in which they are drawn: by kind, and those of
    /// a kind along a Hilbert curve, so that each `RUN` of them stand close
    /// together.
    fn order(&self) -> Vec<usize> {
        let lattice = Lattice::of(self.tile);
        let along = |place: Place| {
            let (lat, lon) = match place {
                Place::Cell(cell) => (lattice.site(cell).0, lattice.site(cell).1),
                Place::Own { lat, lon, .. } => (lat, lon),
            };
            hilbert(within(lon, self.tile[1]).into(), within(lat, self.tile[0]).into())
        };
        let mut order: Vec<usize> = (0..self.trees.len()).collect();
        order.sort_by_cached_key(|&n| (self.trees[n].kind, along(self.trees[n].place), n));
        order
    }

    /// The level with one tree in 2^`halved`: each second, fourth or
    /// sixteenth of a kind in the order in which they are drawn. Those are the
    /// last ones that the renderer leaves of each run (`render/src/thin.rs`).
    pub fn thinned(&self, halved: u8) -> Trees {
        let order = self.order();
        let mut left: Vec<usize> =
            order.chunk_by(|&a, &b| self.trees[a].kind == self.trees[b].kind).flat_map(|stand| stand.iter().copied().step_by(1 << halved)).collect();
        left.sort_unstable();
        Trees { halved, trees: left.into_iter().map(|n| self.trees[n]).collect(), ..*self }
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let lattice = Lattice::of(self.tile);
        let mut bits = vec![0u8; lattice.cells().div_ceil(8) as usize];
        let mut trees = self.trees.clone();
        trees.sort_by_key(|t| match t.place {
            Place::Cell(cell) => (0, u64::from(cell)),
            Place::Own { lat, lon, .. } => (1, hilbert(within(lon, self.tile[1]).into(), within(lat, self.tile[0]).into())),
        });
        let mut own = Vec::new();
        for tree in &trees {
            match tree.place {
                Place::Cell(cell) if cell < lattice.cells() && bits[cell as usize / 8] >> (cell % 8) & 1 == 0 => bits[cell as usize / 8] |= 1 << (cell % 8),
                Place::Cell(cell) => return Err(format!("two trees or none in cell {cell} of {:?}", self.tile)),
                Place::Own { lat, lon, radius } => {
                    own.push([within(lon, self.tile[1]).to_le_bytes(), within(lat, self.tile[0]).to_le_bytes(), ((radius * 16.0).round().clamp(1.0, 65535.0) as u16).to_le_bytes()]);
                }
            }
        }
        let low = trees.iter().map(|t| t.ground).fold(f64::INFINITY, f64::min) as f32;
        let mut body = Vec::new();
        self.tile.iter().for_each(|n| body.extend(n.to_le_bytes()));
        body.extend(low.to_le_bytes());
        body.extend([self.halved, u8::from(self.closed)]);
        body.extend(bits);
        body.extend((own.len() as u32).to_le_bytes());
        for n in 0..3 {
            planes(&own.iter().map(|o| o[n]).collect::<Vec<_>>(), &mut body);
        }
        body.extend(trees.iter().map(|t| t.kind as u8));
        planes(&trees.iter().map(|t| ((t.height * 8.0).round().clamp(1.0, 65535.0) as u16).to_le_bytes()).collect::<Vec<_>>(), &mut body);
        let mut before = 0i32;
        let steps: Vec<[u8; 2]> = trees
            .iter()
            .map(|t| {
                let up = ((t.ground - f64::from(low)) * 16.0).round().clamp(0.0, 65535.0) as i32;
                ((up - std::mem::replace(&mut before, up)) as i16).to_le_bytes()
            })
            .collect();
        planes(&steps, &mut body);
        let mut out = MAGIC.to_vec();
        out.extend(u32::try_from(body.len()).map_err(|_| "a tile of trees is too large")?.to_le_bytes());
        out.extend(miniz_oxide::deflate::compress_to_vec(&body, 9));
        Ok(out)
    }

    /// The trees of a file.
    pub fn decode(bytes: &[u8]) -> Result<Trees, String> {
        if !bytes.starts_with(&MAGIC) {
            return Err("not a tile of trees".into());
        }
        Trees::from_body(&crate::mesh::inflated(bytes)?)
    }

    fn from_body(body: &[u8]) -> Result<Trees, String> {
        let rest = std::cell::Cell::new(body);
        let take = |count: usize| {
            let (bytes, after) = rest.get().split_at_checked(count).ok_or("a tile of trees ends early")?;
            rest.set(after);
            Ok::<&[u8], String>(bytes)
        };
        let word = |bytes: &[u8]| <[u8; 4]>::try_from(bytes).expect("four bytes");
        let tile = [i32::from_le_bytes(word(take(4)?)), i32::from_le_bytes(word(take(4)?))];
        if tile[0].unsigned_abs() > 90 * TILES as u32 || tile[1].unsigned_abs() > 180 * TILES as u32 {
            return Err(format!("no tile {tile:?}"));
        }
        let low = f32::from_le_bytes(word(take(4)?));
        let flags = take(2)?;
        let (halved, closed) = (flags[0], flags[1] == 1);
        if halved > 5 || !low.is_finite() {
            return Err("a tile of trees with a wrong head".into());
        }
        let lattice = Lattice::of(tile);
        let bits = take(lattice.cells().div_ceil(8) as usize)?;
        let cells: Vec<u32> = (0..lattice.cells()).filter(|&n| bits[n as usize / 8] >> (n % 8) & 1 == 1).collect();
        let own = u32::from_le_bytes(word(take(4)?)) as usize;
        if own > body.len() {
            return Err("more trees than the file holds".into());
        }
        let count = cells.len() + own;
        let short = |count: usize| {
            let bytes = take(2 * count)?;
            Ok::<Vec<[u8; 2]>, String>((0..count).map(|n| [bytes[n], bytes[count + n]]).collect())
        };
        let (east, north, radius) = (short(own)?, short(own)?, short(own)?);
        let kinds = take(count)?.to_vec();
        let (heights, steps) = (short(count)?, short(count)?);
        let mut up = 0i32;
        let trees = (0..count)
            .map(|n| {
                up += i32::from(i16::from_le_bytes(steps[n]));
                let place = match n.checked_sub(cells.len()) {
                    None => Place::Cell(cells[n]),
                    Some(n) => {
                        let within = |v: [u8; 2], tile: i32| (f64::from(tile) + (f64::from(u16::from_le_bytes(v)) + 0.5) / 65536.0) / TILES;
                        Place::Own { lat: within(north[n], tile[0]), lon: within(east[n], tile[1]), radius: f64::from(u16::from_le_bytes(radius[n]).max(1)) / 16.0 }
                    }
                };
                Ok(Tree { place, kind: *Kind::ALL.get(usize::from(kinds[n])).ok_or("no such kind of tree")?, height: f64::from(u16::from_le_bytes(heights[n]).max(1)) / 8.0, ground: f64::from(low) + f64::from(up) / 16.0 })
            })
            .collect::<Result<Vec<_>, String>>()?;
        if !rest.get().is_empty() || trees.is_empty() {
            return Err("a tile of trees with a wrong length".into());
        }
        Ok(Trees { tile, halved, closed, trees })
    }

    /// Each tree where it stands, about the tile's origin.
    fn placed(&self) -> Vec<Placement> {
        let plan = plan(self.tile);
        let basis = Quat::from_mat3(&glam::Mat3::from_cols(plan.east().as_vec3(), plan.north().as_vec3(), plan.up().as_vec3()));
        let lattice = Lattice::of(self.tile);
        self.trees
            .iter()
            .map(|tree| {
                let (lat, lon, seed, radius) = match tree.place {
                    Place::Cell(cell) => {
                        let (lat, lon, seed) = lattice.site(cell);
                        (lat, lon, seed, tree.kind.radius(tree.height, seed))
                    }
                    Place::Own { lat, lon, radius } => {
                        let place = u32::from(within(lat, self.tile[0])) << 16 | u32::from(within(lon, self.tile[1]));
                        (lat, lon, noise::xxh32(noise::VEGETATION.key().0, &[self.tile[0] as u32, self.tile[1] as u32, place]), radius)
                    }
                };
                let root = geodesy::to_ecef(Geodetic::from_degrees(lat, lon, tree.ground)) - plan.origin();
                let share = |shift: u32| (seed >> shift & 255) as f32 / 255.0;
                let form = tree.kind.form();
                // Two crowns of one tree are not round alike.
                let narrow = if matches!(form.leaves, Leaves::Layers(_)) { 0.90 + 0.10 * share(8) } else { 0.76 + 0.24 * share(8) };
                let turn = Quat::from_rotation_z(share(0) * std::f32::consts::TAU);
                let lean = Quat::from_rotation_x(form.lean * share(24) * share(24));
                let rotation = (basis * Quat::from_rotation_z(share(16) * std::f32::consts::TAU) * lean * turn).normalize();
                Placement { translation: root.as_vec3(), rotation, scale: Vec3::new(radius as f32, radius as f32 * narrow, tree.height as f32) }
            })
            .collect()
    }

    /// The trees as they are drawn: kind by kind, and those of a kind so
    /// that each `RUN` of them stand close together.
    pub fn planted(&self) -> Planted {
        let order = self.order();
        let placed = self.placed();
        Planted {
            origin: plan(self.tile).origin(),
            stands: order.chunk_by(|&a, &b| self.trees[a].kind == self.trees[b].kind).map(|stand| Stand { kind: self.trees[stand[0]].kind, count: stand.len() as u32 }).collect(),
            placements: order.iter().map(|&n| placed[n]).collect(),
            closed: self.closed,
        }
    }
}

/// The distance of cell (x, y) along a Hilbert curve over 2^16 by 2^16
/// cells (Hilbert, "Ueber die stetige Abbildung einer Line auf ein
/// Flaechenstueck", Mathematische Annalen 38, 1891), quadrant by
/// quadrant from the largest.
fn hilbert(mut x: u64, mut y: u64) -> u64 {
    let n = 1u64 << 16;
    let mut d = 0;
    let mut s = n / 2;
    while s > 0 {
        let (rx, ry) = (u64::from(x & s > 0), u64::from(y & s > 0));
        d += s * s * ((3 * rx) ^ ry);
        // Turn the quadrant so that the curve in it starts and ends where
        // its neighbours' do.
        if ry == 0 {
            if rx == 1 {
                (x, y) = (n - 1 - x, n - 1 - y);
            }
            std::mem::swap(&mut x, &mut y);
        }
        s /= 2;
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wood on every cell, and some trees with places of their own.
    fn wood() -> Trees {
        let tile = tile(37.17, -122.22);
        let kinds = [Kind::Redwood, Kind::Redwood, Kind::Fir, Kind::LiveOak];
        let mut trees: Vec<Tree> = (0..Lattice::of(tile).cells())
            .map(|cell| Tree { place: Place::Cell(cell), kind: kinds[cell as usize % 4], height: 20.0 + f64::from(cell % 30), ground: 100.0 + f64::from(cell % 700) / 7.0 })
            .collect();
        trees.extend((0..100).map(|n| Tree { place: Place::Own { lat: (f64::from(tile[0]) + f64::from(n) / 101.0) / TILES, lon: (f64::from(tile[1]) + f64::from(n * 37 % 101) / 101.0) / TILES, radius: 3.0 }, kind: Kind::Palm, height: 9.0, ground: 90.0 }));
        Trees { tile, halved: 0, closed: true, trees }
    }

    #[test]
    fn a_tile_survives_its_file() {
        let wood = wood();
        let bytes = wood.encode().unwrap();
        println!("{} trees in {} bytes", wood.trees.len(), bytes.len());
        assert!(bytes.len() < 4 * wood.trees.len());
        let read = Trees::decode(&bytes).unwrap();
        assert_eq!((read.tile, read.halved, read.closed, read.trees.len()), (wood.tile, 0, true, wood.trees.len()));
        for (a, b) in wood.planted().placements.iter().zip(read.planted().placements) {
            assert!(a.translation.distance(b.translation) < 0.1 && (a.scale - b.scale).abs().max_element() < 0.1, "{a:?} {b:?}");
        }
        // What was read is written as it was.
        assert_eq!(Trees::decode(&read.encode().unwrap()).unwrap(), read);
        assert!(Trees::decode(&bytes[..bytes.len() - 9]).is_err());
    }

    /// A coarser level has each fourth tree of each kind, in the same order.
    #[test]
    fn a_coarser_level_is_each_fourth_tree() {
        let whole = Trees::decode(&wood().encode().unwrap()).unwrap();
        let far = Trees::decode(&whole.thinned(2).encode().unwrap()).unwrap().planted();
        let whole = whole.planted();
        let (mut at, mut kept) = (0, Vec::<&Placement>::new());
        for stand in &whole.stands {
            kept.extend(whole.placements[at..at + stand.count as usize].iter().step_by(4));
            at += stand.count as usize;
        }
        assert_eq!(kept.len(), far.placements.len());
        assert!(kept.iter().zip(&far.placements).all(|(a, b)| a.scale == b.scale && a.translation.distance(b.translation) < 0.05));
    }

    /// The trees of a run stand close together.
    #[test]
    fn a_run_is_close_together() {
        let planted = wood().planted();
        let mut at = 0;
        for stand in &planted.stands {
            for run in planted.placements[at..at + stand.count as usize].chunks_exact(RUN) {
                let middle = run.iter().map(|p| p.translation).sum::<Vec3>() / RUN as f32;
                let across = run.iter().map(|p| p.translation.distance(middle)).fold(0.0, f32::max);
                assert!(stand.kind == Kind::Palm || across < 260.0, "{:?}: {across} m", stand.kind);
            }
            at += stand.count as usize;
        }
    }

    /// How much of the picture a crown covers from the side, the mean over
    /// the headings: half of what its triangles cover, front and back.
    fn covers(mesh: &Mesh) -> f32 {
        (0..90)
            .map(|h| {
                let (y, x) = (std::f32::consts::TAU * h as f32 / 90.0).sin_cos();
                let crown = mesh.indices.chunks(3).filter(|t| mesh.vertices[t[0] as usize].material != material::BALLAST);
                crown.map(|t| {
                    let [a, b, c] = [0, 1, 2].map(|n| mesh.vertices[t[n] as usize].position);
                    (b - a).cross(c - a).dot(Vec3::new(x, y, 0.0)).abs() / 4.0
                }).sum::<f32>()
            })
            .sum::<f32>()
            / 90.0
    }

    /// Each coarser crown covers as much of the picture as the finest and
    /// has fewer triangles, and the top of each faces the sky.
    #[test]
    fn coarser_crowns_cover_as_much() {
        let mut bad = Vec::new();
        for kind in Kind::ALL {
            let shapes = shapes(kind);
            let form = kind.form();
            let line: Vec<_> = shapes.iter().map(|s| (s.mesh.indices.len() / 3, covers(&s.mesh) / covers(&shapes[0].mesh), s.error)).collect();
            println!("{kind:?}: {line:.3?}");
            if form.leaves != Leaves::Fronds && line.iter().any(|(_, share, _)| !(0.95..1.05).contains(share)) || !line.is_sorted_by(|a, b| a.0 > b.0 && a.2 < b.2) {
                bad.push(kind);
            }
            let scale = Vec3::new(form.spread as f32, form.spread as f32, 1.0);
            // A cone's top faces out as its sides do.
            for vertex in shapes.iter().filter(|_| !matches!(form.leaves, Leaves::Layers(_))).flat_map(|s| &s.mesh.vertices).filter(|v| v.position.z == 1.0) {
                assert!((vertex.normal / scale).normalize().z > 0.85, "{kind:?}");
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }
}
