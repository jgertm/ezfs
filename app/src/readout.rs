//! The controls page's live readout: the pad that flies, each stick and
//! trigger as the pad reports it beside what the simulator takes from
//! it, the buttons held, and the controls the aircraft receives. It is
//! drawn beside the Gamepad screen's rows (`pause.rs`), from
//! `input::readout`, every frame; the flight is held while it shows.
//!
//! A stick is a circle: its dead zone filled at the centre, the snap's
//! sectors drawn either side of each axis, the stick as reported a ring
//! and the value taken a dot, a line between. A trigger is a thin bar as
//! reported, its dead zone marked, over a thick bar as taken.

use input::family::Family;
use input::device::{Own, doing};
use input::readout::{LEFT, RIGHT, Readout, STICK_L, STICK_R, signed, unsigned};
use render::ui::{Font, Frame};

use input::Function;

use crate::App;

const INK: [f32; 4] = [0.91, 0.94, 0.97, 1.0];
const DIM: [f32; 4] = [0.58, 0.67, 0.75, 1.0];
const LIVE: [f32; 4] = [0.486, 0.796, 1.0, 1.0];
const TRACK: [f32; 4] = [0.141, 0.188, 0.235, 1.0];
const RULE: [f32; 4] = [0.165, 0.22, 0.275, 1.0];
const ON_LIVE: [f32; 4] = [0.043, 0.067, 0.094, 1.0];

/// Where a family's controls are, of the body's width and height: the
/// body's height to its width; the left and right sticks, the d-pad,
/// the face buttons, VIEW and MENU; Deck's screen or PlayStation's
/// touchpad, if it has one.
struct Shape {
    aspect: f32,
    left: [f32; 2],
    right: [f32; 2],
    dpad: [f32; 2],
    face: [f32; 2],
    view: [f32; 2],
    menu: [f32; 2],
    panel: Option<[f32; 4]>,
}

fn shape(family: Family) -> Shape {
    match family {
        Family::Deck => Shape {
            aspect: 0.42, left: [0.2, 0.3], right: [0.8, 0.3], dpad: [0.085, 0.32], face: [0.915, 0.32],
            view: [0.235, 0.12], menu: [0.765, 0.12], panel: Some([0.28, 0.1, 0.44, 0.8]),
        },
        Family::PlayStation => Shape {
            aspect: 0.6, left: [0.36, 0.66], right: [0.64, 0.66], dpad: [0.2, 0.38], face: [0.8, 0.38],
            view: [0.3, 0.16], menu: [0.7, 0.16], panel: Some([0.37, 0.08, 0.26, 0.34]),
        },
        Family::Xbox | Family::Nintendo | Family::Generic => Shape {
            aspect: 0.6, left: [0.24, 0.36], right: [0.64, 0.64], dpad: [0.36, 0.64], face: [0.76, 0.36],
            view: [0.42, 0.36], menu: [0.58, 0.36], panel: None,
        },
    }
}

/// What the page shows of the pad that flies: its readout, the
/// controls the aircraft takes from it now, and its name.
pub(crate) struct Shown {
    pub readout: Option<Readout>,
    pub controls: sim::Controls,
    pub name: String,
    /// The stick's response drawn in place of the buttons: while a row
    /// of the stick's tuning has the focus.
    pub graph: bool,
    /// The family of the pad that flies; none for the touch controls and
    /// the mouse, which have no pad to draw.
    pub family: Option<Family>,
    /// A joystick in place of a pad: its controls.
    pub hand: Option<Own>,
}

pub(crate) fn shown(app: &App) -> Shown {
    let readout = app.pads.pad.as_ref().map(input::readout::of);
    // The controls as this frame's input gives them: no time passes, so
    // a key held moves nothing that a rate moves (throttle, trim).
    let inputs = input::Inputs::new(&app.keys, &app.pads);
    let controls = input::controls(&app.flight.controls, &app.flight.trim_holds, &inputs, 0.0).0;
    let name = app.pads.pad.as_ref().map_or(String::new(), |p| input::gamepad::name(&p.id).to_string());
    let family = app.pads.pad.as_ref().filter(|p| p.id != input::touch::ID && p.id != input::mouse::ID).map(|p| Family::of(&p.id));
    let hand = app.pads.pad.as_ref().map(|p| p.own.clone()).filter(|own| own.kind == input::device::Kind::Joystick);
    let family = family.filter(|_| hand.is_none());
    Shown { readout, controls, name, graph: false, family, hand }
}

