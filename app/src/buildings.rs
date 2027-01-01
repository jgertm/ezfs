//! The ordinary buildings in the browser: the tree of tiles
//! (`building::tile`), which tiles of it to draw, and fetching them.
//!
//! The tree is walked as the bridges' is (`bridges`): a tile is drawn
//! where its tolerance is no more than `SHARP` pixels at the nearest
//! point of its box, and where it is not, its children, once
//! every sibling has arrived, including those outside the view. Its tiles go into the
//! renderer's arenas of bridges under keys of their own, and are drawn
//! in the same draw: a building is a landmark's part, its look and its
//! windows the part's (`render::bridges::Building`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use building::lod;
use render::bridges::CELLS;
use render::shadow::CASCADES;
use building::tile::{Root, Tile};
use glam::DVec3;
use landmark::bridges::Node;
use scene::FLAT_ENOUGH;

/// How many pixels a tile's tolerance may come to where it is drawn:
/// half again the terrain's `FLAT_ENOUGH`. A block's outline half a
/// pixel further from its buildings' is not seen by day; at night its
/// windows send out the same light at every level (`window_scale`), and
/// the meter reads cells, not the pixels they fall in (meter.wgsl). It
/// halved the buildings' triangles at Golden Gate, PayPal Park and SAP
/// Center and took 0.4 to 1 ms from their frames.
const SHARP: f64 = 1.5 * FLAT_ENOUGH;

/// How much nearer than where a tile is swapped for its children their
/// buildings have colours of their own, as a share: at half the distance
/// the children are swapped for theirs.
const EASED: f64 = 0.7;

/// How much a tile's buildings have the colours of the blocks that they
/// are merged in a level up (`building::tile::Part::far`), where the
/// parent's tolerance is `pixels`: 1 where the parent is swapped for them.
fn eased(pixels: f64) -> f32 {
    let t = ((SHARP / pixels - EASED) / (1.0 - EASED)).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)) as f32
}
use terrain::TileId;
use crate::platform::Error;

use crate::assets;
use crate::terrain_view::Eye;

/// The root of the tree.
pub const ROOT: &str = "assets/buildings/buildings.json";

/// A tile's key in the renderer: a bridge's (`bridges::key`) with the
/// top bit set, which no bridge's has.
pub fn key(id: TileId) -> u64 {
    1 << 63 | crate::bridges::key(id)
}

/// The key of a tile's far casters (`Tile::far`) in the renderer: its
/// `key` with the next bit set, which no level's has.
pub fn far_key(id: TileId) -> u64 {
    key(id) | 1 << 62
}

/// What casts for tile `id` into cascade `k` of the shadow maps: in the
/// four finest, the tile; in the coarsest, a tile of blocks' far
/// casters, and a tile of buildings without its houses
/// (`render::bridges::HOUSE_CASCADES`).
pub fn cast_key(id: TileId, k: usize) -> u64 {
    if k >= render::bridges::HOUSE_CASCADES && id.level <= lod::BLOCKS { far_key(id) } else { key(id) }
}

pub struct Buildings {
    pub root: Root,
    children: ids::KeyMap<TileId, Vec<Node>>,
    /// As `bridges::Bridges` keeps them.
    meshes: ids::KeyMap<TileId, (Rc<render::bridges::Prepared>, u64)>,
    /// Each held tile's far casters (`Tile::far`), where it has any.
    far: ids::KeyMap<TileId, Rc<render::bridges::Prepared>>,
    /// Tiles whose far casters are in the renderer, and the frame each
    /// was last cast in.
    far_on_gpu: ids::KeyMap<TileId, u64>,
    /// Each tile that has arrived, as read: a child's buildings may be its
    /// parent's (`building::tile`), and the parent is kept while the child
    /// can still arrive, being on the way to it.
    read: ids::KeyMap<TileId, Arc<Tile>>,
    on_gpu: ids::KeyMap<TileId, u64>,
    in_flight: ids::KeySet<TileId>,
    failed: ids::KeySet<TileId>,
}

pub type Shared = Rc<RefCell<Buildings>>;

