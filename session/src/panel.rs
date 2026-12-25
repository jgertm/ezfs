//! The panel of the autopilot, the autothrottle and the FMS: what each
//! selection does to them, as the mode control panel of an airliner has it.
//! The rows of Aircraft Actions work it (`actions`).
//!
//! - A **mode** acts at once.
//! - A **value** that no mode flies is only selected: the aircraft does not
//!   move until a mode takes it. `fly_it` takes it. A value that a mode
//!   flies acts at once.
//! - VS and FLC go over to ALT at the selected altitude, where they lead to
//!   it (`Autopilot::armed`). A vertical speed that leads away from it goes
//!   on: there is no capture.
//! - VNAV needs NAV. A new lateral mode ends both, a new vertical mode ends
//!   VNAV alone.
//!
//! All of it is plain data in and out, but for what needs the aircraft and
//! the earth, which `flight` does in the next frame (`actions::State`).
use crate::autopilot::{self, Autopilot, Climb};
use crate::autothrottle::{Speed, Stop};
use crate::flight::Flight;

const FOOT: f64 = 0.3048;
const FPM: f64 = FOOT / 60.0;
/// The steps of the values: ft, ft/min, degrees.
pub const ALTITUDE_STEP: f64 = 500.0;
pub const CLIMB_STEP: f64 = 100.0;
pub const HEADING_STEP: f64 = 10.0;
/// The most climb or descent that can be selected, ft/min: what the window
/// of a transport's panel has.
const MOST_CLIMB: f64 = 6000.0;
/// Altitudes no farther apart are one, m.
const SAME: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lateral {
    Lvl,
    Hdg,
    Nav,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vertical {
    Alt,
    Vs,
    Flc,
    Vnav,
}

impl Lateral {
    pub fn name(self) -> &'static str {
        match self {
            Lateral::Lvl => "LVL",
            Lateral::Hdg => "HDG",
            Lateral::Nav => "NAV",
        }
    }
}

impl Vertical {
    pub fn name(self) -> &'static str {
        match self {
            Vertical::Alt => "ALT",
            Vertical::Vs => "VS",
            Vertical::Flc => "FLC",
            Vertical::Vnav => "VNAV",
        }
    }
}

/// What it flies now.
pub fn lateral(f: &Flight) -> Lateral {
    match (f.fms.engaged, f.autopilot.heading) {
        (true, _) => Lateral::Nav,
        (false, Some(_)) => Lateral::Hdg,
        (false, None) => Lateral::Lvl,
    }
}

pub fn vertical(f: &Flight) -> Vertical {
    match f.autopilot.changing {
        _ if f.fms.engaged && f.fms.vertical => Vertical::Vnav,
        Some(Climb::Vs(_)) => Vertical::Vs,
        Some(Climb::Flc(_)) => Vertical::Flc,
        None => Vertical::Alt,
    }
}

/// The modes there are, in the order of the rows: NAV and VNAV only where
/// there is a path to fly.
pub fn laterals(f: &Flight) -> &'static [Lateral] {
    let all = &[Lateral::Lvl, Lateral::Hdg, Lateral::Nav];
    if f.fms.available { all } else { &all[..2] }
}

pub fn verticals(f: &Flight) -> &'static [Vertical] {
    let all = &[Vertical::Alt, Vertical::Vs, Vertical::Flc, Vertical::Vnav];
    if f.fms.available { all } else { &all[..3] }
}

/// The mode `way` on from `now`, 0 for the next and round again.
pub fn turned<T: Copy + PartialEq>(all: &[T], now: T, way: i32) -> T {
    let (n, i) = (all.len() as i32, all.iter().position(|m| *m == now).unwrap_or(0) as i32);
    all[if way == 0 { (i + 1) % n } else { (i + way.signum()).clamp(0, n - 1) } as usize]
}

/// The next multiple of `step` above or below `value`.
fn next(value: f64, step: f64, up: bool) -> f64 {
    let steps = (value / step * 1e3).round() / 1e3;
    step * if up { (steps + 1.0).floor() } else { (steps - 1.0).ceil() }
}

