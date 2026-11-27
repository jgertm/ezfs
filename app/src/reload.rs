//! Hot reload. The dev server reports which files changed after each
//! rebuild; data files are swapped into the running app, and a code
//! change reloads the page with the flight carried across, at the same
//! airport only: `session::snapshot`.

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{EventSource, MessageEvent};

use session::airport::Airport;
use session::snapshot;

use crate::flight::Flight;

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok()?
}

/// Saves the flight, flown at `airport`, and reloads the page.
pub fn reload_page(flight: &Flight, airport: &Airport) {
    if let (Some(storage), Some(json)) = (storage(), snapshot::save(flight, airport)) {
        let _ = storage.set_item(snapshot::KEY, &json);
    }
    if let Some(window) = web_sys::window() {
        let _ = window.location().reload();
    }
}

/// The flight saved before the last reload, if any, to fly on at
/// `airport`. A snapshot that no longer parses, because the state's
/// shape changed, or that was flown at another airport, is dropped.
pub fn take_snapshot(airport: &Airport) -> Option<Flight> {
    let storage = storage()?;
    let json = storage.get_item(snapshot::KEY).ok()??;
    let _ = storage.remove_item(snapshot::KEY);
    snapshot::restore(&json, airport)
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
