//! Live Aircraft Actions. Render `rows` in the shared GPU UI and highlight
//! `Flight.actions.selected`. Input capture and mutations live here, so both
//! platforms have exactly the same behaviour without pausing the simulation.
use crate::flight::Flight;
use crate::level_trim::Outcome;
use crate::panel::{self, Lateral, Vertical};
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
    /// The autopilot's panel is shown in place of the list. It stays so for
    /// the next opening.
    #[serde(skip)]
    pub panel: bool,
    /// How long the list's left or right has been held on a trim
    /// (`input::trim`).
    #[serde(skip)]
    pub held: input::trim::Held,
    /// Trim for level flight asked for from the list, to be started by
    /// the flight, which has the earth to solve it on (`flight::fly`).
    #[serde(skip)]
    pub asked: bool,
    /// How the last trim for level flight came out, and when, `State::time`.
    #[serde(skip)]
    pub level: Option<(Outcome, f64)>,
    /// Where the pitch, the roll and the yaw trim are on their way to, and how
    /// long it still takes, s (`flight::RUN`).
    #[serde(skip)]
    pub running: Option<([f64; 3], f64)>,
    /// How long the hand still does not move the trims after a press of
    /// level trim, s (`flight::SLIP`).
    #[serde(skip)]
    pub slip: f64,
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
    /// The same of the autothrottle; and NAV asked for, with VNAV or
    /// without.
    #[serde(skip)]
    pub autothrottle: bool,
    #[serde(skip)]
    pub follow: Option<bool>,
    /// The automatic rudder as the list has just set it, for the app to
    /// keep as its setting.
    #[serde(skip)]
    pub auto_rudder: Option<bool>,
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
    /// A helicopter's governor, and its throttle: its twist grip closed, or
    /// not.
    Governor,
    Throttle,
    /// Opens the autopilot's panel, whose rows are the next ones.
    Panel,
    RollTrim,
    YawTrim,
    YawDamper,
    AutoRudder,
    Back,
    Autopilot,
    Lateral,
    Heading,
    Vertical,
    Altitude,
    Climb,
    Speed,
    Autothrottle,
}
#[derive(Clone, Debug)]
pub struct Row {
    pub action: Action,
    /// Short: the list is narrow on a phone, beside the touch controls.
    pub label: &'static str,
    pub value: String,
    /// A word before the value: how it stands.
    pub note: &'static str,
    /// The word is the mode that A flies the value in: it is drawn after
    /// what the device calls A.
    pub offers: bool,
    /// Nothing flies the value now.
    pub dim: bool,
    /// Its group: the levers, the lights and fuel, the flaps and trims,
    /// the view. A gap is drawn between groups.
    pub group: u8,
}

/// The list's order.
const ORDER: [Action; 18] = [
    Action::Gear,
    Action::Airbrake,
    Action::Reverse,
    Action::Autobrake,
    Action::ExteriorLights,
    Action::LandingLights,
    Action::Fuel,
    Action::MapRange,
    Action::Throttle,
    Action::Governor,
    Action::Flaps,
    Action::PitchTrim,
    Action::LevelTrim,
    Action::Panel,
    Action::RollTrim,
    Action::YawTrim,
    Action::YawDamper,
    Action::AutoRudder,
];

/// The rows of the autopilot's panel, always these while it is on.
const PANEL: [Action; 9] = [
    Action::Back,
    Action::Autopilot,
    Action::Lateral,
    Action::Heading,
    Action::Vertical,
    Action::Altitude,
    Action::Climb,
    Action::Speed,
    Action::Autothrottle,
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
        Action::RollTrim => ac.helicopter.is_some() || ac.lateral_trim.aileron.is_some_and(|t| t.cockpit.is_some()),
        Action::YawTrim => ac.helicopter.is_some() || ac.lateral_trim.rudder.is_some_and(|t| t.cockpit.is_some()),
        Action::YawDamper => ac.lateral_trim.rudder.is_some_and(|t| t.damper.is_some()),
        Action::ExteriorLights | Action::LandingLights | Action::Fuel | Action::PitchTrim | Action::MapRange => true,
        Action::LevelTrim | Action::Panel => crate::autopilot::fitted(ac),
        Action::Governor | Action::Throttle => ac.helicopter.is_some(),
        Action::AutoRudder => ac.helicopter.is_none(),
        a => PANEL.contains(&a),
    }
}

/// How long the screen says how a trim for level flight came out, s.
const SAID: f64 = 4.0;

/// What the screen says of the last trim for level flight, for a while, and
/// whether the aircraft now flies level.
pub fn trimmed(flight: &Flight) -> Option<(&'static str, bool)> {
    let (outcome, at) = flight.actions.level?;
    (flight.leveling.is_none() && flight.state.time < at + SAID).then(|| (outcome.says(flight.controls.throttle), outcome == Outcome::Level))
}

/// What the list holds for the aircraft, in its order: what the flight
/// goes by. `rows` is the same list as it is drawn.
pub fn listed(ac: &Aircraft) -> Vec<Action> {
    ORDER.into_iter().filter(|a| has(ac, *a)).collect()
}

