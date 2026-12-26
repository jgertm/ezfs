//! What an aircraft can strike, from the files that the game draws: the
//! landmarks' finest levels with their trees, and the finest tiles of the
//! bridges and of the buildings.
//!
//! `World` says which files a flight and its camera need next (`ask`) and
//! holds what was made of them (`put`). It does not know how a file comes: a
//! page fetches it, a test reads it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use building::tile::Tile;
use glam::{DVec3, Vec3};
use landmark::bridges::{self, Node};
use landmark::index::{Copies, Entry, Index, placed};
use landmark::mesh::{PlacedLevel, Placement, material};
use landmark::trees::{Trees, shapes};
use sim::State;
use sim::solid::{HARD, LEAVES, Place, Shape, Solid};
use terrain::TileId;

/// How far ahead a flight's solids are asked for, s, and how far beside its
/// path, m: choices. The path is straight, and what is ahead is asked for
/// again all the time. A file is here within two seconds, in which a turn of
/// 7 g leaves the path by 137 m.
pub const AHEAD: f64 = 5.0;
pub const BESIDE: f64 = 150.0;

/// The path of the next `AHEAD` seconds, ECEF, m.
#[derive(Clone, Copy, Debug)]
pub struct Course {
    from: DVec3,
    to: DVec3,
}

impl Course {
    pub fn of(state: &State) -> Course {
        Course { from: state.pos, to: state.pos + state.vel * AHEAD }
    }

    /// That of something that stands still.
    pub fn at(place: DVec3) -> Course {
        Course { from: place, to: place }
    }

    /// A line that is looked along.
    pub fn between(from: DVec3, to: DVec3) -> Course {
        Course { from, to }
    }

    /// Whether the path comes within `beside` of a box, given by its middle
    /// and three half axes, each measured along the axes of the box.
    fn meets(&self, centre: DVec3, half: &[[f64; 3]; 3], beside: f64) -> bool {
        let (from, way) = (self.from - centre, self.to - self.from);
        let mut span = (0.0f64, 1.0f64);
        half.iter().all(|&axis| {
            let axis = DVec3::from_array(axis);
            let length = axis.length();
            let reach = length + beside;
            if length == 0.0 {
                return true;
            }
            let (at, rate) = (from.dot(axis / length), way.dot(axis / length));
            if rate.abs() < 1e-9 {
                return at.abs() <= reach;
            }
            let (a, b) = ((-reach - at) / rate, (reach - at) / rate);
            span = (span.0.max(a.min(b)), span.1.min(a.max(b)));
            span.0 <= span.1
        })
    }

    /// The same for a sphere.
    fn meets_sphere(&self, centre: DVec3, radius: f64, beside: f64) -> bool {
        let way = self.to - self.from;
        let t = ((centre - self.from).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
        (self.from + way * t).distance(centre) <= radius + beside
    }
}

/// A file that has solids, or says where they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// The landmark's number in the index.
    Landmark(u32),
    Bridges(TileId),
    Buildings(TileId),
}

/// A file to fetch.
#[derive(Clone, Debug)]
pub struct File {
    pub source: Source,
    /// Where it is served, from the site's root, and its digest.
    pub path: String,
    pub digest: String,
    pub bytes: u64,
    kind: Kind,
}

#[derive(Clone, Debug)]
enum Kind {
    Landmark(Standing, Option<Copies>),
    Bridges,
    /// The tile over it, whose buildings it can repeat.
    Buildings(Option<Arc<Tile>>),
}

/// What of a landmark can be struck.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Standing {
    All,
    Trees,
    /// The towers alone: the rotors turn (`Entry::is_wind_farm`).
    Turbines,
}

/// The finish of a wind turbine's tower (`landmark/turbines`).
const TOWER: u8 = material::AVIATION_WHITE;

fn leaves(material: u8) -> bool {
    material == material::FOLIAGE || material::leaves(material)
}

/// What a file holds: by default nothing.
#[derive(Default)]
pub struct Read {
    solids: Vec<Arc<Solid>>,
    under: Under,
}

