//! No tutorial in the scene page (`//app:stage`): `app/src/tutorial.rs`
//! is the shipped page's.

use render::ui::Frame;
use session::tutorial::{Family, Run};

use crate::{App, start::Start};

pub fn starting(_: &Start) -> Option<Run> {
    None
}

/// No airport to land at.
pub type Lands = ();

pub async fn lands() -> Result<Lands, crate::platform::Error> {
    Ok(())
}

pub fn site(app: &App) -> &session::airport::Site {
    &app.site
}

pub fn ground_points(_: &App) -> Vec<(f64, f64)> {
    Vec::new()
}

pub fn family(_: &App) -> Family {
    Family::Keys
}

pub fn follow(_: &mut App, _: Option<Run>) {}

pub fn draw(_: &App, _: &render::View, _: &mut Frame) {}

/// What a pointer can hit of the tutorial's: nothing here.
pub enum Hit {}

/// The flight before a tutorial: none starts here.
pub struct Before;

pub fn pads(_: &mut App) -> bool {
    false
}

pub fn offer(_: &crate::platform::Window, _: &Start) -> bool {
    false
}