/// What the list shows: what the aircraft has (`listed`), less what has
/// a key of its own where the list is tapped (`State::tapped`); or the
/// autopilot's panel, of which only the switches and the speed show while
/// it is off. The row back is for taps: a pad has a button for it.
pub fn shown(ac: &Aircraft, flight: &Flight) -> Vec<Action> {
    if flight.actions.panel {
        let there = |a: &Action| match a {
            Action::Back => flight.actions.tapped,
            Action::Autopilot | Action::Speed | Action::Autothrottle => true,
            _ => flight.autopilot.engaged,
        };
        return PANEL.into_iter().filter(there).collect();
    }
    let keyed = |a: &Action| flight.actions.tapped && matches!(a, Action::Flaps | Action::PitchTrim | Action::LevelTrim);
    let there = |a: &Action| *a != Action::MapRange || flight.actions.map;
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
    let ap = &flight.autopilot;
    let on = |v| if v { "on" } else { "off" }.to_string();
    // To the step: a tenth of a percent (`input::trim::STEP`).
    let trim = |v: f64| format!("{:+.1}%", v * 100.0);
    let helicopter = ac.helicopter.is_some();
    let (label, group, value) = match action {
        Action::Throttle => ("Throttle", 2, if c.grip == Some(crate::rotorcraft::CLOSED) { "idle" } else { "open" }.to_string()),
        Action::Governor => ("Governor", 2, on(!c.governor_off)),
        Action::PitchTrim if helicopter => ("Cyclic forward/aft", 2, trim(c.trim)),
        Action::RollTrim if helicopter => ("Cyclic left/right", 2, trim(c.roll_trim)),
        Action::YawTrim if helicopter => ("Pedals", 2, trim(c.yaw_trim)),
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
        // Solving, how it came out, or "unable", the word a pilot
        // answers with what cannot be done.
        Action::LevelTrim => (
            "Level flight",
            2,
            match (flight.leveling.is_some(), flight.actions.level) {
                (true, _) => "...",
                (false, Some((Outcome::Level | Outcome::Stop, _))) => "set",
                (false, Some((Outcome::Climbs, _))) => "climbs",
                (false, Some((Outcome::Sinks, _))) => "sinks",
                (false, Some(_)) => "unable",
                (false, None) => "",
            }
            .to_string(),
        ),
        // With the trims: it holds the attitude and trims.
        Action::Panel => ("Autopilot", 2, if ap.engaged { "on ›" } else { "off ›" }.to_string()),
        Action::Back => ("‹ Back", 0, String::new()),
        Action::Autopilot => ("Autopilot", 0, on(ap.engaged)),
        Action::Lateral => (
            "Lateral mode",
            1,
            panel::lateral(flight).name().to_string(),
        ),
        Action::Heading => ("Heading", 1, crate::autopilot::shown(panel::heading(flight))),
        Action::Vertical => (
            "Vertical mode",
            2,
            panel::vertical(flight).name().to_string(),
        ),
        Action::Altitude => ("Altitude", 2, panel::altitude(ap).map_or(String::new(), |m| format!("{:.0} ft", m / FOOT))),
        Action::Climb => ("Vert speed", 2, format!("{} fpm", crate::autopilot::rate(panel::climb(flight)))),
        Action::Speed => ("Speed", 3, panel::speed(flight).map_or(String::new(), |v| v.shown().to_lowercase())),
        Action::Autothrottle => ("Autothrottle", 3, on(flight.autothrottle.engaged())),
        Action::RollTrim => ("Aileron trim", 2, trim(c.roll_trim)),
        Action::YawTrim => ("Rudder trim", 2, trim(c.yaw_trim)),
        Action::YawDamper => ("Yaw damper", 2, on(!c.damper_off)),
        Action::AutoRudder => ("Auto rudder", 2, on(flight.auto_rudder.on())),
    };
    let (note, dim) = stands(flight, action);
    let offers = action == Action::Altitude && matches!(note, "FLC" | "VS");
    Row { action, label, value, note, offers, dim, group }
}

/// Whether the elevator holds the airspeed: FLC, until it levels off.
fn by_pitch(flight: &Flight) -> bool {
    panel::vertical(flight) == Vertical::Flc && flight.autopilot.armed && flight.autopilot.capture.is_none()
}

