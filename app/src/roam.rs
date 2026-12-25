//! The player's hands on the pause menu's map: a drag, the wheel, a pinch,
//! two fingers, keys and a gamepad move and zoom it (`chart::moved`), a click
//! puts a marker on it, and the marker's buttons take the flight there, or to
//! the start of the runway under it (`pause::fly_to`).
//!
//! | Hand | Moves | Zooms | Marks | Goes |
//! |---|---|---|---|---|
//! | Mouse | drag | wheel, about the pointer | click | button, or a double click |
//! | Trackpad | drag | pinch or two fingers | click | the same |
//! | Touch | one finger | two fingers | tap | button, or a double tap |
//! | Keys | | `+` and `-` | | |
//! | Gamepad | right stick, which moves a cross-hair | the triggers | select | select |
//!
//! Escape, or the gamepad's back, takes the marker away first. The aim button
//! on the map, or Home, brings the map back to the aircraft.
//!
//! The map's own pixels are renderer pixels from its top left corner.

use input::Function;
use render::ui::{Font, Frame};

use crate::pause::{DIM, FOCUS, GOLD, INK, PANEL};
use crate::{App, map, pause, platform};

/// The pointer of a mouse among the fingers.
pub(crate) const MOUSE: i32 = -1;

/// How far a press goes before it is a drag, and how near the last a second
/// click is, font pixels; and how soon after it, ms. Choices.
const SLOP: f32 = 6.0;
const DOUBLE: f64 = 500.0;

/// One press of a key or a button zooms by so much: two are twice as near.
const STEP: f64 = std::f64::consts::SQRT_2;
/// How far a wheel turns for the map to be e times as large, px (a notch is
/// 100: a quarter), and a trackpad's pinch, whose events are finer.
const WHEEL: f64 = 450.0;
const PINCH: f64 = 100.0;
/// The gamepad's: map widths a second at the stick's end, and e-folds a
/// second at the trigger's.
const STICK: f64 = 0.6;
const TRIGGER: f64 = 1.4;
/// How near the edge the cross-hair comes before the map moves under it, of
/// the map's size.
const EDGE: f32 = 0.12;

/// How far from its runways, or its middle, a click is an airport's, font
/// pixels: a little more than its symbol.
const NEAR: f32 = 12.0;

/// A finger, or the mouse's button, down on the map.
#[derive(Clone, Copy, Debug)]
struct Finger {
    id: i32,
    from: [f32; 2],
    at: [f32; 2],
    dragged: bool,
}

/// Where the player has the map: plain data, with the menu that is open.
#[derive(Clone, Debug)]
pub(crate) struct Roam {
    /// The place in the map's middle, degrees; None on the aircraft.
    pub(crate) at: Option<[f64; 2]>,
    pub(crate) width_nm: f64,
    /// The place marked, degrees, and which of its buttons has the focus.
    pub(crate) marker: Option<[f64; 2]>,
    focus: usize,
    /// The gamepad's cross-hair, while the gamepad has the map.
    cross: Option<[f32; 2]>,
    fingers: Vec<Finger>,
    /// Where the pointer was last, renderer pixels.
    pointer: (f32, f32),
    /// The last click, for a second: when, ms, and where.
    clicked: Option<(f64, [f32; 2])>,
    /// When the gamepad was last looked at, ms.
    padded: f64,
}

impl Default for Roam {
    fn default() -> Roam {
        Roam { at: None, width_nm: map::WIDTH_NM, marker: None, focus: 0, cross: None, fingers: Vec::new(), pointer: (0.0, 0.0), clicked: None, padded: 0.0 }
    }
}

/// Where a marker's button takes the flight.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum To {
    /// Into the air at a place, degrees.
    Air([f64; 2]),
    /// To the start of a runway: the airport's code and the runway's end.
    Runway(String, String),
}

impl To {
    fn label(&self) -> String {
        match self {
            To::Air(_) => "FLY HERE".into(),
            To::Runway(code, end) => format!("{code} RWY {end}"),
        }
    }
}

/// A thing on the map that is pressed.
#[derive(Clone, Debug, PartialEq)]
enum Button {
    Closer,
    Farther,
    /// Back to the aircraft.
    Home,
    To(usize, To),
}

