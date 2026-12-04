//! Touch controls on the page: the thumbs' pointer events in,
//! `input::touch` in between, and a gamepad out, which flies and works
//! the menus with the real pads (`frame`, `input::gamepad::poll`).
//!
//! The controls are drawn by the page, not the renderer: elements over
//! the canvas, placed in CSS pixels of the viewport, so the picture's
//! render scale never moves or blurs them. They are hidden until the
//! page is touched, or from the start on a device whose pointer is a
//! finger, and are never on a page drawn for a picture (`bare`,
//! `driven`). A gamepad that flies hides them until the next touch.
//!
//! The events are taken at the window, before anything else on the page
//! sees them: one on a control is the controls' alone. One the controls
//! do not want, a tap on a menu over the sky, goes on to the menu.

use std::rc::Rc;

use input::Command;
use input::touch::{self as touch, Context, Control, Insets, Layout, Role, Side, Touch};
use js_sys::Reflect;
use wasm_bindgen::{JsCast, JsValue, prelude::Closure};
use web_sys::{Element, Event, Window};

use crate::{App, Shared, obey};

/// The touch pad's index among the gamepads: none a browser gives.
const INDEX: u32 = 1 << 20;

/// What the page keeps of the controls.
pub(crate) struct Page {
    shown: bool,
    /// Where everything is, for the viewport as it was last measured.
    layout: Layout,
    state: Touch,
    /// A menu was open last frame.
    menu: bool,
    /// The aircraft was on its wheels last frame.
    ground: bool,
    /// When a thumb last did something, ms, the pad's timestamp.
    stamp: f64,
    /// What was last written to the page, so that it is written again
    /// only when it changes.
    drawn: String,
    published: String,
}

impl Default for Page {
    fn default() -> Self {
        Page {
            shown: false,
            layout: Layout::new(0.0, 0.0, Insets::default()),
            state: Touch::default(),
            menu: false,
            ground: true,
            stamp: 0.0,
            drawn: String::new(),
            published: String::new(),
        }
    }
}

