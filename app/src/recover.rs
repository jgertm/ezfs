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
use wasm_bindgen::{JsCast, JsValue};

use crate::App;

pub const KEY: &str = "ezfs.recover.v1";

/// What a recovery leaves the next starts in the tab, for
/// `render::memory::KEPT`.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Recovery {
    /// The bytes it may hold, all of it counted (`render::memory`).
    pub budget: u64,
    /// The starts made again on their own: one at most.
    pub tries: u32,
    /// When the failure was, ms since the epoch.
    pub at: f64,
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok()?
}

/// Forgets the tab's recovery (`fresh`): the page starts as a new tab's.
pub fn forget() {
    if let Some(storage) = storage() {
        let _ = storage.remove_item(KEY);
    }
}

/// The recovery this start keeps to, if a failure in the tab left one
/// within `KEPT`.
pub fn recovery() -> Option<Recovery> {
    let kept: Recovery = serde_json::from_str(&storage()?.get_item(KEY).ok()??).ok()?;
    (js_sys::Date::now() - kept.at < render::memory::KEPT).then_some(kept)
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

/// What the renderer holds now, all of it counted: the frame's own
/// counts (targets, the ground's buffers and tables) and what `account`
/// counts besides (the canvas, the clouds' noise, the waves' tiles).
pub fn held(renderer: &Renderer, counted: u64) -> u64 {
    let items = render::account(renderer.size(), renderer.scale(), renderer.tuning(), renderer.clouded());
    counted + items.iter().filter(|item| !item.target).map(|item| item.bytes).sum::<u64>()
}

/// How long a start again waits after letting go of the device, ms.
const RELOAD_AFTER: i32 = 1500;

/// Reloads the page after `ms`.
fn reload_after(window: &web_sys::Window, ms: i32) {
    let reload = wasm_bindgen::closure::Closure::once_into_js(|| {
        if let Some(window) = web_sys::window() {
            let _ = window.location().reload();
        }
    });
    let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(reload.unchecked_ref(), ms);
}

/// The renderer has stopped drawing: said, and the page started again,
/// once, or ended with its message.
pub fn stopped(app: &mut App, failure: Failure) {
    app.stopped = true;
    let made = app.renderer.made().join(", ");
    let held = held(&app.renderer, app.counted_bytes);
    let detail = format!(
        "{} after {} frames; holding {} MiB (picture {}x{}, samples {}, {} tiles); last made: {made}",
        failure.message,
        app.renderer.frame(),
        render::memory::mib(held),
        app.renderer.picture_size().0,
        app.renderer.picture_size().1,
        app.renderer.tuning().scene_samples().name(),
        app.renderer.tile_count(),
    );
    let now = js_sys::Date::now();
    let tries = app.recovery.map_or(0, |r| r.tries);
    let budget = render::memory::halved(app.budget, held);
    let keep = |tries| {
        if let Some(storage) = storage() {
            let _ = storage.set_item(KEY, &serde_json::to_string(&Recovery { budget, tries, at: now }).unwrap_or_default());
        }
    };
    if render::memory::again(failure.kind, crate::resume::kept(&app.start), tries) {
        crate::beacon::lost(&format!("{detail}; starting again within {} MiB", render::memory::mib(budget)));
        crate::resume::save(app);
        keep(tries + 1);
        // What the device held let go of first, and a moment for the
        // browser to free it, before the next page asks for its own.
        app.renderer.release();
        reload_after(&app.window, RELOAD_AFTER);
        return;
    }
    crate::beacon::lost(&detail);
    // A reload by hand after this starts within half as much, and is
    // not started again on its own.
    if failure.kind.recoverable() {
        keep(tries.max(1));
    }
    crate::fatal(&failure.message);
}
