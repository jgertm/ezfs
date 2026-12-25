//! The tiles that are loaded, and what the ground is according to them.
//!
//! Tiles arrive one at a time, so at any moment the ground is known in
//! patches of differing detail. A question about a point is answered by
//! the finest tile loaded there.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::{Index, Presence, Surface, Tile, TileId};

pub struct Tiles {
    pub index: Index,
    loaded: HashMap<TileId, Arc<Tile>>,
}

/// The tiles loaded about a place as they were at one moment, to ask on
/// another thread (`Tiles::about`).
#[derive(Clone)]
pub struct Patch {
    deepest: u8,
    loaded: HashMap<TileId, Arc<Tile>>,
}

impl Patch {
    /// The finest of them containing a point given in degrees.
    pub fn finest_loaded(&self, lat: f64, lon: f64) -> Option<&Arc<Tile>> {
        finest(&self.loaded, self.deepest, lat, lon)
    }

    /// A number of which tiles they are, whatever their order.
    pub fn print(&self) -> u64 {
        self.loaded.keys().map(print).fold(0, u64::wrapping_add)
    }
}

fn print(id: &TileId) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}

fn finest(loaded: &HashMap<TileId, Arc<Tile>>, deepest: u8, lat: f64, lon: f64) -> Option<&Arc<Tile>> {
    let leaf = TileId::containing(deepest, lat, lon);
    (0..=leaf.level).rev().find_map(|level| loaded.get(&leaf.ancestor(level)))
}

/// Whether a tile is anywhere within `dlat` and `dlon` degrees of a place.
fn near(id: TileId, lat: f64, lon: f64, dlat: f64, dlon: f64) -> bool {
    let half = id.size() / 2.0;
    let across = (id.west() + half - lon + 180.0).rem_euclid(360.0) - 180.0;
    (id.south() + half - lat).abs() <= half + dlat && across.abs() <= half + dlon
}

impl Tiles {
    pub fn new(index: Index) -> Tiles {
        Tiles {
            index,
            loaded: HashMap::new(),
        }
    }

    pub fn insert(&mut self, tile: Tile) {
        self.loaded.insert(tile.id, Arc::new(tile));
    }

    pub fn remove(&mut self, id: TileId) {
        self.loaded.remove(&id);
    }

    pub fn get(&self, id: TileId) -> Option<&Arc<Tile>> {
        self.loaded.get(&id)
    }

    pub fn is_loaded(&self, id: TileId) -> bool {
        self.loaded.contains_key(&id)
    }