pub async fn open() -> Result<Shared, Error> {
    let json = assets::load_text(ROOT).await?;
    let root = Root::from_json(&json).map_err(|e| Error::from(&format!("{ROOT}: {e}")))?;
    Ok(Rc::new(RefCell::new(Buildings { root, children: Default::default(), meshes: Default::default(), far: Default::default(), far_on_gpu: Default::default(), read: Default::default(), on_gpu: Default::default(), in_flight: Default::default(), failed: Default::default() })))
}

pub use crate::bridges::Selection;

struct Tree<'a> {
    buildings: &'a Buildings,
}

impl<'a> scene::Tree for Tree<'a> {
    type Id = &'a Node;
    type Draw = &'a Node;

    fn roots(&self, out: &mut Vec<&'a Node>) {
        out.extend(self.buildings.root.roots.iter().rev());
    }

    fn node(&self, node: &'a Node) -> scene::Node {
        let id = node.id();
        let obb = scene::Obb { centre: node.centre(), half: node.half.map(DVec3::from_array) };
        scene::Node {
            volume: Some(scene::Volume::obb(obb, node.radius())),
            error: if id.level >= self.buildings.root.leaf_level { 0.0 } else { lod::tolerance(id.level) },
            thickness: node.fade * scene::GONE,
            refine: scene::Refine::ReplaceAll,
            levels: 1,
        }
    }

    fn children(&self, node: &'a Node, out: &mut Vec<&'a Node>) {
        if let Some(children) = self.buildings.children.get(&node.id()) {
            out.extend(children.iter().rev());
        }
    }

    fn status(&self, node: &'a Node, _level: usize) -> scene::Status {
        let id = node.id();
        if self.buildings.meshes.contains_key(&id) && self.buildings.children.contains_key(&id) {
            scene::Status::Ready
        } else if self.buildings.failed.contains(&id) {
            scene::Status::Failed
        } else {
            scene::Status::Missing
        }
    }

    fn draw(&self, node: &'a Node, _level: usize, _parts: u64) -> Option<&'a Node> {
        Some(node)
    }
}

/// The tree as far as it is known, every tile in it taken as here: the
/// tiles a picture would draw once all had come, as far as the tiles
/// read say what is under them (`Buildings::cost`).
struct Known<'a> {
    buildings: &'a Buildings,
}

impl<'a> scene::Tree for Known<'a> {
    type Id = &'a Node;
    type Draw = &'a Node;

    fn roots(&self, out: &mut Vec<&'a Node>) {
        Tree { buildings: self.buildings }.roots(out)
    }

    fn node(&self, node: &'a Node) -> scene::Node {
        Tree { buildings: self.buildings }.node(node)
    }

    fn children(&self, node: &'a Node, out: &mut Vec<&'a Node>) {
        Tree { buildings: self.buildings }.children(node, out)
    }

    fn status(&self, node: &'a Node, _level: usize) -> scene::Status {
        if self.buildings.failed.contains(&node.id()) { scene::Status::Failed } else { scene::Status::Ready }
    }

    fn draw(&self, node: &'a Node, _level: usize, _parts: u64) -> Option<&'a Node> {
        Some(node)
    }
}

impl Buildings {
    pub fn is_idle(&self) -> bool {
        self.in_flight.is_empty()
    }

