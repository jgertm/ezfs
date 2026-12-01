//! Hot reload. The dev server reports which files changed after each
//! rebuild; data files are swapped into the running app, and a code
//! change reloads the page, which resumes the flight as after any
//! reload (`resume`, `session::snapshot`).

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{EventSource, MessageEvent};


/// Reloads the page. The flight is written first (`resume::save`), and
/// the page that loads resumes it, as after any reload.
pub fn reload() {
    if let Some(window) = web_sys::window() {
        let _ = window.location().reload();
    }
}

/// Calls `on_change` with the changed paths after every rebuild.
pub fn listen(on_change: impl Fn(Vec<String>) + 'static) {
    let Ok(source) = EventSource::new("/events") else {
        return;
    };
    let handler = Closure::<dyn Fn(MessageEvent)>::new(move |event: MessageEvent| {
        let paths = event
            .data()
            .as_string()
            .and_then(|json| serde_json::from_str(&json).ok());
        if let Some(paths) = paths {
            on_change(paths);
        }
    });
    source.set_onmessage(Some(handler.as_ref().unchecked_ref()));
    // Both live for as long as the page does.
    handler.forget();
    std::mem::forget(source);
}
