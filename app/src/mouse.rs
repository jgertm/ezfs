//! The mouse or a trackpad as a yoke: its events in, `input::mouse` in
//! between, and a gamepad out, which flies with the real pads and the
//! touch controls (`frame`, `input::gamepad::poll`).
//!
//! In the page a click on the picture locks the pointer to it (the
//! Pointer Lock API, asking for movement without the system's
//! acceleration where the browser has it: Chrome and Edge on Windows and
//! macOS). Never on a page drawn for a picture (`bare`, `driven`), and
//! not for a touch or a pen: touch has its own controls. The native
//! program feeds the same functions from its window (`native::Sim`).
//!
//! What the page keeps from the browser, only while the pointer is
//! locked: the wheel's default (scrolling, and on a Mac trackpad the
//! swipe back and forward through the history and the pinch to zoom,
//! which come as wheel events) and the right button's menu. Nothing
//! while it is not, but for the wheel over the menu's map (`roam`).

use input::Command;
use input::mouse::{self, Escape, Mouse, Tuning};

use crate::{App, obey};

/// The mouse pad's index among the gamepads: none a browser gives, nor
/// the touch pad's.
const INDEX: u32 = (1 << 20) + 1;

/// What the page keeps of the mouse.
#[derive(Default)]
pub(crate) struct Page {
    pub(crate) state: Mouse,
    pub(crate) tuning: Tuning,
    /// The system scrolls the content with the fingers (macOS).
    pub(crate) natural: bool,
    /// What was last written to the page, so that it is written again
    /// only when it changes.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    drawn: String,
}

impl Page {
    pub(crate) fn new(tuning: Tuning, natural: bool) -> Page {
        Page { tuning, natural, ..Page::default() }
    }
}

/// Whether a key is held that turns the view with the mouse.
pub(crate) fn looks(app: &App) -> bool {
    input::key_held(input::Duty::Flight, input::Function::Look, &app.keys)
}

/// Whether the mouse holds the view.
pub(crate) fn turns(app: &App) -> bool {
    app.mouse.state.captured && (app.mouse.state.button_look || looks(app))
}

/// The lock was granted.
pub(crate) fn captured(app: &mut App, time: f64) {
    app.mouse.state = mouse::captured(&app.mouse.state, time);
}

/// The lock is gone: the stick centres.
pub(crate) fn lost(app: &mut App, time: f64) {
    if app.mouse.state.captured {
        app.mouse.state = mouse::lost(&app.mouse.state, time);
    }
}

pub(crate) fn moved(app: &mut App, dx: f64, dy: f64, shift: bool, time: f64) {
    let page = &mut app.mouse;
    page.state = mouse::moved(&page.state, &page.tuning, dx, dy, shift, time);
}

pub(crate) fn button(app: &mut App, button: i16, down: bool, time: f64) {
    let duty = crate::air_combat::duty(app);
    let page = &mut app.mouse;
    page.state = if down { mouse::pressed(&page.state, button, duty, time) } else { mouse::let_go(&page.state, button) };
}

pub(crate) fn wheel(app: &mut App, delta: f64, mode: u32, shift: bool, time: f64) {
    let page = &mut app.mouse;
    page.state = mouse::scrolled(&page.state, &page.tuning, delta, mode, page.natural, shift, time);
}

/// A key went down: one for pitch or roll takes its axis from the mouse;
/// Escape lets go of it first, and says whether it did (and is then the
/// mouse's, and pauses nothing).
pub(crate) fn key(app: &mut App, code: &str, time: f64) -> Option<Escape> {
    for function in input::key_functions(code) {
        app.mouse.state = mouse::key_takes(&app.mouse.state, function);
    }
    if code != "Escape" {
        return None;
    }
    let escape = mouse::escape(&app.mouse.state, time);
    if escape == Escape::Release {
        release(app, time);
    }
    (escape != Escape::Pass).then_some(escape)
}

/// Lets go of the pointer, from the page's side: the stick centres, and
/// the browser is asked to end the lock.
pub(crate) fn release(app: &mut App, time: f64) {
    lost(app, time);
    #[cfg(target_arch = "wasm32")]
    web::exit_lock(&app.window);
}

