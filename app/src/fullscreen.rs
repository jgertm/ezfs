//! Full screen: the page's root element, so that the instruments and
//! the touch controls are in it, through the Fullscreen API
//! (https://fullscreen.spec.whatwg.org/), or Safari's prefixed one.
//!
//! A browser goes full screen only in answer to the user: a key, a
//! click, or a touch as it ends. The key (`Command::ToggleFullscreen`)
//! and the touch controls call in from their events; the pause menu's
//! row from the frame after, within the moment of activation a browser
//! allows for it. A pad's button is no such answer, so the row does
//! nothing worked by a pad alone.
//!
//! Where the page cannot go full screen the controls are not shown: on
//! an iPhone, whose Safari has the API for video only (a page added to
//! the home screen opens full screen by its manifest, `web/manifest.
//! webmanifest`), and where the window is full screen already and not by
//! the page, as the Steam Deck's kiosk is and a browser's own full
//! screen: the page could not take it out.

use js_sys::{Function, Reflect};
use wasm_bindgen::{JsCast, JsValue, prelude::Closure};
use web_sys::Window;

use crate::Shared;

fn get(object: &JsValue, key: &str) -> JsValue {
    Reflect::get(object, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

/// Calls `object[method](args)`, if there is such a method.
fn call(object: &JsValue, method: &str, args: &[JsValue]) -> Option<JsValue> {
    let f = get(object, method).dyn_into::<Function>().ok()?;
    f.apply(object, &args.iter().collect::<js_sys::Array>()).ok()
}

fn document(window: &Window) -> JsValue {
    window.document().map(JsValue::from).unwrap_or(JsValue::UNDEFINED)
}

/// The page is full screen, by its own asking.
pub(crate) fn active(window: &Window) -> bool {
    let d = document(window);
    ["fullscreenElement", "webkitFullscreenElement"].iter().any(|k| {
        let e = get(&d, k);
        !e.is_null() && !e.is_undefined()
    })
}

/// The page can go full screen and come out again.
pub(crate) fn available(window: &Window) -> bool {
    let d = document(window);
    let enabled = ["fullscreenEnabled", "webkitFullscreenEnabled"].iter().any(|k| get(&d, k).as_bool() == Some(true));
    let elsewise = call(window.as_ref(), "matchMedia", &[JsValue::from_str("(display-mode: fullscreen)")])
        .is_some_and(|m| get(&m, "matches").as_bool() == Some(true));
    enabled && (active(window) || !elsewise)
}

/// Into full screen, or out.
pub(crate) fn toggle(app: &mut crate::App) {
    let window = &app.window;
    if !available(window) {
        return;
    }
    let d = document(window);
    let promise = if active(window) {
        call(&d, "exitFullscreen", &[]).or_else(|| call(&d, "webkitExitFullscreen", &[]))
    } else {
        let root = get(&d, "documentElement");
        let options = js_sys::Object::new();
        let _ = Reflect::set(&options, &JsValue::from_str("navigationUI"), &JsValue::from_str("hide"));
        call(&root, "requestFullscreen", &[options.into()]).or_else(|| call(&root, "webkitRequestFullscreen", &[]))
    };
    quiet(promise);
}

/// A refusal is no error of the page's: the control stays as it was.
fn quiet(promise: Option<JsValue>) {
    if let Some(promise) = promise.and_then(|p| p.dyn_into::<js_sys::Promise>().ok()) {
        let ignore = Closure::<dyn FnMut(JsValue)>::new(|_| {});
        let _ = promise.catch(&ignore);
        ignore.forget();
    }
}

/// Follows the page into full screen and out, however it went (Escape,
/// the system's gesture, the controls): the controls say which, and a
/// page gone full screen asks to stay in landscape where the browser
/// allows that (Chrome and Firefox on Android; Safari does not).
pub(crate) fn install(shared: &Shared) {
    let window = shared.borrow().window.clone();
    for name in ["fullscreenchange", "webkitfullscreenchange"] {
        let weak = std::rc::Rc::downgrade(shared);
        let closure = Closure::<dyn Fn(web_sys::Event)>::new(move |_| {
            let Some(shared) = weak.upgrade() else { return };
            let Ok(mut app) = shared.try_borrow_mut() else { return };
            if active(&app.window) {
                let orientation = get(&get(app.window.as_ref(), "screen"), "orientation");
                quiet(call(&orientation, "lock", &[JsValue::from_str("landscape")]));
            }
            crate::touch::refresh(&mut app);
            crate::pause::publish(&app);
        });
        let _ = window.add_event_listener_with_callback(name, closure.as_ref().unchecked_ref());
        closure.forget();
    }
}
