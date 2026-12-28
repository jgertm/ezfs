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
use std::rc::Rc;

use glam::DVec3;
use landmark::bridges::{self, Node, Root, Tile};
use scene::FLAT_ENOUGH;
use landmark::mesh::paint;
use render::shadow::CASCADES;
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

/// How many texels of each cascade of the shadow maps a tile's tolerance
/// may come to where the cascade takes it (`cascaded`): one in the four
/// finest, so that a house's shadow there is cast by the house with its
/// own roof, or in the fourth by its block of level 13, which holds every
/// low block (`building::lod::LOW_LEFT_OUT`); two in the coarsest, which
/// the shadow lookup's soft edge spans (`cascade_ahead` in common.wgsl
/// reads two texels each way).
pub const CAST_TEXELS: [f64; CASCADES] = [1.0, 1.0, 1.0, 1.0, 2.0];

/// The cascades the decks cast into: the three finest, to 900 m. A deck
/// is made of the same cross-section at every level, so a coarse level
/// is hardly lighter; the decks in the coarser two would come to more
/// triangles than everything else drawn into the maps.
pub const DECK_CASCADES: usize = 3;

/// For each cascade of the shadow maps, of texel `texels`, the tiles
/// that cast into it, and of those the ones not drawn, held for their
/// shadows: `Selection::cascaded` and `Selection::casters`.
///
/// Each of the first `cascades` cascades takes each tile chosen, `draws`
/// and `casting`, at the coarsest level of the tree, `levels` from the
/// root to the leaves, whose `tolerance` is no more than `CAST_TEXELS`
/// of its texels: its ancestor there, or the coarsest ancestor finer
/// than that which is `held`, or itself. A coarse map's shadows are cast
/// from a coarse level's shapes, as a landmark's are
/// (`Landmarks::select`). A tile chosen coarser casts as it is.
#[allow(clippy::too_many_arguments)]
pub fn cascaded(draws: &[TileId], casting: &[TileId], texels: [f64; CASCADES], (root, leaf): (u8, u8), tolerance: fn(u8) -> f64, held: impl Fn(&TileId) -> bool, cascades: usize) -> ([Vec<TileId>; CASCADES], Vec<TileId>) {
    let cascaded: [Vec<TileId>; CASCADES] = std::array::from_fn(|k| {
        if k >= cascades {
            return Vec::new();
        }
        let level = (root..leaf).find(|&l| tolerance(l) <= CAST_TEXELS[k] * texels[k]).unwrap_or(leaf);
        let mut tiles: Vec<TileId> = draws
            .iter()
            .chain(casting)
            .map(|&id| (level..id.level).map(|l| id.ancestor(l)).find(|a| held(a)).unwrap_or(id))
            .collect();
        tiles.sort_unstable();
        tiles.dedup();
        tiles
    });
    let drawn: ids::KeySet<TileId> = draws.iter().copied().collect();
    let mut casters: Vec<TileId> = cascaded.iter().flatten().filter(|id| !drawn.contains(id)).copied().collect();
    casters.sort_unstable();
    casters.dedup();
    (cascaded, casters)
}

/// The tile of a renderer key (`key`, `buildings::key`,
/// `buildings::far_key`).
#[cfg(not(target_arch = "wasm32"))]
pub fn tile_of(key: u64) -> TileId {
    TileId { level: (key >> 56 & 0x3f) as u8, x: (key >> 28 & 0xfff_ffff) as u32, y: (key & 0xfff_ffff) as u32 }
}

/// Whether the tile of renderer key `coarse` stands in for the tile of
/// key `fine` in a shadow map, both of bridges or both of buildings
/// (`key`, `buildings::key`): it is an ancestor of it, or the same tile's
/// far casters (`buildings::far_key`).
#[cfg(not(target_arch = "wasm32"))]
pub fn ancestor(coarse: u64, fine: u64) -> bool {
    let id = tile_of;
    let far = |key: u64| key >> 62 & 1 == 1;
    let (kind, coarse_id, fine_id) = (coarse >> 63 == fine >> 63, id(coarse), id(fine));
    let below = coarse_id.level < fine_id.level && fine_id.ancestor(coarse_id.level) == coarse_id;
    kind && !far(fine) && (below || (far(coarse) && coarse_id == fine_id))
}

pub struct Bridges {
    pub root: Root,
    /// The children of each tile that has arrived.
    children: ids::KeyMap<TileId, Vec<Node>>,
    /// Each tile that has arrived, as the renderer takes it, and the
    /// frame it was last drawn or looked into in. A tile is in the
    /// renderer only while it is drawn (`on_gpu`): one looked through to
    /// its children is not, so the GPU holds what is drawn and little
    /// more.
    meshes: ids::KeyMap<TileId, (Rc<render::bridges::Prepared>, u64)>,
    /// Tiles in the renderer, and the frame each was last drawn in.
    on_gpu: ids::KeyMap<TileId, u64>,
    in_flight: ids::KeySet<TileId>,
    failed: ids::KeySet<TileId>,
}

pub type Shared = Rc<RefCell<Bridges>>;

pub async fn open() -> Result<Shared, Error> {
    let json = assets::load_text(ROOT).await?;
    let root = Root::from_json(&json).map_err(|e| Error::from(&format!("{ROOT}: {e}")))?;
    Ok(Rc::new(RefCell::new(Bridges { root, children: Default::default(), meshes: Default::default(), on_gpu: Default::default(), in_flight: Default::default(), failed: Default::default() })))
}

