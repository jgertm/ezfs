//! No pause menu, so no map, in the scene page (`//app:stage`):
//! `app/src/map.rs` is the shipped page's.

use crate::App;

#[derive(Default)]
pub(crate) struct Map;

pub(crate) fn want(_: &mut App) {}

/// The scene page makes no sound.
pub(crate) fn resistivity(_: &Map, _: &session::airport::Site, _: &terrain::Tiles, _: f64, _: f64) -> f64 {
    0.0
}
