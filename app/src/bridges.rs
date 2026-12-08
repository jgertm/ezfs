//! The map's bridges in the browser: the tree of tiles
//! (`landmark::bridges`), which tiles of it to draw, and fetching them.
//!
//! Tiles are chosen by the scene's traversal, as terrain tiles are, from
//! the root down: a tile is drawn where its tolerance is no more than
//! `FLAT_ENOUGH` pixels at the nearest point of its box, and where it is
//! not, its children are, once every one of them in sight has arrived;
//! until then the tile itself. A tile is looked into only if it is in
//! sight and something under it can still be seen there (`Node::fade`). Each is fetched under its
//! digest and kept for good by the browser; the renderer holds it while
//! it is drawn and for a while after.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use glam::DVec3;
use landmark::bridges::{self, Node, Root, Tile};
use scene::FLAT_ENOUGH;
use landmark::mesh::paint;
use terrain::TileId;
use crate::platform::Error;

use crate::assets;
use crate::terrain_view::Eye;

/// The root of the tree.
pub const ROOT: &str = "assets/bridges/bridges.json";

/// A tile's key in the renderer.
pub fn key(id: TileId) -> u64 {
    (id.level as u64) << 56 | (id.x as u64) << 28 | id.y as u64
}

pub struct Bridges {
    pub root: Root,
    /// The children of each tile that has arrived.
    children: HashMap<TileId, Vec<Node>>,
    /// Each tile that has arrived, as the renderer takes it, and the
    /// frame it was last drawn or looked into in. A tile is in the
    /// renderer only while it is drawn (`on_gpu`): one looked through to
    /// its children is not, so the GPU holds what is drawn and little
    /// more.
    meshes: HashMap<TileId, (Rc<render::bridges::Mesh>, u64)>,
    /// Tiles in the renderer, and the frame each was last drawn in.
    on_gpu: HashMap<TileId, u64>,
    in_flight: HashSet<TileId>,
    failed: HashSet<TileId>,
}

pub type Shared = Rc<RefCell<Bridges>>;

pub async fn open() -> Result<Shared, Error> {
    let json = assets::load_text(ROOT).await?;
    let root = Root::from_json(&json).map_err(|e| Error::from(&format!("{ROOT}: {e}")))?;
    Ok(Rc::new(RefCell::new(Bridges { root, children: HashMap::new(), meshes: HashMap::new(), on_gpu: HashMap::new(), in_flight: HashSet::new(), failed: HashSet::new() })))
}

#[derive(Default)]
pub struct Selection {
    pub draws: Vec<TileId>,
    /// Tiles out of sight that cast a shadow into it.
    pub casters: Vec<TileId>,
    /// Tiles looked into, which are kept with those drawn.
    pub used: Vec<TileId>,
    /// Tiles to fetch, most wanted first, with their nodes.
    pub fetch: Vec<Node>,
    pub complete: bool,
}

/// The tree as the scene's traversal walks it: a tile's children replace
/// it once every one of them in sight has arrived. Its error is its
/// tolerance, none at the leaves; it is gone where a pixel is larger
/// than its `fade`, which is a thickness of `GONE` of that.
struct Tree<'a> {
    bridges: &'a Bridges,
}

impl<'a> scene::Tree for Tree<'a> {
    type Id = &'a Node;
    type Draw = &'a Node;

    // Roots and children are walked last first, as the stack this walk
    // was before took them: the renderer orders the tiles it draws by
    // how near they are, and among tiles the camera is inside, which are
    // all as near, by the order they come in, and a cascade's shadows
    // are drawn from the nearest to the last that reaches into it.
    fn roots(&self, out: &mut Vec<&'a Node>) {
        out.extend(self.bridges.root.roots.iter().rev());
    }

