//! Terrain tiles in the browser: which are loaded, and fetching more.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use terrain::{Fetch, Index, Item, Page, TileId, Tiles};
use crate::platform::Error;

use crate::assets;

/// How many files may be on their way at once, tiles and pages of the
/// index together. Over HTTP/2 they share one connection; over HTTP/1.1
/// the browser queues all but six.
const MAX_IN_FLIGHT: usize = 24;

pub struct TileCache {
    pub tiles: Tiles,
    /// Tiles and index pages asked for and not yet arrived.
    in_flight: HashSet<Item>,
    /// Addresses that could not be fetched or read, and why; not asked
    /// for again.
    failed: HashMap<String, String>,
    /// How many tiles have been loaded or let go of (`changes`).
    changes: u64,
}

impl TileCache {
    pub fn insert(&mut self, tile: terrain::Tile) {
        self.tiles.insert(tile);
        self.changes += 1;
    }

    pub fn remove(&mut self, id: terrain::TileId) {
        if self.tiles.is_loaded(id) {
            self.tiles.remove(id);
            self.changes += 1;
        }
    }

    /// A count that changes whenever the ground the tiles give may: what
    /// was worked out from it before holds while this is the same.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Whether nothing is on its way.
    /// Tiles and pages of the index asked for and not yet come, and
    /// those that failed to load, all told: for the telemetry.
    pub fn waited_for(&self) -> usize {
        self.in_flight.len()
    }

    pub fn failed(&self) -> usize {
        self.failed.len()
    }

    /// Why the finest ground at a point, degrees, will not come, if a file
    /// that it needs has failed.
    pub fn failure(&self, lat: f64, lon: f64) -> Option<&str> {
        let needed = towards(&self.tiles, self.tiles.candidates(lat, lon));
        needed.iter().filter(|fetch| fetch.certain).find_map(|fetch| self.failed.get(&fetch.address())).map(String::as_str)
    }

    pub fn is_idle(&self) -> bool {
        self.in_flight.is_empty()
    }
}

pub type SharedTiles = Rc<RefCell<TileCache>>;

/// Fetches the root of the terrain index. It says what sets of tiles
/// there are; which tiles, and under what digests, is in the index's
/// pages, fetched as they are needed like the tiles themselves.
pub async fn open() -> Result<SharedTiles, Error> {
    let json = assets::load_text(assets::TERRAIN_INDEX).await?;
    let index = Index::from_json(&json).map_err(|e| Error::from(&e.to_string()))?;
    Ok(Rc::new(RefCell::new(TileCache {
        tiles: Tiles::new(index),
        in_flight: HashSet::new(),
        failed: HashMap::new(),
        changes: 0,
    })))
}

/// Fetches a tile or a page of the index and takes it in. Each is asked
/// for under a digest, so the browser can keep it for good: see
/// `terrain/src/index.rs`. A tile takes a page about 15 ms of the Steam
/// Deck to decode: one that comes under a flight waits for a frame's turn
/// (`turn::heavy`). A start waits for its own, and may draw no frame
/// meanwhile that gives one.
async fn fetch(cache: &SharedTiles, fetch: &Fetch, in_flight: bool) -> Result<(), Error> {
    let address = fetch.address();
    let error = |e: &dyn std::fmt::Display| Error::from(&format!("{address}: {e}"));
    // What arrives must be what was asked for, or it would be asked for
    // again and again.
    match fetch.item {
        Item::Tile(id) => {
            let decode = |bytes: Vec<u8>| terrain::decode(&bytes).map_err(|e| e.to_string());
            let tile = if in_flight { assets::load_decoded(&address, decode).await? } else { assets::load_light(&address, decode).await? };
            if tile.id != id {
                return Err(error(&"holds another tile"));
            }
            cache.borrow_mut().insert(tile);
        }
        Item::Page(root) => {
            let page = assets::load_light(&address, |bytes| Page::decode(&bytes).map_err(|e| e.to_string())).await?;
            if page.root != root {
                return Err(error(&"holds another page"));
            }
            cache.borrow_mut().tiles.index.insert_page(page).map_err(|e| error(&e))?;
        }
    }
    Ok(())
}

/// What to fetch next to come by the `wanted` tiles that are not loaded,
/// in their order: a tile the index knows, or the index pages that will
/// say whether there is one.
fn towards(tiles: &Tiles, wanted: impl IntoIterator<Item = TileId>) -> Vec<Fetch> {
    let mut seen = HashSet::new();
    wanted
        .into_iter()
        .filter(|&id| !tiles.is_loaded(id))
        .flat_map(|id| tiles.index.towards(id))
        .filter(|fetch| seen.insert(fetch.item))
        .collect()
}

/// Loads every tile there is at a point given in degrees, and waits for
/// them. That takes two round trips to the server: one for all the
/// index pages on the way down to the point, asked for at once, and one
/// for all the tiles they list.
pub async fn load_at(cache: &SharedTiles, lat: f64, lon: f64) -> Result<(), Error> {
    loop {
        let fetches = {
            let tiles = &cache.borrow().tiles;
            towards(tiles, tiles.candidates(lat, lon))
        };
        if fetches.is_empty() {
            return Ok(());
        }
        let results = futures_util::future::join_all(fetches.iter().map(|f| fetch(cache, f, false))).await;
        // A page asked for ahead of the one above it may not exist; the
        // one above will say. Anything known to exist has to arrive. The
        // topmost page asked for is always known to, so each turn either
        // learns something or fails.
        for (fetch, result) in fetches.iter().zip(results) {
            if fetch.certain {
                result?;
            } else if result.is_err() {
                crate::platform::may_be_absent(&fetch.address());
            }
        }
    }
}

/// Starts fetching what it takes to come by the `wanted` tiles, as far
/// as the limit on concurrent fetches allows. Call it every frame with
/// the tiles in order of importance.
pub fn request(cache: &SharedTiles, wanted: impl IntoIterator<Item = TileId>) {
    let start: Vec<Fetch> = {
        let c = cache.borrow();
        let free = MAX_IN_FLIGHT.saturating_sub(c.in_flight.len());
        towards(&c.tiles, wanted)
            .into_iter()
            .filter(|fetch| !c.in_flight.contains(&fetch.item) && !c.failed.contains_key(&fetch.address()))
            .take(free)
            .collect()
    };
    for wanted in start {
        cache.borrow_mut().in_flight.insert(wanted.item);
        let cache = cache.clone();
        crate::platform::spawn(async move {
            let result = fetch(&cache, &wanted, true).await;
            let mut c = cache.borrow_mut();
            c.in_flight.remove(&wanted.item);
            // What could not be fetched is not asked for again.
            if let Err(why) = result {
                c.failed.insert(wanted.address(), crate::said(&why));
                if !wanted.certain {
                    crate::platform::may_be_absent(&wanted.address());
                }
            }
        });
    }
}

/// The tiles the flight model needs around a point given in degrees:
/// every tile there is or may be at the point itself, then at points
/// `reach` degrees either side, so that the ground is there before the
/// aircraft is.
pub fn around(tiles: &Tiles, lat: f64, lon: f64, reach: f64) -> Vec<TileId> {
    let mut wanted = Vec::new();
    for (dlat, dlon) in [(0.0, 0.0), (reach, 0.0), (-reach, 0.0), (0.0, reach), (0.0, -reach)] {
        for id in tiles.candidates(lat + dlat, lon + dlon) {
            if !wanted.contains(&id) {
                wanted.push(id);
            }
        }
    }
    wanted
}
