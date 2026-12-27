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
use crate::platform::Error;

use crate::assets;
use crate::terrain_view::Eye;

/// The root of the list of landmarks, which comes in pages as they are
/// wanted: `landmark::index`, "The pages".
pub const INDEX: &str = "assets/landmarks/index.json";

/// A landmark of the list and one of its levels.
pub type Level = (usize, usize);

/// A level's key in the renderer.
pub fn key((landmark, level): Level) -> u64 {
    (landmark as u64) << 8 | level as u64
}

pub struct Landmarks {
    pub index: Index,
    /// Where each landmark comes in the order they are drawn in: the cell
    /// of the root's tree whose page it came in, and its place there. A
    /// landmark's number is by when its page came, which is another each
    /// time; where two surfaces meet, the order says which one is seen.
    order: Vec<(u32, u32)>,
    /// What each casts, as its path and the list say.
    casting: Vec<Casting>,
    /// Meshes that have arrived and are not yet in the renderer, with
    /// the pavement of an airport's level.
    arrived: Vec<(Level, render::PreparedLandmark, Option<(render::pavement::Mesh, Vec<Chunk>)>)>,
    /// Airports' far meshes that have arrived, with their far fields:
    /// each under the level one past the airport's last (`far_level`).
    arrived_far: Vec<(Level, render::pavement::Mesh, Vec<Chunk>)>,
    /// The levels of airports held without their pavement, which the
    /// far mesh drew all of when they were fetched (`far_covers`), and
    /// those whose pavement is on its way by itself.
    unpaved: ids::KeySet<Level>,
    paving_in_flight: ids::KeySet<Level>,
    /// Where each chunk of each level's pavement in the renderer is.
    paved: ids::KeyMap<Level, Vec<Chunk>>,
    /// Levels in the renderer, and the frame each was last drawn in.
    held: ids::KeyMap<Level, u64>,
    in_flight: ids::KeySet<Level>,
    /// Levels that could not be fetched or read; not asked for again.
    failed: ids::KeySet<Level>,
    /// The cells whose pages are on their way.
    pages_in_flight: HashSet<u32>,
    /// Whether the vegetation is drawn: without it, a page's trees are
    /// left out as it is put in the list.
    vegetation: bool,
}

pub type Shared = Rc<RefCell<Landmarks>>;

use index::Entry;

/// The index.
pub async fn open(vegetation: bool) -> Result<Shared, Error> {
    let json = assets::load_text(INDEX).await?;
    let index = Index::from_root_json(&json).map_err(|e| Error::from(&format!("{INDEX}: {e}")))?;
    Ok(Rc::new(RefCell::new(Landmarks {
        // The root's own come before every page's.
        order: (0..index.landmarks.len() as u32).map(|place| (0, place)).collect(),
        casting: index.landmarks.iter().map(|entry| Casting::of(entry, &index)).collect(),
        index,
        arrived: Vec::new(),
        arrived_far: Vec::new(),
        unpaved: Default::default(),
        paving_in_flight: Default::default(),
        paved: Default::default(),
        held: Default::default(),
        in_flight: Default::default(),
        failed: Default::default(),
        pages_in_flight: HashSet::new(),
        vegetation,
    })))
}

// The tiles of trees go where the last of their crowns has shrunk away.
const _: () = assert!(index::FAR_CROWN as f32 == render::FAR_CROWN && index::NEAR_CROWN as f32 == render::NEAR_CROWN && index::CLOSED_CROWN as f32 == render::CLOSED_CROWN && index::CLOSED_FAR as f32 == render::CLOSED_FAR);

/// How many of the cascades, the finest first, trees cast into: to 900 m.
const TREE_CASCADES: usize = 3;

/// Which cascades a landmark casts into and how: worked out once, when it
/// comes, because each frame asks it of every landmark for every cascade.
#[derive(Clone, Copy)]
struct Casting {
    /// How many cascades, the finest first: none for ground vegetation.
    cascades: usize,
    /// The widest texel, m (`Index::shadow_max_texel`).
    texel: f64,
    /// The finest level, for one that casts at its cascade's own level also
    /// where it is in sight (`Index::shadow_levels`).
    level: Option<usize>,
    wind_farm: bool,
    vegetation: bool,
}

impl Casting {
    fn of(entry: &Entry, index: &Index) -> Casting {
        let finest = &entry.levels[0].path;
        let vegetation = entry.is_vegetation();
        Casting {
            cascades: match vegetation {
                _ if entry.is_ground_vegetation() => 0,
                true => TREE_CASCADES,
                false => render::shadow::CASCADES,
            },
            texel: index.shadow_max_texel.get(finest).copied().unwrap_or(f64::INFINITY),
            level: index.shadow_levels.get(finest).copied(),
            wind_farm: entry.is_wind_farm(),
            vegetation,
        }
    }
}

/// What to draw this frame, and what would make it better.
#[derive(Default)]
pub struct Selection {
    pub draws: Vec<Level>,
    /// What casts a shadow into the picture, in sight or not: every
    /// landmark that can shade a cascade (`casters`), at the level it is
    /// drawn at when in sight (`render::shadow`), and at each level of it
    /// in `cascaded`: what is kept in the renderer for the shadows, beside
    /// `draws`.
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
    /// would stand where its surface is not, and shade it. The index may
    /// explicitly nominate an aggregate caster whose outer hull agrees with
    /// the visible geometry (container tiers collapse their narrow seams),
    /// or give up this rule for the level the texel asks for.
    pub cascaded: [Vec<Level>; render::shadow::CASCADES],
    /// Levels to fetch, most wanted first.
    pub fetch: Vec<Level>,
    /// Cells whose pages of the list are wanted, most wanted first.
    pub pages: Vec<u32>,
    /// Whether every landmark in sight is drawn at the level it should be.
    pub complete: bool,
}

