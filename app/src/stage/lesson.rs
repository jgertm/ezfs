//! No fighter lessons in the scene page (`//app:stage`): `app/src/lesson.rs`
//! is the shipped page's.

use combat::Combat;
use render::ui::Frame;
use session::flight::{Beginning, Flight};
use sim::Earth;

use crate::App;

#[derive(Default)]
pub(crate) struct State;

pub(crate) fn runs(_: &App) -> bool {
    false
}

pub(crate) fn below(_: &App, _: &Frame) -> f32 {
    0.0
}

pub(crate) fn stands(_: &State) -> bool {
    false
}

pub(crate) fn ground_points(_: &App) -> Option<Vec<(f64, f64)>> {
    None
}

pub(crate) fn start(_: &App, _: &Earth) -> Option<Beginning> {
    None
}

pub(crate) fn begin(_: &App, _: &Earth) -> Option<Combat> {
    None
}

pub(crate) fn told(_: &State, _: &sim::Aircraft, combat: Option<Combat>, _: &sim::State) -> Option<Combat> {
    combat
}

pub(crate) fn peace(_: &State, setting: bool) -> bool {
    setting
}

pub(crate) fn advance(_: &State, _: &sim::Aircraft, _: &Flight, _: bool, _: Option<&Combat>, _: f64) {}

pub(crate) fn starting(_: &mut App) {}

pub(crate) fn again(_: &mut App) {}

pub(crate) fn follow(_: &mut App, _: ()) {}

pub(crate) fn publish(_: &mut App, _: &render::View) {}

pub(crate) fn draw(_: &App, _: &render::View, _: &mut Frame) {}