    /// What to draw from `eye`, and what casts a shadow into the cascades
    /// seen from `casting`, as `bridges::Bridges::select`; and, for each
    /// cascade of texel `texels`, the tiles that cast into it
    /// (`Selection::cascaded`); and how much each tile drawn has its
    /// blocks' colours (`eased`).
    ///
    /// A cascade takes each tile chosen at the coarsest level whose
    /// tolerance is within `bridges::CAST_TEXELS` of its texels
    /// (`bridges::cascaded`): the blocks of a coarse level stand in for
    /// the buildings in the coarse maps.
    pub fn select(&self, eye: &Eye, ground: &std::sync::Arc<scene::Ground>, casting: &[scene::View], texels: [f64; CASCADES]) -> (Selection, Vec<(TileId, render::bridges::Eased)>) {
        // Over the horizon the ground drawn makes: hidden by it, as the
        // landmarks are (`landmarks::Landmarks::select`).
        let camera = scene::View { ground: Some(ground.clone()), ..eye.view() };
        let view = scene::View {
            cull: scene::Cull::Any(std::iter::once(camera.clone()).chain(casting.iter().cloned()).collect()),
            horizon: None,
            ..camera.clone()
        };
        let tree = Tree { buildings: self };
        let chosen = scene::traverse(&tree, &view, SHARP, scene::Limits::default());
        let (mut draws, mut seen_casting) = (Vec::new(), Vec::new());
        for node in chosen.draws {
            let volume = scene::Tree::node(&tree, node).volume.expect("a tile's bounds");
            if camera.sees(&volume) {
                draws.push(node.id());
            } else if casting.iter().any(|view| view.sees(&volume)) {
                seen_casting.push(node.id());
            }
        }
        // How far each tile drawn is from the swap with its parent, by the
        // measure of the walk: the same for all of the parent's children.
        let mut parents: ids::KeyMap<TileId, f32> = Default::default();
        for node in &chosen.kept {
            let n = scene::Tree::node(&tree, node);
            parents.insert(node.id(), eased(n.error * view.pixels_per_metre(&n.volume.expect("a tile's bounds"))));
        }
        let eased = draws.iter().filter(|id| id.level > self.root.root_level).map(|id| {
            let parent = id.ancestor(id.level - 1);
            let scale = |id| self.read.get(id).map_or(1.0, |tile| tile.window_scale);
            (*id, render::bridges::Eased { share: parents.get(&parent).copied().unwrap_or(0.0), windows: scale(&parent) / scale(id) })
        }).collect();
        // The root level leaves out the low blocks (`lod`): no coarser
        // stands in for the buildings.
        let levels = (self.root.root_level + 1, self.root.leaf_level);
        let (cascaded, _) = crate::bridges::cascaded(&draws, &seen_casting, texels, levels, lod::tolerance, |id| self.meshes.contains_key(id), CASCADES);
        // A tile of blocks casts into the coarse cascades by its far
        // casters (`cast_key`), and only by them.
        let far_cast = |k: usize, id: &TileId| cast_key(*id, k) != key(*id);
        let mut far: Vec<TileId> = (0..CASCADES).flat_map(|k| cascaded[k].iter().filter(move |id| far_cast(k, id))).filter(|id| self.far.contains_key(id)).copied().collect();
        far.sort_unstable();
        far.dedup();
        let drawn: ids::KeySet<TileId> = draws.iter().copied().collect();
        let mut casters: Vec<TileId> = (0..CASCADES).flat_map(|k| cascaded[k].iter().filter(move |id| !far_cast(k, id))).filter(|id| !drawn.contains(id)).copied().collect();
        casters.sort_unstable();
        casters.dedup();
        let selection = Selection {
            draws,
            casters,
            cascaded,
            far,
            used: chosen.kept.iter().map(|node| node.id()).collect(),
            fetch: chosen.fetch.into_iter().map(|want| want.id.clone()).collect(),
            complete: chosen.complete,
        };
        (selection, eased)
    }

    /// What the tiles drawn from `eye` would cost once all had come
    /// (`crate::reach`), from what the tree says of each: the tiles, as
    /// far as the tiles read say what is under them. A tile whose
    /// children are not known yet counts as itself, so the cost of a
    /// picture far finer than the one drawn is under what it will be;
    /// a step of the reach goes at most a level of tiles past what is
    /// drawn.
    pub fn cost(&self, eye: &Eye) -> crate::reach::Cost {
        let camera = eye.view();
        let chosen = scene::traverse(&Known { buildings: self }, &camera, SHARP, scene::Limits::default());
        chosen.draws.iter().fold(crate::reach::Cost::default(), |cost, node| crate::reach::Cost {
            tiles: cost.tiles + 1.0,
            triangles: cost.triangles + node.triangles as f64,
            bytes: cost.bytes + node.bytes as f64,
        })
    }

    /// Whether the tile `id`, held, has far casters (`Tile::far`).
    pub fn has_far(&self, id: TileId) -> bool {
        self.far.contains_key(&id)
    }

