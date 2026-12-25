//! What a native program says while it starts: the page's loading
//! screen's lines (`loading` in the page), on standard error.

use crate::platform::Window;

pub fn began(_: &Window, step: &str, detail: &str) {
    if let Some(text) = crate::loading_lines::line(step, detail) {
        eprintln!("ezfs: {text}");
    }
}

pub fn ended(_: &str, _: &str) {}

/// The page's bar does not wait for a file the start does not ask for:
/// a native program has no bar.
pub fn skipped(_: &str) {}

pub fn marked(window: &Window, mark: &str) {
    if let Some(next) = telemetry::MARKS.contains(&mark).then(|| telemetry::next_mark(mark)).flatten() {
        began(window, next, "");
    }
}

/// The page's loading bar (`loading` in the page): a native program
/// says its steps and has no bar.
pub fn progress() {}

/// The page's loading screen says that there is no connection.
pub fn connection() {}

/// The page's give-up on a picture that does not complete: a native
/// program has no loading screen to take away.
pub fn waiting(_: &Window) {}

/// The page's loading screen goes when the flight is ready; a native
/// program has none.
pub fn ready(_: &Window) {}
