//! The Gamepad screen's rows: the tuning of the pad that flies
//! (`input::tuning`), each a value changed by left and right and felt at
//! once in the readout beside them (`readout.rs`).
//!
//! FEEL writes a preset's three numbers into DEAD ZONE, CURVE and SNAP,
//! which stay in view; a number changed makes FEEL read CUSTOM. A row
//! that differs from the default is marked; A or Enter on it sets it back.
//! Each INVERT row turns one axis round. RESET ALL acts when held for
//! `HOLD` seconds, A, Enter or a finger, and not before.

use input::tuning::{self, Invert, Preset, Tuning};

use crate::App;

/// How long RESET ALL is held, s.
pub(crate) const HOLD: f64 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Knob {
    Feel,
    Deadzone,
    Curve,
    Snap,
    Trigger,
    Look,
    /// The touch stick's travel: the touch controls' alone.
    Stick,
    /// The mouse yoke's travel and its wheel's way: the mouse's alone.
    Travel,
    Wheel,
    /// An axis by its index in `Invert::AXES`.
    Invert(usize),
    ResetAll,
}

/// The axes' names on the rows.
const INVERT: [&str; 6] = ["Invert pitch", "Invert roll", "Invert rudder", "Invert throttle", "Invert look ↔", "Invert look ↕"];

/// The pad that flies, and its tuning as felt now: the address's, or
/// the one stored for the pad.
pub(crate) fn current(app: &App) -> Option<(String, Tuning)> {
    let pad = app.pads.pad.as_ref()?;
    let given = app.start.settings.tuning.filter(|_| !input::device::joystick_of(&pad.id).is_some());
    let tuning = given.unwrap_or_else(|| tuning::of(&app.tunings, &pad.id));
    Some((pad.id.clone(), tuning))
}

fn percent(v: f64) -> String {
    format!("{}", (v * 100.0).round() as i64)
}

/// Each row: its label, the knob, its value and unit, and whether it
/// differs from the default. None without a pad that flies.
pub(crate) fn rows(app: &App) -> Vec<(String, Knob, String, &'static str, bool)> {
    let Some((id, t)) = current(app) else { return Vec::new() };
    let d = input::device::tuning_of(&id);
    let joystick = input::device::joystick_of(&id).is_some();
    let touch = app.pads.pad.as_ref().is_some_and(|p| p.id == input::touch::ID);
    let mouse = app.pads.pad.as_ref().is_some_and(|p| p.id == input::mouse::ID);
    let feel = t.preset().map_or("Custom", |p| match p {
        Preset::Relaxed => "Relaxed",
        Preset::Standard => "Standard",
        Preset::Direct => "Direct",
    });
    let mut rows = vec![
        ("Feel".to_string(), Knob::Feel, feel.to_string(), "", t.preset() != Some(Preset::Standard)),
        ("Dead zone".into(), Knob::Deadzone, percent(t.deadzone), "%", t.deadzone != d.deadzone),
        ("Curve".into(), Knob::Curve, percent(t.curve), "%", t.curve != d.curve),
        ("Snap".into(), Knob::Snap, format!("{}", t.snap.round() as i64), "°", t.snap != d.snap),
        ("Trigger dead zone".into(), Knob::Trigger, percent(t.trigger), "%", t.trigger != d.trigger),
        ("Look speed".into(), Knob::Look, percent(t.look), "%", t.look != d.look),
    ];
    // The touch controls have no triggers and look by a drag; their stick
    // has a size.
    // A joystick has no feel to choose: the presets are for a thumb.
    if joystick {
        rows.retain(|r| r.1 != Knob::Feel);
        rows.iter_mut().filter(|r| r.1 == Knob::Trigger).for_each(|r| r.0 = "Twist dead zone".into());
    }
    if touch || mouse {
        rows.retain(|r| !matches!(r.1, Knob::Trigger | Knob::Look));
    }
    if touch {
        rows.push(("Stick size".into(), Knob::Stick, format!("{}", t.stick.round() as i64), "mm", t.stick != d.stick));
    }
    if mouse {
        let (m, dm) = (app.mouse.tuning, input::mouse::Tuning::default());
        rows.push(("Travel".into(), Knob::Travel, format!("{}", m.travel.round() as i64), "px", m.travel != dm.travel));
        rows.push(("Reverse wheel".into(), Knob::Wheel, if m.trim_px < 0.0 { "on" } else { "off" }.into(), "", m.trim_px < 0.0));
    }
    for (i, name) in Invert::AXES.iter().enumerate() {
        if (touch || mouse) && name.starts_with("look") {
            continue;
        }
        let on = t.invert.get(name) == Some(true);
        rows.push((INVERT[i].to_string(), Knob::Invert(i), if on { "on" } else { "off" }.into(), "", on));
    }
    let held = app.tune_hold.map_or(0.0, |start| ((crate::platform::now() - start) / 1000.0 / HOLD).clamp(0.0, 1.0));
    let filled = (held * 8.0).round() as usize;
    let bar = if app.tune_hold.is_some_and(f64::is_finite) { format!("{}{}", "█".repeat(filled), "░".repeat(8 - filled)) } else { String::new() };
    rows.push(("Reset all".into(), Knob::ResetAll, bar, "", false));
    rows
}