/// The pavement to draw this frame.
#[derive(Default)]
pub struct Pavement {
    /// A far mesh's come after its airport's others.
    pub draws: Vec<Run>,
    /// The levels it is drawn from, which are kept while they are.
    pub used: Vec<Level>,
    /// Levels a chunk in sight asks for that have not arrived.
    pub fetch: Vec<Level>,
    /// Whether every chunk in sight is drawn at the level it asks for.
    pub complete: bool,
}

/// Squares of a chunk that follow each other and are drawn at one level.
#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub level: Level,
    /// Which of the level's chunks.
    pub chunk: usize,
    /// The first square and the one after the last.
    pub squares: [usize; 2],
    /// The tile the chunk is cut from.
    pub tile: terrain::TileId,
    /// Whether the chunk is large enough in the picture to be drawn for
    /// its depth before the terrain (`DEPTH_SPAN`).
    pub depth: bool,
    /// Whether its airport's far mesh is drawn too, which it hands over to
    /// (pavement.wgsl, `far_share`).
    pub far: bool,
    /// Its airport's far mesh, if it has arrived.
    pub field: Option<Level>,
}

/// A chunk of an airport's pavement: the finest terrain tile it is cut
/// from and which block of it (`landmark::paving::BLOCK`), a sphere about
/// it, and its squares.
#[derive(Clone, Debug)]
pub struct Chunk {
    pub tile: terrain::TileId,
    pub block: u32,
    pub centre: glam::DVec3,
    pub radius: f64,
    pub squares: Vec<Square>,
}

/// A square of a chunk (`landmark::paving::SQUARE`): a sphere about it.
/// One with no pavement has no triangles.
#[derive(Clone, Copy, Debug)]
pub struct Square {
    pub centre: glam::DVec3,
    pub radius: f64,
    pub triangles: u32,
}

/// How far an edge of pavement may be pushed out beyond its chunk's
/// vertices for its blur to be drawn, m: a pixel's footprint where a
/// chunk is still in sight (`landmark_paving`).
const PUSHED: f64 = 64.0;

/// How wide, rad, a chunk of pavement must seem from the eye to be drawn
/// for its depth before the terrain (`render::Draw::PavementDepth`), so
/// that the terrain it covers is not shaded: a draw more for each chunk,
/// worth it where a chunk fills much of the picture, as those about an
/// aircraft on or over its airport do, and not for an airport seen from
/// afar, whose chunks are a few pixels of a draw each.
const DEPTH_SPAN: f64 = 0.5;

/// An airport's far mesh's level: one past its last (`fetch`).
pub fn far_level(index: &Index, n: usize) -> Option<Level> {
    let levels = &index.landmarks[n].levels;
    levels.first()?.pavement.as_ref()?.far.as_ref()?;
    Some((n, levels.len()))
}

/// How far wrong the footprints of a chunk's pixels worked out here may
/// be, as a factor: the eye's height over the chunk's ground taken as
/// over its middle, a pixel's angle as at the middle of the picture.
const FOOTPRINT_SLACK: f64 = 2.0;

/// The footprint of a pixel on flat ground `distance` from the eye, along
/// the view and across it, m: `angle` a pixel, `height` the eye's above
/// the ground.
fn footprints(angle: f64, distance: f64, height: f64) -> (f64, f64) {
    let across = angle * distance;
    (across * (distance / height.max(1.0)).max(1.0), across)
}

/// What `far_share` in pavement.wgsl says of footprints along and
/// across: 0 where none of the pavement is the far mesh's, 1 where all.
fn far_share(along: f64, across: f64) -> f64 {
    let step = |a: f64, b: f64, x: f64| ((x - a) / (b - a)).clamp(0.0, 1.0);
    step(4.0 * render::pavement::FAR_SIDE, 8.0 * render::pavement::FAR_SIDE, along)
        * step(0.5 * render::pavement::FAR_ACROSS, render::pavement::FAR_ACROSS, across)
}

/// How many frames a level may go undrawn before its mesh is dropped.
const KEEP_FRAMES: u64 = 600;

impl Landmarks {
    /// How many levels are on their way: for the telemetry.
    pub fn waited_for(&self) -> usize {
        self.in_flight.len()
    }

    /// Whether nothing is on its way.
    pub fn is_idle(&self) -> bool {
        self.in_flight.is_empty() && self.paving_in_flight.is_empty() && self.arrived.is_empty() && self.arrived_far.is_empty() && self.pages_in_flight.is_empty()
    }

    /// Whether landmark `n` casts into cascade `k`, of texels `texel` m
    /// wide, at all: not ground vegetation; trees only into the three
    /// finest, to 900 m; and not into a cascade whose texel is wider
    /// than its list allows (`Index::shadow_max_texel`).
    pub fn casts_in(&self, n: usize, k: usize, texel: f64) -> bool {
        k < self.casting[n].cascades && texel <= self.casting[n].texel
    }