/// The open map: the player's state, the view, and its rectangle.
fn open(app: &App) -> Option<(&Roam, chart::View, [f32; 4])> {
    let p = app.pause.as_ref().filter(|p| !p.busy)?;
    let rect = pause::map_place(app, p)?;
    Some((&p.roam, map::view(app, [rect[2], rect[3]], pause::text_size(app)), rect))
}

fn roam(app: &mut App) -> &mut Roam {
    app.rested = None;
    &mut app.pause.as_mut().expect("the menu is open").roam
}

/// The map as `view` has it. The runways' numbers, and the starts there, are
/// the airports' index's.
fn set(app: &mut App, view: chart::View) {
    let r = roam(app);
    (r.at, r.width_nm) = (view.at, view.width_nm);
    pause::ask_index(app);
    tell(app);
}

/// What the hands have done, for a test of the page: `data-map`.
fn tell(app: &App) {
    let Some(p) = &app.pause else { return };
    let told = serde_json::json!({ "at": p.roam.at, "width_nm": p.roam.width_nm, "marker": p.roam.marker });
    platform::set_body(&app.window, "data-map", Some(&told.to_string()));
}

fn within([_, _, w, h]: [f32; 4], [x, y]: [f32; 2]) -> bool {
    (0.0..w).contains(&x) && (0.0..h).contains(&y)
}

/// Whether a flight can be taken elsewhere now: not in a round of Air
/// Combat, which has its place, nor in the tutorial.
fn travels(app: &App) -> bool {
    app.combat.is_none() && app.tutorial.is_none() && !crate::air_combat::plays(app) && !pause::stages_combat(app)
}