fn get(object: &JsValue, key: &str) -> JsValue {
    Reflect::get(object, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

fn number(object: &JsValue, key: &str) -> f64 {
    get(object, key).as_f64().unwrap_or(0.0)
}

fn element(window: &Window, selector: &str) -> Option<Element> {
    window.document()?.query_selector(selector).ok()?
}

/// The viewport, CSS pixels, and the safe area's insets, measured from
/// an element laid out by them (`#touch-safe`).
fn measure(window: &Window) -> Layout {
    let width = window.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    let height = window.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    let insets = element(window, "#touch-safe")
        .map(|safe| {
            let r = safe.get_bounding_client_rect_js();
            Insets {
                left: number(&r, "left").max(0.0),
                top: number(&r, "top").max(0.0),
                right: (width - number(&r, "right")).max(0.0),
                bottom: (height - number(&r, "bottom")).max(0.0),
            }
        })
        .unwrap_or_default();
    Layout::new(width, height, insets)
}

trait BoundingRect {
    fn get_bounding_client_rect_js(&self) -> JsValue;
}
impl BoundingRect for Element {
    fn get_bounding_client_rect_js(&self) -> JsValue {
        get(self.as_ref(), "getBoundingClientRect")
            .dyn_into::<js_sys::Function>()
            .ok()
            .and_then(|f| f.call0(self.as_ref()).ok())
            .unwrap_or(JsValue::UNDEFINED)
    }
}

const SIDES: [(Side, &str); 2] = [(Side::Left, "left"), (Side::Right, "right")];
const CONTROLS: [Control; 12] = [
    Control::Brake,
    Control::Back,
    Control::Actions,
    Control::View,
    Control::Recenter,
    Control::Pause,
    Control::Up,
    Control::Down,
    Control::Left,
    Control::Right,
    Control::Throttle,
    Control::Fullscreen,
];

/// The elements, once.
fn build(window: &Window) {
    let Some(body) = window.document().and_then(|d| d.body()) else { return };
    let mut html = String::from("<div id=\"touch-safe\"></div><div id=\"touch\" hidden>");
    for (_, side) in SIDES {
        html += &format!("<div class=\"tpad\" data-side=\"{side}\"></div>");
        for control in CONTROLS {
            let name = control.name();
            let inner = if control == Control::Throttle { "<i></i><b></b><span></span>" } else { "<span></span>" };
            html += &format!("<div class=\"tc\" data-side=\"{side}\" data-control=\"{name}\">{inner}</div>");
        }
    }
    for role in ["stick", "pedals", "look"] {
        html += &format!("<div class=\"tknob\" data-role=\"{role}\" hidden><i></i></div>");
    }
    html += "</div>";
    let _ = body.insert_adjacent_html("beforeend", &html);
}

fn px(v: f64) -> String {
    format!("{:.1}px", v)
}

/// Places the elements where the layout says.
fn place(window: &Window, page: &Page) {
    let l = &page.layout;
    if let Some(root) = element(window, "#touch") {
        let _ = root.set_attribute("style", &format!("font-size:{}", px(1.6 * l.mm)));
    }
    for &(side, control, r) in &l.controls {
        let name = SIDES.iter().find(|(s, _)| *s == side).unwrap().1;
        if let Some(e) = element(window, &format!("#touch .tc[data-side={name}][data-control={}]", control.name())) {
            let _ = e.set_attribute("style", &format!("left:{};top:{};width:{};height:{}", px(r.left), px(r.top), px(r.width()), px(r.height())));
        }
    }
    for (side, r) in &l.pads {
        let name = SIDES.iter().find(|(s, _)| s == side).unwrap().1;
        if let Some(e) = element(window, &format!("#touch .tpad[data-side={name}]")) {
            let _ = e.set_attribute("style", &format!("left:{};top:{};width:{};height:{}", px(r.left), px(r.top), px(r.width()), px(r.height())));
        }
    }
}

/// Shows the controls, measured for the viewport as it is now.
fn show(app: &mut App) {
    let page = &mut app.touch;
    page.shown = true;
    page.layout = measure(&app.window);
    page.drawn.clear();
    place(&app.window, page);
    if let Some(root) = element(&app.window, "#touch") {
        root.remove_attribute("hidden").ok();
    }
    crate::platform::set_body_class(&app.window, "touching", true);
}

fn hide(app: &mut App) {
    let page = &mut app.touch;
    page.shown = false;
    page.state = touch::release(&page.state);
    if let Some(root) = element(&app.window, "#touch") {
        root.set_attribute("hidden", "").ok();
    }
    crate::platform::set_body_class(&app.window, "touching", false);
    publish(app);
}

/// Lets go of every thumb: stick, pedals and brakes centre and come
/// off, the throttle and trims stay.
fn release(app: &mut App) {
    app.touch.state = touch::release(&app.touch.state);
}

fn listen(window: &Window, event: &str, capture: bool, handler: impl Fn(Event) + 'static) {
    let closure = Closure::<dyn Fn(Event)>::new(handler);
    let _ = window.add_event_listener_with_callback_and_bool(event, closure.as_ref().unchecked_ref(), capture);
    closure.forget();
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Down,
    Move,
    Up,
    Cancel,
}

fn pointer(shared: &Shared, kind: Kind, event: &Event) {
    let e: &JsValue = event.as_ref();
    if get(e, "pointerType").as_string().as_deref() != Some("touch") {
        return;
    }
    let id = number(e, "pointerId") as i32;
    let at = (number(e, "clientX"), number(e, "clientY"));
    let Ok(mut app) = shared.try_borrow_mut() else { return };
    let app = &mut *app;
    let now = app.window.performance().map_or(0.0, |p| p.now());
    let owned = app.touch.state.fingers.iter().any(|f| f.id == id && f.role != Role::Nothing);
    let take = |event: &Event| {
        event.prevent_default();
        event.stop_propagation();
    };
    match kind {
        Kind::Down => {
            if !app.touch.shown {
                show(app);
            }
            let context = Context { menu: app.pause.is_some(), throttle: app.flight.controls.throttle };
            let available = crate::fullscreen::available(&app.window);
            let shown = move |c: Control| c != Control::Fullscreen || available;
            let page = &mut app.touch;
            page.state = touch::down(&page.state, &page.layout, id, at, context, &shown);
            page.stamp = now;
            if page.state.fingers.iter().any(|f| f.id == id && f.role != Role::Nothing) {
                take(event);
            }
        }
        Kind::Move => {
            let page = &mut app.touch;
            page.state = touch::moved(&page.state, &page.layout, id, at);
            if owned {
                page.stamp = now;
                take(event);
            }
        }
        Kind::Up => {
            let (state, control) = touch::up(&app.touch.state, id);
            app.touch.state = state;
            app.touch.stamp = now;
            if owned {
                take(event);
            }
            // As the touch ends, where a browser lets a page go full
            // screen.
            if control == Some(Control::Fullscreen) {
                crate::fullscreen::toggle(app);
            }
        }
        Kind::Cancel => release(app),
    }
}

/// Listens to the thumbs, and shows the controls at once where the
/// pointer is a finger.
pub(crate) fn install(shared: &Shared) {
    let app = shared.borrow();
    if app.start.bare || app.driven {
        return;
    }
    let window = app.window.clone();
    drop(app);
    build(&window);
    for (name, kind) in [("pointerdown", Kind::Down), ("pointermove", Kind::Move), ("pointerup", Kind::Up), ("pointercancel", Kind::Cancel)] {
        let weak = Rc::downgrade(shared);
        listen(&window, name, true, move |event| {
            if let Some(shared) = weak.upgrade() {
                pointer(&shared, kind, &event);
            }
        });
    }
    // A long press would select or call up a menu of the browser's.
    listen(&window, "contextmenu", true, {
        let weak = Rc::downgrade(shared);
        move |event| {
            if weak.upgrade().is_some_and(|s| s.borrow().touch.shown) {
                event.prevent_default();
            }
        }
    });
    // The page hidden or out of focus lets go of the thumbs: their ends
    // would never come.
    for name in ["blur", "visibilitychange", "pagehide"] {
        let weak = Rc::downgrade(shared);
        listen(&window, name, false, move |_| {
            if let Some(shared) = weak.upgrade() {
                if let Ok(mut app) = shared.try_borrow_mut() {
                    release(&mut app);
                }
            }
        });
    }
    // A new viewport places the controls again; a turn of the screen
    // also lets go of the thumbs.
    for name in ["resize", "orientationchange"] {
        let weak = Rc::downgrade(shared);
        listen(&window, name, false, move |event| {
            let Some(shared) = weak.upgrade() else { return };
            let Ok(mut app) = shared.try_borrow_mut() else { return };
            let app = &mut *app;
            let layout = measure(&app.window);
            let turned = (layout.width > layout.height) != (app.touch.layout.width > app.touch.layout.height);
            if event.type_() == "orientationchange" || turned {
                release(app);
            }
            if app.touch.shown && layout != app.touch.layout {
                app.touch.layout = layout;
                place(&app.window, &app.touch);
            }
        });
    }
    let coarse = get(window.as_ref(), "matchMedia")
        .dyn_into::<js_sys::Function>()
        .ok()
        .and_then(|f| f.call1(window.as_ref(), &JsValue::from_str("(pointer: coarse)")).ok())
        .is_some_and(|m| get(&m, "matches").as_bool() == Some(true));
    if coarse {
        show(&mut shared.borrow_mut());
    }
}

/// The pad the thumbs make this frame, if the controls are shown; and
/// the throttle where a strip has put it.
pub(crate) fn pad(app: &mut App) -> Option<input::Pad> {
    if !app.touch.shown {
        return None;
    }
    let menu = app.pause.is_some();
    if menu != app.touch.menu {
        app.touch.menu = menu;
        if menu {
            // The flight is held behind the menu, so the pad's stick
            // going to centre is not seen as a release when it resumes:
            // the forces the thumbs held come off here.
            let held = |wanted: fn(&Role) -> bool| app.touch.state.fingers.iter().any(|f| wanted(&f.role));
            let (stick, pedals, brake) = (
                held(|r| matches!(r, Role::Stick { .. })),
                held(|r| matches!(r, Role::Pedals { .. } | Role::Brake { .. })) || (app.touch.ground && held(|r| matches!(r, Role::Stick { .. }))),
                held(|r| matches!(r, Role::Brake { .. })),
            );
            let controls = &mut app.flight.controls;
            if stick {
                (controls.pitch, controls.roll) = (0.0, 0.0);
            }
            if pedals {
                controls.yaw = 0.0;
            }
            if brake {
                controls.brake = 0.0;
            }
            release(app);
        }
    }
    if let Some(throttle) = app.touch.state.throttle {
        if throttle != app.flight.controls.throttle {
            obey(app, Command::SetThrottle(throttle));
        }
    }
    let page = &mut app.touch;
    let (state, pad) = touch::sample(&page.state, &page.layout, page.ground, INDEX, page.stamp);
    page.state = state;
    Some(pad)
}

/// After the frame's flight: what the controls show.
pub(crate) fn after(app: &mut App, ground: bool) {
    app.touch.ground = ground;
    // A gamepad picked up hides the controls.
    if app.touch.shown && app.pads.pad.as_ref().is_some_and(|p| p.id != touch::ID) {
        hide(app);
        return;
    }
    if !app.touch.shown {
        return;
    }
    draw(app);
    publish(app);
}

/// The labels, which buttons are down, the throttle and the thumbs'
/// knobs: written when they change.
fn draw(app: &mut App) {
    let window = app.window.clone();
    let page = &app.touch;
    let menu = page.menu;
    let fullscreen = crate::fullscreen::available(&window);
    let on = crate::fullscreen::active(&window);
    let throttle = (app.flight.controls.throttle * 100.0).round();
    let down: Vec<String> = page
        .state
        .fingers
        .iter()
        .filter_map(|f| match f.role {
            Role::Button(c) => Some(c.name().to_string()),
            Role::Brake { .. } => Some("brake".into()),
            Role::Throttle { .. } => Some("throttle".into()),
            _ => None,
        })
        .collect();
    let knobs: Vec<(String, Option<((f64, f64), (f64, f64), f64)>)> = [("stick", touch::STICK_TRAVEL), ("pedals", touch::PEDAL_TRAVEL), ("look", touch::LOOK_TRAVEL)]
        .iter()
        .map(|&(role, travel)| {
            let at = page.state.fingers.iter().find_map(|f| match (role, f.role) {
                ("stick", Role::Stick { from }) | ("pedals", Role::Pedals { from }) | ("look", Role::Look { from }) => Some((from, f.at)),
                _ => None,
            });
            (role.to_string(), at.map(|(from, at)| (from, at, travel * page.layout.mm)))
        })
        .collect();
    let signature = format!("{menu}{fullscreen}{on}{throttle}{down:?}{knobs:?}{:?}", page.layout.mm);
    if signature == app.touch.drawn {
        return;
    }
    app.touch.drawn = signature;
    for (_, side) in SIDES {
        for control in CONTROLS {
            let Some(e) = element(&window, &format!("#touch .tc[data-side={side}][data-control={}]", control.name())) else { continue };
            let shown = touch::visible(control, menu) && (control != Control::Fullscreen || fullscreen);
            let _ = if shown { e.remove_attribute("hidden") } else { e.set_attribute("hidden", "") };
            let _ = e.class_list().toggle_with_force("down", down.iter().any(|d| d == control.name()));
            let _ = e.class_list().toggle_with_force("on", control == Control::Fullscreen && on);
            if let Ok(Some(label)) = e.query_selector("span") {
                let text = if control == Control::Throttle { format!("{throttle:.0}") } else { control.label(menu).to_string() };
                label.set_text_content(Some(&text));
            }
            if control == Control::Throttle {
                if let Ok(Some(fill)) = e.query_selector("i") {
                    let _ = fill.set_attribute("style", &format!("height:{throttle:.0}%"));
                }
                if let Ok(Some(label)) = e.query_selector("b") {
                    label.set_text_content(Some(control.label(menu)));
                }
            }
        }
    }
    for (role, knob) in knobs {
        let Some(e) = element(&window, &format!("#touch .tknob[data-role={role}]")) else { continue };
        match knob {
            Some(((x0, y0), (x, y), travel)) => {
                let _ = e.remove_attribute("hidden");
                let _ = e.set_attribute("style", &format!("left:{};top:{};width:{};height:{}", px(x0 - travel), px(y0 - travel), px(2.0 * travel), px(2.0 * travel)));
                let (dx, dy) = (x - x0, y - y0);
                let scale = (travel / dx.hypot(dy)).min(1.0);
                if let Ok(Some(dot)) = e.query_selector("i") {
                    let _ = dot.set_attribute("style", &format!("left:{};top:{}", px(travel + dx * scale), px(travel + dy * scale)));
                }
            }
            None => {
                let _ = e.set_attribute("hidden", "");
            }
        }
    }
}

/// What the controls are doing, for tests: `data-touch` on the body.
fn publish(app: &mut App) {
    let page = &app.touch;
    let roles: Vec<&str> = page
        .state
        .fingers
        .iter()
        .map(|f| match f.role {
            Role::Stick { .. } => "stick",
            Role::Pedals { .. } => "pedals",
            Role::Brake { .. } => "brake",
            Role::Throttle { .. } => "throttle",
            Role::Look { .. } => "look",
            Role::Button(c) => c.name(),
            Role::Nothing => "nothing",
        })
        .collect();
    let state = serde_json::json!({
        "shown": page.shown,
        "menu": page.menu,
        "fingers": roles,
        "mm": page.layout.mm,
        "fullscreen": crate::fullscreen::active(&app.window),
        "fullscreen_available": crate::fullscreen::available(&app.window),
    })
    .to_string();
    if state != app.touch.published {
        crate::platform::set_body(&app.window, "data-touch", Some(&state));
        app.touch.published = state;
    }
}

/// The page went into full screen or out: the full screen control says
/// which.
pub(crate) fn refresh(app: &mut App) {
    if app.touch.shown {
        app.touch.drawn.clear();
        draw(app);
        publish(app);
    }
}