    /// What to draw from `eye`, and what casts a shadow into the
    /// cascades seen from `casting` (`casters::views`), which are
    /// `cascades`.
    /// `ground` is the ground drawn this frame (`terrain_view::ground`),
    /// whose horizon hides a landmark beyond it.
    pub fn select(&self, eye: &Eye, ground: &std::sync::Arc<scene::Ground>, casting: &[scene::View], cascades: &[render::shadow::Cascade; render::shadow::CASCADES]) -> Selection {
        let status = |n: usize, level: usize| {
            if self.held.contains_key(&(n, level)) {
                scene::Status::Ready
            } else if self.failed.contains(&(n, level)) {
                scene::Status::Failed
            } else {
                scene::Status::Missing
            }
        };
        let tree = index::Tree { index: &self.index, status, only: None };
        let view = scene::View { ground: Some(ground.clone()), ..eye.view() };
        let seen = scene::traverse(&tree, &view, FLAT_ENOUGH, scene::Limits::default());
        // A cascade's view looks only at what casts into it or the next
        // finer: the renderer judges a caster by its sphere, wider than its
        // box here. So no low plant is waited for, and the coarsest views
        // pass over the trees.
        let cast: Vec<_> = casting
            .iter()
            .enumerate()
            .map(|(k, view)| {
                let shadow_tree = index::Tree {
                    index: &self.index,
                    status: |n: usize, level: usize| {
                        let entry = &self.index.landmarks[n];
                        if self.casting[n].wind_farm && !entry.visible(eye.pixels_per_metre(entry.centre(), entry.radius)) {
                            scene::Status::Absent
                        } else {
                            status(n, level)
                        }
                    },
                    only: Some(&|n| k <= self.casting[n].cascades && self.casting[n].cascades > 0),
                };
                scene::traverse(&shadow_tree, view, FLAT_ENOUGH, scene::Limits::default())
            })
            .collect();
        // In an order that does not depend on which page came first.
        let order = |&(n, level): &Level| (self.order[n], level);
        let mut draws = seen.draws;
        draws.sort_unstable_by_key(order);
        // Trees cast into the finer cascades alone (`casts_in`). A tile of
        // them beyond the last of those casts nothing unless a cascade sees
        // it: far off, a region has hundreds of them. Twice its reach holds
        // its corners.
        let reach = 2.0 * cascades[TREE_CASCADES - 1].reach;
        let casts = |&&(n, _): &&Level| {
            let entry = &self.index.landmarks[n];
            !self.casting[n].vegetation || (entry.centre() - eye.position).length() - entry.radius < reach
        };
        let mut casters: Vec<Level> = draws.iter().filter(casts).chain(cast.iter().flat_map(|c| &c.draws)).copied().collect();
        casters.sort_unstable_by_key(order);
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
                .filter(|&&(n, _)| self.casts_in(n, k, texel))
                .map(|&(n, seen)| {
                    let entry = &self.index.landmarks[n];
                    let aggregate = self.casting[n].level;
                    if aggregate.is_none() && draws.binary_search_by_key(&order(&(n, seen)), order).is_ok() && !inside_finer(n) {
                        return (n, seen);
                    }
                    let wanted = entry.level(1.0 / texel).max(seen).max(aggregate.unwrap_or(0));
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
            levels.sort_unstable_by_key(order);
            levels.dedup();
            levels
        });
        casters.extend(cascaded.iter().flatten().copied());
        casters.sort_unstable_by_key(order);
        casters.dedup();
        let mut wanted: Vec<scene::Want<index::Item>> = seen.fetch.into_iter().chain(cast.into_iter().flat_map(|c| c.fetch)).collect();
        wanted.sort_by_key(|want| match want.id {
            index::Item::Landmark(n) => n,
            index::Item::Cell(_) => u32::MAX,
        });
        let mut pages: Vec<u32> = Vec::new();
        for want in wanted {
            match want.id {
                index::Item::Landmark(n) if !fetch.contains(&(n as usize, want.level)) => fetch.push((n as usize, want.level)),
                index::Item::Cell(n) if !pages.contains(&n) => pages.push(n),
                _ => {}
            }
        }
        for level in coarser {
            if !fetch.contains(&level) {
                fetch.push(level);
            }
        }
        Selection { draws, casters, cascaded, fetch, pages, complete }
    }

    /// Drops every mesh that was not drawn in `frame`: see `prune` in
    /// lib.rs.
    pub fn prune(&mut self, renderer: &mut render::Renderer, frame: u64) {
        let (paved, unpaved) = (&mut self.paved, &mut self.unpaved);
        self.held.retain(|&level, last| {
            let keep = *last == frame;
            if !keep {
                renderer.drop_landmark(key(level));
                paved.remove(&level);
                unpaved.remove(&level);
            }
            keep
        });
    }

    /// The pavement drawn, for the counts (`perf::Counts::pavement`): for
    /// each airport and level, `<airport> <level> draws` and
    /// `<airport> <level> triangles`.
    pub fn pavement_tally(&self, paving: &Pavement) -> std::collections::BTreeMap<String, u64> {
        let mut out = std::collections::BTreeMap::new();
        for &Run { level: (n, level), chunk, squares: [first, end], .. } in &paving.draws {
            let entry = &self.index.landmarks[n];
            let name = &entry.name;
            let triangles = self.paved.get(&(n, level)).and_then(|c| c.get(chunk)).map_or(0, |c| c.squares[first..end].iter().map(|s| s.triangles as u64).sum());
            let level = if level == entry.levels.len() { "far".to_string() } else { level.to_string() };
            *out.entry(format!("{name} {level} draws")).or_insert(0) += 1;
            *out.entry(format!("{name} {level} triangles")).or_insert(0) += triangles;
        }
        out
    }

