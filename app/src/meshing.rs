//! The ground's meshes, made on other threads while a flight is flown.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use render::{PreparedTile, TileMesh};
use terrain::{Geoid, Tile, TileId};

use crate::terrain_view::{self, Bounds};
use crate::{assets, platform};

/// A tile's mesh, as the renderer takes it, and its bounds.
type Made = (TileMesh, PreparedTile, Bounds);

/// Tiles that get their meshes on the threads that prepare the assets
/// (`assets::elsewhere`): a mesh takes the Steam Deck 15 to 35 ms, a frame
/// or two of a flight.
#[derive(Default)]
pub struct Aside {
    asked: HashSet<TileId>,
    come: Rc<RefCell<VecDeque<(TileId, Result<Made, String>)>>>,
}

/// The most tiles at once `Aside` makes meshes of. The queue of the
/// threads has places left for the files.
const MOST_ASIDE: usize = 3;

impl Aside {
    /// Asks for the meshes of the first of `tiles`, each with its parent.
    pub fn ask<'a>(&mut self, tiles: impl Iterator<Item = (&'a Arc<Tile>, Option<&'a Arc<Tile>>)>, geoid: &Geoid) {
        for (tile, parent) in tiles.take(MOST_ASIDE) {
            if self.asked.len() >= MOST_ASIDE || !self.asked.insert(tile.id) {
                continue;
            }
            let (tile, parent, sea, come) = (tile.clone(), parent.cloned(), terrain_view::SeaLevel::under(tile.id, geoid), self.come.clone());
            let id = tile.id;
            platform::spawn(async move {
                let made = assets::aside(move || {
                    let (mesh, bounds) = terrain_view::mesh_over(&tile, &sea, parent.as_deref());
                    let prepared = PreparedTile::new(&mesh);
                    (mesh, prepared, bounds)
                });
                let made = made.await;
                come.borrow_mut().push_back((id, made));
            });
        }
    }

    /// The next mesh that has come, and whose.
    pub fn take(&mut self) -> Option<(TileId, Result<Made, String>)> {
        let next = self.come.borrow_mut().pop_front()?;
        self.asked.remove(&next.0);
        Some(next)
    }
}
