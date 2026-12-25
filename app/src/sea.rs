//! The geoid model in the page: its tiles as they come.
//!
//! A start reads the tiles of the model about it (`load`), a few
//! kilobytes each, and the page reads the others once its picture is
//! first complete (`rest`), nearest first, one after another. A frame that needs
//! sea level where no tile has come asks for the tiles and is not drawn
//! (`there`): nothing stands in for sea level.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use terrain::{Geoid, GeoidTile};

use crate::{assets, platform};

/// The mean radius of the earth, m (IUGG, 2a + b over 3 of WGS 84).
const EARTH_RADIUS: f64 = 6_371_008.8;

/// How much farther than the horizon sea level is wanted, degrees of
/// arc: the heightfield's coarse level reaches 61 km, half a degree,
/// from a camera on the ground.
const MARGIN: f64 = 1.0;

/// The tiles sea level may be asked of from `height` above the
/// ellipsoid, m, over a latitude and longitude, degrees: to the horizon
/// and `MARGIN` beyond.
pub fn wanted(lat: f64, lon: f64, height: f64) -> Vec<GeoidTile> {
    let horizon = (EARTH_RADIUS / (EARTH_RADIUS + height.max(0.0))).acos().to_degrees();
    GeoidTile::about(lat, lon, horizon + MARGIN)
}

/// A tile's file, asked for by its label among those of the index.
fn path(tile: GeoidTile, labels: &str) -> String {
    format!("{}{}?v={}", assets::GEOID_TILES, tile.name(), terrain::geoid_label(labels, tile).unwrap_or_default())
}

/// The model with `tiles`, read together, and the labels the tiles are
/// asked for by (`terrain_geoid::TILES_INDEX`).
pub async fn load(tiles: Vec<GeoidTile>) -> Result<(Geoid, String), platform::Error> {
    let index = format!("{}index.json", assets::GEOID_TILES);
    let text = assets::load_text(&index).await?;
    let digest = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["tiles"].as_str().map(String::from)).filter(|labels| GeoidTile::all().all(|tile| terrain::geoid_label(labels, tile).is_some())).ok_or_else(|| platform::error(format!("{index}: not a label for each tile")))?;
    let digest = &digest;
    let path = |tile: GeoidTile| path(tile, digest);
    let files = futures_util::future::try_join_all(tiles.iter().map(|&tile| async move { assets::load_bytes(&path(tile)).await })).await?;
    let mut geoid: Option<Geoid> = None;
    for (tile, file) in tiles.iter().zip(&files) {
        let read = match &mut geoid {
            None => Geoid::of_tile(file).map(|made| geoid = Some(made)),
            Some(geoid) => geoid.insert(file).map(|_| ()),
        };
        read.map_err(|e| platform::error(format!("{}: {e}", path(*tile))))?;
    }
    Ok((geoid.ok_or_else(|| platform::error("no tile of the geoid asked for"))?, digest.clone()))
}

/// The tiles asked for and those that have come and are not yet in the
/// model.
#[derive(Default)]
pub struct Sea {
    /// The tiles' labels (`load`).
    pub digest: String,
    asked: Rc<RefCell<BTreeSet<GeoidTile>>>,
    come: Rc<RefCell<Vec<(GeoidTile, Result<Vec<u8>, String>)>>>,
    /// The tiles that did not come, or could not be read, and why: only
    /// a frame that needs one stops for it (`there`).
    failed: BTreeMap<GeoidTile, String>,
    /// Whether the rest of the model is being asked for (`rest`).
    rest: bool,
}

impl Sea {
    /// For the tiles of the labels `digest`.
    pub fn of(digest: String) -> Sea {
        Sea { digest, ..Sea::default() }
    }

    /// Takes the tiles that have come into `geoid`: all of them, or one
    /// for a frame of a flight flown, each a millisecond or two to read.
    pub fn take(&mut self, geoid: &mut Arc<Geoid>, one: bool) {
        loop {
            let Some((tile, file)) = self.come.borrow_mut().pop() else { return };
            let read = file.and_then(|file| Arc::make_mut(geoid).insert(&file).map_err(|e| format!("{}: {e}", path(tile, &self.digest))));
            if let Err(why) = read {
                self.failed.insert(tile, why);
            }
            if one {
                return;
            }
        }
    }

    /// Whether `geoid` has every one of `tiles`; those it has not are
    /// asked for, and taken as soon as they have come. One that failed is
    /// the error.
    pub fn there(&mut self, geoid: &mut Arc<Geoid>, tiles: &[GeoidTile]) -> Result<bool, String> {
        if tiles.iter().all(|&tile| geoid.has(tile)) {
            return Ok(true);
        }
        self.take(geoid, false);
        if let Some(why) = tiles.iter().find_map(|tile| self.failed.get(tile)) {
            return Err(why.clone());
        }
        for &tile in tiles.iter().filter(|&&tile| !geoid.has(tile)) {
            if self.asked.borrow_mut().insert(tile) {
                let (come, at) = (self.come.clone(), path(tile, &self.digest));
                platform::spawn(async move {
                    let file = assets::load_bytes(&at).await.map_err(|e| crate::said(&e));
                    come.borrow_mut().push((tile, file));
                });
            }
        }
        Ok(tiles.iter().all(|&tile| geoid.has(tile)))
    }

    /// Asks for every tile `geoid` has not and none has asked for, the
    /// nearest to a latitude and longitude, degrees, first, one after
    /// another: once, when the picture is first complete. A tile counts
    /// as asked for only in its turn: a frame that needs one asks for it
    /// before that (`there`).
    pub fn rest(&mut self, geoid: &Geoid, lat: f64, lon: f64) {
        if std::mem::replace(&mut self.rest, true) {
            return;
        }
        let here = GeoidTile::at(lat, lon);
        let apart = |tile: &GeoidTile| {
            let columns = (tile.column as i32 - here.column as i32).rem_euclid(terrain_columns());
            (tile.row as i32 - here.row as i32).abs().max(columns.min(terrain_columns() - columns))
        };
        let mut tiles: Vec<GeoidTile> = GeoidTile::all().filter(|&tile| !geoid.has(tile)).collect();
        tiles.sort_by_key(apart);
        let (asked, come, digest) = (self.asked.clone(), self.come.clone(), self.digest.clone());
        platform::spawn(async move {
            for tile in tiles {
                if !asked.borrow_mut().insert(tile) {
                    continue;
                }
                let file = assets::load_bytes(&path(tile, &digest)).await.map_err(|e| crate::said(&e));
                come.borrow_mut().push((tile, file));
            }
        });
    }
}

fn terrain_columns() -> i32 {
    (360 / terrain::GEOID_TILE) as i32
}