#[derive(Default)]
enum Under {
    #[default]
    Nothing,
    Bridges(Vec<Node>),
    Buildings(Arc<Tile>),
}

impl File {
    pub fn read(self, bytes: &[u8]) -> Result<Read, String> {
        match (self.kind, self.source) {
            (Kind::Landmark(Standing::Trees, _), _) => Ok(Read { solids: tree_solids(&Trees::decode(bytes)?), under: Under::Nothing }),
            (Kind::Landmark(standing, copies), _) => Ok(Read { solids: landmark_solids(&placed(bytes, copies.as_ref())?, standing), under: Under::Nothing }),
            (Kind::Bridges, _) => {
                let tile = bridges::Tile::decode(bytes)?;
                let solids = if tile.children.is_empty() { landmark_solids(&PlacedLevel { model: tile.model, faces: Default::default(), placements: Vec::new() }, Standing::All) } else { Vec::new() };
                Ok(Read { solids, under: Under::Bridges(tile.children) })
            }
            (Kind::Buildings(parent), Source::Buildings(id)) => Ok(Read::buildings(Arc::new(Tile::decode(bytes, id, parent.as_deref())?))),
            _ => unreachable!("only a tile of buildings has buildings"),
        }
    }
}

impl Read {
    /// A tile of buildings that is there already.
    pub fn buildings(tile: Arc<Tile>) -> Read {
        let solids = if tile.children.is_empty() { building_solids(&tile) } else { Vec::new() };
        Read { solids, under: Under::Buildings(tile) }
    }
}

/// How far a landmark's solid may be from its finest level, m: a choice.
const SOLID: f64 = 0.05;

/// The solids of a landmark's level, from its file.
pub fn landmark(bytes: &[u8]) -> Result<Vec<Arc<Solid>>, String> {
    Ok(landmark_solids(&PlacedLevel::decode(bytes)?, Standing::All))
}

fn landmark_solids(level: &PlacedLevel, standing: Standing) -> Vec<Arc<Solid>> {
    let mesh = level.mesh();
    let corners: Vec<Vec3> = mesh.vertices.iter().map(|v| v.position).collect();
    let places = places(&level.placements);
    let of = |crush: f64, take: &dyn Fn(u8) -> bool| {
        let indices: Vec<u32> = mesh.indices.chunks_exact(3).filter(|t| take(mesh.vertices[t[0] as usize].material)).flatten().copied().collect();
        Solid::new(mesh.origin, Shape::new(corners.clone(), &indices), places.clone(), crush).map(Arc::new)
    };
    match standing {
        Standing::Turbines => of(HARD, &|m| m == TOWER).into_iter().collect(),
        Standing::All | Standing::Trees => of(HARD, &|m| !leaves(m)).into_iter().chain(of(LEAVES, &leaves)).collect(),
    }
}

/// One solid for the trees of each kind.
fn tree_solids(trees: &Trees) -> Vec<Arc<Solid>> {
    let planted = trees.planted();
    let mut first = 0;
    planted
        .stands
        .iter()
        .filter_map(|stand| {
            let held = &planted.placements[first..first + stand.count as usize];
            first += held.len();
            let mesh = shapes(stand.kind).swap_remove(0).mesh;
            let shape = Shape::new(mesh.vertices.iter().map(|v| v.position).collect(), &mesh.indices);
            Solid::new(planted.origin, shape, places(held), LEAVES).map(Arc::new)
        })
        .collect()
}

fn places(placements: &[Placement]) -> Vec<Place> {
    placements.iter().map(|p| Place { translation: p.translation, rotation: p.rotation, scale: p.scale }).collect()
}

fn building_solids(tile: &Tile) -> Vec<Arc<Solid>> {
    let (mut corners, mut indices) = (Vec::new(), Vec::new());
    for part in &tile.parts {
        let mesh = building::mesh::mesh(part, tile.origin);
        let first = corners.len() as u32;
        corners.extend(mesh.vertices.iter().map(|v| v.position));
        indices.extend(mesh.indices.iter().map(|n| n + first));
    }
    Solid::new(tile.origin, Shape::new(corners, &indices), Vec::new(), HARD).map(Arc::new).into_iter().collect()
}