fn circle(frame: &mut Frame, c: [f32; 2], r: f32, width: f32, color: [f32; 4]) {
    let n = 48;
    for i in 0..n {
        let a = |k: usize| k as f32 / n as f32 * std::f32::consts::TAU;
        frame.smooth_line([c[0] + r * a(i).cos(), c[1] + r * a(i).sin()], [c[0] + r * a(i + 1).cos(), c[1] + r * a(i + 1).sin()], width, color);
    }
}

/// A round dot: a capsule a hair long, for a capsule of no length has no
/// direction to be drawn along.
fn disc(frame: &mut Frame, c: [f32; 2], r: f32, color: [f32; 4]) {
    frame.smooth_line([c[0] - 0.01, c[1]], [c[0] + 0.01, c[1]], 2.0 * r, color);
}

/// One stick: dead zone and snap from the pad's tuning.
fn stick(frame: &mut Frame, c: [f32; 2], r: f32, u: f32, s: &input::readout::Stick, deadzone: f64, snap: f64) {
    disc(frame, c, r, [0.035, 0.055, 0.078, 0.6]);
    circle(frame, c, r, 1.5 * u, DIM);
    frame.rect(c[0] - r, c[1] - 0.5 * u, 2.0 * r, u, RULE);
    frame.rect(c[0] - 0.5 * u, c[1] - r, u, 2.0 * r, RULE);
    let inner = r * deadzone as f32;
    if snap > 0.0 {
        for base in [0.0f32, 90.0, 180.0, 270.0] {
            for side in [-1.0f32, 1.0] {
                let a = (base + side * snap as f32).to_radians();
                let (x, y) = (a.cos(), a.sin());
                frame.smooth_line([c[0] + inner * x, c[1] + inner * y], [c[0] + r * x, c[1] + r * y], u, [DIM[0], DIM[1], DIM[2], 0.55]);
            }
        }
    }
    if inner > 0.0 {
        disc(frame, c, inner, [DIM[0], DIM[1], DIM[2], 0.28]);
        circle(frame, c, inner, u, DIM);
    }
    let at = |v: [f64; 2]| [c[0] + v[0] as f32 * r, c[1] + v[1] as f32 * r];
    let (raw, out) = (at(s.raw), at(s.out));
    let dot = (r / 11.0).max(3.0 * u);
    if (raw[0] - out[0]).hypot(raw[1] - out[1]) > 2.0 * u {
        frame.smooth_line(raw, out, 1.5 * u, [LIVE[0], LIVE[1], LIVE[2], 0.55]);
    }
    disc(frame, out, dot, LIVE);
    circle(frame, raw, dot + 2.0 * u, 1.5 * u, INK);
}

/// A bar of 0..1 from the left, or of -1..1 from its middle.
fn bar(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, v: f64, centred: bool, color: [f32; 4]) {
    frame.rect(x, y, w, h, TRACK);
    if centred {
        let m = x + w / 2.0;
        let l = v.clamp(-1.0, 1.0).abs() as f32 * w / 2.0;
        frame.rect(if v < 0.0 { m - l } else { m }, y, l, h, color);
        frame.rect(m - 0.5 * h.min(2.0), y - h * 0.4, h.min(2.0), h * 1.8, DIM);
    } else {
        frame.rect(x, y, v.clamp(0.0, 1.0) as f32 * w, h, color);
    }
}

