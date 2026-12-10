//! No pause menu, so no map, in the scene page (`//app:stage`):
//! `app/src/map.rs` is the shipped page's.

use crate::App;

#[derive(Default)]
pub(crate) struct Map;

pub(crate) fn want(_: &mut App) {}