/// The solids near a flight, and what is known of where others are.
#[derive(Clone)]
pub struct World {
    bridges: bridges::Root,
    buildings: building::tile::Root,
    /// What each tile of bridges read has under it, and each tile of
    /// buildings read.
    decks: HashMap<TileId, Vec<Node>>,
    tiles: HashMap<TileId, Arc<Tile>>,
    held: BTreeMap<Source, Vec<Arc<Solid>>>,
    /// Those held that the aircraft was not yet seen outside of (`enter`).
    fresh: BTreeSet<Source>,
    /// The files asked for that have not come. One that cannot be had stays.
    asked: HashSet<Source>,
    solids: Arc<[Arc<Solid>]>,
}

/// What a flight needs next, the nearest first.
#[derive(Debug, Default)]
pub struct Wanted {
    pub files: Vec<File>,
    /// Cells of the index whose pages are wanted.
    pub pages: Vec<u32>,
}

impl World {
    pub fn new(bridges: bridges::Root, buildings: building::tile::Root) -> World {
        World { bridges, buildings, decks: HashMap::new(), tiles: HashMap::new(), held: BTreeMap::new(), fresh: BTreeSet::new(), asked: HashSet::new(), solids: Arc::new([]) }
    }

    /// What is held and has the aircraft outside it, for
    /// `sim::Earth::solids`.
    pub fn solids(&self) -> Arc<[Arc<Solid>]> {
        self.solids.clone()
    }

    /// Whether a file asked for has not come.
    pub fn waits(&self) -> bool {
        !self.asked.is_empty()
    }

    /// How high the highest of all that is held is above the ellipsoid, m.
    pub fn top(&self) -> Option<f64> {
        self.held.values().flatten().map(|solid| solid.top()).reduce(f64::max)
    }

    /// The memory the solids hold, bytes.
    pub fn bytes(&self) -> usize {
        self.solids.iter().map(|s| s.bytes()).sum()
    }

    /// The files that lie by one of some paths and are not here, which are
    /// then on their way, and the pages of the index. What all of the paths
    /// have left goes.
    pub fn ask(&mut self, index: &Index, paths: &[Course]) -> Wanted {
        let mut wanted = Vec::new();
        let mut pages = Vec::new();
        let mut near = HashSet::new();
        for beside in [BESIDE, 2.0 * BESIDE] {
            self.walk(index, paths, beside, &mut |found| match found {
                Found::Page(cell) if beside == BESIDE => pages.push(cell),
                Found::Page(_) => {}
                Found::File(source, distance, file) => {
                    near.insert(source);
                    if beside == BESIDE && !self.held.contains_key(&source) && !self.asked.contains(&source) {
                        wanted.push((distance, file()));
                    }
                }
            });
        }
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.asked.extend(wanted.iter().map(|(_, f)| f.source));
        let before = self.held.len();
        self.held.retain(|source, _| near.contains(source));
        self.fresh.retain(|source| near.contains(source));
        self.decks.retain(|&id, _| near.contains(&Source::Bridges(id)));
        self.tiles.retain(|&id, _| near.contains(&Source::Buildings(id)));
        if self.held.len() != before {
            self.list();
        }
        Wanted { files: wanted.into_iter().map(|(_, f)| f).collect(), pages }
    }

    /// A file comes when the aircraft can be inside what it holds already,
    /// and a flight can start there. No wall was struck then: a file's
    /// solids count from when `within` is false for them all.
    pub fn enter(&mut self, within: impl Fn(&Arc<Solid>) -> bool) {
        let (held, before) = (&self.held, self.fresh.len());
        self.fresh.retain(|source| held[source].iter().any(&within));
        if self.fresh.len() != before {
            self.list();
        }
    }

    /// Another flight starts among what is held.
    pub fn start(&mut self) {
        self.fresh = self.held.keys().copied().collect();
        self.list();
    }