/// The pad the mouse makes this frame, once it has flown; the trim, the
/// throttle and the view where the wheel and a look have moved them. A
/// menu opening lets go of the pointer, as it lets go of the thumbs
/// (`touch::pad`): the flight is held behind it, so the stick going to
/// centre would not be seen as a release, and the force comes off here.
pub(crate) fn pad(app: &mut App, time: f64) -> Option<input::Pad> {
    if app.pause.is_some() && app.mouse.state.captured {
        let held = mouse::deflection(&app.mouse.state, &app.mouse.tuning);
        if held.0 != 0.0 {
            app.flight.controls.roll = 0.0;
        }
        if held.1 != 0.0 {
            app.flight.controls.pitch = 0.0;
        }
        release(app, time);
    }
    let (state, pad, taken) = mouse::sample(&app.mouse.state, &app.mouse.tuning, INDEX);
    app.mouse.state = state;
    if taken.look != (0.0, 0.0) {
        obey(app, Command::Look { yaw: taken.look.0, pitch: taken.look.1 });
    }
    if taken.trim != 0.0 {
        obey(app, Command::MoveTrim(taken.trim));
    }
    if taken.throttle != 0.0 {
        let throttle = (app.flight.controls.throttle + taken.throttle).clamp(0.0, 1.0);
        obey(app, Command::SetThrottle(throttle));
    }
    pad
}