/// How a row of the panel stands: its word, and whether it is dim: every
/// value that no mode flies.
fn stands(flight: &Flight, action: Action) -> (&'static str, bool) {
    let ap = &flight.autopilot;
    let (lateral, vertical) = (panel::lateral(flight), panel::vertical(flight));
    match action {
        Action::Lateral => (
            match lateral {
                Lateral::Lvl => "wings level",
                Lateral::Hdg => "to the heading",
                Lateral::Nav => "along the path",
            },
            false,
        ),
        Action::Heading => ("", lateral != Lateral::Hdg),
        Action::Vertical => (
            match vertical {
                _ if ap.capture.is_some() => "level off",
                Vertical::Alt => "hold altitude",
                Vertical::Vs => "at vertical speed",
                Vertical::Flc => "at speed",
                Vertical::Vnav => "along the path",
            },
            false,
        ),
        Action::Altitude => match vertical {
            Vertical::Vnav => ("", true),
            Vertical::Vs if !ap.armed => ("AWAY", false),
            _ if ap.capture.is_some() => ("CAP", false),
            Vertical::Vs | Vertical::Flc if ap.armed => ("ARMED", false),
            _ if ap.levelling || !panel::elsewhere(flight) => ("HOLD", false),
            // What A does (`offers`).
            _ if panel::way_there(flight) == Vertical::Flc => ("FLC", false),
            _ => ("VS", false),
        },
        Action::Climb => ("", vertical != Vertical::Vs),
        // Who holds it: the elevator in FLC, the autothrottle else.
        Action::Speed => match (flight.autothrottle.engaged(), vertical) {
            _ if by_pitch(flight) => ("by pitch", false),
            (true, _) => ("by power", false),
            (false, _) => ("not held", true),
        },
        Action::Autothrottle if flight.autothrottle.engaged() => (panel::thrust(flight), false),
        _ => ("", false),
    }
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

/// The ranges of a cockpit's map, nautical miles: a choice, each twice the
/// one before; 40 within 80 is seen on the PC-21's (app/src/instruments.md).
pub const MAP_RANGES: [f64; 5] = [5.0, 10.0, 20.0, 40.0, 80.0];
/// The one a flight starts with: 20.
pub(crate) const MAP_RANGE: u8 = 2;

/// The range of the flight's map, nautical miles.
pub fn map_range(flight: &Flight) -> f64 {
    MAP_RANGES[usize::from(flight.map_range).min(MAP_RANGES.len() - 1)]
}

const FOOT: f64 = 0.3048;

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
        Action::Throttle => c.grip = crate::rotorcraft::turned(toggle(c.grip != Some(crate::rotorcraft::CLOSED))),
        Action::Governor => c.governor_off = !toggle(!c.governor_off),
        Action::Flaps => c.flaps = flap_lever(ac, c.flaps, if direction < 0 { -1 } else { 1 }),
        Action::PitchTrim => c.trim = (c.trim + step * flight.trim_rate).clamp(-1.0, 1.0),
        Action::LevelTrim => flight.actions.asked |= direction == 0,
        Action::Panel => {
            if direction >= 0 {
                (flight.actions.panel, flight.actions.selected) = (true, Action::Autopilot);
            }
        }
        Action::Back => (flight.actions.panel, flight.actions.selected) = (false, Action::Panel),
        Action::Autopilot => flight.actions.autopilot |= toggle(flight.autopilot.engaged) != flight.autopilot.engaged,
        // The panel: left and right a mode or a step on; A the next mode, or
        // the value flown.
        Action::Lateral | Action::Heading | Action::Vertical | Action::Altitude | Action::Climb if !flight.autopilot.engaged => {}
        Action::Lateral => panel::set_lateral(flight, panel::turned(panel::laterals(flight), panel::lateral(flight), direction)),
        Action::Vertical => {
            let (now, to) = (panel::vertical(flight), panel::turned(panel::verticals(flight), panel::vertical(flight), direction));
            if to != now {
                panel::set_vertical(flight, to);
            }
        }
        Action::Heading if direction == 0 => panel::fly_heading(flight),
        Action::Heading => panel::step_heading(flight, direction > 0),
        Action::Altitude if direction == 0 => panel::fly_altitude(flight),
        Action::Altitude => panel::step_altitude(flight, direction > 0),
        Action::Climb if direction == 0 => panel::fly_climb(flight),
        Action::Climb => panel::step_climb(flight, direction > 0),
        Action::Speed if direction != 0 => panel::step_speed(flight, direction > 0),
        // A on the speed: the autothrottle holds it.
        Action::Speed => flight.actions.autothrottle |= !flight.autothrottle.engaged(),
        Action::Autothrottle => flight.actions.autothrottle |= toggle(flight.autothrottle.engaged()) != flight.autothrottle.engaged(),
        Action::RollTrim => c.roll_trim = (c.roll_trim + step).clamp(-1.0, 1.0),
        Action::YawTrim => c.yaw_trim = (c.yaw_trim + step).clamp(-1.0, 1.0),
        Action::YawDamper => c.damper_off = !toggle(!c.damper_off),
        Action::AutoRudder => {
            let on = toggle(flight.auto_rudder.on());
            flight.auto_rudder = flight.auto_rudder.set(on);
            flight.actions.auto_rudder = Some(on);
        }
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

/// Back: from the panel to the list, and from the list to the flight.
pub fn back(flight: &mut Flight) {
    if flight.actions.panel {
        (flight.actions.panel, flight.actions.selected) = (false, Action::Panel);
    } else {
        flight.actions.open = false;
    }
}

/// The row `delta` on, round and round: the pads', and the page's keys.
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
            back(flight);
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