    /// The squares of pavement of the airports drawn that are in sight and
    /// at least a pixel across, each at its own level: the level its tolerance would be at the
    /// square's nearest point were the square a landmark of its own
    /// (`Entry::level`), so that the far end of an airport seen from a
    /// runway's final is drawn as coarsely as the near end is finely.
    /// Every level is cut into squares along the same cells of the finest
    /// tiles of the terrain, so a square of one level stands in for the
    /// same one of another. Squares that follow each other at one level are
    /// one draw (`Run`). Where they meet, the two outlines differ by less than
    /// the coarser tolerance, under a pixel, and a skirt down each side
    /// closes the difference in height. What the coarser level
    /// leaves out has faded out in the finer by then (`pavement.wgsl`),
    /// the pixel's footprint on the ground being no less than at the
    /// square's nearest point. A square whose level has not arrived is
    /// drawn at the nearest that has, a coarser one first, and the level
    /// is fetched.
    ///
    /// An airport's far mesh is fetched with the first of its pavement in
    /// sight, and drawn after the rest, each chunk of it where some
    /// pixel of it may draw its far field (pavement.wgsl, `far_share`);
    /// a chunk of a level is left out where the far mesh draws all of it.
    /// Each is judged by the footprints of a pixel at its nearest and
    /// farthest points, with `FOOTPRINT_SLACK`.
    ///
    /// An airport none of whose pavement has come is judged whole
    /// (`far_covers`): its level's pavement is fetched unless the far
    /// mesh draws all of the airport.
    pub fn pavement(&self, drawn: &[Level], view: &scene::View, forced: Option<usize>, far: bool) -> Pavement {
        let mut out = Pavement { complete: true, ..Pavement::default() };
        let angle = 1.0 / view.focal;
        // The footprints along and across at a sphere's nearest and
        // farthest points, from the eye's height over its middle.
        let reach = |centre: glam::DVec3, radius: f64| {
            let height = (view.eye - centre).dot(centre.normalize()).abs();
            let distance = centre.distance(view.eye);
            (footprints(angle, (distance - radius).max(1.0), height), footprints(angle, distance + radius, height))
        };
        for &(n, _) in drawn {
            let entry = &self.index.landmarks[n];
            if entry.levels.iter().all(|l| l.pavement.is_none()) {
                continue;
            }
            // A level forced, or the far field left out, draws the levels alone.
            let far = far_level(&self.index, n).filter(|_| far && forced.is_none());
            let far_chunks = far.and_then(|level| self.paved.get(&level));
            let field = far.filter(|_| far_chunks.is_some());
            let mut in_sight = false;
            let loaded: Vec<(usize, &Vec<Chunk>)> = (0..entry.levels.len()).filter_map(|l| self.paved.get(&(n, l)).map(|c| (l, c))).collect();
            // Each block's chunk at each loaded level, and a sphere about
            // all of them.
            let mut tiles: HashMap<(terrain::TileId, u32), (glam::DVec3, f64, Vec<(usize, usize)>)> = HashMap::new();
            for &(l, chunks) in &loaded {
                for (k, c) in chunks.iter().enumerate() {
                    let t = tiles.entry((c.tile, c.block)).or_insert((c.centre, 0.0, Vec::new()));
                    t.1 = t.1.max(c.radius + c.centre.distance(t.0));
                    t.2.push((l, k));
                }
            }
            let mut tiles: Vec<_> = tiles.into_iter().collect();
            tiles.sort_unstable_by_key(|(tile, _)| *tile);
            if loaded.is_empty() {
                let (centre, radius) = (entry.centre(), entry.radius);
                let sphere = scene::Volume::sphere(centre, radius + PUSHED);
                if view.sees(&sphere) && 2.0 * radius * view.pixels_per_metre(&sphere) >= index::SPECK {
                    in_sight = true;
                    if !self.far_covers(n, view, forced, far.is_some()) {
                        for &level in drawn.iter().filter(|&&(m, l)| m == n && entry.levels[l].pavement.is_some() && !self.failed.contains(&(m, l))) {
                            out.complete = false;
                            out.fetch.push(level);
                        }
                    }
                }
            }
            for ((tile, _), (centre, radius, at)) in tiles {
                // In sight and at least a pixel across, as a landmark must
                // be (`landmark::index::SPECK`).
                let seen = |centre: glam::DVec3, radius: f64| {
                    let sphere = scene::Volume::sphere(centre, radius + PUSHED);
                    view.sees(&sphere) && 2.0 * radius * view.pixels_per_metre(&sphere) >= index::SPECK
                };
                if !seen(centre, radius) {
                    continue;
                }
                in_sight = true;
                // All of it the far mesh's.
                if far_chunks.is_some() {
                    let ((along, across), _) = reach(centre, radius);
                    if far_share(along / FOOTPRINT_SLACK, across / FOOTPRINT_SLACK) >= 1.0 {
                        continue;
                    }
                }
                let depth = 2.0 * radius / (centre.distance(view.eye) - radius).max(1.0) >= DEPTH_SPAN;
                let mut run: Option<Run> = None;
                for square in 0..SQUARES * SQUARES {
                    // The levels that have pavement in the square, and a
                    // sphere about all of it.
                    let of = |l: usize, k: usize| self.paved[&(n, l)][k].squares[square];
                    let has = || at.iter().copied().filter(|&(l, k)| of(l, k).triangles > 0);
                    let Some((l, k)) = has().next() else { continue };
                    let centre = of(l, k).centre;
                    let radius = has().map(|(l, k)| of(l, k)).fold(0.0, |radius: f64, s| radius.max(s.radius + s.centre.distance(centre)));
                    let all_far = far_chunks.is_some() && {
                        let ((along, across), _) = reach(centre, radius);
                        far_share(along / FOOTPRINT_SLACK, across / FOOTPRINT_SLACK) >= 1.0
                    };
                    if all_far || !seen(centre, radius) {
                        out.draws.extend(run.take());
                        continue;
                    }
                    let want = forced.map_or_else(|| entry.level(view.pixels_per_metre(&scene::Volume::sphere(centre, radius))), |l| l.min(entry.levels.len() - 1));
                    // A level that has arrived with nothing in this square
                    // leaves it out: what pavement there is there is too
                    // thin to draw.
                    if self.paved.contains_key(&(n, want)) && !has().any(|(l, _)| l == want) {
                        continue;
                    }
                    let (level, chunk) = has().min_by_key(|&(l, _)| if l >= want { (0, l - want) } else { (1, want - l) }).expect("a level has the square");
                    // Until the level wanted arrives, or for good if it
                    // cannot be had, the nearest that has.
                    if level != want && entry.levels[want].pavement.is_some() && !self.failed.contains(&(n, want)) {
                        out.complete = false;
                        if !out.fetch.contains(&(n, want)) {
                            out.fetch.push((n, want));
                        }
                    }
                    match &mut run {
                        Some(run) if run.level == (n, level) => run.squares[1] = square + 1,
                        _ => out.draws.extend(run.replace(Run { level: (n, level), chunk, squares: [square, square + 1], tile, depth, far: far_chunks.is_some(), field })),
                    }
                    if !out.used.contains(&(n, level)) {
                        out.used.push((n, level));
                    }
                }
                out.draws.extend(run);
            }
            let Some(far) = far.filter(|_| in_sight) else { continue };
            match far_chunks {
                Some(chunks) => {
                    out.used.push(far);
                    for (k, c) in chunks.iter().enumerate() {
                        let sphere = scene::Volume::sphere(c.centre, c.radius + PUSHED);
                        if !view.sees(&sphere) {
                            continue;
                        }
                        let (_, (along, across)) = reach(c.centre, c.radius);
                        if far_share(along * FOOTPRINT_SLACK, across * FOOTPRINT_SLACK) > 0.0 {
                            out.draws.push(Run { level: far, chunk: k, squares: [0, c.squares.len()], tile: c.tile, depth: false, far: false, field: Some(far) });
                        }
                    }
                }
                None if !self.failed.contains(&far) => {
                    out.complete = false;
                    out.fetch.push(far);
                }
                None => {}
            }
        }
        out
    }

