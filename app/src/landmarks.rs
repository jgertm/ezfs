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
use landmark::mesh::{PlacedLevel, paint};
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
    /// Meshes that have arrived and are not yet in the renderer, with
    /// the pavement of an airport's level.
    arrived: Vec<(Level, render::landmark::Mesh, Option<(render::pavement::Mesh, Vec<Chunk>)>)>,
    /// Where each chunk of each level's pavement in the renderer is.
    paved: HashMap<Level, Vec<Chunk>>,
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
        paved: HashMap::new(),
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
    /// landmark that can shade a cascade (`casters`), at the level it is
    /// drawn at when in sight (`render::shadow`), and at each level of it
    /// in `cascaded`: what is kept in the renderer for the shadows.
    pub casters: Vec<Level>,
    /// For each cascade, the landmarks that can shade it, each at the
    /// level its texel asks for, as the camera's pixel does in sight:
    /// the coarsest whose tolerance is no more than `FLAT_ENOUGH` texels,
    /// and never finer than the level in sight. Where that level has not
    /// arrived, the coarsest that has between the two, and it is fetched.
    /// A landmark drawn in sight casts at the level it is drawn at into a
    /// cascade it can be shaded from itself: one not wholly inside the
    /// next finer cascade short of where the two blend (`landmark_shadow`
    /// in common.wgsl, from 0.8 of its reach). A coarser copy of it there
    /// would stand where its surface is not, and shade it.
    pub cascaded: [Vec<Level>; render::shadow::CASCADES],
    /// Levels to fetch, most wanted first.
    pub fetch: Vec<Level>,
    /// Whether every landmark in sight is drawn at the level it should be.
    pub complete: bool,
}

/// A chunk of an airport's pavement: the finest terrain tile it is cut
/// from, and a sphere about it.
#[derive(Clone, Copy, Debug)]
pub struct Chunk {
    pub tile: terrain::TileId,
    pub centre: glam::DVec3,
    pub radius: f64,
}

/// How far an edge of pavement may be pushed out beyond its chunk's
/// vertices for its blur to be drawn, m: a pixel's footprint where a
/// chunk is still in sight (`landmark_paving`).
const PUSHED: f64 = 64.0;

/// How many frames a level may go undrawn before its mesh is dropped.
const KEEP_FRAMES: u64 = 600;

impl Landmarks {
    /// Whether nothing is on its way.
    pub fn is_idle(&self) -> bool {
        self.in_flight.is_empty() && self.arrived.is_empty()
    }

    /// What to draw from `eye`, and what casts a shadow into the
    /// cascades seen from `casting` (`casters::views`), which are
    /// `cascades`.
    pub fn select(&self, eye: &Eye, casting: &[scene::View], cascades: &[render::shadow::Cascade; render::shadow::CASCADES]) -> Selection {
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
        // Out of sight, a landmark matters only for its shadow: whatever
        // can shade a cascade. Its level is the one it is drawn at when
        // in sight.
        let cast: Vec<_> = casting.iter().map(|view| scene::traverse(&tree, view, FLAT_ENOUGH, scene::Limits::default())).collect();
        // In the order of the list.
        let mut draws = seen.draws;
        draws.sort_unstable();
        let mut casters: Vec<Level> = draws.iter().chain(cast.iter().flat_map(|c| &c.draws)).copied().collect();
        casters.sort_unstable();
        casters.dedup();
        let mut fetch: Vec<Level> = Vec::new();
        let mut complete = seen.complete && cast.iter().all(|c| c.complete);
        // The casters' coarser levels, fetched after what is in sight.
        let mut coarser: Vec<Level> = Vec::new();
        // Each caster at its cascade's level: `Selection::cascaded`. The
        // levels go from the finest, 0, to the coarsest.
        let cascaded: [Vec<Level>; render::shadow::CASCADES] = std::array::from_fn(|k| {
            let texel = cascades[k].texel;
            // Whether all of a landmark is where the cascade finer than
            // this one serves alone: within 0.8 of its reach of the
            // camera, less a texel for the grid it is moved on.
            let inside_finer = |n: usize| {
                k > 0 && {
                    let entry = &self.index.landmarks[n];
                    let finer = &cascades[k - 1];
                    (entry.centre() - eye.position).length() + entry.radius < 0.8 * finer.reach - finer.texel
                }
            };
            let mut levels: Vec<Level> = casters
                .iter()
                .map(|&(n, seen)| {
                    if draws.binary_search(&(n, seen)).is_ok() && !inside_finer(n) {
                        return (n, seen);
                    }
                    let wanted = self.index.landmarks[n].level(1.0 / texel).max(seen);
                    let held = (seen..=wanted).rev().find(|&level| self.held.contains_key(&(n, level))).unwrap_or(seen);
                    if held != wanted && !self.failed.contains(&(n, wanted)) {
                        complete = false;
                        if !coarser.contains(&(n, wanted)) {
                            coarser.push((n, wanted));
                        }
                    }
                    (n, held)
                })
                .collect();
            levels.sort_unstable();
            levels.dedup();
            levels
        });
        casters.extend(cascaded.iter().flatten().copied());
        casters.sort_unstable();
        casters.dedup();
        let mut wanted: Vec<scene::Want<index::Item>> = seen.fetch.into_iter().chain(cast.into_iter().flat_map(|c| c.fetch)).collect();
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
        for level in coarser {
            if !fetch.contains(&level) {
                fetch.push(level);
            }
        }
        Selection { draws, casters, cascaded, fetch, complete }
    }

