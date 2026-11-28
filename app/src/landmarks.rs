//! Landmarks in the browser: the list of them, which level of each to
//! draw, and fetching the meshes. `landmark::index` says who owns a
//! landmark and how a level is chosen; this does it.
//!
//! A landmark is chosen as a terrain tile is, by the scene's traversal
//! over the index's tree: by the same eye, from how many pixels a metre
//! comes to at the nearest point of its bounds. Its
//! levels are fetched as tiles are, each under its digest, so that a
//! browser keeps it for good. The level wanted is drawn once it has
//! arrived; until then the nearest level that has, a coarser one first.
//! With nothing loaded the coarsest is fetched along with the one
//! wanted: it is a few kilobytes, and something to draw at once.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use landmark::index::{self, FLAT_ENOUGH, Index};
use landmark::mesh::{Model, paint};
use wasm_bindgen::JsValue;

use crate::assets;
use crate::terrain_view::Eye;

/// The list of landmarks: `landmark::index`.
pub const INDEX: &str = "assets/landmarks/landmarks.json";

/// A landmark of the list and one of its levels.
pub type Level = (usize, usize);

/// A level's key in the renderer.
pub fn key((landmark, level): Level) -> u64 {
    (landmark as u64) << 8 | level as u64
}

pub struct Landmarks {
    pub index: Index,
    /// Meshes that have arrived and are not yet in the renderer.
    arrived: Vec<(Level, render::landmark::Mesh)>,
    /// Levels in the renderer, and the frame each was last drawn in.
    held: HashMap<Level, u64>,
    in_flight: HashSet<Level>,
    /// Levels that could not be fetched or read; not asked for again.
    failed: HashSet<Level>,
}

pub type Shared = Rc<RefCell<Landmarks>>;

pub async fn open() -> Result<Shared, JsValue> {
    let json = assets::load_text(INDEX).await?;
    let index = Index::from_json(&json).map_err(|e| JsValue::from_str(&format!("{INDEX}: {e}")))?;
    Ok(Rc::new(RefCell::new(Landmarks {
        index,
        arrived: Vec::new(),
        held: HashMap::new(),
        in_flight: HashSet::new(),
        failed: HashSet::new(),
    })))
}

/// What to draw this frame, and what would make it better.
#[derive(Default)]
pub struct Selection {
    pub draws: Vec<Level>,
    /// What casts a shadow into the picture, in sight or not: every
    /// landmark near enough, at the level it is drawn at when in sight
    /// (`render::shadow`).
    pub casters: Vec<Level>,
    /// Levels to fetch, most wanted first.
    pub fetch: Vec<Level>,
    /// Whether every landmark in sight is drawn at the level it should be.
    pub complete: bool,
}

/// How far from the camera a landmark can cast a shadow that is drawn,
/// m: to the corners of the farthest cascade's cube, and on by the
/// length of the shadow of a structure 100 m high with the sun 5 degrees
/// up, which could fall into the cube from outside it. A landmark
/// farther than that casts no shadow, though with the sun lower its
/// shadow could reach the cube.
const SHADOW_REACH: f64 = render::shadow::CASCADE_REACH[render::shadow::CASCADES - 1] * 1.733 + 1143.0;

/// How many frames a level may go undrawn before its mesh is dropped.
const KEEP_FRAMES: u64 = 600;

impl Landmarks {
    /// Whether nothing is on its way.
    pub fn is_idle(&self) -> bool {
        self.in_flight.is_empty() && self.arrived.is_empty()
    }