/// The stick's response: how far it is pushed (raw, across) against what
/// is taken (out, up), the dead zone shaded, the standard response
/// dashed behind, and the stick's dot on the curve.
fn graph(frame: &mut Frame, s: &input::readout::Stick, t: &input::tuning::Tuning, [x, y, side]: [f32; 3], ts: f32, u: f32, line: f32) {
    let font = Font::DepartureMono;
    frame.rect(x, y, side, side, [0.035, 0.055, 0.078, 0.6]);
    for g in [0.25f32, 0.5, 0.75] {
        frame.rect(x + g * side, y, u, side, RULE);
        frame.rect(x, y + side - g * side, side, u, RULE);
    }
    frame.rect(x, y, side * t.deadzone as f32, side, [DIM[0], DIM[1], DIM[2], 0.16]);
    let response = |d: f64, dz: f64, curve: f64| input::gamepad::curve_with(input::gamepad::rescale(d, dz).min(1.0), curve);
    let at = |d: f64, v: f64| [x + d as f32 * side, y + side - v.clamp(0.0, 1.0) as f32 * side];
    let n = 48;
    let standard = input::tuning::Tuning::default();
    for i in 0..n {
        let (a, b) = (i as f64 / n as f64, (i + 1) as f64 / n as f64);
        if i % 2 == 0 {
            frame.smooth_line(at(a, response(a, standard.deadzone, standard.curve)), at(b, response(b, standard.deadzone, standard.curve)), 1.5 * u, DIM);
        }
        frame.smooth_line(at(a, response(a, t.deadzone, t.curve)), at(b, response(b, t.deadzone, t.curve)), 2.5 * u, LIVE);
    }
    let d = s.raw[0].hypot(s.raw[1]).min(1.0);
    let p = at(d, response(d, t.deadzone, t.curve));
    frame.rect(p[0] - 0.5 * u, p[1], u, y + side - p[1], [INK[0], INK[1], INK[2], 0.5]);
    frame.rect(x, p[1] - 0.5 * u, p[0] - x, u, [INK[0], INK[1], INK[2], 0.5]);
    disc(frame, p, 4.0 * u, LIVE);
    circle(frame, p, 6.0 * u, 1.5 * u, INK);
    // Read off the axes.
    let raw = unsigned(d);
    let out = unsigned(response(d, t.deadzone, t.curve));
    frame.text(x + side + 12.0 * u, y + side - ts, ts, "RAW", DIM);
    frame.text(x + side + 12.0 * u + font.width("RAW", ts) + font.width(" ", ts), y + side - ts, ts, &raw, INK);
    let given = &lang::say_as("stick", "OUT");
    frame.said(x + side + 12.0 * u, y, ts, given, LIVE);
    frame.text(x + side + 12.0 * u + font.width_said(given, ts) + font.width(" ", ts), y, ts, &out, LIVE);
    frame.text(x + side + 12.0 * u, y + line, ts, "- - STANDARD", DIM);
}

/// A rounded rectangle's outline.
fn rounded(frame: &mut Frame, [x, y, w, h]: [f32; 4], r: f32, width: f32, color: [f32; 4]) {
    let r = r.min(w / 2.0).min(h / 2.0);
    frame.smooth_line([x + r, y], [x + w - r, y], width, color);
    frame.smooth_line([x + r, y + h], [x + w - r, y + h], width, color);
    frame.smooth_line([x, y + r], [x, y + h - r], width, color);
    frame.smooth_line([x + w, y + r], [x + w, y + h - r], width, color);
    for (cx, cy, from) in [(x + r, y + r, 180.0f32), (x + w - r, y + r, 270.0), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 90.0)] {
        for k in 0..6 {
            let a = |k: usize| (from + 15.0 * k as f32).to_radians();
            frame.smooth_line([cx + r * a(k).cos(), cy + r * a(k).sin()], [cx + r * a(k + 1).cos(), cy + r * a(k + 1).sin()], width, color);
        }
    }
}

