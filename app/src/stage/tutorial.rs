//! No tutorial in the scene page (`//app:stage`): `app/src/tutorial.rs`
//! is the shipped page's.

use render::ui::Frame;
use session::tutorial::{Family, Run};

use crate::{App, start::Start};

pub fn starting(_: &Start) -> Option<Run> {
    None
}

pub fn family(_: &App) -> Family {
    Family::Keys
}

pub fn follow(_: &mut App, _: Option<Run>) {}

pub fn draw(_: &App, _: &render::View, _: &mut Frame) {}