fn set(app: &mut App, change: impl FnOnce(&mut Tuning)) {
    let Some((id, mut t)) = current(app) else { return };
    change(&mut t);
    crate::set_tuning(app, &id, t);
}

/// The mouse yoke's travel: CSS pixels, from the least to the most, by.
const TRAVEL: (f64, f64, f64) = (100.0, 1200.0, 50.0);

fn mouse(app: &mut App, knob: Knob, up: Option<bool>) {
    let mut m = app.mouse.tuning;
    let d = input::mouse::Tuning::default();
    match (knob, up) {
        (Knob::Travel, Some(up)) => {
            let step = if up { TRAVEL.2 } else { -TRAVEL.2 };
            m.travel = ((m.travel / TRAVEL.2).round() * TRAVEL.2 + step).clamp(TRAVEL.0.max(m.deadzone + TRAVEL.2), TRAVEL.1);
        }
        (Knob::Travel, None) => m.travel = d.travel,
        (Knob::Wheel, _) => m.trim_px = -m.trim_px,
        _ => return,
    }
    crate::set_mouse(app, m);
}

/// Left or right on a row.
pub(crate) fn step(app: &mut App, knob: Knob, up: bool) {
    if matches!(knob, Knob::Travel | Knob::Wheel) {
        return mouse(app, knob, Some(up));
    }
    let sign = if up { 1.0 } else { -1.0 };
    let by = |v: f64, (lo, hi, step): (f64, f64, f64)| ((v / step).round() * step + sign * step).clamp(lo, hi);
    set(app, |t| match knob {
        Knob::Feel => {
            let at = t.preset().and_then(|p| Preset::ALL.iter().position(|q| *q == p));
            let next = match (at, up) {
                (Some(i), true) => (i + 1).min(Preset::ALL.len() - 1),
                (Some(i), false) => i.saturating_sub(1),
                // From custom: the standard feel.
                (None, _) => 1,
            };
            *t = t.with_preset(Preset::ALL[next]);
        }
        Knob::Deadzone => t.deadzone = by(t.deadzone, tuning::DEADZONE),
        Knob::Curve => t.curve = by(t.curve, tuning::CURVE),
        Knob::Snap => t.snap = by(t.snap, tuning::SNAP),
        Knob::Trigger => t.trigger = by(t.trigger, tuning::DEADZONE),
        Knob::Look => t.look = by(t.look, tuning::LOOK),
        Knob::Stick => t.stick = by(t.stick, tuning::STICK),
        Knob::Invert(i) => {
            let name = Invert::AXES[i];
            let on = t.invert.get(name) == Some(true);
            t.invert.set(name, !on);
        }
        Knob::ResetAll | Knob::Travel | Knob::Wheel => {}
    });
}

/// A or Enter on a row: an inversion turns, a value changed goes back
/// to its default; RESET ALL is held instead (`hold`).
pub(crate) fn choose(app: &mut App, knob: Knob) {
    if matches!(knob, Knob::Travel | Knob::Wheel) {
        return mouse(app, knob, None);
    }
    let Some((id, _)) = current(app) else { return };
    let d = input::device::tuning_of(&id);
    set(app, |t| match knob {
        Knob::Feel => *t = t.with_preset(Preset::Standard),
        Knob::Deadzone => t.deadzone = d.deadzone,
        Knob::Curve => t.curve = d.curve,
        Knob::Snap => t.snap = d.snap,
        Knob::Trigger => t.trigger = d.trigger,
        Knob::Look => t.look = d.look,
        Knob::Stick => t.stick = d.stick,
        Knob::Invert(i) => {
            let name = Invert::AXES[i];
            let on = t.invert.get(name) == Some(true);
            t.invert.set(name, !on);
        }
        Knob::ResetAll | Knob::Travel | Knob::Wheel => {}
    });
}

/// Each frame on the RESET ALL row: `held` while A, Enter or a finger is
/// down on it. Held `HOLD` seconds, the pad's tuning is the default.
pub(crate) fn hold(app: &mut App, held: bool) {
    let now = crate::platform::now();
    match (held, app.tune_hold) {
        (false, _) => app.tune_hold = None,
        (true, None) => app.tune_hold = Some(now),
        (true, Some(start)) if (now - start) / 1000.0 >= HOLD => {
            // Done until let go: no second reset while it is held on.
            app.tune_hold = Some(f64::INFINITY);
            if let Some((id, _)) = current(app) {
                crate::set_tuning(app, &id, input::device::tuning_of(&id));
                if id == input::mouse::ID {
                    crate::set_mouse(app, input::mouse::Tuning::default());
                }
            }
        }
        (true, Some(_)) => {}
    }
}