    fn node(&self, node: &'a Node) -> scene::Node {
        let id = node.id();
        let obb = scene::Obb { centre: node.centre(), half: node.half.map(DVec3::from_array) };
        scene::Node {
            volume: Some(scene::Volume::obb(obb, node.radius())),
            error: if id.level >= self.bridges.root.leaf_level { 0.0 } else { bridges::tolerance(id.level) },
            thickness: node.fade * scene::GONE,
            refine: scene::Refine::Replace,
            levels: 1,
        }
    }

    fn children(&self, node: &'a Node, out: &mut Vec<&'a Node>) {
        if let Some(children) = self.bridges.children.get(&node.id()) {
            out.extend(children.iter().rev());
        }
    }

    fn status(&self, node: &'a Node, _level: usize) -> scene::Status {
        let id = node.id();
        if self.bridges.meshes.contains_key(&id) && self.bridges.children.contains_key(&id) {
            scene::Status::Ready
        } else if self.bridges.failed.contains(&id) {
            scene::Status::Failed
        } else {
            scene::Status::Missing
        }
    }

    fn draw(&self, node: &'a Node, _level: usize, _parts: u64) -> Option<&'a Node> {
        Some(node)
    }
}

/// How many frames a tile may go unused before its mesh is dropped, and
/// undrawn before the renderer lets it go.
const KEEP_FRAMES: u64 = 600;
const KEEP_ON_GPU: u64 = 60;

impl Bridges {
    pub fn is_idle(&self) -> bool {
        self.in_flight.is_empty()
    }

    /// What to draw from `eye`, and what casts a shadow into the cascades
    /// seen from `casting` (`casters::views`, the ones the bridges cast
    /// into). One walk for all of them, so that a tile is refined the
    /// same way for its shadow as for the picture.
    pub fn select(&self, eye: &Eye, casting: &[scene::View]) -> Selection {
        let camera = eye.view();
        let view = scene::View {
            cull: scene::Cull::Any(std::iter::once(camera.clone()).chain(casting.iter().cloned()).collect()),
            horizon: None,
            ..camera.clone()
        };
        let tree = Tree { bridges: self };
        let chosen = scene::traverse(&tree, &view, FLAT_ENOUGH, scene::Limits::default());
        let (mut draws, mut casters) = (Vec::new(), Vec::new());
        for node in chosen.draws {
            let volume = scene::Tree::node(&tree, node).volume.expect("a tile's bounds");
            if camera.sees(&volume) {
                draws.push(node.id());
            } else if casting.iter().any(|view| view.sees(&volume)) {
                casters.push(node.id());
            }
        }
        Selection {
            draws,
            casters,
            used: chosen.kept.iter().map(|node| node.id()).collect(),
            fetch: chosen.fetch.into_iter().map(|want| want.id.clone()).collect(),
            complete: chosen.complete,
        }
    }

    /// Lets go of every tile that was not used in `frame`: see `prune`
    /// in lib.rs.
    pub fn prune(&mut self, renderer: &mut render::Renderer, frame: u64) {
        self.on_gpu.retain(|&id, last| {
            let keep = *last == frame;
            if !keep {
                renderer.drop_bridges(key(id));
            }
            keep
        });
        let children = &mut self.children;
        self.meshes.retain(|&id, (_, last)| {
            let keep = *last == frame;
            if !keep {
                children.remove(&id);
            }
            keep
        });
    }