    pub fn loaded(&self) -> impl Iterator<Item = TileId> + '_ {
        self.loaded.keys().copied()
    }

    /// Every tile containing a point given in degrees that is known to
    /// exist, from the coarsest to the finest.
    pub fn chain(&self, lat: f64, lon: f64) -> Vec<TileId> {
        let known = |(id, presence)| matches!(presence, Presence::Present(_)).then_some(id);
        self.index.column(lat, lon).into_iter().filter_map(known).collect()
    }

    /// Every tile containing a point given in degrees that exists or
    /// may, as far as the index's pages say so far, from the coarsest to
    /// the finest: what to load for full detail there.
    pub fn candidates(&self, lat: f64, lon: f64) -> Vec<TileId> {
        self.index.column(lat, lon).into_iter().map(|(id, _)| id).collect()
    }

    /// The finest loaded tile containing a point given in degrees.
    pub fn finest_loaded(&self, lat: f64, lon: f64) -> Option<&Arc<Tile>> {
        finest(&self.loaded, self.index.deepest(), lat, lon)
    }

    /// The loaded tiles that are anywhere within `dlat` and `dlon` degrees
    /// of a place.
    pub fn about(&self, lat: f64, lon: f64, dlat: f64, dlon: f64) -> Patch {
        self.about_to(u8::MAX, lat, lon, dlat, dlon)
    }

    /// Those of them no deeper than `level`.
    pub fn about_to(&self, level: u8, lat: f64, lon: f64, dlat: f64, dlon: f64) -> Patch {
        let loaded = self.loaded.iter().filter(|(id, _)| id.level <= level && near(**id, lat, lon, dlat, dlon)).map(|(id, tile)| (*id, tile.clone())).collect();
        Patch { deepest: self.index.deepest(), loaded }
    }

    /// The `Patch::print` of the tiles `about` a place.
    pub fn print_about(&self, lat: f64, lon: f64, dlat: f64, dlon: f64) -> u64 {
        self.print_about_to(u8::MAX, lat, lon, dlat, dlon)
    }

    /// The `Patch::print` of the tiles `about_to` a place.
    pub fn print_about_to(&self, level: u8, lat: f64, lon: f64, dlat: f64, dlon: f64) -> u64 {
        self.loaded.keys().filter(|id| id.level <= level && near(**id, lat, lon, dlat, dlon)).map(print).fold(0, u64::wrapping_add)
    }

    /// Whether the finest tile there is at a point is loaded. It is not
    /// while the index has yet to say which tile that is.
    pub fn is_complete(&self, lat: f64, lon: f64) -> bool {
        let column = self.index.column(lat, lon);
        column.iter().all(|(_, presence)| *presence != Presence::Unknown)
            && column.last().is_none_or(|&(id, _)| self.is_loaded(id))
    }

    /// Height of the ground above the ellipsoid at a point given in
    /// degrees, m, as far as the loaded tiles know it.
    pub fn height(&self, lat: f64, lon: f64) -> Option<f64> {
        self.finest_loaded(lat, lon).map(|tile| tile.height(lat, lon))
    }

    /// Fraction of water at a point given in degrees, 0 to 1.
    pub fn water(&self, lat: f64, lon: f64) -> Option<f64> {
        self.finest_loaded(lat, lon).map(|tile| tile.water(lat, lon))
    }

    /// The ground cover of the sample nearest to a point given in degrees, as
    /// a place on the scale of covers (`//ground`), 0 to 1.
    pub fn cover(&self, lat: f64, lon: f64) -> Option<f64> {
        let tile = self.finest_loaded(lat, lon)?;
        let nearest = |from: f64, at: f64| {
            let (i, along) = crate::surface::along(tile, from, at);
            i + (along >= 0.5) as usize
        };
        let (i, j) = (nearest(tile.id.west(), lon), nearest(tile.id.south(), lat));
        Some((-tile.cover_at(i, j)).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GRID;
    use terrain_format::testing::{complete, paged, set};

    fn flat(id: TileId, metres: f32) -> Tile {
        Tile::from_metres(id, std::iter::repeat_n(metres, GRID * GRID))
    }

    fn tiles() -> Tiles {
        Tiles::new(complete(vec![set("world", 0, 0, 3, &[(0, 0), (1, 0)])]))
    }

    #[test]
    fn the_finest_loaded_tile_answers() {
        let mut tiles = tiles();
        let (lat, lon) = (37.5, -122.1);
        assert_eq!(tiles.height(lat, lon), None);
        assert_eq!(tiles.chain(lat, lon).len(), 4);

        tiles.insert(flat(TileId::containing(0, lat, lon), 10.0));
        assert_eq!(tiles.height(lat, lon), Some(10.0));
        assert!(!tiles.is_complete(lat, lon));

        // A finer tile takes over where it is, and only there.
        tiles.insert(flat(TileId::containing(3, lat, lon), 30.0));
        assert_eq!(tiles.height(lat, lon), Some(30.0));
        assert_eq!(tiles.height(-lat, lon), Some(10.0));
        assert!(tiles.is_complete(lat, lon));

        tiles.remove(TileId::containing(3, lat, lon));
        assert_eq!(tiles.height(lat, lon), Some(10.0));
    }

    #[test]
    fn a_patch_has_the_tiles_about_a_place() {
        let mut tiles = tiles();
        let (lat, lon) = (37.5, -179.9);
        let print = |tiles: &Tiles| tiles.print_about(lat, lon, 0.4, 0.5);
        let finest = TileId::containing(3, lat, lon);
        tiles.insert(flat(TileId::containing(0, lat, lon), 10.0));
        tiles.insert(flat(finest, 30.0));
        // Across the 180th meridian too.
        tiles.insert(flat(TileId::containing(3, lat, 179.9), 50.0));
        let patch = tiles.about(lat, lon, 0.4, 0.5);
        assert_eq!([lon, 179.9].map(|lon| patch.finest_loaded(lat, lon).unwrap().height(lat, lon)), [30.0, 50.0]);
        assert_eq!(patch.print(), print(&tiles));
        // A tile elsewhere is none of its business.
        tiles.insert(flat(TileId::containing(3, -lat, 60.0), 5.0));
        assert_eq!(patch.print(), print(&tiles));
        tiles.remove(finest);
        assert_ne!(patch.print(), print(&tiles));
        // The patch still has it.
        assert_eq!(patch.finest_loaded(lat, lon).unwrap().height(lat, lon), 30.0);
    }

    #[test]
    fn nothing_is_complete_before_the_index_says_what_there_is() {
        // The world to level 3, with pages at levels 0 and 2.
        let (world, pages) = paged(set("world", 0, 2, 3, &[(0, 0), (1, 0)]), |_| true);
        let mut tiles = Tiles::new(Index::new(vec![world]).unwrap());
        let (lat, lon) = (37.5, -122.1);
        let at = |level| TileId::containing(level, lat, lon);

        // No page loaded: every level may have a tile, none is known to.
        assert_eq!(tiles.candidates(lat, lon).len(), 4);
        assert!(tiles.chain(lat, lon).is_empty());
        assert!(!tiles.is_complete(lat, lon));

        // With the top page, levels 0 and 1 are known. Loading them all
        // is not having the finest there is: level 2 and 3 are open.
        let page = |root| pages.iter().find(|page| page.root == root).unwrap().clone();
        tiles.index.insert_page(page(at(0))).unwrap();
        assert_eq!(tiles.chain(lat, lon), vec![at(0), at(1)]);
        tiles.insert(flat(at(0), 10.0));
        tiles.insert(flat(at(1), 20.0));
        assert_eq!(tiles.height(lat, lon), Some(20.0));
        assert!(!tiles.is_complete(lat, lon));

        tiles.index.insert_page(page(at(2))).unwrap();
        assert_eq!(tiles.chain(lat, lon), tiles.candidates(lat, lon));
        assert!(!tiles.is_complete(lat, lon));
        tiles.insert(flat(at(3), 30.0));
        assert!(tiles.is_complete(lat, lon));
    }
}