/// After the frame's flight: the stick's indicator, and what the mouse
/// is doing for tests (`data-mouse` on the body).
pub(crate) fn after(app: &mut App) {
    let page = &app.mouse;
    let (x, y) = mouse::deflection(&page.state, &page.tuning);
    let look = turns(app);
    let state = serde_json::json!({
        "captured": page.state.captured,
        "stick": [x, y],
        "look": look,
        "flies": app.pads.pad.as_ref().is_some_and(|p| p.id == mouse::ID),
    })
    .to_string();
    if state == page.drawn {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    web::draw(&app.window, page.state.captured, (x, y), look);
    crate::platform::set_body(&app.window, "data-mouse", Some(&state));
    app.mouse.drawn = state;
}

#[cfg(target_arch = "wasm32")]
pub(crate) use web::install;
// The scene page has no menu, which asks for the mouse.
#[cfg(all(target_arch = "wasm32", not(stage)))]
pub(crate) use web::request;

#[cfg(target_arch = "wasm32")]
mod web {
    use std::rc::Rc;

    use js_sys::{Function, Object, Promise, Reflect};
    use wasm_bindgen::{JsCast, JsValue, prelude::Closure};
    use web_sys::{Element, Event, Window};

    use crate::Shared;

    fn get(object: &JsValue, key: &str) -> JsValue {
        Reflect::get(object, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
    }

    fn number(object: &JsValue, key: &str) -> f64 {
        get(object, key).as_f64().unwrap_or(0.0)
    }

    fn call(object: &JsValue, method: &str, args: &[JsValue]) -> Option<JsValue> {
        let f = get(object, method).dyn_into::<Function>().ok()?;
        f.apply(object, &args.iter().collect()).ok()
    }

    fn element(window: &Window, selector: &str) -> Option<Element> {
        window.document()?.query_selector(selector).ok()?
    }

    fn locked(app: &crate::App) -> bool {
        let document = app.window.document().map(JsValue::from).unwrap_or(JsValue::UNDEFINED);
        let element = get(&document, "pointerLockElement");
        !element.is_null() && !element.is_undefined() && element == JsValue::from(app.canvas.clone())
    }

    pub(super) fn exit_lock(window: &Window) {
        if let Some(document) = window.document() {
            call(document.as_ref(), "exitPointerLock", &[]);
        }
    }

    /// Asks for the pointer, from a click on the picture: without the
    /// system's acceleration where the browser can, so that where the
    /// hand is is where the stick is, and as it comes where it cannot
    /// (Firefox and Safari ignore the option; Chrome on Linux refuses
    /// it).
    pub(crate) fn request(app: &crate::App) {
        let canvas: JsValue = app.canvas.clone().into();
        let options = Object::new();
        let _ = Reflect::set(&options, &JsValue::from_str("unadjustedMovement"), &JsValue::TRUE);
        let asked = call(&canvas, "requestPointerLock", &[options.into()]);
        if let Some(promise) = asked.and_then(|p| p.dyn_into::<Promise>().ok()) {
            let again = Closure::once(move |_: JsValue| {
                if let Some(promise) = call(&canvas, "requestPointerLock", &[]).and_then(|p| p.dyn_into::<Promise>().ok()) {
                    // Refused again (too soon after Escape): nothing to do.
                    let quiet = Closure::<dyn FnMut(JsValue)>::new(|_: JsValue| {});
                    let _ = promise.catch(&quiet);
                    quiet.forget();
                }
            });
            let _ = promise.catch(&again);
            again.forget();
        }
    }

    fn listen(target: &JsValue, event: &str, passive: bool, handler: impl Fn(Event) + 'static) {
        let closure = Closure::<dyn Fn(Event)>::new(handler);
        let options = Object::new();
        let _ = Reflect::set(&options, &JsValue::from_str("passive"), &JsValue::from_bool(passive));
        let _ = Reflect::set(&options, &JsValue::from_str("capture"), &JsValue::TRUE);
        call(target, "addEventListener", &[JsValue::from_str(event), closure.as_ref().clone(), options.into()]);
        closure.forget();
    }

    /// The indicator, once; listens to the pointer, the wheel and the lock.
    pub(crate) fn install(shared: &Shared) {
        let app = shared.borrow();
        if app.start.bare || app.driven {
            return;
        }
        let window = app.window.clone();
        drop(app);
        if let Some(body) = window.document().and_then(|d| d.body()) {
            let _ = body.insert_adjacent_html("beforeend", "<div id=\"yoke\" hidden><i></i></div>");
        }
        let document: JsValue = window.document().map(JsValue::from).unwrap_or(JsValue::UNDEFINED);
        let on = |target: &JsValue, name: &str, passive: bool, handler: fn(&mut crate::App, &Event)| {
            let weak = Rc::downgrade(shared);
            listen(target, name, passive, move |event| {
                let Some(shared) = weak.upgrade() else { return };
                let Ok(mut app) = shared.try_borrow_mut() else { return };
                handler(&mut app, &event);
            });
        };
        on(&document, "pointerlockchange", true, |app, event| {
            let time = event.time_stamp();
            if locked(app) {
                if app.pause.is_some() {
                    // Granted as a menu opened: not wanted now.
                    exit_lock(&app.window);
                } else {
                    super::captured(app, time);
                }
            } else {
                super::lost(app, time);
            }
        });
        on(window.as_ref(), "mousemove", true, |app, event| {
            if app.mouse.state.captured {
                let e: &JsValue = event.as_ref();
                let shift = get(e, "shiftKey").as_bool() == Some(true);
                super::moved(app, number(e, "movementX"), number(e, "movementY"), shift, event.time_stamp());
            }
        });
        for (name, down) in [("mousedown", true), ("mouseup", false)] {
            let handler: fn(&mut crate::App, &Event) = if down {
                |app, event| {
                    if app.mouse.state.captured {
                        event.prevent_default();
                        super::button(app, number(event.as_ref(), "button") as i16, true, event.time_stamp());
                    }
                }
            } else {
                |app, event| super::button(app, number(event.as_ref(), "button") as i16, false, event.time_stamp())
            };
            on(window.as_ref(), name, true, handler);
        }
        // Not passive: a wheel's default is kept from the browser while
        // the mouse flies, and over the menu's map.
        on(window.as_ref(), "wheel", false, |app, event| {
            let e: &JsValue = event.as_ref();
            if !app.mouse.state.captured {
                // The menu's map, on which a trackpad's pinch comes with
                // Control.
                #[cfg(not(stage))]
                if crate::roam::wheel(app, number(e, "deltaY"), number(e, "deltaMode") as u32, get(e, "ctrlKey").as_bool() == Some(true)) {
                    event.prevent_default();
                }
                return;
            }
            event.prevent_default();
            let shift = get(e, "shiftKey").as_bool() == Some(true);
            let (dx, dy) = (number(e, "deltaX"), number(e, "deltaY"));
            let look = shift || app.mouse.state.button_look;
            let delta = if look && dx.abs() > dy.abs() { dx } else { dy };
            super::wheel(app, delta, number(e, "deltaMode") as u32, shift, event.time_stamp());
        });
        on(window.as_ref(), "contextmenu", true, |app, event| {
            if app.mouse.state.captured {
                event.prevent_default();
            }
        });
        // The page hidden or out of focus: the browser ends the lock, and
        // the stick centres now, whether or not it says so.
        for name in ["blur", "visibilitychange", "pagehide"] {
            on(window.as_ref(), name, true, |app, event| {
                if app.mouse.state.captured {
                    super::release(app, event.time_stamp());
                }
            });
        }
    }

    /// The stick's indicator: shown only while the mouse flies, a faint
    /// ring with a knob where the stick is, brighter off centre.
    pub(super) fn draw(window: &Window, captured: bool, (x, y): (f64, f64), look: bool) {
        let Some(yoke) = element(window, "#yoke") else { return };
        if !captured {
            let _ = yoke.set_attribute("hidden", "");
            return;
        }
        let _ = yoke.remove_attribute("hidden");
        let classes = yoke.class_list();
        let _ = classes.toggle_with_force("held", x != 0.0 || y != 0.0);
        let _ = classes.toggle_with_force("look", look);
        if let Ok(Some(knob)) = yoke.query_selector("i") {
            let _ = knob.set_attribute("style", &format!("left:{:.1}%;top:{:.1}%", 50.0 + 50.0 * x, 50.0 + 50.0 * y));
        }
    }
}
