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
    // The pipelines are some sixty-six, most made in no time: the first
    // is said as it begins, so that a start that stops there says so,
    // and the others only when they end, if they took a while or were
    // refused. A record each way of every one was more in ten seconds
    // than the site's rate limit lets through, and what was dropped was
    // the end of the start.
    if is_pipeline(step) && !detail.starts_with("1 of ") {
        crate::beacon::began_quietly(step);
    } else {
        crate::beacon::began(step, detail);
    }
}

fn is_pipeline(step: &str) -> bool {
    step.starts_with("pipeline ")
}

/// A pipeline's making is said if it took this long, ms.
const SLOW_PIPELINE_MS: f64 = 20.0;

/// A step of the start ends.
pub fn ended(step: &str, detail: &str) {
    if is_pipeline(step) {
        crate::beacon::ended_if_slow(step, detail, SLOW_PIPELINE_MS);
    } else {
        crate::beacon::ended(step, detail);
    }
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