    /// Drops every mesh that was not drawn in `frame`: see `prune` in
    /// lib.rs.
    pub fn prune(&mut self, renderer: &mut render::Renderer, frame: u64) {
        let paved = &mut self.paved;
        self.held.retain(|&level, last| {
            let keep = *last == frame;
            if !keep {
                renderer.drop_landmark(key(level));
                paved.remove(&level);
            }
            keep
        });
    }

    /// The chunks of pavement of the levels drawn that are in sight and
    /// at least a pixel across, as a landmark must be
    /// (`landmark::index::SPECK`): the level, which of its chunks, and the
    /// tile it is cut from.
    pub fn pavement(&self, drawn: &[Level], view: &scene::View) -> Vec<(Level, usize, terrain::TileId)> {
        drawn
            .iter()
            .filter_map(|level| self.paved.get(level).map(|chunks| (level, chunks)))
            .flat_map(|(level, chunks)| {
                chunks
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| {
                        let sphere = scene::Volume::sphere(c.centre, c.radius + PUSHED);
                        view.sees(&sphere) && 2.0 * c.radius * view.pixels_per_metre(&sphere) >= index::SPECK
                    })
                    .map(move |(n, c)| (*level, n, c.tile))
            })
            .collect()
    }

    /// Hands the renderer the meshes that have arrived, notes what was
    /// drawn in `frame`, and drops what has not been drawn for a while.
    pub fn settle(&mut self, renderer: &mut render::Renderer, drawn: &[Level], frame: u64) {
        for (level, mesh, pavement) in self.arrived.drain(..) {
            renderer.upload_landmark(key(level), &mesh);
            if let Some((pavement, chunks)) = pavement {
                renderer.upload_pavement(key(level), &pavement);
                self.paved.insert(level, chunks);
            }
            self.held.insert(level, frame);
        }
        for level in drawn {
            self.held.insert(*level, frame);
        }
        let paved = &mut self.paved;
        self.held.retain(|&level, last| {
            let keep = frame - *last <= KEEP_FRAMES;
            if !keep {
                renderer.drop_landmark(key(level));
                paved.remove(&level);
            }
            keep
        });
    }
}

