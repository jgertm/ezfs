//! No touch controls in the native program: it has a gamepad and a
//! keyboard (`app/src/touch.rs` is the page's).

use crate::App;

#[derive(Default)]
pub(crate) struct Page;

pub(crate) fn pad(_: &mut App) -> Option<input::Pad> {
    None
}

pub(crate) fn after(_: &mut App, _: bool) {}

pub(crate) fn column(_: &App) -> Option<(f64, f64, f64)> {
    None
}
