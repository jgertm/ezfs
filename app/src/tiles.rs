//! Terrain tiles in the browser: which are loaded, and fetching more.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use terrain::{Index, TileId, Tiles};
use wasm_bindgen::JsValue;

use crate::assets;

/// How many tiles may be on their way at once. Over HTTP/2 they share
/// one connection; over HTTP/1.1 the browser queues all but six.
const MAX_IN_FLIGHT: usize = 24;

pub struct TileCache {
    pub tiles: Tiles,
    /// Tiles asked for and not yet arrived.
    in_flight: HashSet<TileId>,
    /// Tiles that could not be fetched or read; not asked for again.
    failed: HashSet<TileId>,
}

impl TileCache {
    /// Whether no tile is on its way.
    pub fn is_idle(&self) -> bool {
        self.in_flight.is_empty()
    }
}

pub type SharedTiles = Rc<RefCell<TileCache>>;

pub async fn open() -> Result<SharedTiles, JsValue> {
    let json = assets::load_text(assets::TERRAIN_INDEX).await?;
    let index = Index::from_json(&json).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(Rc::new(RefCell::new(TileCache {
        tiles: Tiles::new(index),
        in_flight: HashSet::new(),
        failed: HashSet::new(),
    })))
}

async fn fetch(cache: &SharedTiles, id: TileId) -> Result<(), JsValue> {
    // Asked for under its directory's digest, a tile can be kept by the
    // browser for good: see `tiler/src/index.rs`.
    let path = {
        let index = &cache.borrow().tiles.index;
        let path = index.locate(id).ok_or_else(|| JsValue::from_str("no such tile"))?;
        match index.digest(id) {
            Some(digest) => format!("{path}?v={digest}"),
            None => path,
        }
    };
    let bytes = assets::load_bytes(&path).await?;
    let tile = terrain::decode(&bytes).map_err(|e| JsValue::from_str(&format!("{path}: {e}")))?;
    cache.borrow_mut().tiles.insert(tile);
    Ok(())
}

/// Loads every tile there is at a point given in degrees, all at once,
/// and waits for them.
pub async fn load_at(cache: &SharedTiles, lat: f64, lon: f64) -> Result<(), JsValue> {
    let chain = cache.borrow().tiles.chain(lat, lon);
    let missing = chain.into_iter().filter(|&id| !cache.borrow().tiles.is_loaded(id));
    futures_util::future::try_join_all(missing.map(|id| fetch(cache, id))).await?;
    Ok(())
}

/// Starts fetching the first of the `wanted` tiles that are neither
/// loaded nor on their way, as far as the limit on concurrent fetches
/// allows. Call it every frame with the tiles in order of importance.
pub fn request(cache: &SharedTiles, wanted: impl IntoIterator<Item = TileId>) {
    let start: Vec<TileId> = {
        let c = cache.borrow();
        let free = MAX_IN_FLIGHT.saturating_sub(c.in_flight.len());
        wanted
            .into_iter()
            .filter(|id| {
                !c.tiles.is_loaded(*id) && !c.in_flight.contains(id) && !c.failed.contains(id)
            })
            .take(free)
            .collect()
    };
    for id in start {
        cache.borrow_mut().in_flight.insert(id);
        let cache = cache.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let result = fetch(&cache, id).await;
            let mut c = cache.borrow_mut();
            c.in_flight.remove(&id);
            if result.is_err() {
                c.failed.insert(id);
            }
        });
    }
}

/// The tiles the flight model needs around a point given in degrees: the
/// full chain under the point itself, then under points `reach` degrees
/// either side, so that the ground is there before the aircraft is.
pub fn around(tiles: &Tiles, lat: f64, lon: f64, reach: f64) -> Vec<TileId> {
    let mut wanted = Vec::new();
    for (dlat, dlon) in [(0.0, 0.0), (reach, 0.0), (-reach, 0.0), (0.0, reach), (0.0, -reach)] {
        for id in tiles.chain(lat + dlat, lon + dlon) {
            if !wanted.contains(&id) {
                wanted.push(id);
            }
        }
    }
    wanted
}
