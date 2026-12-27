//! The land's colour in the browser: which tiles of it are loaded, which
//! each terrain tile is drawn with, and fetching more. `land` says what a
//! tile of it is; terrain.wgsl reads it. README, "The land's colour".
//!
//! The land's tiles are cut along the terrain's quadtree and indexed as
//! the terrain is (`terrain::Index`, with a root of its own), but only
//! down to a coarse level (10 in the Bay Area, 6 elsewhere): a terrain
//! tile is drawn with the tile of the land at its address or, below
//! those levels or until that one has come, the finest above it that
//! has. Each is put on the GPU for the page's date, its two nearest
//! months blended (`land::months_at`), and again when the date moves.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use land::LandTile;
use render::{LandDraw, TileDraw};
use terrain::{Fetch, Index, Item, Page, Presence, TileId};
use crate::platform::Error;

use crate::assets;
use crate::terrain_view;

/// The root of the land's index.
pub const INDEX: &str = "assets/land/land.json";

/// How many files may be on their way at once.
const MAX_IN_FLIGHT: usize = 8;

/// How many frames a tile may go undrawn before it is let go of.
const KEEP_FRAMES: u64 = 600;

/// How far the date may move, as a share of the way between two months'
/// middles (about a month), before the tiles are blended for it again:
/// about half a day.
const REBLEND: f32 = 1.0 / 60.0;

pub struct Land {
    index: Index,
    /// Tiles that have come and are not yet on the GPU.
    arrived: Vec<LandTile>,
    /// Tiles on the GPU: what each holds, for blending again, and the
    /// frame it was last drawn in.
    held: ids::KeyMap<TileId, (LandTile, u64)>,
    /// The months the tiles on the GPU are blended for.
    blended: Option<(usize, usize, f32)>,
    in_flight: HashSet<Item>,
    /// Addresses that could not be fetched or read; not asked for again.
    failed: HashSet<String>,
}

pub type Shared = Rc<RefCell<Land>>;

pub async fn open() -> Result<Shared, Error> {
    let json = assets::load_text(INDEX).await?;
    let index = Index::from_json(&json).map_err(|e| Error::from(&format!("{INDEX}: {e}")))?;
    Ok(Rc::new(RefCell::new(Land {
        index,
        arrived: Vec::new(),
        held: Default::default(),
        blended: None,
        in_flight: Default::default(),
        failed: Default::default(),
    })))
}

/// The key a tile of the land is put on the GPU under.
fn key(id: TileId) -> u64 {
    terrain_view::key(id)
}

/// How to draw terrain tile `on` with the land of `land`, a tile at its
/// level or above.
fn draw(on: TileId, land: TileId) -> LandDraw {
    let down = on.level - land.level;
    let scale = 1.0 / (1u32 << down) as f32;
    LandDraw {
        key: key(land),
        place: [scale, (on.x - (land.x << down)) as f32 * 256.0 * scale, (on.y - (land.y << down)) as f32 * 256.0 * scale],
    }
}

/// What a frame's terrain needs of the land.
#[derive(Default)]
pub struct Selection {
    /// Tiles to fetch, coarsest first.
    pub fetch: Vec<TileId>,
    /// The tiles drawn.
    pub drawn: Vec<TileId>,
    /// Whether every terrain tile is drawn with its own tile of the land.
    pub complete: bool,
}

impl Land {
    /// The months and the share between them that the tiles on the GPU
    /// are blended for (`land::months_at`).
    pub fn blended(&self) -> Option<(usize, usize, f32)> {
        self.blended
    }

    /// Has every tile blended again for the date of the next frame. A new
    /// scene's land is its own date's: within `REBLEND` of the scene
    /// before, it would keep that scene's.
    pub fn date_again(&mut self) {
        self.blended = None;
    }

    /// Whether nothing is on its way.
    pub fn is_idle(&self) -> bool {
        self.in_flight.is_empty() && self.arrived.is_empty()
    }