    /// Whether an airport's far mesh draws all of its pavement from
    /// `view`, by the footprints of a pixel at the nearest point of the
    /// airport: its levels are then fetched without their pavement
    /// (`request`). Not where the far mesh is left out, a level is
    /// forced or the far mesh cannot be had.
    pub fn far_covers(&self, n: usize, view: &scene::View, forced: Option<usize>, far: bool) -> bool {
        let Some(level) = far_level(&self.index, n).filter(|level| far && forced.is_none() && !self.failed.contains(level)) else { return false };
        let _ = level;
        let entry = &self.index.landmarks[n];
        let centre = entry.centre();
        let height = (view.eye - centre).dot(centre.normalize()).abs();
        let (along, across) = footprints(1.0 / view.focal, (centre.distance(view.eye) - entry.radius).max(1.0), height);
        far_share(along / FOOTPRINT_SLACK, across / FOOTPRINT_SLACK) >= 1.0
    }

    /// Hands the renderer the meshes that have arrived, notes what was
    /// drawn in `frame`, and drops what has not been drawn for a while.
    pub fn settle(&mut self, renderer: &mut render::Renderer, drawn: &[Level], frame: u64) {
        // Keep terrain and ordinary landmark uploads moving during a turn
        // into a forest. Each tree batch fits individually (asset test).
        let mut budget = 256 * 1024usize;
        let mut deferred = Vec::new();
        for (level, mesh, pavement) in self.arrived.drain(..) {
            if Entry::is_vegetation(&self.index.landmarks[level.0]) {
                if mesh.bytes > budget && budget < 256 * 1024 {
                    deferred.push((level, mesh, pavement));
                    continue;
                }
                budget = budget.saturating_sub(mesh.bytes);
                self.in_flight.remove(&level);
            }
            if mesh.of_trees() && !renderer.has_trees() {
                renderer.upload_trees(&tree_kinds());
            }
            renderer.upload_landmark(key(level), mesh);
            match pavement {
                Some((pavement, chunks)) => {
                    renderer.upload_pavement(key(level), &pavement);
                    self.paved.insert(level, chunks);
                }
                None if self.index.landmarks[level.0].levels[level.1].pavement.is_some() => {
                    self.unpaved.insert(level);
                }
                None => {}
            }
            self.held.insert(level, frame);
        }
        self.arrived = deferred;
        for (level, mesh, chunks) in self.arrived_far.drain(..) {
            if !crate::held::wants_pavement(&self.held, level, self.index.landmarks[level.0].levels.len()) {
                continue;
            }
            renderer.upload_pavement(key(level), &mesh);
            self.paved.insert(level, chunks);
            self.unpaved.remove(&level);
            self.held.insert(level, frame);
        }
        for level in drawn {
            self.held.insert(*level, frame);
        }
        let (paved, unpaved) = (&mut self.paved, &mut self.unpaved);
        self.held.retain(|&level, last| {
            let keep = frame - *last <= KEEP_FRAMES;
            if !keep {
                renderer.drop_landmark(key(level));
                paved.remove(&level);
                unpaved.remove(&level);
            }
            keep
        });
    }
}

/// The vertices of a mesh as the renderer takes them.
fn vertices(mesh: &landmark::mesh::Mesh) -> Vec<render::landmark::Vertex> {
    mesh.vertices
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
        .collect()
}

fn placements(placements: &[landmark::mesh::Placement]) -> Vec<render::landmark::Placement> {
    let place = |(n, p): (usize, &landmark::mesh::Placement)| render::landmark::Placement { translation: p.translation.to_array(), rotation: p.rotation.to_array(), scale: p.scale.to_array(), ordinal: n as u32 };
    placements.iter().enumerate().map(place).collect()
}