#[derive(Default)]
pub struct Selection {
    pub draws: Vec<TileId>,
    /// Tiles out of sight that cast a shadow into it.
    pub casters: Vec<TileId>,
    /// For each cascade of the shadow maps, the tiles that cast into
    /// it, of those drawn and `casters`: for buildings, each at the
    /// level the cascade's texel asks for (`Buildings::select`).
    pub cascaded: [Vec<TileId>; render::shadow::CASCADES],
    /// Tiles of buildings whose far casters cast into the coarse
    /// cascades (`buildings::far_key`). None for bridges.
    pub far: Vec<TileId>,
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
pub(crate) const KEEP_FRAMES: u64 = 600;
const KEEP_ON_GPU: u64 = 60;

/// How many frames a tile may go undrawn before the renderer lets it go.
/// Where there is room it stays as long as its mesh does. A view that
/// turns back then finds it: a hundred tiles handed over again in one
/// frame took the Steam Deck 30 to 60 ms. Where a tile in the picture
/// found no room, none out of it stays: it is a hole until it has room.
pub(crate) fn keep_on_gpu(renderer: &render::Renderer) -> u64 {
    match () {
        _ if renderer.refuses_bridges() => 0,
        _ if renderer.keeps_bridges() => KEEP_FRAMES,
        _ => KEEP_ON_GPU,
    }
}

impl Bridges {
    pub fn is_idle(&self) -> bool {
        self.in_flight.is_empty()
    }

    /// What to draw from `eye`, and what casts a shadow into the cascades
    /// seen from `casting` (`casters::views`, the ones the bridges cast
    /// into). One walk for all of them, so that a tile is refined the
    /// same way for its shadow as for the picture. Each of the cascades
    /// the decks cast into (`DECK_CASCADES`), of texel `texels`, takes
    /// the tiles chosen at a level of its own (`cascaded`).
    pub fn select(&self, eye: &Eye, ground: &std::sync::Arc<scene::Ground>, casting: &[scene::View], texels: [f64; CASCADES]) -> Selection {
        // Over the horizon the ground drawn makes: hidden by it, as the
        // landmarks are (`landmarks::Landmarks::select`).
        let camera = scene::View { ground: Some(ground.clone()), ..eye.view() };
        let view = scene::View {
            cull: scene::Cull::Any(std::iter::once(camera.clone()).chain(casting.iter().cloned()).collect()),
            horizon: None,
            ..camera.clone()
        };
        let tree = Tree { bridges: self };
        let chosen = scene::traverse(&tree, &view, FLAT_ENOUGH, scene::Limits::default());
        let (mut draws, mut seen_casting) = (Vec::new(), Vec::new());
        for node in chosen.draws {
            let volume = scene::Tree::node(&tree, node).volume.expect("a tile's bounds");
            if camera.sees(&volume) {
                draws.push(node.id());
            } else if casting.iter().any(|view| view.sees(&volume)) {
                seen_casting.push(node.id());
            }
        }
        let levels = (self.root.root_level, self.root.leaf_level);
        let (cascaded, casters) = cascaded(&draws, &seen_casting, texels, levels, bridges::tolerance, |id| self.meshes.contains_key(id), DECK_CASCADES);
        Selection {
            draws,
            casters,
            cascaded,
            far: Vec::new(),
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
        crate::held::note(&mut self.meshes, &selection.used, frame);
        for id in selection.draws.iter().chain(&selection.casters) {
            if !renderer.has_bridges(key(*id))
                && let Some((mesh, _)) = self.meshes.get(id)
            {
                renderer.upload_bridges(key(*id), mesh);
            }
            self.on_gpu.insert(*id, frame);
        }
        let kept = keep_on_gpu(renderer);
        self.on_gpu.retain(|&id, last| {
            let keep = frame.saturating_sub(*last) <= kept;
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
        buildings: false,
        cells: Vec::new(),
        tall: Vec::new(),
    }
}

async fn fetch(bridges: &Shared, node: Node) -> Result<(), Error> {
    let address = {
        let b = bridges.borrow();
        format!("{}?v={}", node.path(&b.root.dir), node.digest)
    };
    let id = node.id();
    let (tile, made) = assets::load_decoded(&address, move |bytes| {
        let tile = Tile::decode(&bytes).map_err(|e| e.to_string())?;
        if tile.id != id {
            return Err("not the tile its node names".into());
        }
        let made = render::bridges::Prepared::decks(mesh(&tile), {
            // The pixels it is drawn at, m: from its tolerance to its
            // parent's, and twice as far to spare, as its nearest point is
            // not that of its box.
            let coarser = if id.level > bridges::ROOT_LEVEL { 2.0 * bridges::tolerance(id.level - 1) as f32 } else { f32::INFINITY };
            bridges::tolerance(id.level) as f32..coarser
        });
        Ok((tile, made))
    })
    .await?;
    let mut b = bridges.borrow_mut();
    b.children.insert(tile.id, tile.children);
    // Kept from the frame it arrives in: `settle` notes it from then.
    b.meshes.insert(tile.id, (Rc::new(made), crate::held::ARRIVED));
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