/// The pad in hand, drawn after its family, each control lit while it is
/// held, and what each does written beside it.
fn drawing(frame: &mut Frame, family: Family, r: &Readout, [x0, y0, w]: [f32; 3], ts: f32, u: f32, line: f32) {
    let font = Font::DepartureMono;
    let s = shape(family);
    let column = LEFT.iter().chain(RIGHT.iter()).map(|(_, l)| font.width(l, ts)).fold(0.0, f32::max) + 12.0 * u;
    let bw = w - 2.0 * column;
    let bh = bw * s.aspect;
    let height = 8.0 * line;
    let (bx, by) = (x0 + column, y0 + (height - bh).max(0.0) / 2.0 + 10.0 * u);
    let at = |p: [f32; 2]| [bx + p[0] * bw, by + p[1] * bh];
    let held = |i: usize| r.held.get(i).copied().unwrap_or(false);
    let lit = |on: bool| if on { LIVE } else { DIM };
    // The shoulders and triggers on the top edge, a trigger filled as far
    // as it is pulled.
    for (i, left) in [(4usize, true), (5, false), (6, true), (7, false)] {
        let trigger = i >= 6;
        let (bx0, bw0) = if left { (bx + 0.06 * bw, 0.2 * bw) } else { (bx + 0.74 * bw, 0.2 * bw) };
        let y = by - if trigger { 12.0 * u } else { 5.0 * u };
        let pulled = if trigger { r.triggers[if left { 0 } else { 1 }].raw as f32 } else if held(i) { 1.0 } else { 0.0 };
        frame.rect(bx0, y, bw0 * pulled, 4.0 * u, LIVE);
        rounded(frame, [bx0, y, bw0, 4.0 * u], 2.0 * u, u, lit(pulled > 0.0));
    }
    rounded(frame, [bx, by, bw, bh], bh * 0.28, 1.5 * u, DIM);
    if let Some([px, py, pw, ph]) = s.panel {
        rounded(frame, [bx + px * bw, by + py * bh, pw * bw, ph * bh], 3.0 * u, u, RULE);
    }
    // The sticks: the knob where the stick is, lit while it is out of its
    // dead zone or pressed.
    let sr = (0.055 * bw).max(6.0 * u);
    for (c, st, press) in [(s.left, &r.left, 10usize), (s.right, &r.right, 11)] {
        let c = at(c);
        let on = st.out != [0.0, 0.0] || held(press);
        circle(frame, c, sr, u, lit(on));
        disc(frame, [c[0] + st.raw[0] as f32 * sr * 0.6, c[1] + st.raw[1] as f32 * sr * 0.6], sr * 0.55, if on { LIVE } else { [DIM[0], DIM[1], DIM[2], 0.35] });
    }
    // The d-pad, a key each way.
    let k = (0.03 * bw).max(4.0 * u);
    let d = at(s.dpad);
    for (i, dx, dy) in [(12usize, 0.0f32, -1.0f32), (13, 0.0, 1.0), (14, -1.0, 0.0), (15, 1.0, 0.0)] {
        let (cx, cy) = (d[0] + dx * k * 1.2, d[1] + dy * k * 1.2);
        if held(i) {
            frame.rect(cx - k * 0.6, cy - k * 0.6, k * 1.2, k * 1.2, LIVE);
        }
        rounded(frame, [cx - k * 0.6, cy - k * 0.6, k * 1.2, k * 1.2], u, u, lit(held(i)));
    }
    // The face buttons by place, with the family's names.
    let fr = (0.032 * bw).max(ts * 0.75);
    let f = at(s.face);
    for (i, dx, dy) in [(0usize, 0.0f32, 1.0f32), (1, 1.0, 0.0), (2, -1.0, 0.0), (3, 0.0, -1.0)] {
        let c = [f[0] + dx * fr * 1.6, f[1] + dy * fr * 1.6];
        if held(i) {
            disc(frame, c, fr, LIVE);
        }
        circle(frame, c, fr, u, lit(held(i)));
        let name = family.name(i);
        frame.text(c[0] - font.width(name, ts) / 2.0, c[1] - ts / 2.0, ts, name, if held(i) { ON_LIVE } else { DIM });
    }
    for (i, p) in [(8usize, s.view), (9, s.menu)] {
        let c = at(p);
        if held(i) {
            frame.rect(c[0] - 3.0 * u, c[1] - 2.0 * u, 6.0 * u, 4.0 * u, LIVE);
        }
        rounded(frame, [c[0] - 3.0 * u, c[1] - 2.0 * u, 6.0 * u, 4.0 * u], u, u, lit(held(i)));
    }
    // What each does, beside the pad, a line to its control.
    let place = |i: usize| -> [f32; 2] {
        match i {
            STICK_L | 10 => at(s.left),
            STICK_R | 11 => at(s.right),
            4 | 6 => [bx + 0.16 * bw, by - if i == 6 { 10.0 * u } else { 3.0 * u }],
            5 | 7 => [bx + 0.84 * bw, by - if i == 7 { 10.0 * u } else { 3.0 * u }],
            8 => at(s.view),
            9 => at(s.menu),
            12 | 13 => [d[0], d[1] - k * 1.2],
            14 | 15 => [d[0] - k * 1.2, d[1]],
            0 => [f[0], f[1] + fr * 1.6],
            1 => [f[0] + fr * 1.6, f[1]],
            2 => [f[0] - fr * 1.6, f[1]],
            3 => [f[0], f[1] - fr * 1.6],
            _ => at(s.face),
        }
    };
    let on = |i: usize| match i {
        STICK_L => r.left.out != [0.0, 0.0],
        STICK_R => r.right.out != [0.0, 0.0],
        6 | 7 => r.triggers[i - 6].out > 0.0,
        12 => held(12) || held(13),
        14 => held(14) || held(15),
        _ => held(i),
    };
    for (side, list) in [(0, &LEFT[..]), (1, &RIGHT[..])] {
        for (n, (i, label)) in list.iter().enumerate() {
            let y = y0 + n as f32 * line;
            let color = if on(*i) { LIVE } else { INK };
            let (tx, from) = if side == 0 {
                let tx = x0 + column - 12.0 * u - font.width(label, ts);
                (tx, [x0 + column - 8.0 * u, y + ts / 2.0])
            } else {
                (x0 + w - column + 12.0 * u, [x0 + w - column + 8.0 * u, y + ts / 2.0])
            };
            frame.text(tx, y, ts, label, color);
            frame.smooth_line(from, place(*i), if on(*i) { 1.5 * u } else { u }, if on(*i) { LIVE } else { RULE });
        }
    }
}

