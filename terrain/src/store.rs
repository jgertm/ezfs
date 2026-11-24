//! The tiles that are loaded, and what the ground is according to them.
//!
//! Tiles arrive one at a time, so at any moment the ground is known in
//! patches of differing detail. A question about a point is answered by
//! the finest tile loaded there.

use std::collections::HashMap;
use std::rc::Rc;

use crate::address::TileId;
use crate::index::Index;
use crate::tile::Tile;

pub struct Tiles {
    pub index: Index,
    loaded: HashMap<TileId, Rc<Tile>>,
}

impl Tiles {
    pub fn new(index: Index) -> Tiles {
        Tiles {
            index,
            loaded: HashMap::new(),
        }
    }

    pub fn insert(&mut self, tile: Tile) {
        self.loaded.insert(tile.id, Rc::new(tile));
    }

    pub fn remove(&mut self, id: TileId) {
        self.loaded.remove(&id);
    }

    pub fn get(&self, id: TileId) -> Option<&Rc<Tile>> {
        self.loaded.get(&id)
    }

    pub fn is_loaded(&self, id: TileId) -> bool {
        self.loaded.contains_key(&id)
    }

    pub fn loaded(&self) -> impl Iterator<Item = TileId> + '_ {
        self.loaded.keys().copied()
    }

    /// Every existing tile that contains a point given in degrees, from
    /// the coarsest to the finest: what to load for full detail there.
    pub fn chain(&self, lat: f64, lon: f64) -> Vec<TileId> {
        let finest = self.index.finest(lat, lon).map_or(0, |id| id.level);
        (0..=finest)
            .map(|level| TileId::containing(level, lat, lon))
            .filter(|&id| self.index.exists(id))
            .collect()
    }

    /// The finest loaded tile containing a point given in degrees.
    pub fn finest_loaded(&self, lat: f64, lon: f64) -> Option<&Rc<Tile>> {
        self.chain(lat, lon).into_iter().rev().find_map(|id| self.loaded.get(&id))
    }

    /// Whether the finest tile there is at a point is loaded.
    pub fn is_complete(&self, lat: f64, lon: f64) -> bool {
        self.index.finest(lat, lon).is_none_or(|id| self.is_loaded(id))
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::TileSet;
    use crate::tile::GRID;

    fn flat(id: TileId, metres: f32) -> Tile {
        Tile::from_metres(id, std::iter::repeat_n(metres, GRID * GRID))
    }

    fn tiles() -> Tiles {
        Tiles::new(
            Index::new(vec![TileSet {
                digests: Default::default(),
                name: "world".into(),
                dir: "tiles".into(),
                root_level: 0,
                block_level: 0,
                leaf_level: 3,
                roots: [(0, 0), (1, 0)].into_iter().collect(),
            }])
            .unwrap(),
        )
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
}
