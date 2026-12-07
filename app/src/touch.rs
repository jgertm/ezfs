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
//! At rest they are faint outlines; a control comes up to full strength
//! with a thumb on it or near it (`input::touch::lit`), and fades back.
//! The pad is a faint ring until a thumb is on it, then a ring and a
//! knob where the thumb is.
//!
//! The events are taken at the window, before anything else on the page
//! sees them: one on a control is the controls' alone. One the controls
//! do not want, a tap on a menu, goes on to the menu.

use std::rc::Rc;

use input::Command;
use input::touch::{self as touch, Context, Control, Insets, Layout, Mode, Role, Side, Touch};
use js_sys::Reflect;
use wasm_bindgen::{JsCast, JsValue, prelude::Closure};
use web_sys::{Element, Event, Window};

use crate::{App, Shared, obey};

/// The touch pad's index among the gamepads: none a browser gives.
const INDEX: u32 = 1 << 20;

/// What the page keeps of the controls.
pub(crate) struct Page {
    shown: bool,
    /// The viewport and its safe area as last measured, CSS pixels.
    viewport: (f64, f64, Insets),
    mode: Mode,
    /// Where everything is, for the viewport and the mode.
    layout: Layout,
    state: Touch,
    /// The aircraft was on its wheels last frame.
    ground: bool,
    /// When a thumb last did something, ms, the pad's timestamp.
    stamp: f64,
    /// What was last written to the page, so that it is written again
    /// only when it changes.
    drawn: String,
    placed: String,
    published: String,
}

