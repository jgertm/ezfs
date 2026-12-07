//! The gamepads of a native program: what it read last
//! (`crate::native::Sim::set_pads`), already as the browser's Gamepad
//! API gives them; the layouts set up are kept while it runs.

use input::{Layout, Pad};

use crate::platform::Window;

pub fn saved_layout(window: &Window, id: &str) -> Option<Layout> {
    serde_json::from_str(window.layouts.borrow().get(id)?).ok()
}

pub fn save_layout(window: &Window, id: &str, layout: &Layout) {
    if let Ok(json) = serde_json::to_string(layout) {
        window.layouts.borrow_mut().insert(id.to_string(), json);
    }
}

/// Each pad's tuning, kept beside the layouts while the program runs.
pub fn saved_tuning(window: &Window, id: &str) -> Option<input::tuning::Tuning> {
    serde_json::from_str(window.layouts.borrow().get(&format!("tune:{id}"))?).ok()
}

pub fn save_tuning(window: &Window, id: &str, tuning: &input::tuning::Tuning) {
    // A pad at the default has none, as in the page.
    if *tuning == input::tuning::Tuning::default() {
        window.layouts.borrow_mut().remove(&format!("tune:{id}"));
    } else if let Ok(json) = serde_json::to_string(tuning) {
        window.layouts.borrow_mut().insert(format!("tune:{id}"), json);
    }
}

/// The mouse yoke's tuning, kept while the program runs.
pub fn saved_mouse(window: &Window) -> Option<input::mouse::Tuning> {
    input::mouse::Tuning::parse(window.layouts.borrow().get("mouse")?)
}

pub fn save_mouse(window: &Window, tuning: &input::mouse::Tuning) {
    if *tuning == input::mouse::Tuning::default() {
        window.layouts.borrow_mut().remove("mouse");
    } else {
        window.layouts.borrow_mut().insert("mouse".into(), format!("{},{},{}", tuning.travel, tuning.deadzone, tuning.trim_px));
    }
}

pub fn forget_layout(window: &Window, id: &str) {
    window.layouts.borrow_mut().remove(id);
}

pub fn read(window: &Window) -> Vec<Pad> {
    window.pads.borrow().clone()
}
