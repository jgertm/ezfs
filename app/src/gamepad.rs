//! Reads the gamepads from the browser's Gamepad API into plain data;
//! `input::gamepad` takes it from there.
//!
//! The API is only there in a secure context (HTTPS, or localhost), and
//! browsers show a pad to a page only once a button on it has been
//! pressed while the page is in front.

use wasm_bindgen::JsCast;
use web_sys::{Gamepad, GamepadButton, GamepadMappingType, Window};

use input::Pad;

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
            standard: pad.mapping() == GamepadMappingType::Standard,
            timestamp: pad.timestamp(),
            axes: pad.axes().iter().map(|axis| axis.as_f64().unwrap_or(0.0)).collect(),
            buttons: pad
                .buttons()
                .iter()
                .map(|button| {
                    // A switch is pressed or not; some browsers give
                    // its value as 0 either way.
                    let button = button.unchecked_into::<GamepadButton>();
                    button.value().max(button.pressed() as u8 as f64)
                })
                .collect(),
        })
        .collect()
}