impl Default for Page {
    fn default() -> Self {
        Page {
            shown: false,
            viewport: (0.0, 0.0, Insets::default()),
            mode: Mode::Flight,
            layout: Layout::new(0.0, 0.0, Insets::default(), Mode::Flight),
            state: Touch::default(),
            ground: true,
            stamp: 0.0,
            drawn: String::new(),
            placed: String::new(),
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

fn bounding(e: &Element) -> JsValue {
    get(e.as_ref(), "getBoundingClientRect")
        .dyn_into::<js_sys::Function>()
        .ok()
        .and_then(|f| f.call0(e.as_ref()).ok())
        .unwrap_or(JsValue::UNDEFINED)
}

/// The picture's box, CSS pixels, and the safe area's insets within it,
/// measured from an element laid out by them (`#touch-safe`). The
/// controls are laid out over the picture, so from the canvas's own box,
/// not the window's: in Safari the two differ while its toolbar shows or
/// hides, and the page is measured again every frame (`pad`), so that
/// the controls follow the picture through the toolbar's animation, which
/// sends no event until it ends.
fn measure(window: &Window) -> (f64, f64, Insets) {
    let picture = element(window, "#view").map(|c| bounding(&c));
    let (x, y, width, height) = match &picture {
        Some(r) if number(r, "width") > 0.0 => (number(r, "left"), number(r, "top"), number(r, "width"), number(r, "height")),
        _ => (
            0.0,
            0.0,
            window.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(0.0),
            window.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(0.0),
        ),
    };
    let insets = element(window, "#touch-safe")
        .map(|safe| {
            let r = bounding(&safe);
            Insets {
                left: (number(&r, "left") - x).max(0.0),
                top: (number(&r, "top") - y).max(0.0),
                right: (x + width - number(&r, "right")).max(0.0),
                bottom: (y + height - number(&r, "bottom")).max(0.0),
            }
        })
        .unwrap_or_default();
    (width, height, insets)
}

/// Lays the controls out again where the picture has changed size: a
/// toolbar shown or hidden, the screen turned.
fn follow(app: &mut App) {
    let viewport = measure(&app.window);
    if viewport == app.touch.viewport {
        return;
    }
    let (w, h, _) = app.touch.viewport;
    if (viewport.0 > viewport.1) != (w > h) {
        release(app);
    }
    app.touch.viewport = viewport;
    relayout(&mut app.touch);
    place(&app.window, &mut app.touch);
}

/// Lays the controls out again for the viewport and mode the page has.
fn relayout(page: &mut Page) {
    let (w, h, insets) = page.viewport;
    let travel = page.layout.stick_travel;
    page.layout = Layout::new(w, h, insets, page.mode);
    page.layout.stick_travel = travel;
}

/// What the controls are for now.
fn mode_of(app: &App) -> Mode {
    // The Gamepad screen keeps the controls flying: the stick is tried
    // there, and the rows are tapped.
    if crate::pause::tries_controls(app) {
        Mode::Flight
    } else if app.pause.is_some() {
        Mode::Menu
    } else if app.flight.actions.open {
        Mode::Actions
    } else {
        Mode::Flight
    }
}

const SIDES: [(Side, &str); 2] = [(Side::Left, "left"), (Side::Right, "right")];
const CONTROLS: [Control; 14] = [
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
    Control::Yaw,
    Control::Level,
    Control::Fullscreen,
];

fn side_name(side: Side) -> &'static str {
    SIDES.iter().find(|(s, _)| *s == side).unwrap().1
}

/// The elements, once: every control of every mode, placed or hidden
/// by `place`.
fn build(window: &Window) {
    let Some(body) = window.document().and_then(|d| d.body()) else { return };
    let mut html = String::from("<div id=\"touch-safe\"></div><div id=\"touch\" hidden>");
    for (_, side) in SIDES {
        // The stick's ring, the left's one control, says what it is.
        if side == "left" {
            html += &format!("<div class=\"tpad\" data-side=\"left\"><span>{}</span></div>", input::touch::STICK_LABEL);
        }
        for control in CONTROLS {
            let name = control.name();
            let inner = match control {
                Control::Throttle => "<i></i><b></b><span></span><em></em>",
                Control::Yaw => "<i></i><span></span>",
                _ => "<span></span>",
            };
            html += &format!("<div class=\"tc\" data-side=\"{side}\" data-control=\"{name}\" hidden>{inner}</div>");
        }
    }
    for role in ["stick", "pedals"] {
        html += &format!("<div class=\"tknob\" data-role=\"{role}\" hidden><i></i></div>");
    }
    html += "</div>";
    let _ = body.insert_adjacent_html("beforeend", &html);
}

fn px(v: f64) -> String {
    format!("{:.1}px", v)
}

fn rect_style(r: &touch::Rect) -> String {
    format!("left:{};top:{};width:{};height:{}", px(r.left), px(r.top), px(r.width()), px(r.height()))
}

/// Places the elements where the layout says, and hides the rest: when
/// the viewport or the mode changes.
fn place(window: &Window, page: &mut Page) {
    let l = &page.layout;
    let ratio = crate::platform::pixel_ratio(window);
    let signature = format!("{:?}{ratio}", l);
    if signature == page.placed {
        return;
    }
    page.placed = signature;
    if let Some(root) = element(window, "#touch") {
        // The labels at the menu's one text size: the 11 px font with a
        // font pixel on whole device pixels (pause::text_size).
        let label = 11.0 * ratio.round().max(1.0) / ratio;
        let _ = root.set_attribute("style", &format!("font-size:{};--label:{}", px(1.7 * l.mm), px(label)));
        let _ = root.set_attribute("data-mode", &format!("{:?}", l.mode).to_lowercase());
    }
    for (side, name) in SIDES {
        for control in CONTROLS {
            let Some(e) = element(window, &format!("#touch .tc[data-side={name}][data-control={}]", control.name())) else { continue };
            match l.controls.iter().find(|(s, c, _)| *s == side && *c == control) {
                Some((_, _, r)) => {
                    let _ = e.set_attribute("style", &rect_style(r));
                    let _ = e.remove_attribute("data-unplaced");
                }
                None => {
                    let _ = e.set_attribute("data-unplaced", "");
                }
            }
        }
        if let Some(e) = element(window, &format!("#touch .tpad[data-side={name}]")) {
            match l.pad(side) {
                Some(r) => {
                    let _ = e.set_attribute("style", &rect_style(&r));
                    let _ = e.remove_attribute("data-unplaced");
                }
                None => {
                    let _ = e.set_attribute("data-unplaced", "");
                }
            }
        }
    }
    page.drawn.clear();
}

/// Shows the controls, measured for the viewport as it is now.
fn show(app: &mut App) {
    let mode = mode_of(app);
    let page = &mut app.touch;
    page.shown = true;
    page.viewport = measure(&app.window);
    page.mode = mode;
    relayout(page);
    page.placed.clear();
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
            let context = Context { mode: app.touch.mode, throttle: app.flight.controls.throttle };
            let available = crate::fullscreen::available(&app.window);
            let shown = move |c: Control| c != Control::Fullscreen || available;
            let page = &mut app.touch;
            page.state = touch::down(&page.state, &page.layout, id, at, context, &shown);
            page.stamp = now;
            if page.state.fingers.iter().any(|f| f.id == id && f.role != Role::Nothing) {
                take(event);
            }
            draw(app);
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
    // A turn of the screen lets go of the thumbs, whatever the size
    // does; the size itself is followed every frame.
    let weak = Rc::downgrade(shared);
    listen(&window, "orientationchange", false, move |_| {
        if let Some(shared) = weak.upgrade() {
            if let Ok(mut app) = shared.try_borrow_mut() {
                release(&mut app);
            }
        }
    });
    let weak = Rc::downgrade(shared);
    listen(&window, "resize", false, move |_| {
        if let Some(shared) = weak.upgrade() {
            if let Ok(mut app) = shared.try_borrow_mut() {
                if app.touch.shown {
                    follow(&mut app);
                }
            }
        }
    });
    let coarse = get(window.as_ref(), "matchMedia")
        .dyn_into::<js_sys::Function>()
        .ok()
        .and_then(|f| f.call1(window.as_ref(), &JsValue::from_str("(pointer: coarse)")).ok())
        .is_some_and(|m| get(&m, "matches").as_bool() == Some(true));
    if coarse {
        show(&mut shared.borrow_mut());
    }
}

/// The pad the thumbs make this frame, if the controls are shown; the
/// throttle where a strip has put it, and the view where a drag on the
/// sky has turned it.
pub(crate) fn pad(app: &mut App) -> Option<input::Pad> {
    if !app.touch.shown {
        return None;
    }
    follow(app);
    let mode = mode_of(app);
    if mode != app.touch.mode {
        if mode == Mode::Menu {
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
        app.touch.mode = mode;
        relayout(&mut app.touch);
        place(&app.window, &mut app.touch);
    }
    if let Some(throttle) = app.touch.state.throttle {
        if throttle != app.flight.controls.throttle {
            obey(app, Command::SetThrottle(throttle));
        }
    }
    // The stick's travel, as the touch pad's tuning has it.
    let travel = app.start.settings.tuning.unwrap_or_else(|| input::tuning::of(&app.tunings, touch::ID)).stick;
    if travel != app.touch.layout.stick_travel {
        app.touch.layout.stick_travel = travel;
        place(&app.window, &mut app.touch);
    }
    let page = &mut app.touch;
    let (state, pad, (yaw, pitch)) = touch::sample(&page.state, &page.layout, page.ground, INDEX, page.stamp);
    page.state = state;
    if yaw != 0.0 || pitch != 0.0 {
        obey(app, Command::Look { yaw, pitch });
    }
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

/// The labels, which controls are lit and down, the throttle and the
/// thumbs' knobs: written when they change.
fn draw(app: &mut App) {
    let window = app.window.clone();
    let page = &app.touch;
    let mode = page.mode;
    let fullscreen = crate::fullscreen::available(&window);
    let on = crate::fullscreen::active(&window);
    let throttle = (app.flight.controls.throttle * 100.0).round();
    // The parking brake, set at a start on the runway until the throttle
    // opens or the brakes are touched: BRAKE says PARK, in amber.
    let parked = app.flight.parking_brake;
    let lit = touch::lit(&page.state, &page.layout);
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
    // A thumb on the stick: its ring where it landed, its knob where it
    // is, and the resting ring gone. The pedals are YAW's own knob.
    let knobs: Vec<(&str, Option<((f64, f64), (f64, f64))>)> = ["stick", "pedals"]
        .iter()
        .map(|&role| {
            let at = page.state.fingers.iter().find_map(|f| match (role, f.role) {
                ("stick", Role::Stick { from }) => Some((from, f.at)),
                _ => None,
            });
            (role, at)
        })
        .collect();
    let pedals = page.state.fingers.iter().find_map(|f| match f.role {
        Role::Pedals { from } => Some(f.at.0 - from.0),
        _ => None,
    });
    let touched: Vec<Side> = knobs.iter().filter_map(|(_, k)| k.and_then(|(from, _)| page.layout.side_at(from))).collect();
    let signature = format!("{mode:?}{fullscreen}{on}{throttle}{parked}{lit:?}{down:?}{knobs:?}{pedals:?}{touched:?}{}", page.placed.len());
    if signature == app.touch.drawn {
        return;
    }
    app.touch.drawn = signature;
    let page = &app.touch;
    let travel = page.layout.stick_travel * page.layout.mm;
    for (side, name) in SIDES {
        for control in CONTROLS {
            let Some(e) = element(&window, &format!("#touch .tc[data-side={name}][data-control={}]", control.name())) else { continue };
            let shown = page.layout.controls.iter().any(|(s, c, _)| *s == side && *c == control) && (control != Control::Fullscreen || fullscreen);
            let _ = if shown { e.remove_attribute("hidden") } else { e.set_attribute("hidden", "") };
            let classes = e.class_list();
            let _ = classes.toggle_with_force("lit", lit.contains(&(side, control)) || touch::closes(control, mode));
            let _ = classes.toggle_with_force("down", down.iter().any(|d| d == control.name()) && lit.contains(&(side, control)));
            let parking = control == Control::Brake && mode == touch::Mode::Flight && parked;
            let _ = classes.toggle_with_force("on", (control == Control::Fullscreen && on) || parking);
            if let Ok(Some(label)) = e.query_selector("span") {
                let text = match control {
                    Control::Throttle => format!("{throttle:.0}"),
                    _ if parking => format!("{}\nPARK", control.label(mode)),
                    _ => control.label(mode).to_string(),
                };
                label.set_text_content(Some(&text));
            }
            if control == Control::Yaw {
                // Its knob where the rudder is: off centre by the thumb's
                // slide, to the stop at the pedals' travel.
                let reach = touch::PEDAL_TRAVEL * page.layout.mm;
                let off = pedals.unwrap_or(0.0).clamp(-reach, reach);
                let _ = classes.toggle_with_force("lit", pedals.is_some() || lit.contains(&(side, control)));
                if let Ok(Some(knob)) = e.query_selector("i") {
                    let _ = knob.set_attribute("style", &format!("left:calc(50% + {})", px(off)));
                }
            }
            if control == Control::Throttle {
                // The fill and the handle at the setting; the setting beside
                // the handle, under it when there is room, else over it.
                if let Ok(Some(fill)) = e.query_selector("i") {
                    let _ = fill.set_attribute("style", &format!("height:{throttle:.0}%"));
                }
                if let Ok(Some(handle)) = e.query_selector("b") {
                    let _ = handle.set_attribute("style", &format!("bottom:{throttle:.0}%"));
                }
                if let Ok(Some(word)) = e.query_selector("em") {
                    word.set_text_content(Some(control.label(mode)));
                }
                let rect = page.layout.controls.iter().find(|(s, c, _)| *s == side && *c == control).map(|&(_, _, r)| r);
                if let (Ok(Some(label)), Some(r)) = (e.query_selector("span"), rect) {
                    let y = r.height() * (1.0 - throttle / 100.0);
                    let line = 13.0;
                    let held = down.iter().any(|d| d == "throttle");
                    let top = if held { y } else if y + 4.0 + line <= r.height() { y + 4.0 } else { y - 4.0 - line };
                    let _ = label.set_attribute("style", &format!("top:{}", px(top)));
                }
            }
        }
        if let Some(e) = element(&window, &format!("#touch .tpad[data-side={name}]")) {
            let _ = e.class_list().toggle_with_force("touched", touched.contains(&side));
        }
    }
    for (role, knob) in knobs {
        let Some(e) = element(&window, &format!("#touch .tknob[data-role={role}]")) else { continue };
        match knob {
            Some(((x0, y0), (x, y))) => {
                let _ = e.remove_attribute("hidden");
                let _ = e.set_attribute("style", &format!("left:{};top:{};width:{};height:{}", px(x0 - travel), px(y0 - travel), px(2.0 * travel), px(2.0 * travel)));
                let (dx, dy) = (x - x0, y - y0);
                let scale = if dx == 0.0 && dy == 0.0 { 1.0 } else { (travel / dx.hypot(dy)).min(1.0) };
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

/// Where the controls are, CSS pixels, while they are shown.
pub(crate) fn layout(app: &App) -> Option<&input::touch::Layout> {
    app.touch.shown.then_some(&app.touch.layout)
}

/// Where the menus, the Aircraft Actions list and the instruments go
/// while the controls are shown (`pause::draw`), CSS pixels, with the
/// viewport's width and whether it is upright (`Layout::panel`).
pub(crate) fn panel(app: &App) -> Option<(touch::Rect, f64, bool)> {
    let page = &app.touch;
    page.shown.then(|| (page.layout.panel(), page.layout.width, page.layout.portrait))
}

/// What the controls are doing, for tests: `data-touch` on the body,
/// with where the menu's rows and the instruments are drawn, CSS pixels.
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
    let panel = page.layout.panel();
    let state = serde_json::json!({
        "shown": page.shown,
        "mode": format!("{:?}", page.mode).to_lowercase(),
        "fingers": roles,
        "mm": page.layout.mm,
        "panel": [panel.left, panel.top, panel.right, panel.bottom],
        "fullscreen": crate::fullscreen::active(&app.window),
        "fullscreen_available": crate::fullscreen::available(&app.window),
        "drawn": crate::pause::drawn(app, page.layout.width),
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
