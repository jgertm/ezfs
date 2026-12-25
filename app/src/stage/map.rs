//! No pause menu, so no map, in the scene page (`//app:stage`):
//! `app/src/map.rs` is the shipped page's.

use crate::App;

#[derive(Default)]
pub(crate) struct Map;

pub(crate) fn want(_: &mut App) {}

pub(crate) fn ground(_: &App, _: &terrain::Tiles) -> Vec<terrain::TileId> {
    Vec::new()
}

/// The scene page makes no sound.
pub(crate) fn resistivity(_: &Map, _: &session::airport::Site, _: &terrain::Tiles, _: f64, _: f64) -> f64 {
    0.0
}

/// The scene page does not know the map: water is what the terrain says.
pub(crate) fn is_water(_: &Map, runway: &session::airport::Site, tiles: &terrain::Tiles, lat: f64, lon: f64) -> bool {
    tiles.water(lat, lon).is_some_and(|w| w > 0.5) && !runway.holds(sim::Geodetic::from_degrees(lat, lon, 0.0))
}
