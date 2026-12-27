//! A flight kept across a reload of the page: a native program does not
//! reload, and keeps none. But one that takes a flight over from another
//! starts with it as a reloaded page does (`native::handover`).

use std::cell::RefCell;

use crate::App;

type Flown = (session::flight::Flight, Option<combat::Combat>);

thread_local! {
    static LEFT: RefCell<Option<Flown>> = const { RefCell::new(None) };
}

/// The next start on this thread takes up `flown`, or nothing.
#[cfg_attr(stage, allow(dead_code))]
pub fn leave(flown: Option<Flown>) {
    LEFT.set(flown);
}

pub fn kept(_: &crate::start::Start) -> bool {
    false
}

pub fn left(_: &crate::start::Start) -> bool {
    LEFT.with_borrow(Option::is_some)
}

pub fn save(_: &App) {}

pub fn take(_: &crate::platform::Window, _: &str, _: &sim::Aircraft, _: &session::airport::Airport) -> Option<Flown> {
    LEFT.take()
}

/// Nothing is kept natively.
pub fn forget() {}
