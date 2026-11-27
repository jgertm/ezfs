//! Landmarks in the browser: the list of them, which level of each to
//! draw, and fetching the meshes. `landmark::index` says who owns a
//! landmark and how a level is chosen; this does it.
//!
//! A landmark is chosen as a terrain tile is: by the same eye, from how
//! many pixels a metre comes to at the nearest point of its bounds. Its
//! levels are fetched as tiles are, each under its digest, so that a
//! browser keeps it for good. The level wanted is drawn once it has
//! arrived; until then the nearest level that has, a coarser one first.
//! With nothing loaded the coarsest is fetched along with the one
//! wanted: it is a few kilobytes, and something to draw at once.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use landmark::index::{Entry, Index};
use landmark::mesh::{Model, paint};
use landmark::paint::Sheet;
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
    /// The sheets of pavement and paint, by landmark: those that have
    /// arrived and are not yet in the renderer, those in it, those on
    /// their way and those that could not be had.
    sheets_arrived: Vec<(usize, render::paint::Sheet)>,
    sheets_held: HashSet<usize>,
    sheets_in_flight: HashSet<usize>,
    sheets_failed: HashSet<usize>,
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
        sheets_arrived: Vec::new(),
        sheets_held: HashSet::new(),
        sheets_in_flight: HashSet::new(),
        sheets_failed: HashSet::new(),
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
    /// The landmarks whose sheets of pavement and paint are laid on the
    /// ground, the nearest first, and those whose sheets to fetch.
    pub paints: Vec<usize>,
    pub fetch_paint: Vec<usize>,
}

/// The level of an entry to draw from `eye`, if any of it is large
/// enough to be drawn from there, and whether it is in sight. A level
/// follows from the distance alone, so that a landmark that comes into
/// sight is drawn at the level its shadow was cast from.
fn wanted(entry: &Entry, eye: &Eye) -> Option<(usize, bool)> {
    let focal = eye.pixels / (2.0 * (eye.fov_y / 2.0).tan());
    let distance = entry.distance(eye.position);
    let per_metre = focal / distance.max(1.0);
    let seen = eye.sees(entry.centre(), entry.radius);
    // Out of sight, it matters only for its shadow, which the farthest
    // cascade holds; and only if what it shades is in the picture, which
    // is never decided here: the cascades reach all round.
    let casts = distance <= SHADOW_REACH;
    (entry.visible(per_metre) && (seen || casts)).then(|| (entry.level(per_metre), seen))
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
        self.in_flight.is_empty() && self.arrived.is_empty() && self.sheets_in_flight.is_empty() && self.sheets_arrived.is_empty()
    }

    pub fn select(&self, eye: &Eye) -> Selection {
        let mut out = Selection { complete: true, ..Selection::default() };
        let mut painted: Vec<(f64, usize)> = Vec::new();
        for (n, entry) in self.index.landmarks.iter().enumerate() {
            let Some((level, seen)) = wanted(entry, eye) else { continue };
            // What it lays on the ground is drawn whenever any of it is.
            if seen && entry.paint.is_some() {
                if self.sheets_held.contains(&n) {
                    painted.push((entry.distance(eye.position), n));
                } else if !self.sheets_failed.contains(&n) {
                    out.fetch_paint.push(n);
                    out.complete = false;
                }
            }
            let held = |level: &usize| self.held.contains_key(&(n, *level));
            // The level wanted, or the nearest there is: a coarser one
            // rather than a finer.
            let nearest = (level..entry.levels.len()).find(held).or_else(|| (0..level).rev().find(held));
            if let Some(drawn) = nearest {
                if seen {
                    out.draws.push((n, drawn));
                }
                out.casters.push((n, drawn));
            }
            if nearest != Some(level) {
                let missing = !self.failed.contains(&(n, level));
                out.complete &= !missing;
                if missing {
                    out.fetch.push((n, level));
                }
                let coarsest = (n, entry.levels.len() - 1);
                if nearest.is_none() && coarsest.1 != level && !self.failed.contains(&coarsest) {
                    out.fetch.push(coarsest);
                }
            }
        }
        painted.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.paints = painted.into_iter().map(|(_, n)| n).collect();
        out
    }

    /// Hands the renderer the meshes that have arrived, notes what was
    /// drawn in `frame`, and drops what has not been drawn for a while.
    pub fn settle(&mut self, renderer: &mut render::Renderer, drawn: &[Level], frame: u64) {
        // A sheet is kept once it has arrived: a few hundred kilobytes
        // for an airport, and a flight comes back to where it began.
        for (n, sheet) in self.sheets_arrived.drain(..) {
            renderer.upload_paint(n as u64, sheet);
            self.sheets_held.insert(n);
        }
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

async fn fetch_sheet(landmarks: &Shared, n: usize) -> Result<(), JsValue> {
    let address = {
        let l = &landmarks.borrow().index.landmarks[n];
        let paint = l.paint.as_ref().ok_or_else(|| JsValue::from_str("a landmark without a sheet"))?;
        format!("{}?v={}", paint.path, paint.digest)
    };
    let bytes = assets::load_bytes(&address).await?;
    let sheet = Sheet::decode(&bytes).map_err(|e| JsValue::from_str(&format!("{address}: {e}")))?;
    let packed = sheet.packed();
    let sheet = render::paint::Sheet { origin: sheet.plan.origin(), east: sheet.plan.east(), north: sheet.plan.north(), bounds: packed.bounds, words: packed.words };
    landmarks.borrow_mut().sheets_arrived.push((n, sheet));
    Ok(())
}

/// Starts fetching the sheets of the landmarks `wanted` that are not on
/// their way.
pub fn request_paint(landmarks: &Shared, wanted: impl IntoIterator<Item = usize>) {
    for n in wanted {
        if !landmarks.borrow_mut().sheets_in_flight.insert(n) {
            continue;
        }
        let landmarks = landmarks.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let result = fetch_sheet(&landmarks, n).await;
            let mut l = landmarks.borrow_mut();
            l.sheets_in_flight.remove(&n);
            if result.is_err() {
                l.sheets_failed.insert(n);
            }
        });
    }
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
