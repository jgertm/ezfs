//! Live Aircraft Actions. Render `rows` in the shared GPU UI and highlight
//! `Flight.actions.selected`. Input capture and mutations live here, so both
//! platforms have exactly the same behaviour without pausing the simulation.
use crate::flight::Flight;
use serde::{Deserialize, Serialize};
use sim::Aircraft;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct State {
    pub selected: usize,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Gear,
    Airbrake,
    ExteriorLights,
    LandingLights,
    Fuel,
    Flaps,
    PitchTrim,
    LevelTrim,
    RollTrim,
    YawTrim,
    InvertLook,
}
#[derive(Clone, Debug)]
pub struct Row {
    pub action: Action,
    pub label: &'static str,
    pub value: String,
    pub enabled: bool,
}

pub fn rows(ac: &Aircraft, flight: &Flight) -> Vec<Row> {
    let c = flight.controls;
    let on = |v| if v { "on" } else { "off" }.to_string();
    // To the step: a tenth of a percent (`input::trim::STEP`).
    let trim = |v: f64| format!("{:+.1}%", v * 100.0);
    vec![
        Row {
            action: Action::Gear,
            label: "Landing gear",
            value: if ac.gear_time.is_none() {
                "fixed"
            } else if c.gear > 0.5 {
                "up"
            } else {
                "down"
            }
            .into(),
            enabled: ac.gear_time.is_some(),
        },
        Row {
            action: Action::Airbrake,
            label: "Airbrake",
            value: on(c.airbrake > 0.5),
            enabled: ac.airbrake_time.is_some(),
        },
        Row {
            action: Action::ExteriorLights,
            label: "Position / anticollision lights",
            value: on(flight.lights.exterior),
            enabled: true,
        },
        Row {
            action: Action::LandingLights,
            label: "Landing / taxi lights",
            value: on(flight.lights.landing),
            enabled: true,
        },
        Row {
            action: Action::Fuel,
            label: "Fuel supply",
            value: on(!c.cutoff),
            enabled: true,
        },
        Row {
            action: Action::Flaps,
            label: "Flaps",
            value: format!("{:.0}%", c.flaps * 100.0),
            enabled: ac
                .description
                .flaps
                .contains_key(&sim::aircraft::Input::Flap),
        },
        Row {
            action: Action::PitchTrim,
            label: "Pitch trim",
            value: trim(c.trim),
            enabled: true,
        },
        Row {
            action: Action::LevelTrim,
            label: "Trim for level flight",
            // Solving, found, or none to be had: "unable", the word a
            // pilot answers with what cannot be done.
            value: match (flight.leveling.is_some(), flight.actions.level) {
                (true, _) => "...",
                (false, Some(true)) => "set",
                (false, Some(false)) => "unable",
                (false, None) => "",
            }
            .into(),
            enabled: true,
        },
        Row {
            action: Action::RollTrim,
            label: "Aileron trim",
            value: trim(c.roll_trim),
            enabled: ac.lateral_trim.aileron.is_some_and(|t| t.cockpit.is_some()),
        },
        Row {
            action: Action::YawTrim,
            label: "Rudder trim",
            value: trim(c.yaw_trim),
            enabled: ac.lateral_trim.rudder.is_some_and(|t| t.cockpit.is_some()),
        },
        Row {
            action: Action::InvertLook,
            label: "Invert vertical look",
            value: on(flight.look.invert_vertical),
            enabled: true,
        },
    ]
}