    pub fn select(&self, eye: &Eye) -> Selection {
        let tree = index::Tree {
            index: &self.index,
            status: |n: usize, level: usize| {
                if self.held.contains_key(&(n, level)) {
                    scene::Status::Ready
                } else if self.failed.contains(&(n, level)) {
                    scene::Status::Failed
                } else {
                    scene::Status::Missing
                }
            },
        };
        let view = eye.view();
        let seen = scene::traverse(&tree, &view, FLAT_ENOUGH, scene::Limits::default());
        // Out of sight, a landmark matters only for its shadow, which the
        // farthest cascade holds; and only if what it shades is in the
        // picture, which is never decided here: the cascades reach all
        // round. Its level is the one it is drawn at when in sight.
        let shadow = scene::View { cull: scene::Cull::Ball { centre: eye.position, reach: SHADOW_REACH }, horizon: None, ..view };
        let cast = scene::traverse(&tree, &shadow, FLAT_ENOUGH, scene::Limits::default());
        // In the order of the list.
        let mut draws = seen.draws;
        draws.sort_unstable();
        let mut casters: Vec<Level> = draws.iter().chain(&cast.draws).copied().collect();
        casters.sort_unstable();
        casters.dedup();
        let mut fetch: Vec<Level> = Vec::new();
        let mut wanted: Vec<scene::Want<index::Item>> = seen.fetch.into_iter().chain(cast.fetch).collect();
        wanted.sort_by_key(|want| match want.id {
            index::Item::Landmark(n) => n,
            index::Item::Cell(_) => u32::MAX,
        });
        for want in wanted {
            if let index::Item::Landmark(n) = want.id
                && !fetch.contains(&(n as usize, want.level))
            {
                fetch.push((n as usize, want.level));
            }
        }
        Selection { draws, casters, fetch, complete: seen.complete && cast.complete }
    }

    /// Drops every mesh that was not drawn in `frame`: see `prune` in
    /// lib.rs.
    pub fn prune(&mut self, renderer: &mut render::Renderer, frame: u64) {
        self.held.retain(|&level, last| {
            let keep = *last == frame;
            if !keep {
                renderer.drop_landmark(key(level));
            }
            keep
        });
    }

    /// Hands the renderer the meshes that have arrived, notes what was
    /// drawn in `frame`, and drops what has not been drawn for a while.
    pub fn settle(&mut self, renderer: &mut render::Renderer, drawn: &[Level], frame: u64) {
        for (level, mesh) in self.arrived.drain(..) {
            renderer.upload_landmark(key(level), &mesh);
            self.held.insert(level, frame);
        }
        for level in drawn {
            self.held.insert(*level, frame);
        }
        self.held.retain(|&level, last| {
            let keep = frame - *last <= KEEP_FRAMES;
            if !keep {
                renderer.drop_landmark(key(level));
            }
            keep
        });
    }
}

/// A mesh as the renderer takes it.
fn mesh(model: &Model) -> Result<render::landmark::Mesh, String> {
    let mesh = model.mesh();
    if mesh.lines.len() > render::landmark::MAX_LINES {
        return Err(format!("{} lines; the renderer draws {}", mesh.lines.len(), render::landmark::MAX_LINES));
    }
    Ok(render::landmark::Mesh {
        origin: mesh.origin,
        vertices: mesh
            .vertices
            .iter()
            .map(|v| {
                render::landmark::Vertex::new(
                    v.position.to_array(),
                    v.reach_right.to_array(),
                    v.reach_up.to_array(),
                    [v.uv[0], v.uv[1], v.reach],
                    v.normal.to_array(),
                    v.light,
                    v.texture,
                    v.material as u32,
                )
            })
            .collect(),
        indices: mesh.indices,
        lines: mesh
            .lines
            .iter()
            .map(|line| render::landmark::Line {
                offset: line.offset,
                half_width: line.half_width,
                cycle: line.cycle,
                stripe: line.stripe,
                phase: line.phase,
                color: if line.color == paint::YELLOW { render::landmark::YELLOW_PAINT } else { render::landmark::WHITE_PAINT },
            })
            .collect(),
    })
}

async fn fetch(landmarks: &Shared, level: Level) -> Result<(), JsValue> {
    let address = {
        let l = &landmarks.borrow().index.landmarks[level.0].levels[level.1];
        format!("{}?v={}", l.path, l.digest)
    };
    let error = |e: &dyn std::fmt::Display| JsValue::from_str(&format!("{address}: {e}"));
    let bytes = assets::load_bytes(&address).await?;
    let model = Model::decode(&bytes).map_err(|e| error(&e))?;
    let mesh = mesh(&model).map_err(|e| error(&e))?;
    landmarks.borrow_mut().arrived.push((level, mesh));
    Ok(())
}

/// Starts fetching the levels `wanted` that are not on their way.
pub fn request(landmarks: &Shared, wanted: impl IntoIterator<Item = Level>) {
    for level in wanted {
        if !landmarks.borrow_mut().in_flight.insert(level) {
            continue;
        }
        let landmarks = landmarks.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let result = fetch(&landmarks, level).await;
            let mut l = landmarks.borrow_mut();
            l.in_flight.remove(&level);
            if result.is_err() {
                l.failed.insert(level);
            }
        });
    }
}