/// A joystick's controls by name, two columns of them, each lit while it
/// is held, and what each does; the twist and the lever where they are.
fn listing(frame: &mut Frame, hand: &Own, r: &Readout, [x0, y0, w]: [f32; 3], ts: f32, u: f32, line: f32) {
    let font = Font::DepartureMono;
    let half = w / 2.0;
    let bw = half - 12.0 * u;
    let controls = || hand.axes.iter().chain(hand.buttons()).copied();
    let rows = input::readout::HAND.iter().filter_map(|(functions, does)| {
        let named = functions.iter().find_map(|&f| doing(controls(), f))?;
        Some((*functions, *does, named.name.trim_end_matches([' ', '↑', '↓', '←', '→'])))
    });
    for (n, (functions, does, control)) in rows.enumerate() {
        let held = hand.buttons().iter().zip(&r.held).any(|(c, &held)| held && c.does.iter().any(|f| functions.contains(f)));
        let axis = match functions[0] {
            Function::Yaw => Some((r.twist[1], true)),
            Function::Throttle => Some((r.lever.unwrap_or(0.0), false)),
            _ => None,
        };
        let on = held || axis.is_some_and(|(v, _)| v != 0.0);
        let (x, y) = (x0 + half * (n % 2) as f32, y0 + line * (n / 2) as f32);
        frame.text(x, y, ts, control, if on { LIVE } else { INK });
        frame.text(x + bw - font.width(does, ts), y, ts, does, if on { LIVE } else { DIM });
        if let Some((v, centred)) = axis {
            bar(frame, x, y + ts + 2.0 * u, bw, 3.0 * u, v, centred, LIVE);
        }
    }
}

