//! No pause menu in the scene page (`//app:stage`): the page the
//! gallery draws has no panels over its picture (`app/src/pause.rs` is
//! the shipped page's).

use crate::App;
use render::ui::Frame;

pub(crate) enum Screen {
    Keys,
}

pub(crate) struct State {
    pub(crate) busy: bool,
}

pub(crate) fn open(_: &mut App, _: Screen) {}

pub(crate) fn ask_index(_: &mut App) {}

pub(crate) fn menu(_: &mut App, _: input::Menu) {}

pub(crate) fn back(_: &mut App) {}

pub(crate) fn key(_: &mut App, _: &str, _: &str, _: bool) -> bool {
    false
}

pub(crate) fn pads(_: &mut App) -> bool {
    false
}

pub(crate) fn text_size(_: &App) -> f32 {
    16.0
}

pub(crate) fn draw_actions(_: &App, _: &mut Frame) {}

pub(crate) fn actions_key(_: &mut App, _: &str, _: bool) -> bool {
    false
}

pub(crate) fn draw(_: &App, _: &mut Frame) {}

pub(crate) fn watch_pointer(_: &crate::Shared) {}

/// A scene of Air Combat names an aircraft with guns.
pub(crate) fn unarmed(_: &mut App) {}

pub(crate) fn publish(_: &App) {}
