//! What the loading screen says while the page starts: the stage it is
//! in, in a few words, so that a start that stops says where
//! ("compiling shaders, 12 of 43") rather than "Starting" for ever. Each
//! step goes to the telemetry too, where there is a session
//! (`beacon`).

use web_sys::Window;

pub use crate::loading_lines::line;

/// Shows a line under the loading bar, and the bar as busy: nothing
/// measures how far the start has got.
pub fn show(window: &Window, text: &str) {
    let Some(document) = window.document() else { return };
    if let Some(stage) = document.get_element_by_id("loading-stage") {
        stage.set_text_content(Some(text));
    }
    if let Some(loading) = document.get_element_by_id("loading") {
        let _ = loading.class_list().add_1("busy");
    }
}

/// A step of the start begins.
pub fn began(window: &Window, step: &str, detail: &str) {
    if let Some(text) = line(step, detail) {
        show(window, &text);
    }
    crate::beacon::began(step, detail);
}

/// A step of the start ends.
pub fn ended(step: &str, detail: &str) {
    crate::beacon::ended(step, detail);
}

/// The page reaches one of its marks (`telemetry::MARKS`): that stage
/// ends, and the next begins.
pub fn marked(window: &Window, mark: &str) {
    if !telemetry::MARKS.contains(&mark) {
        return;
    }
    ended(mark, "");
    if let Some(next) = telemetry::next_mark(mark) {
        began(window, next, "");
    }
}