/// The runway's start at a click: of the nearest airport within `NEAR`, the
/// end of its runway nearest the click where the runway is longer than the
/// airport's symbol, else the one into the wind.
fn runway(app: &App, view: &chart::View, click: [f64; 2]) -> Option<To> {
    let index = app.index.as_ref()?;
    let (t, u) = (chart::Transform::new(view), view.text / 8.0);
    let at = t.pixel(click[0], click[1]);
    let reach = f64::from(NEAR * u) / t.scale / chart::NM;
    let from = |q: [f32; 2]| (q[0] - at[0]).hypot(q[1] - at[1]);
    let ends = |r: &session::index::Runway| [0, 1].map(|n| t.pixel(r.ends[n].lat, r.ends[n].lon));
    // How far the click is from a line.
    let off = |[a, b]: [[f32; 2]; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let along = (((at[0] - a[0]) * dx + (at[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
        from([a[0] + along * dx, a[1] + along * dy])
    };
    // An airport's runways lie within a few miles of its middle.
    let near = index.within_radius_nm(sim::Geodetic::from_degrees(click[0], click[1], 0.0), reach + 3.0);
    let (airport, runway, _) = near
        .iter()
        .flat_map(|(airport, _)| airport.runways.iter().map(|r| (*airport, r, off(ends(r)))))
        .filter(|(.., off)| *off <= NEAR * u)
        .min_by(|a, b| a.2.total_cmp(&b.2))?;
    let [a, b] = ends(runway);
    let end = if (a[0] - b[0]).hypot(a[1] - b[1]) > 2.0 * NEAR * u {
        runway.ends[usize::from(from(b) < from(a))].id.clone()
    } else {
        airport.airport().into_wind(app.flight.weather.wind)?.id.clone()
    };
    Some(To::Runway(airport.icao.clone(), end))
}

/// Where the marker's buttons go.
fn offers(app: &App, view: &chart::View) -> Vec<To> {
    let marker = app.pause.as_ref().and_then(|p| p.roam.marker).filter(|_| travels(app));
    marker.map_or(Vec::new(), |place| std::iter::once(To::Air(place)).chain(runway(app, view, place)).collect())
}

/// The buttons on the map, each with its rectangle, in the map's pixels.
fn buttons(app: &App, (r, view, rect): &(&Roam, chart::View, [f32; 4])) -> Vec<(Button, [f32; 4])> {
    let [_, _, w, h] = *rect;
    let (ts, u) = (view.text, view.text / 8.0);
    let (side, gap) = (3.0 * ts, 4.0 * u);
    let moved = r.at.is_some() || r.width_nm != map::WIDTH_NM;
    let corner = [Some(Button::Closer), Some(Button::Farther), moved.then_some(Button::Home)];
    let top = |i: usize| h - gap - (3 - i) as f32 * (side + gap) + gap;
    let mut out: Vec<(Button, [f32; 4])> = corner.into_iter().flatten().enumerate().map(|(i, b)| (b, [w - gap - side, top(i), side, side])).collect();
    let offers = offers(app, view);
    let Some(place) = r.marker.filter(|_| !offers.is_empty()) else { return out };
    let [x, y] = chart::Transform::new(view).pixel(place[0], place[1]);
    if !within(*rect, [x, y]) {
        return out;
    }
    // Under the marker, or over it where there is no room; one width.
    let wide = offers.iter().map(|to| Font::DepartureMono.width(&to.label(), ts)).fold(0.0, f32::max) + 16.0 * u;
    let tall = offers.len() as f32 * (side + u);
    let y = if y + 10.0 * u + tall <= h - gap { y + 10.0 * u } else { (y - 26.0 * u - tall).max(gap) };
    // Clear of the buttons in the corner.
    let x = (x - 0.5 * wide).clamp(gap, (w - side - 3.0 * gap - wide).max(gap));
    out.extend(offers.into_iter().enumerate().map(|(i, to)| (Button::To(i, to), [x, y + i as f32 * (side + u), wide, side])));
    out
}

fn press(app: &mut App, button: Button) {
    match button {
        Button::Closer => zoom(app, STEP),
        Button::Farther => zoom(app, 1.0 / STEP),
        Button::Home => home(app),
        Button::To(_, to) => pause::fly_to(app, to),
    }
}

fn home(app: &mut App) {
    let r = roam(app);
    (r.at, r.width_nm) = (None, map::WIDTH_NM);
}

/// Zooms about the marker, the cross-hair, or the middle: what a key or a
/// button does.
fn zoom(app: &mut App, factor: f64) {
    let Some((r, view, rect)) = open(app) else { return };
    let t = chart::Transform::new(&view);
    let about = r.cross.or(r.marker.map(|[lat, lon]| t.pixel(lat, lon)).filter(|&at| within(rect, at)));
    let next = match about {
        Some(at) => view.zoomed(at, factor),
        // On the aircraft it stays on it.
        None => chart::View { at: view.at, ..view.zoomed([t.centre[0] as f32, t.centre[1] as f32], factor) },
    };
    set(app, next);
}

/// A press at a place, renderer pixels, of the mouse or of a finger. Whether
/// it is the map's.
pub(crate) fn down(app: &mut App, id: i32, x: f32, y: f32) -> bool {
    let Some(open) = open(app) else { return false };
    let at = [x - open.2[0], y - open.2[1]];
    if !within(open.2, at) {
        return false;
    }
    let button = buttons(app, &open).into_iter().find(|(_, [bx, by, w, h])| (*bx..bx + w).contains(&at[0]) && (*by..by + h).contains(&at[1]));
    let r = roam(app);
    (r.pointer, r.cross) = ((x, y), None);
    if let Some((button, _)) = button {
        r.fingers.clear();
        press(app, button);
        return true;
    }
    r.fingers.retain(|f| f.id != id);
    // Two fingers are a pinch, whatever each has done.
    let other = !r.fingers.is_empty();
    r.fingers.iter_mut().for_each(|f| f.dragged = true);
    r.fingers.push(Finger { id, from: at, at, dragged: other });
    true
}

/// The pointer moved, or a finger. Whether it has the map.
pub(crate) fn moved(app: &mut App, id: i32, x: f32, y: f32) -> bool {
    let Some((r, view, rect)) = open(app) else { return false };
    let to = [x - rect[0], y - rect[1]];
    let Some(&finger) = r.fingers.iter().find(|f| f.id == id) else {
        if id == MOUSE {
            app.pause.as_mut().unwrap().roam.pointer = (x, y);
        }
        return false;
    };
    let slop = SLOP * view.text / 8.0;
    let dragged = finger.dragged || (to[0] - finger.from[0]).hypot(to[1] - finger.from[1]) > slop;
    let next = match r.fingers.iter().find(|f| f.id != id) {
        Some(other) => {
            // The places under the two fingers stay under them.
            let middle = |a: [f32; 2]| [0.5 * (a[0] + other.at[0]), 0.5 * (a[1] + other.at[1])];
            let apart = |a: [f32; 2]| f64::from((a[0] - other.at[0]).hypot(a[1] - other.at[1]).max(1.0));
            Some(view.zoomed(middle(finger.at), apart(to) / apart(finger.at)).dragged(middle(finger.at), middle(to)))
        }
        None => dragged.then(|| view.dragged(finger.at, to)),
    };
    if let Some(next) = next {
        set(app, next);
    }
    let r = roam(app);
    r.pointer = (x, y);
    for f in r.fingers.iter_mut().filter(|f| f.id == id) {
        f.dragged = dragged;
        if dragged {
            f.at = to;
        }
    }
    true
}

/// The button let go, or a finger lifted: a click where it did not drag.
/// Whether it had the map.
pub(crate) fn up(app: &mut App, id: i32) -> bool {
    let Some((r, view, _)) = open(app) else { return false };
    let Some(&finger) = r.fingers.iter().find(|f| f.id == id) else { return false };
    let (now, clicked, slop) = (platform::now(), r.clicked, 2.0 * SLOP * view.text / 8.0);
    let marker = r.marker;
    roam(app).fingers.retain(|f| f.id != id);
    if finger.dragged || !travels(app) {
        return true;
    }
    let again = clicked.is_some_and(|(when, at)| now - when < DOUBLE && (at[0] - finger.at[0]).hypot(at[1] - finger.at[1]) <= slop);
    if let Some(place) = marker.filter(|_| again) {
        pause::fly_to(app, To::Air(place));
        return true;
    }
    mark(app, chart::Transform::new(&view).place(finger.at));
    roam(app).clicked = Some((now, finger.at));
    true
}

/// The system took the finger away: nothing is clicked.
pub(crate) fn lost(app: &mut App, id: i32) -> bool {
    let Some(p) = &mut app.pause else { return false };
    let before = p.roam.fingers.len();
    p.roam.fingers.retain(|f| f.id != id);
    p.roam.fingers.len() < before
}

fn mark(app: &mut App, place: [f64; 2]) {
    let r = roam(app);
    (r.marker, r.focus) = (Some(place), 0);
    pause::ask_index(app);
    tell(app);
}

/// The wheel, as `WheelEvent.deltaY` and its `deltaMode`, or a trackpad's
/// pinch, over the map: away from the player is closer. Whether it was.
pub(crate) fn wheel(app: &mut App, delta: f64, mode: u32, pinch: bool) -> bool {
    let Some((r, view, rect)) = open(app) else { return false };
    let at = [r.pointer.0 - rect[0], r.pointer.1 - rect[1]];
    if !within(rect, at) {
        return false;
    }
    let px = if mode == 1 { delta * input::mouse::LINE_PX } else { delta };
    let next = view.zoomed(at, (-px / if pinch { PINCH } else { WHEEL }).exp());
    set(app, next);
    true
}

/// A key pressed in a menu that shows the map. Whether it was the map's.
pub(crate) fn key(app: &mut App, code: &str) -> bool {
    let Some((r, ..)) = open(app) else { return false };
    match code {
        "Equal" | "NumpadAdd" => zoom(app, STEP),
        "Minus" | "NumpadSubtract" => zoom(app, 1.0 / STEP),
        "Home" => home(app),
        "Escape" if r.marker.is_some() => roam(app).marker = None,
        _ => return false,
    }
    true
}

/// The gamepad's sticks and triggers on the map, and those of its buttons
/// pressed now that are the map's: gives the rest. A joystick's second stick
/// is its hat, which moves the focus: it has no cross-hair.
pub(crate) fn pads(app: &mut App, pressed: Vec<Function>) -> Vec<Function> {
    let Some((r, view, rect)) = open(app) else { return pressed };
    let now = platform::now();
    let dt = ((now - r.padded) / 1000.0).clamp(0.0, 0.1);
    let (cross, marker) = (r.cross, r.marker);
    app.pause.as_mut().unwrap().roam.padded = now;
    let Some(pad) = app.pads.pad.as_ref().filter(|pad| pad.own.kind == input::device::Kind::Gamepad) else { return pressed };
    let stick = [2, 3].map(|axis| input::gamepad::stick(pad, axis));
    let trigger = input::gamepad::button(pad, 7) - input::gamepad::button(pad, 6);
    if stick != [0.0; 2] {
        // From the middle, and with the map under it at the edge.
        let [_, _, w, h] = rect;
        let from = cross.unwrap_or([0.5 * w, 0.5 * h]);
        let go = (STICK * dt) as f32 * w;
        let to = [from[0] + stick[0] as f32 * go, from[1] + stick[1] as f32 * go];
        let kept = [to[0].clamp(EDGE * w, (1.0 - EDGE) * w), to[1].clamp(EDGE * h, (1.0 - EDGE) * h)];
        if kept != to {
            set(app, view.dragged(to, kept));
        }
        let r = roam(app);
        (r.cross, r.marker) = (Some(kept), None);
    }
    if trigger != 0.0 {
        zoom(app, (trigger * TRIGGER * dt).exp());
    }
    let Some(cross) = app.pause.as_ref().unwrap().roam.cross else {
        // A marker that the mouse put there.
        let back = marker.is_some() && pressed.contains(&Function::Back);
        if back {
            roam(app).marker = None;
        }
        return pressed.into_iter().filter(|&f| !(back && f == Function::Back)).collect();
    };
    pressed.into_iter().filter(|&f| !chosen(app, f, cross)).collect()
}

/// A gamepad's button while the cross-hair is on the map. Whether it is the
/// map's.
fn chosen(app: &mut App, function: Function, cross: [f32; 2]) -> bool {
    let Some(open) = open(app) else { return false };
    let to: Vec<To> = offers(app, &open.1);
    let (focus, view) = (open.0.focus, open.1);
    match function {
        Function::Select if !to.is_empty() => pause::fly_to(app, to[focus.min(to.len() - 1)].clone()),
        Function::Select if travels(app) => mark(app, chart::Transform::new(&view).place(cross)),
        Function::Back if !to.is_empty() => roam(app).marker = None,
        Function::Back => {
            roam(app).cross = None;
            home(app);
        }
        Function::Up | Function::Down if to.len() > 1 => roam(app).focus = (focus + 1) % to.len(),
        // Off the map, to the rows.
        Function::Up | Function::Down | Function::Left | Function::Right if to.is_empty() => {
            roam(app).cross = None;
            return false;
        }
        Function::Select | Function::Up | Function::Down | Function::Left | Function::Right => {}
        _ => return false,
    }
    true
}

/// Whether the gamepad has the map, for the keycaps.
pub(crate) fn aims(app: &App) -> bool {
    open(app).is_some_and(|(r, ..)| r.cross.is_some())
}

/// The marker, the cross-hair and the buttons, over the map.
pub(crate) fn draw(app: &App, frame: &mut Frame) {
    let Some(open) = open(app) else { return };
    let (r, view, rect) = &open;
    let (ts, u) = (view.text, view.text / 8.0);
    let on = |[x, y]: [f32; 2]| [rect[0] + x, rect[1] + y];
    const DARK: [f32; 4] = [0.02, 0.03, 0.045, 1.0];
    let t = chart::Transform::new(view);
    if let Some([lat, lon]) = r.marker {
        let at = t.pixel(lat, lon);
        if within(*rect, at) {
            pin(frame, on(at), u);
        }
    }
    if let Some(cross) = r.cross.filter(|_| r.marker.is_none()) {
        let [x, y] = on(cross);
        for (width, color) in [(4.0 * u, DARK), (1.6 * u, INK)] {
            for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                frame.smooth_line([x + 4.0 * u * dx, y + 4.0 * u * dy], [x + 13.0 * u * dx, y + 13.0 * u * dy], width, color);
            }
        }
    }
    for (button, [x, y, w, h]) in buttons(app, &open) {
        let [x, y] = on([x, y]);
        let focused = matches!(&button, Button::To(i, _) if r.cross.is_some() && *i == r.focus);
        frame.rect(x, y, w, h, [PANEL[0], PANEL[1], PANEL[2], 1.0]);
        if focused {
            frame.rect(x, y, w, h, FOCUS);
            frame.rect(x, y, 3.0 * u, h, GOLD);
        }
        for [a, b] in [[[x, y], [x + w, y]], [[x, y + h], [x + w, y + h]], [[x, y], [x, y + h]], [[x + w, y], [x + w, y + h]]] {
            frame.line(a, b, u, DIM);
        }
        let middle = [x + 0.5 * w, y + 0.5 * h];
        let arm = 0.55 * ts;
        match button {
            Button::Closer | Button::Farther => {
                frame.rect(middle[0] - arm, middle[1] - u, 2.0 * arm, 2.0 * u, INK);
                if button == Button::Closer {
                    frame.rect(middle[0] - u, middle[1] - arm, 2.0 * u, 2.0 * arm, INK);
                }
            }
            Button::Home => {
                let around = |i: usize| {
                    let (sin, cos) = (i as f32 / 24.0 * std::f32::consts::TAU).sin_cos();
                    [middle[0] + 0.8 * arm * cos, middle[1] + 0.8 * arm * sin]
                };
                (0..24).for_each(|i| frame.smooth_line(around(i), around(i + 1), 1.4 * u, GOLD));
                for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    frame.smooth_line([middle[0] + 0.5 * arm * dx, middle[1] + 0.5 * arm * dy], [middle[0] + 1.3 * arm * dx, middle[1] + 1.3 * arm * dy], 1.4 * u, GOLD);
                }
            }
            Button::To(_, to) => {
                let label = to.label();
                frame.text(middle[0] - 0.5 * Font::DepartureMono.width(&label, ts), middle[1] - 0.5 * ts, ts, &label, INK);
            }
        }
    }
}

/// The marker: a pin whose point is at the place.
fn pin(frame: &mut Frame, [x, y]: [f32; 2], u: f32) {
    let shape = |grown: f32| -> Vec<[f32; 2]> {
        // Round the head from one side of the point to the other.
        let (radius, head) = (6.0 * u + grown, y - 15.0 * u);
        let arc = (0..=20).map(|i| {
            let a = (0.15 + 0.7 * i as f32 / 20.0) * std::f32::consts::TAU;
            [x - radius * a.sin(), head + radius * a.cos()]
        });
        std::iter::once([x, y + 1.5 * grown]).chain(arc).collect()
    };
    let disc = |r: f32| -> Vec<[f32; 2]> {
        (0..16).map(|i| (i as f32 / 16.0 * std::f32::consts::TAU).sin_cos()).map(|(sin, cos)| [x + r * cos, y - 15.0 * u + r * sin]).collect()
    };
    frame.polygon(&shape(1.5 * u), [0.02, 0.03, 0.045, 1.0]);
    frame.polygon(&shape(0.0), [0.95, 0.33, 0.24, 1.0]);
    frame.polygon(&disc(2.2 * u), INK);
}

/// What the player sees of the map and has on it, for tests: null without a
/// map.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn shown(app: &App) -> serde_json::Value {
    let Some(open) = open(app) else { return serde_json::Value::Null };
    let name = |b: &Button| match b {
        Button::Closer => "closer".to_string(),
        Button::Farther => "farther".into(),
        Button::Home => "home".into(),
        Button::To(_, to) => to.label(),
    };
    serde_json::json!({
        "rect": open.2,
        "width_nm": open.1.width_nm,
        "middle": open.1.middle(),
        "marker": open.0.marker,
        "cross": open.0.cross,
        "focus": open.0.focus,
        "buttons": buttons(app, &open).iter().map(|(b, at)| serde_json::json!({ "name": name(b), "rect": at })).collect::<Vec<_>>(),
    })
}