/// The altitude selected, m: the one held until the pilot selects another.
pub fn altitude(ap: &Autopilot) -> Option<f64> {
    ap.selected.or(ap.altitude)
}

/// The altitude it is at: the one it holds, not its small errors.
fn here(f: &Flight) -> f64 {
    let ap = &f.autopilot;
    let held = ap.altitude.filter(|_| vertical(f) == Vertical::Alt && !ap.levelling);
    held.or(ap.now.map(|(altitude, _)| altitude)).or(ap.altitude).unwrap_or(0.0)
}

/// Whether the altitude selected is another than it is at.
pub fn elsewhere(f: &Flight) -> bool {
    altitude(&f.autopilot).is_some_and(|to| (to - here(f)).abs() > SAME)
}

/// The way to the altitude selected: up, down or none.
fn way(f: &Flight) -> f64 {
    if elsewhere(f) { (altitude(&f.autopilot).unwrap_or(0.0) - here(f)).signum() } else { 0.0 }
}

/// The vertical speed flown, or the one VS would take, m/s: the one
/// selected; else the present climb or descent; else a slope of 3 degrees to
/// the altitude selected.
pub fn climb(f: &Flight) -> f64 {
    let ap = &f.autopilot;
    if let (Vertical::Vs, Some(Climb::Vs(rate))) = (vertical(f), ap.changing) {
        return if ap.armed { rate.abs().copysign(way(f)) } else { rate };
    }
    let step = CLIMB_STEP * FPM;
    let present = ap.now.map(|(_, climb)| climb).filter(|v| vertical(f) != Vertical::Alt && v.abs() > step);
    ap.rate.or(present.map(|v| (v / step).round() * step)).unwrap_or_else(|| autopilot::usual_climb(&f.state) * way(f))
}

/// The heading flown, or the one HDG would turn to, rad.
pub fn heading(f: &Flight) -> f64 {
    let ap = &f.autopilot;
    ap.heading.filter(|_| !f.fms.engaged).or(ap.bug).unwrap_or_else(|| autopilot::heading(&f.state))
}

/// The speed held, or the one that the autothrottle or FLC would take. None
/// before anything has looked.
pub fn speed(f: &Flight) -> Option<Speed> {
    let flown = match f.autopilot.changing {
        Some(Climb::Flc(speed)) => Some(speed),
        _ => None,
    };
    f.autothrottle.speed.or(flown).or(f.autopilot.speed).or(f.autopilot.airspeed)
}

pub fn set_lateral(f: &mut Flight, mode: Lateral) {
    match mode {
        Lateral::Nav => {
            if lateral(f) != Lateral::Nav {
                f.actions.follow = Some(false);
            }
        }
        _ => {
            // LVL keeps the heading that was flown for the next HDG.
            let flown = lateral(f) == Lateral::Hdg;
            let to = heading(f);
            *f = crate::flight::let_go(*f);
            f.autopilot.heading = (mode == Lateral::Hdg).then_some(to);
            f.autopilot.bug = Some(to).filter(|_| flown || mode == Lateral::Hdg).or(f.autopilot.bug);
        }
    }
}

pub fn set_vertical(f: &mut Flight, mode: Vertical) {
    if mode == Vertical::Vnav {
        if vertical(f) != Vertical::Vnav {
            f.actions.follow = Some(true);
        }
        return;
    }
    let (rate, speed) = (climb(f), speed(f));
    leave_vnav(f);
    match mode {
        Vertical::Alt => f.autopilot = autopilot::level_off(&f.autopilot),
        Vertical::Vs => change(f, Climb::Vs(rate)),
        _ => {
            if let Some(speed) = speed {
                change(f, Climb::Flc(speed));
            }
        }
    }
}

/// NAV goes on without VNAV.
fn leave_vnav(f: &mut Flight) {
    if vertical(f) == Vertical::Vnav {
        f.fms.vertical = false;
        f.autothrottle.ahead = 0.0;
        f.autopilot = autopilot::level_off(&f.autopilot);
    }
}