/// Each kind of tree as the renderer takes it, in the order of `Kind::ALL`.
fn tree_kinds() -> Vec<render::landmark::TreeKind> {
    use landmark::trees::{Kind, Leaves, shapes};
    let kind = |kind: Kind| render::landmark::TreeKind {
        shapes: shapes(kind).into_iter().map(|shape| render::landmark::TreeShape { vertices: vertices(&shape.mesh), indices: shape.mesh.indices, error: shape.error }).collect(),
        leaves: match kind.form().leaves {
            Leaves::Lumps => render::landmark::Leaves::Lumps,
            Leaves::Layers(n) => render::landmark::Leaves::Layers(n),
            Leaves::Fronds => render::landmark::Leaves::Fronds,
        },
    };
    Kind::ALL.into_iter().map(kind).collect()
}

/// A landmark's file at one level, as the renderer takes it.
pub(crate) fn prepared(bytes: &[u8], copies: Option<&index::Copies>, airport: bool, tolerance: f32) -> Result<render::PreparedLandmark, String> {
    if !bytes.starts_with(&landmark::trees::MAGIC) {
        return Ok(render::PreparedLandmark::new(mesh(&index::placed(bytes, copies)?, airport)?, tolerance));
    }
    let trees = landmark::trees::Trees::decode(bytes)?;
    let planted = trees.planted();
    Ok(render::PreparedLandmark::trees(render::landmark::Trees {
        origin: planted.origin,
        placements: placements(&planted.placements),
        stands: planted.stands.iter().map(|stand| (stand.kind as usize, stand.count)).collect(),
        halved: trees.halved,
        closed: trees.closed,
    }))
}

