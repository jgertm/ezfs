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

use input::readout::Readout;
use render::ui::{Font, Frame};

use crate::App;

const INK: [f32; 4] = [0.91, 0.94, 0.97, 1.0];
const DIM: [f32; 4] = [0.58, 0.67, 0.75, 1.0];
const LIVE: [f32; 4] = [0.486, 0.796, 1.0, 1.0];
const TRACK: [f32; 4] = [0.141, 0.188, 0.235, 1.0];
const RULE: [f32; 4] = [0.165, 0.22, 0.275, 1.0];
const ON_LIVE: [f32; 4] = [0.043, 0.067, 0.094, 1.0];

/// The standard layout's buttons, as the readout names them.
const BUTTONS: [(usize, &str); 16] = [
    (0, "A"), (1, "B"), (2, "X"), (3, "Y"), (4, "L1"), (5, "R1"), (6, "L2"), (7, "R2"),
    (8, "VIEW"), (9, "MENU"), (10, "L3"), (11, "R3"), (12, "↑"), (13, "↓"), (14, "←"), (15, "→"),
];

/// What the page shows of the pad that flies: its readout, the
/// controls the aircraft takes from it now, and its name.
pub(crate) struct Shown {
    pub readout: Option<Readout>,
    pub controls: sim::Controls,
    pub name: String,
    /// The stick's response drawn in place of the buttons: while a row
    /// of the stick's tuning has the focus.
    pub graph: bool,
}

pub(crate) fn shown(app: &App) -> Shown {
    let readout = app.pads.pad.as_ref().map(input::readout::of);
    // The controls as this frame's input gives them: no time passes, so
    // a key held moves nothing that a rate moves (throttle, trim).
    let inputs = input::Inputs::new(&app.keys, &app.pads);
    let controls = input::controls(&app.flight.controls, &app.flight.trim_holds, &inputs, 0.0).0;
    let name = app.pads.pad.as_ref().map_or(String::new(), |p| input::gamepad::name(&p.id).to_string());
    Shown { readout, controls, name, graph: false }
}

/// A value of -1..1 as the readout writes it: its sign, two decimals,
/// no leading zero: five characters always.
pub(crate) fn signed(v: f64) -> String {
    let s = format!("{:.2}", v.abs());
    let s = s.strip_prefix('0').unwrap_or(&s);
    let sign = if v.abs() < 0.005 { ' ' } else if v < 0.0 { '−' } else { '+' };
    format!("{sign}{s}")
}

/// A value of 0..1, as `signed` but with no sign.
pub(crate) fn unsigned(v: f64) -> String {
    let s = format!("{:.2}", v.clamp(0.0, 1.0));
    if s == "1.00" { s } else { s.strip_prefix('0').unwrap_or(&s).to_string() }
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
    frame.text(x + side + 12.0 * u + font.width("RAW ", ts), y + side - ts, ts, &raw, INK);
    frame.text(x + side + 12.0 * u, y, ts, "OUT", LIVE);
    frame.text(x + side + 12.0 * u + font.width("OUT ", ts), y, ts, &out, LIVE);
    frame.text(x + side + 12.0 * u, y + line, ts, "- - STANDARD", DIM);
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
        let name: String = shown.name.to_uppercase().chars().take(chars).collect();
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
    let sticks = |radius: f32| line + 2.0 * radius + 12.0 * u + 2.0 * line + 8.0 * u;
    let side = (w * 0.5).min(160.0 * u);
    let buttons_h = if shown.graph { side + line + 24.0 * u } else { 2.0 * ch + gap + 16.0 * u };
    let (triggers_h, aircraft_h) = (line + 18.0 * u, 7.0 * line + 4.0 * u);
    let room = rect[3] - (y - y0) - pad;
    let largest = ((w / 2.0 - 16.0 * u) / 2.0).min(64.0 * u);
    let smallest = 24.0 * u;
    let mut radius = largest;
    let (mut show_triggers, mut show_buttons, mut show_aircraft) = (true, true, true);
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
    for (i, (label, s, snap)) in [("L STICK", &r.left, t.snap), ("R STICK", &r.right, 0.0)].into_iter().enumerate() {
        let cx = x0 + w * (0.25 + 0.5 * i as f32);
        frame.text(cx - font.width(label, ts) / 2.0, y, ts, label, DIM);
        stick(frame, [cx, y + line + radius], radius, u, s, t.deadzone, snap);
        let tx = x0 + w * 0.5 * i as f32;
        let ty = y + line + 2.0 * radius + 12.0 * u;
        for (k, (name, v, color)) in [("RAW", s.raw, INK), ("OUT", s.out, LIVE)].into_iter().enumerate() {
            let yy = ty + k as f32 * line;
            frame.text(tx, yy, ts, name, if k == 0 { DIM } else { LIVE });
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
    } else if show_buttons {
        let cw = (w - gap * (per_row - 1) as f32) / per_row as f32;
        for (k, (index, name)) in BUTTONS.iter().enumerate() {
            let (cx, cy) = (x0 + (k % per_row) as f32 * (cw + gap), y + (k / per_row) as f32 * (ch + gap));
            let held = r.held.get(*index).copied().unwrap_or(false);
            if held {
                frame.rect(cx, cy, cw, ch, LIVE);
            } else {
                for (rx, ry, rw, rh) in [(cx, cy, cw, u), (cx, cy + ch - u, cw, u), (cx, cy, u, ch), (cx + cw - u, cy, u, ch)] {
                    frame.rect(rx, ry, rw, rh, RULE);
                }
            }
            frame.text(cx + (cw - font.width(name, ts)) / 2.0, cy + 4.0 * u, ts, name, if held { ON_LIVE } else { DIM });
        }
        y += buttons_h;
    }
    if show_aircraft {
        frame.rect(x0, y - 8.0 * u, w, u, RULE);
        frame.text(x0, y, ts, "AIRCRAFT", DIM);
        y += line + 4.0 * u;
        let c = &shown.controls;
        let label_w = font.width("ELEV ", ts);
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
        frame.text(x0 + label_w, y, ts, &trim, INK);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_five_characters() {
        assert_eq!(signed(0.48), "+.48");
        assert_eq!(signed(-0.25), "−.25");
        assert_eq!(signed(0.0), " .00");
        assert_eq!(signed(1.0), "+1.00");
        assert_eq!(unsigned(0.62), ".62");
        assert_eq!(unsigned(1.0), "1.00");
    }
}
