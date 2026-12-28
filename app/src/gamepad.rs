//! Reads the gamepads from the browser's Gamepad API into plain data;
//! `input::gamepad` takes it from there.
//!
//! The API is only there in a secure context (HTTPS, or localhost), and
//! browsers show a pad to a page only once a button on it has been
//! pressed while the page is in front.
//!
//! Layouts the user set up (`input::setup`) are kept in the browser's
//! local storage, one entry for each pad: `ezfs.pad.v1:` and the
//! pad's id, holding the `input::Layout` as JSON.

use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Gamepad, GamepadButton, Storage, Window};

use input::{Layout, Pad};

/// Versioned: a layout from before a change to its meaning must not be
/// read as if it were current.
const LAYOUT_KEY: &str = "ezfs.pad.v1:";

fn storage(window: &Window) -> Option<Storage> {
    window.local_storage().ok()?
}

/// The layout saved for the pad with this id, if there is one.
pub fn saved_layout(window: &Window, id: &str) -> Option<Layout> {
    let json = storage(window)?.get_item(&format!("{LAYOUT_KEY}{id}")).ok()??;
    serde_json::from_str(&json).ok()
}

/// Saves a pad's layout for later visits. Where the browser keeps
/// nothing for the page, the layout lasts as long as the page.
pub fn save_layout(window: &Window, id: &str, layout: &Layout) {
    if let (Some(storage), Ok(json)) = (storage(window), serde_json::to_string(layout)) {
        let _ = storage.set_item(&format!("{LAYOUT_KEY}{id}"), &json);
    }
}

/// Each pad's tuning (`input::tuning`) is kept the same way, under
/// `ezfs.tune.v1:` and the pad's id, as JSON; a pad at the default has
/// none.
const TUNING_KEY: &str = "ezfs.tune.v1:";

pub fn saved_tuning(window: &Window, id: &str) -> Option<input::tuning::Tuning> {
    let json = storage(window)?.get_item(&format!("{TUNING_KEY}{id}")).ok()??;
    serde_json::from_str(&json).ok()
}

pub fn save_tuning(window: &Window, id: &str, tuning: &input::tuning::Tuning) {
    let Some(storage) = storage(window) else { return };
    let key = format!("{TUNING_KEY}{id}");
    if *tuning == input::device::tuning_of(id) {
        let _ = storage.remove_item(&key);
    } else if let Ok(json) = serde_json::to_string(tuning) {
        let _ = storage.set_item(&key, &json);
    }
}

/// The fighter lessons done (`crate::lesson`), `ezfs.lessons.v1`: a JSON
/// list of their names.
const LESSONS_KEY: &str = "ezfs.lessons.v1";

pub fn saved_lessons(window: &Window) -> Vec<String> {
    let json = storage(window).and_then(|s| s.get_item(LESSONS_KEY).ok().flatten());
    json.and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
}

pub fn save_lessons(window: &Window, done: &[&str]) {
    if let (Some(storage), Ok(json)) = (storage(window), serde_json::to_string(done)) {
        let _ = storage.set_item(LESSONS_KEY, &json);
    }
}

/// The first-flight tutorial completed (`crate::tutorial`),
/// `ezfs.tutorial.completed.v1`: there once it is.
const TUTORIAL_KEY: &str = "ezfs.tutorial.completed.v1";

pub fn saved_tutorial(window: &Window) -> bool {
    storage(window).and_then(|s| s.get_item(TUTORIAL_KEY).ok().flatten()).is_some()
}

pub fn save_tutorial(window: &Window) {
    if let Some(storage) = storage(window) {
        let _ = storage.set_item(TUTORIAL_KEY, "1");
    }
}

/// The mouse yoke's tuning, as the address writes it (`settings.rs`):
/// `ezfs.mouse.v1`; none at the default.
const MOUSE_KEY: &str = "ezfs.mouse.v1";

pub fn saved_mouse(window: &Window) -> Option<input::mouse::Tuning> {
    input::mouse::Tuning::parse(&storage(window)?.get_item(MOUSE_KEY).ok()??)
}

pub fn save_mouse(window: &Window, tuning: &input::mouse::Tuning) {
    let Some(storage) = storage(window) else { return };
    if *tuning == input::mouse::Tuning::default() {
        let _ = storage.remove_item(MOUSE_KEY);
    } else {
        let _ = storage.set_item(MOUSE_KEY, &format!("{},{},{}", tuning.travel, tuning.deadzone, tuning.trim_px));
    }
}

/// The automatic rudder (`settings.rs`), `ezfs.auto-rudder.v1`: there while
/// it is on.
const AUTO_RUDDER_KEY: &str = "ezfs.auto-rudder.v1";

pub fn saved_auto_rudder(window: &Window) -> bool {
    storage(window).and_then(|s| s.get_item(AUTO_RUDDER_KEY).ok().flatten()).is_some()
}

pub fn save_auto_rudder(window: &Window, on: bool) {
    let Some(storage) = storage(window) else { return };
    let _ = if on { storage.set_item(AUTO_RUDDER_KEY, "on") } else { storage.remove_item(AUTO_RUDDER_KEY) };
}

pub fn forget_layout(window: &Window, id: &str) {
    if let Some(storage) = storage(window) {
        let _ = storage.remove_item(&format!("{LAYOUT_KEY}{id}"));
    }
}

/// A snapshot of every connected gamepad; none where the browser has no
/// Gamepad API or does not let this page use it.
pub fn read(window: &Window) -> Vec<Pad> {
    let Ok(pads) = window.navigator().get_gamepads() else {
        return Vec::new();
    };
    pads.iter()
        // The list has a null for every slot without a pad.
        .filter(|pad| pad.is_object())
        .map(|pad| pad.unchecked_into::<Gamepad>())
        .filter(|pad| pad.connected())
        .map(|pad| Pad {
            index: pad.index(),
            id: pad.id(),
            // Read as the text it is: browsers have values of their own
            // here, and the readout shows whatever it says.
            mapping: js_sys::Reflect::get(&pad, &JsValue::from_str("mapping"))
                .ok()
                .and_then(|mapping| mapping.as_string())
                .unwrap_or_default(),
            timestamp: pad.timestamp(),
            axes: pad.axes().iter().map(|axis| axis.as_f64().unwrap_or(0.0)).collect(),
            buttons: pad
                .buttons()
                .iter()
                .map(|button| {
                    // A switch is pressed or not; some browsers give
                    // its value as 0 either way. An analogue trigger is
                    // pressed from a small value on (Chrome: past 30 of
                    // 255): its value, not 1, is how far it is pulled.
                    let button = button.unchecked_into::<GamepadButton>();
                    let value = button.value();
                    if value > 0.0 { value } else { button.pressed() as u8 as f64 }
                })
                .collect(),
            tuning: Default::default(),
            own: Default::default(),
        })
        .collect()
}
