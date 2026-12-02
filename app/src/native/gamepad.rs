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

pub fn forget_layout(window: &Window, id: &str) {
    window.layouts.borrow_mut().remove(id);
}

pub fn read(window: &Window) -> Vec<Pad> {
    window.pads.borrow().clone()
}