/// A mesh as the renderer takes it.
fn mesh(level: &PlacedLevel) -> Result<render::landmark::Mesh, String> {
    let mesh = level.model.mesh();
    if mesh.lines.len() > render::landmark::MAX_LINES {
        return Err(format!("{} lines; the renderer draws {}", mesh.lines.len(), render::landmark::MAX_LINES));
    }
    Ok(render::landmark::Mesh {
        placements: level.placements.iter().enumerate().map(|(n, p)| render::landmark::Placement {
            translation: p.translation.to_array(), rotation: p.rotation.to_array(),
            scale: p.scale.to_array(), ordinal: n as u32,
        }).collect(),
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

/// A level of an airport's pavement as the renderer takes it, and
/// where its chunks are.
fn paving(paving: &landmark::paving::Paving) -> (render::pavement::Mesh, Vec<Chunk>) {
    const _: () = assert!(landmark::paving::Vertex::BYTES == render::pavement::VERTEX_BYTES);
    let chunks = paving.chunks.iter().map(|c| Chunk { tile: c.tile, centre: c.origin, radius: c.radius }).collect();
    let mesh = render::pavement::Mesh {
        below: 0.0,
        chunks: paving
            .chunks
            .iter()
            .map(|c| render::pavement::Chunk { origin: c.origin, vertices: c.vertex_bytes(), indices: c.indices.clone(), paint: c.paint, grid_per_metre: grid_per_metre(&c.vertices) })
            .collect(),
    };
    (mesh, chunks)
}

/// How a chunk's grid changes with a metre of ECEF: the affine map from
/// its vertices' positions to their places in the tile that fits them
/// best, by least squares. The grid is the tile's lattice, which within
/// a chunk is a plane's to a few millionths.
fn grid_per_metre(vertices: &[landmark::paving::Vertex]) -> [[f32; 3]; 2] {
    if vertices.len() < 3 {
        return [[0.0; 3]; 2];
    }
    let n = vertices.len() as f64;
    let p = |v: &landmark::paving::Vertex| glam::DVec3::from_array(v.position.map(f64::from));
    let g = |v: &landmark::paving::Vertex| glam::DVec2::from_array(v.grid.map(f64::from));
    let (pm, gm) = (vertices.iter().map(p).sum::<glam::DVec3>() / n, vertices.iter().map(g).sum::<glam::DVec2>() / n);
    let mut xx = glam::DMat3::ZERO;
    let (mut xe, mut xn) = (glam::DVec3::ZERO, glam::DVec3::ZERO);
    for v in vertices {
        let (d, e) = (p(v) - pm, g(v) - gm);
        xx += glam::DMat3::from_cols(d * d.x, d * d.y, d * d.z);
        xe += d * e.x;
        xn += d * e.y;
    }
    // The vertices lie on the ground, near a plane, so the change along
    // its normal is fitted to noise: a ten-thousandth of the spread added
    // along every axis holds it to nothing, and moves the change along
    // the ground, whose spread is kilometres, by as little.
    let inverse = (xx + glam::DMat3::IDENTITY * ((xx.x_axis.x + xx.y_axis.y + xx.z_axis.z) * 1e-4)).inverse();
    [(inverse * xe).as_vec3().to_array(), (inverse * xn).as_vec3().to_array()]
}

async fn fetch(landmarks: &Shared, level: Level) -> Result<(), JsValue> {
    let (address, paved) = {
        let l = &landmarks.borrow().index.landmarks[level.0].levels[level.1];
        (format!("{}?v={}", l.path, l.digest), l.pavement.as_ref().map(|p| format!("{}?v={}", p.path, p.digest)))
    };
    let error = |at: &str, e: &dyn std::fmt::Display| JsValue::from_str(&format!("{at}: {e}"));
    let bytes = assets::load_bytes(&address).await?;
    let model = PlacedLevel::decode(&bytes).map_err(|e| error(&address, &e))?;
    let mesh = mesh(&model).map_err(|e| error(&address, &e))?;
    // An airport's pavement comes with its level, and is drawn with it.
    let pavement = match paved {
        Some(at) => {
            let bytes = assets::load_bytes(&at).await?;
            Some(paving(&landmark::paving::Paving::decode(&bytes).map_err(|e| error(&at, &e))?))
        }
        None => None,
    };
    landmarks.borrow_mut().arrived.push((level, mesh, pavement));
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