    /// Gives each terrain tile to draw its land.
    pub fn select(&self, draws: &mut [TileDraw]) -> Selection {
        let mut out = Selection { complete: true, ..Selection::default() };
        let deepest = self.index.deepest();
        for draw in draws {
            let on = terrain_view::tile(draw.key);
            let own = if on.level > deepest { on.ancestor(deepest) } else { on };
            // The finest tile of the land that could be there: below a
            // set's leaves there is none, and the one above is the tile.
            let wanted = (0..=own.level).rev().map(|level| own.ancestor(level)).find(|&id| !matches!(self.index.presence(id), Presence::Absent));
            if let Some(wanted) = wanted.filter(|id| !self.held.contains_key(id)) {
                let gone = self.index.towards(wanted).iter().all(|fetch| self.failed.contains(&fetch.address()));
                if !gone {
                    out.complete = false;
                    out.fetch.push(wanted);
                }
            }
            let held = (0..=own.level).rev().map(|level| own.ancestor(level)).find(|id| self.held.contains_key(id));
            if let Some(land) = held {
                draw.land = Some(self::draw(on, land));
                out.drawn.push(land);
            }
        }
        out.fetch.sort_by_key(|id| id.level);
        out.fetch.dedup();
        out
    }

    /// Puts what has come on the GPU for the date `utc`, blends what is
    /// held again if the date has moved, notes what was drawn in `frame`,
    /// and lets go of what has not been drawn for a while.
    pub fn settle(&mut self, renderer: &mut render::Renderer, drawn: &[TileId], frame: u64, utc: f64) {
        let months = land::months_at(utc);
        let moved = self.blended.is_none_or(|(a, b, t)| (a, b) != (months.0, months.1) || (t - months.2).abs() > REBLEND);
        if moved {
            for (id, (tile, _)) in &self.held {
                renderer.upload_land(key(*id), &tile.blend(months));
            }
            self.blended = Some(months);
        }
        let months = self.blended.unwrap_or(months);
        let mut waiting = Vec::new();
        for tile in self.arrived.drain(..) {
            if renderer.upload_land(key(tile.id), &tile.blend(months)) {
                self.held.insert(tile.id, (tile, frame));
            } else {
                waiting.push(tile);
            }
        }
        self.arrived = waiting;
        for id in drawn {
            if let Some((_, last)) = self.held.get_mut(id) {
                *last = frame;
            }
        }
        self.held.retain(|&id, (_, last)| {
            let keep = frame - *last <= KEEP_FRAMES;
            if !keep {
                renderer.drop_land(key(id));
            }
            keep
        });
    }

    /// Lets go of every tile not drawn in `frame`: see `prune` in lib.rs.
    pub fn prune(&mut self, renderer: &mut render::Renderer, frame: u64) {
        self.held.retain(|&id, (_, last)| {
            let keep = *last == frame;
            if !keep {
                renderer.drop_land(key(id));
            }
            keep
        });
    }
}

async fn fetch(land: &Shared, fetch: &Fetch) -> Result<(), Error> {
    let address = fetch.address();
    let error = |e: &dyn std::fmt::Display| Error::from(&format!("{address}: {e}"));
    match fetch.item {
        Item::Tile(id) => {
            let tile = assets::load_light(&address, |bytes| LandTile::decode(&bytes).map_err(|e| e.to_string())).await?;
            if tile.id != id {
                return Err(error(&"holds another tile"));
            }
            land.borrow_mut().arrived.push(tile);
        }
        Item::Page(root) => {
            let page = assets::load_light(&address, |bytes| Page::decode(&bytes).map_err(|e| e.to_string())).await?;
            if page.root != root {
                return Err(error(&"holds another page"));
            }
            land.borrow_mut().index.insert_page(page).map_err(|e| error(&e))?;
        }
    }
    Ok(())
}

/// Starts fetching what it takes to come by the `wanted` tiles, as far
/// as the limit on concurrent fetches allows.
pub fn request(land: &Shared, wanted: impl IntoIterator<Item = TileId>) {
    let start: Vec<Fetch> = {
        let l = land.borrow();
        let free = MAX_IN_FLIGHT.saturating_sub(l.in_flight.len());
        let mut seen = HashSet::new();
        wanted
            .into_iter()
            .flat_map(|id| l.index.towards(id))
            .filter(|fetch| seen.insert(fetch.item))
            .filter(|fetch| !l.in_flight.contains(&fetch.item) && !l.failed.contains(&fetch.address()))
            .take(free)
            .collect()
    };
    for wanted in start {
        land.borrow_mut().in_flight.insert(wanted.item);
        let land = land.clone();
        crate::platform::spawn(async move {
            let result = fetch(&land, &wanted).await;
            let mut l = land.borrow_mut();
            l.in_flight.remove(&wanted.item);
            if result.is_err() {
                l.failed.insert(wanted.address());
                if !wanted.certain {
                    crate::platform::may_be_absent(&wanted.address());
                }
            }
        });
    }
}