    /// Takes what a file holds. It counts once `enter` says so.
    pub fn put(&mut self, source: Source, read: Read) {
        self.asked.remove(&source);
        match (read.under, source) {
            (Under::Bridges(nodes), Source::Bridges(id)) => drop(self.decks.insert(id, nodes)),
            (Under::Buildings(tile), Source::Buildings(id)) => drop(self.tiles.insert(id, tile)),
            _ => {}
        }
        self.held.insert(source, read.solids);
        self.fresh.insert(source);
    }

    fn list(&mut self) {
        self.solids = self.held.iter().filter(|(source, _)| !self.fresh.contains(source)).flat_map(|(_, solids)| solids).cloned().collect();
    }

    /// Calls `found` with each file and page of the index within `beside`
    /// of a path, as far as the tiles read say.
    fn walk<'a>(&'a self, index: &'a Index, paths: &[Course], beside: f64, found: &mut dyn FnMut(Found<'a>)) {
        let meets = |centre: DVec3, half: &[[f64; 3]; 3]| paths.iter().any(|p| p.meets(centre, half, beside));
        let nearest = |distance: &dyn Fn(DVec3) -> f64| paths.iter().map(|p| distance(p.from)).fold(f64::INFINITY, f64::min);
        let mut cells: Vec<u32> = if index.cells.is_empty() { Vec::new() } else { vec![0] };
        while let Some(n) = cells.pop() {
            let cell = &index.cells[n as usize];
            if !paths.iter().any(|p| p.meets_sphere(DVec3::from_array(cell.centre), cell.radius, beside)) {
                continue;
            }
            if cell.page.is_some() {
                found(Found::Page(n));
            }
            cells.extend(&cell.cells);
            for &n in &cell.landmarks {
                let entry = &index.landmarks[n as usize];
                let Some(standing) = standing(entry).filter(|_| meets(entry.centre(), &entry.half)) else { continue };
                let source = Source::Landmark(n);
                found(Found::File(source, nearest(&|from| entry.distance(from)), Box::new(move || {
                    // Not finer than a collision needs.
                    let level = entry.levels.iter().rev().find(|level| level.tolerance <= SOLID).unwrap_or(&entry.levels[0]);
                    File { source, path: level.path.clone(), digest: level.digest.clone(), bytes: level.bytes, kind: Kind::Landmark(standing, entry.copies.clone()) }
                })));
            }
        }
        let mut nodes: Vec<&Node> = self.bridges.roots.iter().collect();
        while let Some(node) = nodes.pop() {
            if meets(node.centre(), &node.half) {
                let source = Source::Bridges(node.id());
                found(Found::File(source, nearest(&|from| node.distance(from)), Box::new(move || File { source, path: node.path(&self.bridges.dir), digest: node.digest.clone(), bytes: node.bytes, kind: Kind::Bridges })));
                nodes.extend(self.decks.get(&node.id()).into_iter().flatten());
            }
        }
        let mut nodes: Vec<(&Node, Option<&'a Arc<Tile>>)> = self.buildings.roots.iter().map(|n| (n, None)).collect();
        while let Some((node, parent)) = nodes.pop() {
            if meets(node.centre(), &node.half) {
                let source = Source::Buildings(node.id());
                found(Found::File(source, nearest(&|from| node.distance(from)), Box::new(move || File { source, path: self.buildings.path(node.id()), digest: node.digest.clone(), bytes: node.bytes, kind: Kind::Buildings(parent.cloned()) })));
                if let Some(tile) = self.tiles.get(&node.id()) {
                    nodes.extend(tile.children.iter().map(|n| (n, Some(tile))));
                }
            }
        }
    }
}

enum Found<'a> {
    /// A cell of the index whose page has not come.
    Page(u32),
    /// Its distance from the nearest path's start, m, and the file.
    File(Source, f64, Box<dyn Fn() -> File + 'a>),
}

/// None for what lies on the ground.
fn standing(entry: &Entry) -> Option<Standing> {
    match entry {
        e if e.is_ground_vegetation() => None,
        e if e.is_vegetation() => Some(Standing::Trees),
        e if e.is_wind_farm() => Some(Standing::Turbines),
        _ => Some(Standing::All),
    }
}
