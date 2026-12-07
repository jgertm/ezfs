//! No touch controls in the scene page (`//app:stage`):
//! `app/src/touch.rs` is the shipped page's.

use crate::{App, Shared};

#[derive(Default)]
pub(crate) struct Page;

pub(crate) fn install(_: &Shared) {}

pub(crate) fn pad(_: &mut App) -> Option<input::Pad> {
    None
}

pub(crate) fn after(_: &mut App, _: bool) {}

pub(crate) fn refresh(_: &mut App) {}
