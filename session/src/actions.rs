//! Live Aircraft Actions. Render `rows` in the shared GPU UI and highlight
//! `Flight.actions.selected`. Input capture and mutations live here, so both
//! platforms have exactly the same behaviour without pausing the simulation.
use crate::autopilot::{Climb, usual_climb};
use crate::flight::Flight;
use input::Function;
use input::function::MENU;
use serde::{Deserialize, Serialize};
use sim::Aircraft;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct State {
    /// The row chosen, by what it does, not where it is: rows come and
    /// go with the aircraft (`rows`). One the aircraft has not stands
    /// for the first row (`selected`). Not kept for a reload.
    #[serde(skip)]
    pub selected: Action,
    pub open: bool,
    /// How long the list's left or right has been held on a trim
    /// (`input::trim`).
    #[serde(skip)]
    pub held: input::trim::Held,
    /// Trim for level flight asked for from the list, to be started by
    /// the flight, which has the earth to solve it on (`flight::fly`).
    #[serde(skip)]
    pub asked: bool,
    /// How the last trim for level flight came out: set, or unable (the
    /// power holds no level flight at this weight and configuration).
    #[serde(skip)]
    pub level: Option<bool>,
    /// The right stick worked as the list's d-pad (`input::steps`).
    #[serde(skip)]
    pub stick: input::steps::Held,
    /// The right stick is the list's, not the view's: from the list's
    /// opening until the stick is back in its deadzone with the list shut.
    #[serde(skip)]
    pub stick_held: bool,
    /// The right stick has been in its deadzone since the list opened:
    /// one held over to look as the list opens moves nothing in it.
    #[serde(skip)]
    pub stick_armed: bool,
    /// The Actions button's press: short opens or closes the list, long
    /// toggles the autopilot (`input::press`).
    #[serde(skip)]
    pub press: input::press::Press,
    /// The autopilot asked for, on or off, from the long press or the
    /// list, to be toggled by the flight, which has the earth to see
    /// whether it can be (`flight::fly`).
    #[serde(skip)]
    pub autopilot: bool,
    /// The same of the autothrottle and of the FMS, from the list.
    #[serde(skip)]
    pub autothrottle: bool,
    #[serde(skip)]
    pub fms: bool,
    /// The aircraft's panel has a map (the app says so).
    #[serde(skip)]
    pub map: bool,
    /// The list is worked by taps, the touch controls shown: its rows
    /// and their ◄ ► are tapped (`tap`); the pad's d-pad and right stick
    /// stay the flight's, as with the list shut; and what has a key of
    /// its own (the flaps, the pitch trim, trim for level flight) is not
    /// listed (`shown`).
    #[serde(skip)]
    pub tapped: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Action {
    #[default]
    Gear,
    Airbrake,
    Reverse,
    Autobrake,
    ExteriorLights,
    LandingLights,
    Fuel,
    MapRange,
    Flaps,
    PitchTrim,
    LevelTrim,
    Autopilot,
    Heading,
    Altitude,
    Climb,
    Autothrottle,
    Fms,
    RollTrim,
    YawTrim,
    YawDamper,
}
#[derive(Clone, Debug)]
pub struct Row {
    pub action: Action,
    /// Short: the list is narrow on a phone, beside the touch controls.
    pub label: &'static str,
    pub value: String,
    /// Its group: the levers, the lights and fuel, the flaps and trims,
    /// the view. A gap is drawn between groups.
    pub group: u8,
}

/// The list's order.
const ORDER: [Action; 20] = [
    Action::Gear,
    Action::Airbrake,
    Action::Reverse,
    Action::Autobrake,
    Action::ExteriorLights,
    Action::LandingLights,
    Action::Fuel,
    Action::MapRange,
    Action::Flaps,
    Action::PitchTrim,
    Action::LevelTrim,
    Action::Autopilot,
    Action::Heading,
    Action::Altitude,
    Action::Climb,
    Action::Autothrottle,
    Action::Fms,
    Action::RollTrim,
    Action::YawTrim,
    Action::YawDamper,
];

/// Whether the aircraft has what `action` works: a control it lacks
/// (the 172S's gear, airbrake, aileron and rudder trims) is not listed.
pub(crate) fn has(ac: &Aircraft, action: Action) -> bool {
    match action {
        Action::Gear => ac.gear_time.is_some(),
        Action::Airbrake => ac.airbrake_time.is_some(),
        Action::Reverse => ac.jets.iter().any(|j| j.engine.reverses()),
        Action::Autobrake => !ac.description.autobrake.is_empty(),
        Action::Flaps => ac.description.flaps.contains_key(&sim::aircraft::Input::Flap),
        Action::RollTrim => ac.lateral_trim.aileron.is_some_and(|t| t.cockpit.is_some()),
        Action::YawTrim => ac.lateral_trim.rudder.is_some_and(|t| t.cockpit.is_some()),
        Action::YawDamper => ac.lateral_trim.rudder.is_some_and(|t| t.damper.is_some()),
        Action::ExteriorLights | Action::LandingLights | Action::Fuel | Action::PitchTrim | Action::LevelTrim | Action::Autopilot | Action::Heading => true,
        Action::Altitude | Action::Climb | Action::Autothrottle | Action::Fms | Action::MapRange => true,
    }
}

/// What the list holds for the aircraft, in its order: what the flight
/// goes by. `rows` is the same list as it is drawn.
pub fn listed(ac: &Aircraft) -> Vec<Action> {
    ORDER.into_iter().filter(|a| has(ac, *a)).collect()
}

/// What the list shows: what the aircraft has (`listed`), less what has
/// a key of its own where the list is tapped (`State::tapped`).
pub fn shown(ac: &Aircraft, flight: &Flight) -> Vec<Action> {
    let keyed = |a: &Action| flight.actions.tapped && matches!(a, Action::Flaps | Action::PitchTrim | Action::LevelTrim);
    // The autopilot's altitude while it holds one, and the FMS where there
    // is a path to fly.
    let there = |a: &Action| match a {
        Action::Altitude | Action::Climb => flight.autopilot.engaged,
        Action::Fms => flight.fms.available,
        Action::MapRange => flight.actions.map,
        _ => true,
    };
    listed(ac).into_iter().filter(|a| !keyed(a) && there(a)).collect()
}

/// The rows the list shows, as it shows them: for what draws the list.
/// The flight does not read them.
pub fn rows(ac: &Aircraft, flight: &Flight) -> Vec<Row> {
    shown(ac, flight).into_iter().map(|action| row(ac, flight, action)).collect()
}

/// The row chosen, of those shown: the first where the one chosen is
/// not shown.
pub fn selected(ac: &Aircraft, flight: &Flight) -> Action {
    let listed = shown(ac, flight);
    listed.iter().find(|a| **a == flight.actions.selected).or(listed.first()).copied().unwrap_or(flight.actions.selected)
}

/// Where the row chosen is in the list, for drawing it.
pub fn index(ac: &Aircraft, flight: &Flight) -> usize {
    let chosen = selected(ac, flight);
    shown(ac, flight).iter().position(|a| *a == chosen).unwrap_or(0)
}

/// A listed action's row: its label, its group and what it is set to.
fn row(ac: &Aircraft, flight: &Flight, action: Action) -> Row {
    let c = flight.controls;
    let on = |v| if v { "on" } else { "off" }.to_string();
    // To the step: a tenth of a percent (`input::trim::STEP`).
    let trim = |v: f64| format!("{:+.1}%", v * 100.0);
    let (label, group, value) = match action {
        Action::Gear => ("Gear", 0, if c.gear > 0.5 { "up" } else { "down" }.to_string()),
        Action::Airbrake => ("Airbrake", 0, if c.airbrake > 0.5 { "out" } else if c.spoilers_armed { "armed" } else { "in" }.to_string()),
        Action::Reverse => ("Reverse", 0, on(c.reverse > 0.0)),
        Action::Autobrake => (
            "Autobrake",
            0,
            match usize::from(c.autobrake) {
                0 => "off".to_string(),
                n if n >= ac.description.autobrake.len() => "max".to_string(),
                n => n.to_string(),
            },
        ),
        Action::ExteriorLights => ("Nav & strobe", 1, on(flight.lights.exterior)),
        Action::LandingLights => ("Landing & taxi", 1, on(flight.lights.landing)),
        Action::Fuel => ("Fuel", 1, on(!c.cutoff)),
        Action::MapRange => ("Map range", 1, format!("{:.0} nm", map_range(flight))),
        Action::Flaps => ("Flaps", 2, ac.flap_positions().swap_remove(flap_detent(ac, c.flaps)).0),
        Action::PitchTrim => ("Pitch trim", 2, trim(c.trim)),
        // Solving, found, or none to be had: "unable", the word a
        // pilot answers with what cannot be done.
        Action::LevelTrim => (
            "Level flight",
            2,
            match (flight.leveling.is_some(), flight.actions.level) {
                (true, _) => "...",
                (false, Some(true)) => "set",
                (false, Some(false)) => "unable",
                (false, None) => "",
            }
            .to_string(),
        ),
        // With the trims: it holds the attitude and trims.
        Action::Autopilot => ("Autopilot", 2, on(flight.autopilot.engaged)),
        // Its HDG mode: the heading, or off (LVL).
        Action::Heading => ("AP heading", 2, flight.autopilot.heading.map_or("off".to_string(), crate::autopilot::shown)),
        // The altitude it holds or goes to, and how it goes there.
        Action::Altitude => ("AP altitude", 2, flight.autopilot.altitude.map_or("off".to_string(), |m| format!("{:.0} ft", m / FOOT))),
        Action::Climb => (
            "AP climb",
            2,
            match flight.autopilot.climb.unwrap_or_else(|| usual_climb(&flight.state)) {
                Climb::Vs(rate) => format!("{:.0} fpm", rate / FOOT * 60.0),
                Climb::Flc(speed) => speed.shown().to_lowercase(),
            },
        ),
        Action::Autothrottle => ("Autothrottle", 2, flight.autothrottle.speed.map_or("off".to_string(), |v| v.shown().to_lowercase())),
        Action::Fms => ("FMS", 2, on(flight.fms.engaged)),
        Action::RollTrim => ("Aileron trim", 2, trim(c.roll_trim)),
        Action::YawTrim => ("Rudder trim", 2, trim(c.yaw_trim)),
        Action::YawDamper => ("Yaw damper", 2, on(!c.damper_off)),
    };
    Row { action, label, value, group }
}

/// The detent the flap lever is at, or nearest to (`Aircraft::flap_positions`).
fn flap_detent(ac: &Aircraft, lever: f64) -> usize {
    let off = |at: f64| (at - lever).abs();
    let all = ac.flap_positions();
    (0..all.len()).min_by(|&a, &b| off(all[a].1).total_cmp(&off(all[b].1))).unwrap_or(0)
}

/// The flap lever `notches` detents on, down for a positive number.
pub(crate) fn flap_lever(ac: &Aircraft, lever: f64, notches: i32) -> f64 {
    let all = ac.flap_positions();
    all[(flap_detent(ac, lever) as i32 + notches).clamp(0, all.len() as i32 - 1) as usize].1
}

/// The steps of the autopilot's heading, degrees: left and right go to
/// the next multiple.
pub const HEADING_STEP: f64 = 10.0;

/// The ranges of a cockpit's map, nautical miles: a choice, each twice the
/// one before; 40 within 80 is seen on the PC-21's (app/src/instruments.md).
pub const MAP_RANGES: [f64; 5] = [5.0, 10.0, 20.0, 40.0, 80.0];
/// The one a flight starts with: 20.
pub(crate) const MAP_RANGE: u8 = 2;

/// The range of the flight's map, nautical miles.
pub fn map_range(flight: &Flight) -> f64 {
    MAP_RANGES[usize::from(flight.map_range).min(MAP_RANGES.len() - 1)]
}

/// The steps of its altitude, ft, and of its vertical speed, ft/min.
const ALTITUDE_STEP: f64 = 500.0;
const CLIMB_STEP: f64 = 100.0;
const FOOT: f64 = 0.3048;

/// The next multiple of `step` above or below `value`.
fn next(value: f64, step: f64, up: bool) -> f64 {
    let steps = (value / step * 1e3).round() / 1e3;
    step * if up { (steps + 1.0).floor() } else { (steps - 1.0).ceil() }
}

/// A activates/toggles; left and right select the value explicitly for
/// switches, or change one notch of flaps or one step of a trim
/// (`input::trim::STEP`).
pub fn change(ac: &Aircraft, flight: &mut Flight, action: Action, direction: i32) {
    if !has(ac, action) {
        return;
    }
    let toggle = |v: bool| if direction == 0 { !v } else { direction > 0 };
    let step = if direction < 0 { -input::trim::STEP } else { input::trim::STEP };
    let c = &mut flight.controls;
    match action {
        Action::Gear => c.gear = toggle(c.gear > 0.5) as u8 as f64,
        // In, armed for the touchdown if it can be, and out.
        Action::Airbrake if ac.description.airbrake_flight < 1.0 => {
            let now = if c.airbrake > 0.5 { 2 } else { i32::from(c.spoilers_armed) };
            let next = if direction == 0 { (now + 1) % 3 } else { (now + direction.signum()).clamp(0, 2) };
            (c.airbrake, c.spoilers_armed) = (f64::from(next / 2), next == 1);
        }
        Action::Airbrake => c.airbrake = toggle(c.airbrake > 0.5) as u8 as f64,
        Action::Reverse => c.reverse = if c.throttle <= 0.0 && toggle(c.reverse > 0.0) { 1.0 } else { 0.0 },
        Action::Autobrake => {
            let settings = ac.description.autobrake.len() as i32 + 1;
            let now = i32::from(c.autobrake);
            c.autobrake = if direction == 0 { (now + 1) % settings } else { (now + direction.signum()).clamp(0, settings - 1) } as u8;
        }
        Action::ExteriorLights => flight.lights.exterior = toggle(flight.lights.exterior),
        Action::LandingLights => flight.lights.landing = toggle(flight.lights.landing),
        Action::Fuel => c.cutoff = !toggle(!c.cutoff),
        // A goes round them.
        Action::MapRange => {
            let (now, all) = (i32::from(flight.map_range), MAP_RANGES.len() as i32);
            flight.map_range = if direction == 0 { (now + 1) % all } else { (now + direction.signum()).clamp(0, all - 1) } as u8;
        }
        Action::Flaps => c.flaps = flap_lever(ac, c.flaps, if direction < 0 { -1 } else { 1 }),
        Action::PitchTrim => c.trim = (c.trim + step * flight.trim_rate).clamp(-1.0, 1.0),
        Action::LevelTrim => flight.actions.asked |= direction == 0,
        Action::Autopilot => flight.actions.autopilot |= toggle(flight.autopilot.engaged) != flight.autopilot.engaged,
        // A: HDG at the present heading, the autopilot engaged for it if
        // it is off, or back to LVL. Left and right turn the heading.
        Action::Heading => {
            *flight = crate::flight::let_go(*flight);
            let ap = &mut flight.autopilot;
            if direction == 0 {
                ap.heading = if ap.heading.is_some() { None } else { Some(crate::autopilot::heading(&flight.state)) };
                flight.actions.autopilot |= !ap.engaged;
            } else if ap.engaged {
                let steps = ap.heading.unwrap_or_else(|| crate::autopilot::heading(&flight.state)).to_degrees().round() / HEADING_STEP;
                let next = if direction < 0 { (steps - 1.0).ceil() } else { (steps + 1.0).floor() };
                ap.heading = Some((next * HEADING_STEP).rem_euclid(360.0).to_radians());
            }
        }
        // A: level off here. Left and right select another altitude, and it
        // goes there.
        Action::Altitude => {
            *flight = crate::flight::let_go(*flight);
            let ap = &mut flight.autopilot;
            *ap = match ap.altitude.filter(|_| direction != 0) {
                Some(m) => crate::autopilot::select(ap, &flight.state, next(m / FOOT, ALTITUDE_STEP, direction > 0) * FOOT),
                None => crate::autopilot::level_off(ap),
            };
        }
        // A: at a vertical speed, or at the present airspeed.
        Action::Climb => {
            let now = flight.autopilot.climb.unwrap_or_else(|| usual_climb(&flight.state));
            let by = match now {
                Climb::Vs(_) if direction == 0 => flight.autopilot.airspeed.map_or(now, Climb::Flc),
                Climb::Flc(_) if direction == 0 => usual_climb(&flight.state),
                Climb::Vs(rate) => Climb::Vs((next(rate / FOOT * 60.0, CLIMB_STEP, direction > 0)).max(CLIMB_STEP) * FOOT / 60.0),
                Climb::Flc(speed) => {
                    // The autothrottle's is the one speed.
                    if flight.autothrottle.engaged() {
                        flight.autothrottle = flight.autothrottle.stepped(direction > 0);
                    }
                    Climb::Flc(flight.autopilot.stepped(speed, direction > 0))
                }
            };
            let ap = &mut flight.autopilot;
            ap.climb = Some(by);
            ap.changing = ap.changing.map(|_| by);
        }
        // A: on at the present speed, or off. Left and right change the speed.
        Action::Autothrottle if direction == 0 => flight.actions.autothrottle = true,
        Action::Autothrottle => {
            *flight = crate::flight::let_go(*flight);
            flight.autothrottle = flight.autothrottle.stepped(direction > 0);
        }
        Action::Fms => flight.actions.fms |= toggle(flight.fms.engaged) != flight.fms.engaged,
        Action::RollTrim => c.roll_trim = (c.roll_trim + step).clamp(-1.0, 1.0),
        Action::YawTrim => c.yaw_trim = (c.yaw_trim + step).clamp(-1.0, 1.0),
        Action::YawDamper => c.damper_off = !toggle(!c.damper_off),
    }
}

/// A tap on the `row`th row shown: chooses it, and works it as A does
/// (`direction` 0) or as left or right does (-1, 1) on its ◄ or ►. A
/// trim's ◄ ► step it once (`input::trim::STEP`).
pub fn tap(ac: &Aircraft, flight: &mut Flight, row: usize, direction: i32) {
    if let Some(&action) = shown(ac, flight).get(row) {
        flight.actions.selected = action;
        // A trim's middle has nothing to do: its ◄ ► move it.
        let trim = matches!(action, Action::PitchTrim | Action::RollTrim | Action::YawTrim);
        if direction != 0 || !trim {
            change(ac, flight, action, direction);
        }
    }
}

/// The shared app can call this for keyboard/pointer UI events too.
pub fn navigate(ac: &Aircraft, flight: &mut Flight, delta: i32) {
    if flight.actions.open && delta != 0 {
        let listed = shown(ac, flight);
        let at = index(ac, flight) as i32;
        flight.actions.selected = listed[(at + delta).rem_euclid(listed.len() as i32) as usize];
    }
}

/// The buttons that a menu has, a bit for each function of `MENU`.
pub const CAPTURE: u32 = (1 << MENU.len()) - 1;

/// Actions reads edges, but for a trim's left and right, which move it
/// as long as they are held (`input::trim`). `captured` survives closing
/// the panel until release, preventing A's apply press from becoming
/// brakes. The right stick is the d-pad's twin (`input::steps`) and its
/// click A's; the view does not see it until it is let go
/// (`State::stick_held`).
pub fn input(ac: &Aircraft, flight: &mut Flight, inputs: &input::Inputs, dt: f64) -> input::Tracking {
    let mut pad = inputs.pad.cloned();
    let mut before = inputs.pad_before.cloned();
    let down = |p: Option<&input::Pad>, f| p.is_some_and(|p| input::gamepad::held(p, f));
    let pressed =
        |f| down(inputs.pad, f) && inputs.pad_before.is_some() && !down(inputs.pad_before, f);
    let rest = |p: &input::Pad| input::gamepad::stick(p, 2) == 0.0 && input::gamepad::stick(p, 3) == 0.0;
    let at_rest = inputs.pad.is_none_or(rest);
    // The Actions button: a short press opens or closes the list, on
    // release; a long one toggles the autopilot, and leaves the list as
    // it is (`input::press`).
    // A pad that is gone (disconnected, or taken by Steam's overlay) has
    // not let go of the button: its press ends with no gesture.
    let was = inputs.pad_before.map(|p| down(Some(p), Function::Actions));
    let (press, gesture) = match inputs.pad {
        Some(_) => input::press::advance(flight.actions.press, down(inputs.pad, Function::Actions), was, dt),
        None => (input::press::Press::default(), None),
    };
    flight.actions.press = press;
    match gesture {
        Some(input::press::Gesture::Short) => flight.actions.open = !flight.actions.open,
        Some(input::press::Gesture::Long) => flight.actions.autopilot = true,
        None => {}
    }
    if flight.actions.open && !flight.actions.tapped {
        flight.captured |= CAPTURE;
        flight.actions.stick_held = true;
        if pressed(Function::Back) {
            flight.actions.open = false;
        } else {
            flight.actions.stick_armed |= at_rest;
            let axis = |a| inputs.pad.and_then(|p| p.axes.get(a).copied()).filter(|_| flight.actions.stick_armed).unwrap_or(0.0);
            let (stick, (across, along)) = input::steps::advance(flight.actions.stick, (axis(2), axis(3)), dt);
            flight.actions.stick = stick;
            navigate(ac, flight, along);
            if pressed(Function::Up) {
                navigate(ac, flight, -1);
            }
            if pressed(Function::Down) {
                navigate(ac, flight, 1);
            }
            let selection = selected(ac, flight);
            if has(ac, selection) {
                let action = selection;
                if matches!(action, Action::PitchTrim | Action::RollTrim | Action::YawTrim) {
                    // A trim moves as its keys do: a step on a tap,
                    // faster the longer it is held.
                    let held = |f| down(inputs.pad, f) as i32 as f64;
                    let way = held(Function::Right) - held(Function::Left) + stick.direction.0 as f64;
                    let (hold, moved) = input::trim::advance(flight.actions.held, way, dt);
                    flight.actions.held = hold;
                    let c = &mut flight.controls;
                    let (trim, rate) = match action {
                        Action::PitchTrim => (&mut c.trim, flight.trim_rate),
                        Action::RollTrim => (&mut c.roll_trim, 1.0),
                        _ => (&mut c.yaw_trim, 1.0),
                    };
                    *trim = (*trim + moved * rate).clamp(-1.0, 1.0);
                } else {
                    flight.actions.held = Default::default();
                    if pressed(Function::Left) {
                        change(ac, flight, action, -1);
                    }
                    if pressed(Function::Right) {
                        change(ac, flight, action, 1);
                    }
                    for _ in 0..across.abs() {
                        change(ac, flight, action, across.signum());
                    }
                }
                if pressed(Function::Select) || pressed(Function::Apply) {
                    change(ac, flight, action, 0);
                }
            }
        }
    }
    if !flight.actions.open || flight.actions.tapped {
        flight.actions.held = Default::default();
        flight.actions.stick = Default::default();
        flight.actions.stick_armed = false;
        if at_rest {
            flight.actions.stick_held = false;
        }
    }
    if flight.actions.stick_held {
        for p in [&mut pad, &mut before].into_iter().flatten() {
            for a in [2, 3] {
                if let Some(value) = p.axes.get_mut(a) {
                    *value = 0.0;
                }
            }
        }
    }
    let mask = flight.captured;
    for (i, function) in MENU.into_iter().enumerate() {
        if mask & (1 << i) != 0 {
            if !down(inputs.pad, function) && !flight.actions.open {
                flight.captured &= !(1 << i);
            }
            for p in [&mut pad, &mut before].into_iter().flatten() {
                input::gamepad::without(p, function);
            }
        }
    }
    input::Tracking {
        pad,
        before,
        ..Default::default()
    }
}
