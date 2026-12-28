//! The gamepads of a native program: what it read last
//! (`crate::native::Sim::set_pads`), already as the browser's Gamepad
//! API gives them; the layouts set up, the tuning of each pad and of the
//! mouse, and the automatic rudder are kept while it runs, and from run to run
//! in the file that `keep_in` names.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use input::{Layout, Pad};

use crate::platform::Window;

/// Where the native program keeps them, if it told one
/// (`native::keep_pads_in`): `Page::layouts` as a JSON object. A flight
/// with no window keeps none.
pub static KEPT_IN: OnceLock<PathBuf> = OnceLock::new();

/// The file's text still to be written: the newest replaces an older one.
static NEXT: Mutex<Option<Vec<u8>>> = Mutex::new(None);
static WRITER: Mutex<()> = Mutex::new(());

/// Gives a page that starts what the last run kept.
pub fn load(window: &Window) {
    let kept = KEPT_IN.get().and_then(|path| std::fs::read(path).ok()).and_then(|json| serde_json::from_slice(&json).ok());
    if let Some(kept) = kept {
        *window.layouts.borrow_mut() = kept;
    }
}

/// On a thread of its own: a disk may take longer than a frame has.
fn store(window: &Window) {
    let (Some(path), Ok(json)) = (KEPT_IN.get(), serde_json::to_vec(&*window.layouts.borrow())) else { return };
    *NEXT.lock().unwrap() = Some(json);
    std::thread::spawn(move || {
        let _one = WRITER.lock().unwrap();
        let Some(json) = NEXT.lock().unwrap().take() else { return };
        let part = path.with_extension("part");
        let _ = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&part, json)).and_then(|()| std::fs::rename(&part, path));
    });
}

pub fn saved_layout(window: &Window, id: &str) -> Option<Layout> {
    serde_json::from_str(window.layouts.borrow().get(id)?).ok()
}

pub fn save_layout(window: &Window, id: &str, layout: &Layout) {
    if let Ok(json) = serde_json::to_string(layout) {
        window.layouts.borrow_mut().insert(id.to_string(), json);
        store(window);
    }
}

/// Each pad's tuning, kept beside the layouts.
pub fn saved_tuning(window: &Window, id: &str) -> Option<input::tuning::Tuning> {
    serde_json::from_str(window.layouts.borrow().get(&format!("tune:{id}"))?).ok()
}

pub fn save_tuning(window: &Window, id: &str, tuning: &input::tuning::Tuning) {
    // A pad at the default has none, as in the page.
    if *tuning == input::device::tuning_of(id) {
        window.layouts.borrow_mut().remove(&format!("tune:{id}"));
    } else if let Ok(json) = serde_json::to_string(tuning) {
        window.layouts.borrow_mut().insert(format!("tune:{id}"), json);
    }
    store(window);
}

/// The mouse yoke's tuning, kept there too.
pub fn saved_mouse(window: &Window) -> Option<input::mouse::Tuning> {
    input::mouse::Tuning::parse(window.layouts.borrow().get("mouse")?)
}

pub fn save_mouse(window: &Window, tuning: &input::mouse::Tuning) {
    if *tuning == input::mouse::Tuning::default() {
        window.layouts.borrow_mut().remove("mouse");
    } else {
        window.layouts.borrow_mut().insert("mouse".into(), format!("{},{},{}", tuning.travel, tuning.deadzone, tuning.trim_px));
    }
    store(window);
}

/// The automatic rudder, kept there too while it is on.
pub fn saved_auto_rudder(window: &Window) -> bool {
    window.layouts.borrow().contains_key("auto-rudder")
}

pub fn save_auto_rudder(window: &Window, on: bool) {
    if on {
        window.layouts.borrow_mut().insert("auto-rudder".into(), "on".into());
    } else {
        window.layouts.borrow_mut().remove("auto-rudder");
    }
    store(window);
}

/// The fighter lessons done, kept there too.
pub fn saved_lessons(window: &Window) -> Vec<String> {
    window.layouts.borrow().get("lessons").and_then(|json| serde_json::from_str(json).ok()).unwrap_or_default()
}

pub fn save_lessons(window: &Window, done: &[&str]) {
    if let Ok(json) = serde_json::to_string(done) {
        window.layouts.borrow_mut().insert("lessons".into(), json);
        store(window);
    }
}

/// The first-flight tutorial completed, kept there too.
pub fn saved_tutorial(window: &Window) -> bool {
    window.layouts.borrow().contains_key("tutorial")
}

pub fn save_tutorial(window: &Window) {
    window.layouts.borrow_mut().insert("tutorial".into(), "completed".into());
    store(window);
}

pub fn forget_layout(window: &Window, id: &str) {
    window.layouts.borrow_mut().remove(id);
    store(window);
}

pub fn read(window: &Window) -> Vec<Pad> {
    window.pads.borrow().clone()
}