    /// Opt-in diagnostics, after settling: CPU readiness, culling and actual
    /// GPU residency, including ancestors that may replace visible children.
    pub fn trace(&self, renderer: &render::Renderer, eye: &Eye, selection: &Selection, frame: u64) -> String {
        let view = eye.view();
        let tree = Tree { buildings: self };
        let nodes: Vec<_> = self.root.roots.iter().chain(self.children.values().flatten()).map(|node| {
            let id = node.id();
            let volume = scene::Tree::node(&tree, node).volume.unwrap();
            serde_json::json!({
                "id": [id.level as u32, id.x, id.y],
                "visible": view.sees(&volume),
                "ready": self.meshes.contains_key(&id),
                "parts": self.meshes.get(&id).map(|(mesh, _)| mesh.parts.len()),
                "error_pixels": scene::Tree::node(&tree, node).error * view.pixels_per_metre(&volume),
                "gpu": renderer.has_bridges(key(id)),
                "tracked_gpu": self.on_gpu.contains_key(&id),
                "failed": self.failed.contains(&id),
                "in_flight": self.in_flight.contains(&id),
            })
        }).collect();
        let ids = |ids: &[TileId]| ids.iter().map(|id| [id.level as u32, id.x, id.y]).collect::<Vec<_>>();
        serde_json::json!({"frame": frame, "eye": eye.position.to_array(), "pixels": eye.pixels, "rotation": eye.rotation.to_array(), "draws": ids(&selection.draws), "casters": ids(&selection.casters), "nodes": nodes, "complete": selection.complete}).to_string()
    }

    /// The triangles of the tiles `draws`, by level, as far as they
    /// are held: what a scene's record counts of the buildings.
    pub fn triangles_by_level(&self, draws: &[TileId]) -> std::collections::BTreeMap<u8, u64> {
        let mut out = std::collections::BTreeMap::new();
        for id in draws {
            if let Some((mesh, _)) = self.meshes.get(id) {
                *out.entry(id.level).or_default() += mesh.indices.len() as u64 / 3;
            }
        }
        out
    }

    /// A tile that has arrived, as read.
    pub fn tile(&self, id: TileId) -> Option<Arc<Tile>> {
        self.read.get(&id).cloned()
    }

    /// Lets go of every tile that was not used in `frame`.
    pub fn prune(&mut self, renderer: &mut render::Renderer, frame: u64) {
        self.on_gpu.retain(|&id, last| {
            let keep = *last == frame;
            if !keep {
                renderer.drop_bridges(key(id));
            }
            keep
        });
        self.far_on_gpu.retain(|&id, last| {
            let keep = *last == frame;
            if !keep {
                renderer.drop_bridges(far_key(id));
            }
            keep
        });
        let (children, read, far) = (&mut self.children, &mut self.read, &mut self.far);
        self.meshes.retain(|&id, (_, last)| {
            let keep = *last == frame;
            if !keep {
                children.remove(&id);
                read.remove(&id);
                far.remove(&id);
            }
            keep
        });
    }

