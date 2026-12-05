//! What the page does when its renderer stops drawing
//! (`render::Failure`): its GPU device lost, or an error nobody asked
//! for. It stops drawing, says so to telemetry, with what the renderer
//! held and last made, and where a new device may draw (a lost one, or
//! an allocation refused), starts again once, with half the memory it
//! held, the flight kept (`resume`: a reload is how Safari gives a page
//! a new device it can trust). A second failure within a minute of that
//! start (`render::memory::again`), or an error a new device would make again, is the page's end:
//! its fatal message, as every failed start's.
//!
//! The device's class and its budget (`render::memory`) are chosen here
//! too, from what the browser says of the device, before the renderer
//! makes anything.
//!
//! **Kept** in the tab's session storage, `ezfs.recover.v1`: the budget
//! the next start keeps to and when the last recovery began. A page
//! that does not keep its flight (`driven`, `still`: the gallery, the
//! timings) never starts again: its failure is its end, as before.

use render::memory::{Class, Device};
use render::{Failure, Renderer};
use wasm_bindgen::JsValue;

use crate::App;

pub const KEY: &str = "ezfs.recover.v1";

/// What a recovery leaves the next start.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Recovery {
    /// The bytes it may hold, of what `render::account` counts.
    pub budget: u64,
    /// When it began, ms since the epoch.
    pub at: f64,
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok()?
}

/// The recovery this start is, if a failure left one.
pub fn recovery() -> Option<Recovery> {
    serde_json::from_str(&storage()?.get_item(KEY).ok()??).ok()
}

/// What the browser says of the device: the screen in CSS pixels,
/// whether its pointer is a finger, and `navigator.deviceMemory` where
/// it has that. Read through JavaScript's names, none of which the page
/// needs beyond this.
pub fn device(window: &web_sys::Window) -> Device {
    let get = |object: &JsValue, name: &str| js_sys::Reflect::get(object, &JsValue::from_str(name)).ok();
    let screen = get(window, "screen").unwrap_or(JsValue::UNDEFINED);
    let side = |name| get(&screen, name).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let matches = |query: &str| {
        get(window, "matchMedia")
            .and_then(|f| js_sys::Function::from(f).call1(window, &JsValue::from_str(query)).ok())
            .and_then(|list| get(&list, "matches"))
            .and_then(|m| m.as_bool())
            .unwrap_or(false)
    };
    Device {
        screen: (side("width"), side("height")),
        touch_first: matches("(pointer: coarse) and (hover: none)"),
        memory_gb: get(&window.navigator(), "deviceMemory").and_then(|v| v.as_f64()),
    }
}

/// The budget a start keeps to: a recovery's, else its class's.
pub fn budget(device: &Device, recovery: Option<Recovery>) -> Option<u64> {
    match recovery {
        Some(r) => Some(r.budget),
        None => Class::of(device).budget(device),
    }
}

/// What the renderer holds now, of what `render::account` counts.
pub fn held(renderer: &Renderer, clouded: bool) -> u64 {
    render::memory::sum(&render::account(renderer.size(), renderer.scale(), renderer.tuning(), clouded), None)
}

/// The renderer has stopped drawing: said, and the page started again
/// or ended.
pub fn stopped(app: &mut App, failure: Failure) {
    app.stopped = true;
    let made = app.renderer.made().join(", ");
    let held = held(&app.renderer, true);
    let detail = format!(
        "{} after {} frames; holding {} MiB (picture {}x{}, samples {}); last made: {made}",
        failure.message,
        app.renderer.frame(),
        render::memory::mib(held),
        app.renderer.picture_size().0,
        app.renderer.picture_size().1,
        app.renderer.tuning().scene_samples().name(),
    );
    let now = js_sys::Date::now();
    let recovered = app.recovery.map(|r| r.at);
    if render::memory::again(failure.kind, crate::resume::kept(&app.start), recovered, now) {
        let budget = render::memory::halved(app.budget, held);
        crate::beacon::lost(&format!("{detail}; starting again within {} MiB", render::memory::mib(budget)));
        crate::resume::save(app);
        if let Some(storage) = storage() {
            let _ = storage.set_item(KEY, &serde_json::to_string(&Recovery { budget, at: now }).unwrap_or_default());
        }
        let _ = app.window.location().reload();
        return;
    }
    crate::beacon::lost(&detail);
    // A reload by hand after this tries again with half as much, as a
    // recovery that is not a quick one.
    if failure.kind.recoverable()
        && let Some(storage) = storage()
    {
        let _ = storage.set_item(KEY, &serde_json::to_string(&Recovery { budget: render::memory::halved(app.budget, held), at: 0.0 }).unwrap_or_default());
    }
    crate::fatal(&failure.message);
}
