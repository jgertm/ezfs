//! A reload of the page resumes the flight (`session::snapshot`): the
//! page writes a snapshot of it to the tab's session storage about once
//! a second, when the tab is hidden and when it is left, and reads it
//! as it starts. A page whose frames are asked for one by one (`driven`:
//! the gallery's clips, `/bench`) or kept still
//! (`still`: the gallery's stills) neither writes nor reads one.

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

use session::snapshot::{self, Page};

use crate::{App, Shared};

/// How often the flight is written, ms: a tab that crashes loses at most
/// this much of it.
const EVERY: f64 = 1000.0;

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok()?
}

/// Whether a page started with `start` keeps its flight across a reload.
pub fn kept(start: &crate::start::Start) -> bool {
    !start.driven && !start.still
}

/// Whether the start may find a flight that a reload left: a tutorial and a
/// lesson start afresh.
pub fn left(start: &crate::start::Start) -> bool {
    kept(start) && start.settings.tutorial.is_none() && start.settings.lesson.is_none()
}

/// The settings of the page's address that define its flight.
fn settings(window: &web_sys::Window) -> String {
    snapshot::settings(&window.location().search().unwrap_or_default(), crate::start::DEFINING)
}

/// The flight a reload left, if it is of the flight this page starts:
/// read once, as the page starts. One that is not is dropped, and the
/// page starts as it would without it.
pub fn take(window: &web_sys::Window, aircraft: &str, ac: &sim::Aircraft, airport: &session::airport::Airport) -> Option<(session::flight::Flight, Option<combat::Combat>)> {
    let storage = storage()?;
    let json = storage.get_item(snapshot::KEY).ok()??;
    let settings = settings(window);
    let page = Page { settings: &settings, aircraft, strips: ac.strips.len(), contacts: ac.contacts.len(), airport, loading: ac.description.loading.as_ref() };
    match snapshot::restore(&json, &page) {
        Ok(flown) => Some(flown),
        Err(_) => {
            let _ = storage.remove_item(snapshot::KEY);
            None
        }
    }
}

/// Forgets the flight a reload left (`fresh`).
pub fn forget() {
    if let Some(storage) = storage() {
        let _ = storage.remove_item(snapshot::KEY);
    }
}

/// Writes the flight now. One that waits for its ground is not yet the
/// flight (`Placing`): none is kept, and a reload starts it as the
/// address says.
pub fn save(app: &App) {
    if !app.keeps_flight {
        return;
    }
    if app.placing.is_some() {
        return forget();
    }
    let settings = settings(&app.window);
    let page = Page {
        settings: &settings,
        aircraft: &app.entries[app.entry].id,
        strips: app.base.strips.len(),
        contacts: app.base.contacts.len(),
        airport: &app.airport,
        loading: app.base.description.loading.as_ref(),
    };
    if let (Some(storage), Some(json)) = (storage(), snapshot::save(&app.flight, app.combat.as_ref(), &page)) {
        let _ = storage.set_item(snapshot::KEY, &json);
    }
}

/// Writes the flight if a second has passed since it was last written.
pub fn tick(app: &mut App, now: f64) {
    if app.keeps_flight && now - app.kept_at >= EVERY {
        app.kept_at = now;
        save(app);
    }
}

/// Writes the flight when the tab is hidden or left: `pagehide` and
/// `visibilitychange`, which a browser sends where it may not send
/// `beforeunload`.
///
/// Left (`pagehide`), the page also lets go of its GPU device at once
/// (`Renderer::release`), and says so to telemetry: Safari's GPU process
/// held a page's device into the next page's start. A page brought back
/// from the browser's cache after that has no device: it is loaded
/// again.
pub fn listen(app: &Shared) {
    let Some(window) = web_sys::window() else { return };
    let write = Closure::<dyn Fn(web_sys::Event)>::new({
        let app = app.clone();
        move |event: web_sys::Event| {
            if let Ok(app) = app.try_borrow() {
                save(&app);
                let hidden = web_sys::window().and_then(|w| w.document()).is_some_and(|d| d.hidden());
                match event.type_().as_str() {
                    "pagehide" => {
                        crate::beacon::left("pagehide");
                        app.renderer.release();
                    }
                    _ if hidden => crate::beacon::left("hidden"),
                    _ => {}
                }
            }
        }
    });
    let _ = window.add_event_listener_with_callback("pagehide", write.as_ref().unchecked_ref());
    if let Some(document) = window.document() {
        let _ = document.add_event_listener_with_callback("visibilitychange", write.as_ref().unchecked_ref());
    }
    write.forget();
    let shown = Closure::<dyn Fn(web_sys::Event)>::new(|event: web_sys::Event| {
        let persisted = js_sys::Reflect::get(&event, &JsValue::from_str("persisted")).ok().and_then(|p| p.as_bool()).unwrap_or(false);
        if persisted
            && let Some(window) = web_sys::window()
        {
            let _ = window.location().reload();
        }
    });
    let _ = window.add_event_listener_with_callback("pageshow", shown.as_ref().unchecked_ref());
    shown.forget();
}
