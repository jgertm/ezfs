//! The native program is full screen or windowed by its own switches,
//! not by a command (`app/src/fullscreen.rs` is the page's).

use crate::App;
use crate::platform::Window;

pub(crate) fn active(_: &Window) -> bool {
    false
}

pub(crate) fn available(_: &Window) -> bool {
    false
}

pub(crate) fn toggle(_: &mut App) {}
