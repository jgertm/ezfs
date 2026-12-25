//! No map data, so no map on a cockpit's display, in the scene page
//! (`//app:stage`): `app/src/cockpit_map.rs` is the shipped page's.

use crate::App;

#[derive(Default)]
pub(crate) struct Display;

impl Display {
    pub(crate) fn print(&self) -> u64 {
        0
    }
}

pub(crate) fn style(_: &App) -> Option<()> {
    None
}

pub(crate) fn draw(_: &App, _: &mut render::ui::Frame, _: [f32; 4], _: &sim::Telemetry, _: glam::Vec3) -> Option<crate::instruments::Page> {
    None
}