    /// Hands the renderer the tiles to draw that it has not, notes what
    /// was used in `frame`, and lets go of what has not been for a while.
    pub fn settle(&mut self, renderer: &mut render::Renderer, selection: &Selection, frame: u64) {
        for id in &selection.used {
            if let Some(entry) = self.meshes.get_mut(id) {
                entry.1 = frame;
            }
        }
        for id in selection.draws.iter().chain(&selection.casters) {
            if !self.on_gpu.contains_key(id)
                && let Some((mesh, _)) = self.meshes.get(id)
            {
                renderer.upload_bridges(key(*id), mesh);
            }
            self.on_gpu.insert(*id, frame);
        }
        self.on_gpu.retain(|&id, last| {
            let keep = frame.saturating_sub(*last) <= KEEP_ON_GPU;
            if !keep {
                renderer.drop_bridges(key(id));
            }
            keep
        });
        let children = &mut self.children;
        self.meshes.retain(|&id, (_, last)| {
            let keep = frame.saturating_sub(*last) <= KEEP_FRAMES;
            if !keep {
                children.remove(&id);
            }
            keep
        });
    }
}

/// A tile as the renderer takes it: each vertex's deck in the bits of
/// its material above the eighth.
fn mesh(tile: &Tile) -> render::bridges::Mesh {
    let mesh = tile.model.mesh();
    // The deck of each sweep, and so of each of its vertices.
    let mut deck_of_vertex = Vec::with_capacity(mesh.vertices.len());
    for (n, part) in tile.parts.iter().enumerate() {
        for sweep in &tile.model.sweeps[part.sweeps[0] as usize..(part.sweeps[0] + part.sweeps[1]) as usize] {
            let count = tile.model.templates[sweep.template as usize].vertices.len() * sweep.rings.len();
            deck_of_vertex.extend(std::iter::repeat_n(n as u32, count));
        }
    }
    let color = |c: u8| match c {
        paint::YELLOW => render::landmark::YELLOW_PAINT,
        paint::RAIL => render::landmark::RAIL_PAINT,
        _ => render::landmark::WHITE_PAINT,
    };
    render::bridges::Mesh {
        origin: mesh.origin,
        vertices: mesh
            .vertices
            .iter()
            .zip(deck_of_vertex)
            .map(|(v, deck)| {
                render::landmark::Vertex::new(
                    v.position.to_array(),
                    v.reach_right.to_array(),
                    v.reach_up.to_array(),
                    [v.uv[0], v.uv[1], v.reach],
                    v.normal.to_array(),
                    v.light,
                    v.texture,
                    v.material as u32 | deck << 8,
                )
            })
            .collect(),
        indices: mesh.indices,
        parts: tile
            .parts
            .iter()
            .map(|part| render::bridges::Part {
                lines: tile.model.lines[part.lines[0] as usize..(part.lines[0] + part.lines[1]) as usize]
                    .iter()
                    .map(|line| render::landmark::Line {
                        offset: line.offset,
                        half_width: line.half_width,
                        cycle: line.cycle,
                        stripe: line.stripe,
                        phase: line.phase,
                        color: color(line.color),
                    })
                    .collect(),
                fade: part.fade,
                building: Default::default(),
            })
            .collect(),
        tallest: render::bridges::TALLEST,
        casts: true,
        buildings: false,
        cells: Vec::new(),
    }
}

async fn fetch(bridges: &Shared, node: Node) -> Result<(), Error> {
    let address = {
        let b = bridges.borrow();
        format!("{}?v={}", node.path(&b.root.dir), node.digest)
    };
    let error = |e: &dyn std::fmt::Display| Error::from(&format!("{address}: {e}"));
    let bytes = assets::load_bytes(&address).await?;
    crate::turn::heavy().await;
    let tile = Tile::decode(&bytes).map_err(|e| error(&e))?;
    if tile.id != node.id() {
        return Err(error(&"not the tile its node names"));
    }
    let made = mesh(&tile);
    let mut b = bridges.borrow_mut();
    b.children.insert(tile.id, tile.children);
    // Kept from the frame it arrives in: `settle` notes it from then.
    b.meshes.insert(tile.id, (Rc::new(made), u64::MAX / 2));
    Ok(())
}

/// Starts fetching the tiles `wanted` that are not on their way.
pub fn request(bridges: &Shared, wanted: impl IntoIterator<Item = Node>) {
    for node in wanted {
        let id = node.id();
        if !bridges.borrow_mut().in_flight.insert(id) {
            continue;
        }
        let bridges = bridges.clone();
        crate::platform::spawn(async move {
            let result = fetch(&bridges, node).await;
            let mut b = bridges.borrow_mut();
            b.in_flight.remove(&id);
            if result.is_err() {
                b.failed.insert(id);
            }
        });
    }
}