/// VS or FLC, armed for the altitude selected where it leads there.
fn change(f: &mut Flight, by: Climb) {
    let way = way(f);
    let armed = match by {
        Climb::Vs(rate) => rate * way > 0.0,
        Climb::Flc(_) => way != 0.0,
    };
    let ap = f.autopilot;
    let to = altitude(&ap).unwrap_or_else(|| here(f));
    // The value it takes is flown now, no more only selected.
    let (rate, speed) = match by {
        Climb::Vs(_) => (None, ap.speed),
        Climb::Flc(_) => (ap.rate, None),
    };
    f.autopilot = Autopilot { altitude: Some(to), changing: Some(by), armed, capture: None, levelling: false, rate, speed, ..ap };
}

/// What the autothrottle does: it holds the speed, or FLC holds it and it
/// has the power to climb or idle.
pub fn thrust(f: &Flight) -> &'static str {
    match autopilot::thrust(&f.autopilot) {
        Some(Stop::Most) => "climb",
        Some(Stop::Idle) => "idle",
        None => "speed",
    }
}

/// How it goes to the altitude selected: FLC where the autothrottle has the
/// power, for its speed; else VS, which climbs at any power and gives the
/// climb up before the stall.
pub fn way_there(f: &Flight) -> Vertical {
    if f.autothrottle.engaged() { Vertical::Flc } else { Vertical::Vs }
}

/// Goes to the altitude selected, or levels off on it.
pub fn fly_altitude(f: &mut Flight) {
    if !elsewhere(f) || f.autopilot.changing.is_some() && f.autopilot.armed && vertical(f) != Vertical::Vnav {
        return;
    }
    if way_there(f) == Vertical::Flc {
        return set_vertical(f, Vertical::Flc);
    }
    leave_vnav(f);
    let rate = climb(f).abs();
    let rate = if rate > 0.0 { rate } else { autopilot::usual_climb(&f.state) };
    change(f, Climb::Vs(rate * way(f)));
}

pub fn step_altitude(f: &mut Flight, up: bool) {
    let Some(now) = altitude(&f.autopilot) else { return };
    f.autopilot.selected = Some(next(now / FOOT, ALTITUDE_STEP, up) * FOOT);
    if let (Vertical::Vs | Vertical::Flc, Some(by)) = (vertical(f), f.autopilot.changing) {
        // The climb goes on as it is, to the new altitude if it leads there.
        change(f, by);
    }
}

pub fn step_climb(f: &mut Flight, up: bool) {
    let rate = next(climb(f) / FPM, CLIMB_STEP, up).clamp(-MOST_CLIMB, MOST_CLIMB) * FPM;
    if vertical(f) == Vertical::Vs { change(f, Climb::Vs(rate)) } else { f.autopilot.rate = Some(rate) }
}

/// VS at the vertical speed selected.
pub fn fly_climb(f: &mut Flight) {
    set_vertical(f, Vertical::Vs);
}

pub fn step_heading(f: &mut Flight, right: bool) {
    let steps = heading(f).to_degrees().round() / HEADING_STEP;
    let next = if right { (steps + 1.0).floor() } else { (steps - 1.0).ceil() };
    let to = (next * HEADING_STEP).rem_euclid(360.0).to_radians();
    f.autopilot.bug = Some(to);
    if lateral(f) == Lateral::Hdg {
        f.autopilot.heading = Some(to);
    }
}

/// HDG to the heading selected.
pub fn fly_heading(f: &mut Flight) {
    set_lateral(f, Lateral::Hdg);
}

/// A new speed: of what holds one, else of what will. The path's ends VNAV.
pub fn step_speed(f: &mut Flight, up: bool) {
    leave_vnav(f);
    if f.autothrottle.engaged() {
        f.autothrottle = f.autothrottle.stepped(up);
    } else if let Some(Climb::Flc(speed)) = f.autopilot.changing {
        f.autopilot.changing = Some(Climb::Flc(f.autopilot.stepped(speed, up)));
    } else {
        f.autopilot.speed = speed(f).map(|v| f.autopilot.stepped(v, up));
    }
}