    /// Hands the renderer the tiles to draw that it has not, notes what
    /// was used in `frame`, and lets go of what has not been for a while.
    pub fn settle(&mut self, renderer: &mut render::Renderer, selection: &Selection, frame: u64) {
        crate::held::note(&mut self.meshes, &selection.used, frame);
        for id in selection.draws.iter().chain(&selection.casters) {
            if !renderer.has_bridges(key(*id))
                && let Some((mesh, _)) = self.meshes.get(id)
            {
                renderer.upload_bridges(key(*id), mesh);
            }
            self.on_gpu.insert(*id, frame);
        }
        for id in &selection.far {
            if !renderer.has_bridges(far_key(*id))
                && let Some(mesh) = self.far.get(id)
            {
                renderer.upload_bridges(far_key(*id), mesh);
            }
            self.far_on_gpu.insert(*id, frame);
        }
        let kept = crate::bridges::keep_on_gpu(renderer);
        self.on_gpu.retain(|&id, last| {
            let keep = frame.saturating_sub(*last) <= kept;
            if !keep {
                renderer.drop_bridges(key(id));
            }
            keep
        });
        self.far_on_gpu.retain(|&id, last| {
            let keep = frame.saturating_sub(*last) <= kept;
            if !keep {
                renderer.drop_bridges(far_key(id));
            }
            keep
        });
        let (children, read, far) = (&mut self.children, &mut self.read, &mut self.far);
        self.meshes.retain(|&id, (_, last)| {
            let keep = frame.saturating_sub(*last) <= crate::bridges::KEEP_FRAMES;
            if !keep {
                children.remove(&id);
                read.remove(&id);
                far.remove(&id);
            }
            keep
        });
    }
}

/// A tile as the renderer takes it: each vertex's building in the bits
/// of its material above the eighth.
pub fn mesh(tile: &Tile) -> render::bridges::Mesh {
    mesh_of(tile, &tile.parts)
}

/// A tile's far casters (`Tile::far`) as the renderer takes them, under
/// `far_key`; None where it has none. Their walls alone, without their
/// roofs: a shadow map draws every face, and a building has no floor, so
/// sunlight that comes in at a roof goes out through a wall
/// (`render::gpu`, `cull_mode`). What the walls enclose is the
/// building's own, and its drawn roof is lit by the walls' tops.
pub fn far_mesh(tile: &Tile) -> Option<render::bridges::Mesh> {
    let walls: Vec<building::tile::Part> = tile.far.iter().map(|p| building::tile::Part { roof_triangles: Vec::new(), ..p.clone() }).collect();
    (!walls.is_empty()).then(|| mesh_of(tile, &walls))
}

/// `parts` of `tile` as the renderer takes them.
fn mesh_of(tile: &Tile, tile_parts: &[building::tile::Part]) -> render::bridges::Mesh {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut parts = Vec::with_capacity(tile_parts.len());
    let mut tallest = 0.0f32;
    let mut tall = Vec::new();
    // The parts cell by cell (`render::bridges::CELLS`), by where their
    // anchors are across the tile, each building in one; each cell's
    // indices counted as they are made.
    let cell_of = |part: &building::tile::Part| {
        let [east, north, _] = building::tile::axes_of(tile.id);
        let a = part.anchor.as_dvec3();
        let half = tile.id.size().to_radians() * sim::geodesy::WGS84.a / 2.0;
        let at = |along: f64| (((along / half + 1.0) / 2.0 * CELLS as f64).floor() as isize).clamp(0, CELLS as isize - 1) as usize;
        // A cell's houses apart from its other buildings
        // (`render::bridges::CELL_GROUPS`).
        let house = part.fade[0] / 8.0 <= render::HOUSE_THICKNESS;
        (at(a.dot(north)) * CELLS + at(a.dot(east))) * 2 + usize::from(house)
    };
    let mut order: Vec<usize> = (0..tile_parts.len()).collect();
    order.sort_by_key(|&n| cell_of(&tile_parts[n]));
    let mut cells = vec![0u32; render::bridges::CELL_GROUPS];
    for n in order {
        let part = &tile_parts[n];
        let made = building::mesh::mesh(part, tile.origin);
        let first = vertices.len() as u32;
        // Its place among the parts as sent, which its vertices name.
        let slot = parts.len() as u32;
        vertices.extend(made.vertices.iter().map(|v| {
            render::landmark::Vertex::new(
                v.position.to_array(),
                v.reach_right.to_array(),
                v.reach_up.to_array(),
                [v.uv[0], v.uv[1], v.reach],
                v.normal.to_array(),
                1.0,
                v.texture,
                v.material as u32 | slot << 8,
            )
        }));
        indices.extend(made.indices.iter().map(|i| i + first));
        cells[cell_of(part)] += made.indices.len() as u32;
        tallest = tallest.max(part.height + part.rise);
        tall.extend(tall_one(part, slot, tile.origin));
        parts.push(render::bridges::Part { lines: Vec::new(), fade: part.fade, building: look(part, tile.window_scale) });
    }
    render::bridges::Mesh { origin: tile.origin, vertices, indices, parts, tallest, buildings: true, cells, tall }
}

/// A tall building as it hides others from the shadow maps
/// (`render::covers`).
fn tall_one(part: &building::tile::Part, slot: u32, origin: glam::DVec3) -> Option<render::covers::Tall> {
    let building::mesh::Shape { centre, half, outline, rise } = (part.height >= render::covers::TALL).then(|| building::mesh::shape(part, origin))??;
    Some(render::covers::Tall { part: slot, centre, half, outline, rise })
}

/// How far a building's colours are varied from its material's, either
/// way, by its look: a tenth, as paint and weather vary. ESTIMATE.
const SPREAD: f32 = 0.1;

/// What the shader knows of a building: its walls and roof as its
/// materials have them (`building::look`), their colours varied a little
/// by its look, whether its ground floor is a shop's, its storey, and its
/// lit windows' luminance, its kind's times its tile's scale
/// (`building::rules::WINDOW_LUMINANCE`, `Tile::window_scale`).
pub fn look(part: &building::tile::Part, window_scale: f32) -> render::bridges::Building {
    let (wall, roof) = (building::look::WALLS[part.wall as usize], building::look::ROOFS[part.roofing as usize]);
    let vary = 1.0 + SPREAD * (2.0 * part.look - 1.0);
    render::bridges::Building {
        wall: if wall.form == building::look::Form::Curtain { wall.color } else { wall.color.map(|c| c * vary) },
        roof: roof.color.map(|c| c * vary),
        form: wall.form.code() as u32,
        storefront: building::look::storefront(part.kind, part.wall, part.height as f64),
        pitched: roof.pitched,
        arcade: wall.arcade,
        turned: building::tile::turned(&part.rings[0]),
        skylights: building::look::skylights(part.kind, part.height, part.look, &part.rings[0]),
        across: wall.across,
        along: wall.along,
        kind: part.kind.code() as u32,
        storey: building::rules::storey(part.kind) as f32,
        look: part.look,
        window: window_scale * building::rules::WINDOW_LUMINANCE[part.kind.code() as usize],
        far: part.far.map(|f| render::bridges::Block { kind: f.kind.code() as u32, wall: f.wall, roof: f.roofing, look: f.look }),
    }
}

async fn fetch(buildings: &Shared, node: Node) -> Result<(), Error> {
    let address = {
        let b = buildings.borrow();
        format!("{}?v={}", b.root.path(node.id()), node.digest)
    };
    let parent = {
        let b = buildings.borrow();
        (node.id().level > b.root.root_level).then(|| b.read.get(&node.id().ancestor(node.id().level - 1)).cloned()).flatten()
    };
    let id = node.id();
    let meshes = |tile: &Tile| (render::bridges::Prepared::new(mesh(tile)), far_mesh(tile).map(render::bridges::Prepared::new));
    let (tile, made) = assets::load_decoded(&address, move |bytes| {
        let tile = Tile::decode(&bytes, id, parent.as_deref()).map_err(|e| e.to_string())?;
        if tile.id != id {
            return Err("not the tile its node names".into());
        }
        let made = assets::elsewhere().then(|| meshes(&tile));
        Ok((tile, made))
    })
    .await?;
    let (made, far) = match made {
        Some(made) => made,
        // On the frame thread: two pieces of work, each in a frame of
        // its own while the flight is flown.
        None => {
            crate::turn::heavy().await;
            meshes(&tile)
        }
    };
    let mut b = buildings.borrow_mut();
    b.children.insert(tile.id, tile.children.clone());
    b.meshes.insert(tile.id, (Rc::new(made), crate::held::ARRIVED));
    if let Some(far) = far {
        b.far.insert(tile.id, Rc::new(far));
    }
    b.read.insert(tile.id, Arc::new(tile));
    Ok(())
}

/// Starts fetching the tiles `wanted` that are not on their way.
pub fn request(buildings: &Shared, wanted: impl IntoIterator<Item = Node>) {
    for node in wanted {
        let id = node.id();
        if !buildings.borrow_mut().in_flight.insert(id) {
            continue;
        }
        let buildings = buildings.clone();
        crate::platform::spawn(async move {
            let result = fetch(&buildings, node).await;
            let mut b = buildings.borrow_mut();
            b.in_flight.remove(&id);
            if result.is_err() {
                b.failed.insert(id);
            }
        });
    }
}