/// A activates/toggles; left and right select the value explicitly for
/// switches, or change one notch of flaps or one step of a trim
/// (`input::trim::STEP`).
pub fn change(ac: &Aircraft, flight: &mut Flight, action: Action, direction: i32) {
    if !rows(ac, flight)
        .iter()
        .any(|r| r.action == action && r.enabled)
    {
        return;
    }
    let toggle = |v: bool| if direction == 0 { !v } else { direction > 0 };
    let step = if direction < 0 { -input::trim::STEP } else { input::trim::STEP };
    let c = &mut flight.controls;
    match action {
        Action::Gear => c.gear = toggle(c.gear > 0.5) as u8 as f64,
        Action::Airbrake => c.airbrake = toggle(c.airbrake > 0.5) as u8 as f64,
        Action::ExteriorLights => flight.lights.exterior = toggle(flight.lights.exterior),
        Action::LandingLights => flight.lights.landing = toggle(flight.lights.landing),
        Action::Fuel => c.cutoff = !toggle(!c.cutoff),
        Action::Flaps => {
            c.flaps = ((c.flaps * 3.0).round() + if direction < 0 { -1.0 } else { 1.0 })
                .clamp(0.0, 3.0)
                / 3.0
        }
        Action::PitchTrim => c.trim = (c.trim + step).clamp(-1.0, 1.0),
        Action::LevelTrim => flight.actions.asked |= direction == 0,
        Action::RollTrim => c.roll_trim = (c.roll_trim + step).clamp(-1.0, 1.0),
        Action::YawTrim => c.yaw_trim = (c.yaw_trim + step).clamp(-1.0, 1.0),
        Action::InvertLook => flight.look.invert_vertical = toggle(flight.look.invert_vertical),
    }
}

/// The shared app can call this for keyboard/pointer UI events too.
pub fn navigate(ac: &Aircraft, flight: &mut Flight, delta: i32) {
    let state = &mut flight.actions;
    if state.open {
        state.selected = (state.selected as i32 + delta).rem_euclid(rows_count(ac) as i32) as usize;
    }
}
fn rows_count(_: &Aircraft) -> usize {
    11
}

pub const CAPTURE: u32 = (1 << 0) | (1 << 1) | (1 << 12) | (1 << 13) | (1 << 14) | (1 << 15);

/// Actions reads edges, but for a trim's left and right, which move it
/// as long as they are held (`input::trim`). `captured` survives closing
/// the panel until release, preventing A's apply press from becoming
/// brakes.
pub fn input(ac: &Aircraft, flight: &mut Flight, inputs: &input::Inputs, dt: f64) -> input::Tracking {
    let mut pad = inputs.pad.cloned();
    let mut before = inputs.pad_before.cloned();
    let down = |p: Option<&input::Pad>, b| input::throttle::down(p, b);
    let pressed =
        |b| down(inputs.pad, b) && inputs.pad_before.is_some() && !down(inputs.pad_before, b);
    if flight.actions.open {
        flight.captured |= CAPTURE;
        if pressed(1) {
            flight.actions.open = false;
        } else {
            if pressed(12) {
                navigate(ac, flight, -1);
            }
            if pressed(13) {
                navigate(ac, flight, 1);
            }
            let selection = flight.actions.selected;
            if let Some(row) = rows(ac, flight).get(selection) {
                let (action, enabled) = (row.action, row.enabled);
                if matches!(action, Action::PitchTrim | Action::RollTrim | Action::YawTrim) {
                    // A trim moves as its keys do: a step on a tap,
                    // faster the longer it is held.
                    let held = |b| down(inputs.pad, b) as i32 as f64;
                    let (hold, moved) = input::trim::advance(flight.actions.held, held(15) - held(14), dt);
                    flight.actions.held = hold;
                    let c = &mut flight.controls;
                    let trim = match action {
                        Action::PitchTrim => &mut c.trim,
                        Action::RollTrim => &mut c.roll_trim,
                        _ => &mut c.yaw_trim,
                    };
                    if enabled {
                        *trim = (*trim + moved).clamp(-1.0, 1.0);
                    }
                } else {
                    flight.actions.held = Default::default();
                    if pressed(14) {
                        change(ac, flight, action, -1);
                    }
                    if pressed(15) {
                        change(ac, flight, action, 1);
                    }
                }
                if pressed(0) {
                    change(ac, flight, action, 0);
                }
            }
        }
    }
    if !flight.actions.open {
        flight.actions.held = Default::default();
    }
    let mask = flight.captured;
    for b in 0..17 {
        if mask & (1 << b) != 0 {
            if !down(inputs.pad, b) && !flight.actions.open {
                flight.captured &= !(1 << b);
            }
            for p in [&mut pad, &mut before].into_iter().flatten() {
                if let Some(value) = p.buttons.get_mut(b) {
                    *value = 0.0;
                }
            }
        }
    }
    input::Tracking {
        pad,
        before,
        ..Default::default()
    }
}
