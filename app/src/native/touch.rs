//! No touch controls in the native program: it has a gamepad and a
//! keyboard (`app/src/touch.rs` is the page's). A headless test can lay
//! them out as a page of a given size would (`Sim::show_touch`), with no
//! elements and no input, so that the menus and the instruments make
//! room for them as on that page.

use input::touch::{Insets, Layout, view};

use crate::App;

#[derive(Default)]
pub(crate) struct Page {
    /// The page's viewport, CSS pixels, while a test shows the controls.
    pub(crate) viewport: Option<(f64, f64)>,
    /// Their layout for the viewport and the mode now.
    layout: Option<Layout>,
}

pub(crate) fn pad(_: &mut App) -> Option<input::Pad> {
    None
}

/// No finger holds the view.
pub(crate) fn turns(_: &App) -> bool {
    false
}

/// Lays the controls out for the mode now, as the page does.
pub(crate) fn after(app: &mut App, _: bool) {
    let mode = view::mode_of(crate::pause::tries_controls(app), app.pause.is_some(), app.flight.actions.open);
    app.touch.layout = app.touch.viewport.map(|(w, h)| Layout::new(w, h, Insets::default(), mode));
}

/// Where the controls are, CSS pixels, while a test shows them.
pub(crate) fn layout(app: &App) -> Option<&Layout> {
    app.touch.layout.as_ref()
}

/// As the page's `touch::panel`.
pub(crate) fn panel(app: &App) -> Option<(input::touch::Rect, f64, bool)> {
    app.touch.layout.as_ref().map(|l| (l.panel(), l.width, l.portrait))
}
