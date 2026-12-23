//! A flight kept across a reload of the page: a native program does not
//! reload, and keeps none.

use crate::App;

pub fn kept(_: &crate::start::Start) -> bool {
    false
}

pub fn save(_: &App) {}

pub fn take(_: &crate::platform::Window, _: &str, _: &sim::Aircraft, _: &session::airport::Airport) -> Option<(session::flight::Flight, Option<combat::Combat>)> {
    None
}

/// Nothing is kept natively.
pub fn forget() {}
