//! Hot reload. The dev server reports which files changed after each
//! rebuild; data files are swapped into the running app, and a code
//! change reloads the page with the flight carried across.

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{EventSource, MessageEvent};

use crate::flight::Flight;

/// Versioned: a snapshot from before a change to the state's meaning must
/// not be restored as if it were current.
const SNAPSHOT_KEY: &str = "flightsim.flight.v3";

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok()?
}

/// Saves the flight and reloads the page.
pub fn reload_page(flight: &Flight) {
    if let (Some(storage), Ok(json)) = (storage(), serde_json::to_string(flight)) {
        let _ = storage.set_item(SNAPSHOT_KEY, &json);
    }
    if let Some(window) = web_sys::window() {
        let _ = window.location().reload();
    }
}

/// The flight saved before the last reload, if any. A snapshot that no
/// longer parses, because the state's shape changed, is dropped.
pub fn take_snapshot() -> Option<Flight> {
    let storage = storage()?;
    let json = storage.get_item(SNAPSHOT_KEY).ok()??;
    let _ = storage.remove_item(SNAPSHOT_KEY);
    serde_json::from_str(&json).ok()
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