/// A mesh as the renderer takes it.
fn mesh(level: &PlacedLevel, airport: bool) -> Result<render::landmark::Mesh, String> {
    let mesh = level.mesh();
    if mesh.lines.len() > render::landmark::MAX_LINES {
        return Err(format!("{} lines; the renderer draws {}", mesh.lines.len(), render::landmark::MAX_LINES));
    }
    Ok(render::landmark::Mesh {
        airport,
        placements: placements(&level.placements),
        origin: mesh.origin,
        vertices: vertices(&mesh),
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

/// The squares along a side of a chunk's tile.
const SQUARES: usize = 256 / landmark::paving::SQUARE as usize;

/// Which square of its chunk a place in the tile's grid is in: along a
/// Z-order curve, so that squares near each other follow each other.
fn square_at(east: f32, north: f32) -> usize {
    let along = |x: f32| ((x / landmark::paving::SQUARE as f32) as usize).min(SQUARES - 1);
    let (x, y) = (along(east), along(north));
    (0..SQUARES.ilog2()).map(|bit| (x >> bit & 1) << (2 * bit) | (y >> bit & 1) << (2 * bit + 1)).sum()
}

/// The parts along a side of a square (`render::pavement::Part`): about
/// 80 m each. Chosen.
const PARTS: usize = 4;

/// Which part of its square a place in the tile's grid is in.
fn part_at(east: f32, north: f32) -> usize {
    let along = |x: f32| (x / (landmark::paving::SQUARE as f32 / PARTS as f32)) as usize % PARTS;
    along(north) * PARTS + along(east)
}

/// The `cap` of a vertex at the foot of a skirt (pavement.wgsl, `vs`).
const SKIRT: f32 = -1.0;

/// The sides of a triangle that lie on a side of its square, as pairs of
/// its corners.
fn sides(corners: &[landmark::paving::Vertex; 3], middle: [f32; 2]) -> impl Iterator<Item = [usize; 2]> {
    let square = landmark::paving::SQUARE as f32;
    let on = move |v: &landmark::paving::Vertex, axis: usize, side: f32| (v.grid[axis] - ((middle[axis] / square).floor() + side) * square).abs() < 1e-3;
    let corners = *corners;
    [[0, 1], [1, 2], [2, 0]].into_iter().filter(move |pair| [(0, 0.0), (0, 1.0), (1, 0.0), (1, 1.0)].iter().any(|&(axis, side)| pair.iter().all(|&k| on(&corners[k], axis, side))))
}

/// A level of an airport's pavement as the renderer takes it, and
/// where its chunks and their squares are. A far mesh's chunks are
/// `whole`: of one square.
fn paving(paving: &landmark::paving::Paving, whole: bool) -> (render::pavement::Mesh, Vec<Chunk>) {
    const _: () = assert!(landmark::paving::Vertex::BYTES == render::pavement::VERTEX_BYTES);
    let count = if whole { 1 } else { SQUARES * SQUARES };
    let (meshes, chunks) = paving
        .chunks
        .iter()
        .map(|c| {
            // Each square's triangles in the file's order, the paint last;
            // those of them that are the pavement's own, no fringe's; and
            // its skirt.
            let mut squares: Vec<[Vec<u32>; 3]> = vec![Default::default(); count];
            // How many of each square's triangles are pavement, not paint.
            let mut paved = vec![0; count];
            let mut vertices = c.vertices.clone();
            // Each corner again, which the shader lowers (pavement.wgsl,
            // `SKIRT_PIXELS`).
            let mut lowered: HashMap<u32, u32> = HashMap::new();
            for (n, triangle) in c.indices.chunks_exact(3).enumerate() {
                let corners = [0, 1, 2].map(|k| c.vertices[triangle[k] as usize]);
                let middle = [0, 1].map(|axis| corners.iter().map(|v| v.grid[axis]).sum::<f32>() / 3.0);
                let square = if whole { 0 } else { square_at(middle[0], middle[1]) };
                let [all, body, skirt] = &mut squares[square];
                all.extend(triangle);
                paved[square] += (3 * n < c.paint as usize) as usize;
                if 3 * n >= c.paint as usize || corners.iter().any(|v| v.push != [0.0; 3]) {
                    continue;
                }
                body.extend(triangle);
                for side in sides(&corners, middle).filter(|_| !whole) {
                    let [a, b] = side.map(|k| triangle[k]);
                    let [below_a, below_b] = [a, b].map(|top| {
                        *lowered.entry(top).or_insert_with(|| {
                            let v = c.vertices[top as usize];
                            vertices.push(landmark::paving::Vertex { cap: SKIRT, ..v });
                            vertices.len() as u32 - 1
                        })
                    });
                    skirt.extend([a, below_a, b, b, below_a, below_b]);
                }
            }
            // The triangles near each other follow each other: the pavement's,
            // then the paint's over it, as they were but for their order. Not
            // a far mesh's, each as long as the airport.
            let place = |triangle: &[u32]| {
                let middle = [0, 1].map(|axis| triangle.iter().map(|&i| vertices[i as usize].grid[axis]).sum::<f32>() / 3.0);
                part_at(middle[0], middle[1])
            };
            let mut parts: Vec<Vec<(usize, usize)>> = vec![Vec::new(); count];
            for (([all, ..], paved), parts) in squares.iter_mut().zip(&paved).zip(&mut parts).filter(|_| !whole) {
                let mut triangles: Vec<(usize, [u32; 3])> = all.chunks_exact(3).enumerate().map(|(n, t)| (place(t) + if n < *paved { 0 } else { PARTS * PARTS }, [t[0], t[1], t[2]])).collect();
                triangles.sort_by_key(|(part, _)| *part);
                *all = triangles.iter().flat_map(|t| t.1).collect();
                *parts = triangles.chunk_by(|a, b| a.0 == b.0).scan(0, |at, part| { let from = *at; *at += 3 * part.len(); Some((from, *at)) }).collect();
            }
            let spheres: Vec<Square> = squares
                .iter()
                .map(|[all, ..]| {
                    let corners = || all.iter().map(|&i| glam::Vec3::from_array(vertices[i as usize].position));
                    let (low, high) = corners().fold((glam::Vec3::INFINITY, glam::Vec3::NEG_INFINITY), |(low, high), p| (low.min(p), high.max(p)));
                    let centre = if all.is_empty() { glam::Vec3::ZERO } else { (low + high) / 2.0 };
                    let radius = corners().map(|p| p.distance(centre)).fold(0.0, f32::max);
                    Square { centre: c.origin + centre.as_dvec3(), radius: radius as f64, triangles: (all.len() / 3) as u32 }
                })
                .collect();
            let mut indices: Vec<u32> = Vec::with_capacity(2 * c.indices.len());
            let [all, body, skirts] = [0, 1, 2].map(|list| {
                let mut at = vec![indices.len() as u32];
                for square in &squares {
                    indices.extend(&square[list]);
                    at.push(indices.len() as u32);
                }
                at
            });
            let vertical = c.origin.normalize().as_vec3();
            let sphere = |of: &[u32]| {
                let held = render::shadow::Bounds::about(of.iter().map(|&i| glam::Vec3::from_array(vertices[i as usize].position)), vertical);
                // Pushed level where it is, a thousandth off the chunk's level
                // six kilometres from its origin.
                let rise = PUSHED as f32 * 1e-3;
                render::shadow::Bounds { radius: held.radius + PUSHED as f32, low: held.low - rise, high: held.high + rise, ..held }
            };
            let about = squares.iter().map(|[all, ..]| sphere(all)).collect();
            let parts = squares.iter().zip(&parts).zip(&all).map(|(([list, ..], parts), start)| parts.iter().map(|&(from, to)| render::pavement::Part { end: start + to as u32, about: sphere(&list[from..to]) }).collect()).collect();
            let grid_per_metre = grid_per_metre(&c.vertices);
            let chunk = render::pavement::Chunk { origin: c.origin, vertices: landmark::paving::vertex_bytes(&vertices), indices, all, body, skirts, squares: about, parts, grid_per_metre };
            (chunk, Chunk { tile: c.tile, block: c.block, centre: c.origin, radius: c.radius, squares: spheres })
        })
        .unzip();
    (render::pavement::Mesh { below: 0.0, field: None, chunks: meshes }, chunks)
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

/// An airport's far field as the renderer takes it.
fn field(far: &landmark::paving::far::FarField) -> Result<render::pavement::Field, String> {
    if far.texel as f32 != render::pavement::FAR_TEXEL {
        return Err(format!("a far field of {} m texels; the renderer reads {} m", far.texel, render::pavement::FAR_TEXEL));
    }
    Ok(render::pavement::Field {
        origin: far.plan.origin(),
        east: far.plan.east().as_vec3().to_array(),
        north: far.plan.north().as_vec3().to_array(),
        west: far.west as f32,
        south: far.south as f32,
        texel: far.texel as f32,
        width: far.width,
        height: far.height,
        levels: far.levels.clone(),
    })
}

/// Fetches an airport's far mesh and its far field (`far_level`).
async fn fetch_far(landmarks: &Shared, level: Level) -> Result<(), Error> {
    let far = {
        let l = landmarks.borrow();
        l.index.landmarks[level.0].levels[0].pavement.as_ref().and_then(|p| p.far.clone()).ok_or_else(|| Error::from("no far field"))?
    };
    let (field_at, mesh_at) = (format!("{}?v={}", far.field, far.field_digest), format!("{}?v={}", far.mesh, far.mesh_digest));
    let field = assets::load_decoded(&field_at, |bytes| field(&landmark::paving::far::FarField::decode(&bytes).map_err(|e| e.to_string())?)).await?;
    let (mut mesh, chunks) = load_paving(&mesh_at, true).await?;
    mesh.field = Some(field);
    landmarks.borrow_mut().arrived_far.push((level, mesh, chunks));
    Ok(())
}

/// Fetches the pavement at `at` as the renderer takes it (`paving`).
async fn load_paving(at: &str, whole: bool) -> Result<(render::pavement::Mesh, Vec<Chunk>), Error> {
    assets::load_decoded(at, move |bytes| Ok(paving(&landmark::paving::Paving::decode(&bytes).map_err(|e| e.to_string())?, whole))).await
}

/// Fetches the pavement of a level held without it (`Landmarks::unpaved`).
async fn fetch_paving(landmarks: &Shared, level: Level) -> Result<(), Error> {
    let at = {
        let l = &landmarks.borrow().index.landmarks[level.0].levels[level.1];
        l.pavement.as_ref().map(|p| format!("{}?v={}", p.path, p.digest)).ok_or_else(|| Error::from("no pavement"))?
    };
    let (mesh, chunks) = load_paving(&at, false).await?;
    landmarks.borrow_mut().arrived_far.push((level, mesh, chunks));
    Ok(())
}

/// Fetches a level, with its pavement if it has any and `paved`.
async fn fetch(landmarks: &Shared, level: Level, paved: bool) -> Result<(), Error> {
    if landmarks.borrow().index.landmarks[level.0].levels.len() == level.1 {
        return fetch_far(landmarks, level).await;
    }
    let (address, copies, tolerance, airport, paved) = {
        let entry = &landmarks.borrow().index.landmarks[level.0];
        let l = &entry.levels[level.1];
        (format!("{}?v={}", l.path, l.digest), entry.copies.clone(), l.tolerance as f32, l.pavement.is_some(), l.pavement.as_ref().filter(|_| paved).map(|p| format!("{}?v={}", p.path, p.digest)))
    };
    let mesh = assets::load_decoded(&address, move |bytes| prepared(&bytes, copies.as_ref(), airport, tolerance)).await?;
    // An airport's pavement comes with its level, and is drawn with it.
    let pavement = match paved {
        Some(at) => Some(load_paving(&at, false).await?),
        None => None,
    };
    landmarks.borrow_mut().arrived.push((level, mesh, pavement));
    Ok(())
}

/// Starts fetching the pages of the list for the cells `wanted` that
/// are not on their way; each is put in the list as it comes.
pub fn request_pages(landmarks: &Shared, wanted: &[u32]) {
    for &n in wanted {
        let page = {
            let mut l = landmarks.borrow_mut();
            let cell = &l.index.cells[n as usize];
            match (&cell.page, cell.page_failed) {
                (Some(page), false) => {
                    let page = page.clone();
                    if !l.pages_in_flight.insert(n) {
                        continue;
                    }
                    page
                }
                _ => continue,
            }
        };
        let landmarks = landmarks.clone();
        crate::platform::spawn(async move {
            let address = format!("{}?v={}", page.path, page.digest);
            let result = assets::load_text(&address)
                .await
                .and_then(|json| index::Page::from_json(&json).map_err(|e| Error::from(&format!("{address}: {e}"))));
            let mut l = landmarks.borrow_mut();
            l.pages_in_flight.remove(&n);
            match result {
                Ok(page) => {
                    let vegetation = l.vegetation;
                    l.index.merge(n as usize, page, |entry| vegetation || !entry.is_vegetation());
                    let held = l.order.len();
                    let come = l.index.landmarks.len() - held;
                    let casting: Vec<_> = l.index.landmarks[held..].iter().map(|entry| Casting::of(entry, &l.index)).collect();
                    l.casting.extend(casting);
                    l.order.extend((0..come as u32).map(|place| (n, place)));
                }
                // A page that cannot be had is not waited for.
                Err(_) => l.index.cells[n as usize].page_failed = true,
            }
        });
    }
}

/// Starts fetching the levels `wanted` that are not on their way. A
/// level of an airport among `covered`, whose far mesh draws all of its
/// pavement (`Landmarks::far_covers`), comes without its pavement; the
/// pavement of a level held without it is fetched by itself once the
/// airport is no longer among them.
pub fn request(landmarks: &Shared, wanted: impl IntoIterator<Item = Level>, covered: &HashSet<usize>) {
    let mut slots = {
        let l = landmarks.borrow();
        2usize.saturating_sub(l.in_flight.iter().filter(|&&(n, _)| Entry::is_vegetation(&l.index.landmarks[n])).count())
    };
    for level in wanted {
        {
            let mut l = landmarks.borrow_mut();
            let tree_batch = Entry::is_vegetation(&l.index.landmarks[level.0]);
            if l.unpaved.contains(&level) && !covered.contains(&level.0) && !l.failed.contains(&level) {
                if l.paving_in_flight.insert(level) {
                    let landmarks = landmarks.clone();
                    crate::platform::spawn(async move {
                        let result = fetch_paving(&landmarks, level).await;
                        let mut l = landmarks.borrow_mut();
                        l.paving_in_flight.remove(&level);
                        if result.is_err() {
                            l.failed.insert(level);
                        }
                    });
                }
                continue;
            }
            if (tree_batch && slots == 0) || l.held.contains_key(&level) || !l.in_flight.insert(level) {
                continue;
            }
            slots -= usize::from(tree_batch);
        }
        let landmarks = landmarks.clone();
        let paved = !covered.contains(&level.0);
        crate::platform::spawn(async move {
            let result = fetch(&landmarks, level, paved).await;
            let mut l = landmarks.borrow_mut();
            if result.is_err() || !Entry::is_vegetation(&l.index.landmarks[level.0]) {
                l.in_flight.remove(&level);
            }
            if result.is_err() {
                l.failed.insert(level);
            }
        });
    }
}