/// Draws the readout in `rect` ([x, y, width, height], renderer
/// pixels), letters `ts` high, `u` a font pixel; the height it took.
pub(crate) fn draw(frame: &mut Frame, shown: &Shown, ts: f32, u: f32, rect: [f32; 4]) -> f32 {
    let font = Font::DepartureMono;
    let [x0, y0, w, _] = rect;
    let pad = 16.0 * u;
    let (x0, w) = (x0 + pad, w - 2.0 * pad);
    let line = ts + 10.0 * u;
    let mut y = y0 + pad;
    frame.text(x0, y, ts, "LIVE", LIVE);
    if !shown.name.is_empty() {
        let chars = ((w - font.width("LIVE", ts) - 16.0 * u) / font.width("M", ts)).floor().max(0.0) as usize;
        let name: String = lang::say(&shown.name).to_uppercase().chars().take(chars).collect();
        frame.text(x0 + w - font.width(&name, ts), y, ts, &name, DIM);
    }
    y += line + 8.0 * u;
    let Some(r) = &shown.readout else {
        frame.text(x0, y, ts, "NO GAMEPAD", DIM);
        return y + line + pad - y0;
    };
    let t = r.tuning;
    // What fits in the height there is, in this order: the sticks, the
    // aircraft's controls, the triggers, the buttons; the sticks smaller
    // before the aircraft's controls go.
    let per_row = 8;
    let gap = 4.0 * u;
    let ch = ts + 8.0 * u;
    // The touch controls and the mouse have one stick and no triggers:
    // it is drawn alone, its values beside it.
    let single = shown.family.is_none();
    let sticks = |radius: f32| if single { 2.0 * radius + 16.0 * u } else { line + 2.0 * radius + 12.0 * u + 2.0 * line + 8.0 * u };
    let side = (w * 0.5).min(160.0 * u);
    let _ = (per_row, gap, ch);
    let buttons_h = if shown.graph { side + line + 24.0 * u } else if shown.family.is_some() || shown.hand.is_some() { 8.0 * line + 24.0 * u } else { 0.0 };
    let (triggers_h, aircraft_h) = (line + 18.0 * u, 7.0 * line + 4.0 * u);
    let room = rect[3] - (y - y0) - pad;
    let largest = if single { (w * 0.45 / 2.0).min(64.0 * u) } else { ((w / 2.0 - 16.0 * u) / 2.0).min(64.0 * u) };
    let smallest = 24.0 * u;
    let mut radius = largest;
    let (mut show_triggers, mut show_buttons, mut show_aircraft) = (!single, true, true);
    let need = |r: f32, t: bool, b: bool, a: bool| sticks(r) + if t { triggers_h } else { 0.0 } + if b { buttons_h } else { 0.0 } + if a { aircraft_h } else { 0.0 };
    if need(radius, true, true, true) > room {
        show_buttons = false;
    }
    if need(radius, true, false, true) > room {
        show_triggers = false;
    }
    if need(radius, false, false, true) > room {
        radius = ((room - need(0.0, false, false, true)) / 2.0).clamp(smallest, largest);
    }
    if need(radius, false, false, true) > room {
        show_aircraft = false;
        radius = ((room - need(0.0, false, false, false)) / 2.0).clamp(smallest, largest);
    }
    // The sticks.
    if single {
        let c = [x0 + radius + 4.0 * u, y + radius];
        stick(frame, c, radius, u, &r.left, t.deadzone, t.snap);
        let tx = c[0] + radius + 16.0 * u;
        for (k, (name, v, color)) in [("RAW", r.left.raw, INK), ("OUT", r.left.out, LIVE)].into_iter().enumerate() {
            let yy = c[1] - line + k as f32 * 2.0 * line;
            frame.said(tx, yy - line * 0.5, ts, &lang::say_as("stick", name), if k == 0 { DIM } else { LIVE });
            let value = format!("{} {}", signed(v[0]), signed(v[1]));
            frame.text(x0 + w - font.width(&value, ts), yy + line * 0.5, ts, &value, color);
        }
    }
    for (i, (label, s, snap)) in [("L STICK", &r.left, t.snap), ("R STICK", &r.right, 0.0)].into_iter().enumerate().filter(|_| !single) {
        let cx = x0 + w * (0.25 + 0.5 * i as f32);
        frame.text(cx - font.width(label, ts) / 2.0, y, ts, label, DIM);
        stick(frame, [cx, y + line + radius], radius, u, s, t.deadzone, snap);
        let tx = x0 + w * 0.5 * i as f32;
        let ty = y + line + 2.0 * radius + 12.0 * u;
        for (k, (name, v, color)) in [("RAW", s.raw, INK), ("OUT", s.out, LIVE)].into_iter().enumerate() {
            let yy = ty + k as f32 * line;
            frame.said(tx, yy, ts, &lang::say_as("stick", name), if k == 0 { DIM } else { LIVE });
            let value = format!("{} {}", signed(v[0]), signed(v[1]));
            frame.text(tx + w / 2.0 - 12.0 * u - font.width(&value, ts), yy, ts, &value, color);
        }
    }
    y += sticks(radius);
    if show_triggers {
        for (i, (label, tr)) in [("L2", r.triggers[0]), ("R2", r.triggers[1])].into_iter().enumerate() {
            let tx = x0 + w * 0.5 * i as f32;
            let bw = w / 2.0 - 12.0 * u;
            frame.text(tx, y, ts, label, DIM);
            let value = format!("{} → {}", unsigned(tr.raw), unsigned(tr.out));
            frame.text(tx + bw - font.width(&value, ts), y, ts, &value, if tr.out > 0.0 { LIVE } else { INK });
            bar(frame, tx, y + line, bw, 2.0 * u, tr.raw, false, DIM);
            frame.rect(tx + bw * t.trigger as f32 - 0.5 * u, y + line - 2.0 * u, u, 6.0 * u, INK);
            bar(frame, tx, y + line + 5.0 * u, bw, 5.0 * u, tr.out, false, LIVE);
        }
        y += triggers_h;
    }
    if show_buttons && shown.graph {
        graph(frame, &r.left, &t, [x0 + 24.0 * u, y + 8.0 * u, side], ts, u, line);
        y += buttons_h;
    } else if let (true, Some(family)) = (show_buttons, shown.family) {
        drawing(frame, family, r, [x0, y + 8.0 * u, w], ts, u, line);
        y += buttons_h;
    } else if let (true, Some(hand)) = (show_buttons, &shown.hand) {
        listing(frame, hand, r, [x0, y + 8.0 * u, w], ts, u, line);
        y += buttons_h;
    }
    if show_aircraft {
        frame.rect(x0, y - 8.0 * u, w, u, RULE);
        frame.text(x0, y, ts, "AIRCRAFT", DIM);
        y += line + 4.0 * u;
        let c = &shown.controls;
        let label_w = ["ELEV", "AIL", "RUD", "THR", "BRK"].iter().map(|name| font.width(name, ts)).fold(0.0, f32::max) + font.width(" ", ts);
        let value_w = font.width("+1.00", ts);
        for (name, v, centred) in [("ELEV", c.pitch, true), ("AIL", c.roll, true), ("RUD", c.yaw, true), ("THR", c.throttle, false), ("BRK", c.brake, false)] {
            frame.text(x0, y, ts, name, DIM);
            bar(frame, x0 + label_w, y + 2.0 * u, w - label_w - value_w - 8.0 * u, ts - 4.0 * u, v, centred, LIVE);
            let value = if centred { signed(v) } else { unsigned(v) };
            frame.text(x0 + w - font.width(&value, ts), y, ts, &value, if v.abs() >= 0.005 { LIVE } else { INK });
            y += line;
        }
        let trim = format!("{:+.1}%", c.trim * 100.0);
        frame.text(x0, y, ts, "TRIM", DIM);
        frame.text(x0 + label_w.max(font.width("TRIM", ts) + font.width(" ", ts)), y, ts, &trim, INK);
        y += line;
    }
    y + pad - y0
}

/// The readout as data, for the page's tests: `data-readout` on the body
/// while the Gamepad screen shows it.
pub(crate) fn published(shown: &Shown) -> serde_json::Value {
    let c = &shown.controls;
    serde_json::json!({
        "pad": shown.readout,
        "name": shown.name,
        "controls": {"pitch": c.pitch, "roll": c.roll, "yaw": c.yaw, "throttle": c.throttle, "brake": c.brake, "trim": c.trim},
    })
}
