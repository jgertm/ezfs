//! What every key and every gamepad control does: one table, `BINDINGS`.
//! The mapping (`controls`, `key_command`, `gamepad::poll`) reads it, and
//! so does the help panel on the page (`help`), so the two cannot disagree.
//!
//! Gamepad controls are named by their index in the Gamepad API's
//! "standard" layout (https://www.w3.org/TR/gamepad/#remapping):
//!
//! | Axis | | Button | | Button | |
//! |---|---|---|---|---|---|
//! | 0 | left stick, right is positive | 0 | bottom face button | 8 | select / back / minus |
//! | 1 | left stick, down is positive | 1 | right face button | 9 | start / menu / plus |
//! | 2 | right stick, right is positive | 2 | left face button | 10, 11 | left, right stick pressed |
//! | 3 | right stick, down is positive | 3 | top face button | 12, 13 | d-pad up, down |
//! | | | 4, 5 | left, right shoulder (L1, R1) | 14, 15 | d-pad left, right |
//! | | | 6, 7 | left, right trigger (L2, R2) | 16 | home |
//!
//! Face buttons are named by where they are, not by their letter: the
//! bottom one is A on an Xbox pad and B on a Nintendo-style one, which
//! most 8BitDo pads are.

/// One-shot actions, triggered when a key or button goes down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    LevelTrim,
    StartOnRunway,
    StartInAir,
    ToggleCamera,
    RecenterLook,
    /// Opens or closes the Aircraft Actions list: a short press of its
    /// button (`press`), on release.
    ToggleActions,
    /// Engages or disconnects the autopilot, the wing leveller
    /// (`session::autopilot`): a long press of the Actions button
    /// (`press`), or its key.
    ToggleAutopilot,
    TogglePause,
    /// Shows or hides the help panel: the page's affair, not the flight's.
    ToggleHelp,
    /// Starts, or abandons, setting a gamepad's layout up (`setup.rs`):
    /// the page's affair too.
    SetUpPad,
    /// The flap lever, a notch at a time.
    FlapsDown,
    FlapsUp,
    /// Cuts the fuel off, or turns it back on: with it off the engine
    /// stops firing and the propeller windmills.
    ToggleFuel,
    /// The gear lever, up or down, and the airbrake switch, out or in:
    /// for an aircraft that has them.
    ToggleGear,
    ToggleAirbrake,
    /// Mutes the engine's sound, or brings it back: the page's affair.
    ToggleSound,
    /// The switches of the aircraft's own lights: position and
    /// anticollision lights, and landing and taxi lights.
    ToggleExteriorLights,
    ToggleLandingLights,
    /// Opens one of the page's menus, or closes it if it is open.
    Menu(Menu),
    /// Puts the page full screen, or takes it out: the page's affair,
    /// and only a browser's (`app/src/fullscreen.rs`).
    ToggleFullscreen,
    /// Sets the throttle, 0..1: from a lever that has a position of its
    /// own, as a touch strip does (`touch.rs`). No key or button.
    SetThrottle(f64),
    /// Turns the view by an angle, radians, yaw right and pitch up: a
    /// drag on the sky (`touch.rs`). No key or button.
    Look { yaw: f64, pitch: f64 },
    /// Moves the pitch trim by a share of its travel, nose up positive:
    /// a wheel (`mouse.rs`). No key or button.
    MoveTrim(f64),
}

/// The pop-up menus over the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    /// What is loaded where: weight and balance.
    Loading,
    /// The weather and the time of day.
    Weather,
    /// Which aircraft to fly.
    Aircraft,
    /// Which airport to start at, by its location indicator.
    Airport,
    /// Whose data and code the simulator is made from. It has no key:
    /// the page's Credits control opens it.
    Credits,
}

/// What a binding moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// The stick and pedals, -1..1: positive pulls back, rolls right,
    /// pushes the right pedal.
    Pitch,
    Roll,
    Yaw,
    LookYaw,
    LookPitch,
    ListBack,
    /// Moved at a rate while the input is held, and left where they are:
    /// positive opens the throttle, trims nose up, trims roll right and
    /// trims nose right. The last two do something only for an aircraft
    /// with aileron and rudder trim in the cockpit.
    Throttle,
    Trim,
    RollTrim,
    YawTrim,
    /// Applied while held.
    Brake,
    Do(Command),
}

/// Keys, as `KeyboardEvent.code` values. Codes name physical keys, so
/// bindings are the same on every keyboard layout. A command may instead
/// name the character a key types, as `KeyboardEvent.key` gives it ("?"),
/// for a key that means its character, wherever the layout puts it; a
/// code is never one character, so the two cannot be confused. For an
/// action with one direction (brakes, commands) the keys are in
/// `positive`.
#[derive(Clone, Copy, Debug)]
pub struct KeyInput {
    pub positive: &'static [&'static str],
    pub negative: &'static [&'static str],
}

/// A gamepad control, by its index in the standard layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PadInput {
    /// A stick axis, positive as the Gamepad API has it: right and down.
    Axis(usize),
    /// Two buttons that push an action either way.
    Buttons { positive: usize, negative: usize },
    Button(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct Binding {
    pub action: Action,
    /// What the help panel says this does, and how it names the inputs.
    pub what: &'static str,
    pub keys: KeyInput,
    pub keys_label: &'static str,
    pub pad: Option<PadInput>,
    pub pad_label: &'static str,
}

const fn keys(
    positive: &'static [&'static str],
    negative: &'static [&'static str],
) -> KeyInput {
    KeyInput { positive, negative }
}

/// Whether a button's command waits to see how long it is held: the
/// Actions button opens the list on a short press and toggles the
/// autopilot on a long one (`press`), so `gamepad::poll` does not give
/// its command as it goes down; the session works it out
/// (`session::actions::input`).
pub fn held_apart(command: Command) -> bool {
    command == Command::ToggleActions
}

/// Shared keyboard and standard-layout controller bindings. The right stick
/// pans the camera; bumpers step/ramp throttle and double taps set idle/full.
pub const BINDINGS: &[Binding] = &[
    Binding {
        action: Action::Pitch,
        what: "pitch (S, stick back: nose up)",
        keys: keys(&["KeyS", "ArrowDown"], &["KeyW", "ArrowUp"]),
        keys_label: "W S / ↑ ↓",
        pad: Some(PadInput::Axis(1)),
        pad_label: "left stick ↕",
    },
    Binding {
        action: Action::Roll,
        what: "roll",
        keys: keys(&["KeyD", "ArrowRight"], &["KeyA", "ArrowLeft"]),
        keys_label: "A D / ← →",
        pad: Some(PadInput::Axis(0)),
        pad_label: "left stick ← →",
    },
    Binding { action: Action::LookYaw, what: "pan camera horizontally", keys: keys(&[], &[]), keys_label: "", pad: Some(PadInput::Axis(2)), pad_label: "right stick ← →" },
    Binding { action: Action::LookPitch, what: "pan camera vertically", keys: keys(&[], &[]), keys_label: "", pad: Some(PadInput::Axis(3)), pad_label: "right stick ↕" },
    Binding { action: Action::ListBack, what: "close Aircraft Actions", keys: keys(&[], &[]), keys_label: "", pad: Some(PadInput::Button(1)), pad_label: "B" },
    Binding {
        action: Action::Yaw,
        what: "rudder, nose wheel",
        keys: keys(&["KeyE"], &["KeyQ"]),
        keys_label: "Q E",
        pad: Some(PadInput::Buttons { positive: 7, negative: 6 }),
        pad_label: "R2 L2 (analog)",
    },
    Binding {
        action: Action::Throttle,
        what: "throttle up, down",
        keys: keys(&["KeyR", "PageUp"], &["KeyF", "PageDown"]),
        keys_label: "R F",
        pad: Some(PadInput::Buttons { positive: 5, negative: 4 }),
        pad_label: "R1 L1 (tap/hold; double tap full/idle)",
    },
    Binding {
        action: Action::Trim,
        what: "trim nose down, up",
        keys: keys(&["KeyG"], &["KeyT"]),
        keys_label: "T G",
        pad: Some(PadInput::Buttons { positive: 13, negative: 12 }),
        pad_label: "d-pad ↑ ↓",
    },
    Binding {
        action: Action::RollTrim,
        what: "aileron trim left, right",
        keys: keys(&["BracketRight"], &["BracketLeft"]),
        keys_label: "[ ]",
        pad: None,
        pad_label: "Aircraft Actions",
    },
    Binding {
        action: Action::YawTrim,
        what: "rudder trim left, right",
        keys: keys(&["Period"], &["Comma"]),
        keys_label: ", .",
        pad: None,
        pad_label: "X / Aircraft Actions",
    },
    Binding {
        action: Action::Do(Command::FlapsUp),
        what: "flaps up a notch",
        keys: keys(&["KeyZ"], &[]),
        keys_label: "Z",
        pad: Some(PadInput::Button(14)),
        pad_label: "d-pad ←",
    },
    Binding {
        action: Action::Do(Command::FlapsDown),
        what: "flaps down a notch",
        keys: keys(&["KeyX"], &[]),
        keys_label: "X",
        pad: Some(PadInput::Button(15)),
        pad_label: "d-pad →",
    },
    Binding {
        action: Action::Brake,
        what: "brakes",
        keys: keys(&["Space"], &[]),
        keys_label: "Space",
        pad: Some(PadInput::Button(0)),
        pad_label: "A",
    },
    Binding {
        action: Action::Do(Command::ToggleCamera),
        what: "camera: chase / cockpit / ground observer",
        keys: keys(&["KeyC"], &[]),
        keys_label: "C",
        pad: Some(PadInput::Button(3)),
        pad_label: "Y",
    },
    Binding {
        action: Action::Do(Command::ToggleActions),
        what: "Aircraft Actions (right stick or D-pad select/change, R3 or A apply, B close)",
        keys: keys(&[], &[]), keys_label: "", pad: Some(PadInput::Button(2)), pad_label: "X",
    },
    Binding {
        action: Action::Do(Command::ToggleAutopilot),
        what: "autopilot: wings level, nose on the horizon, full power",
        keys: keys(&["Backslash"], &[]),
        keys_label: "\\",
        pad: None,
        pad_label: "hold X",
    },
    Binding {
        action: Action::Do(Command::RecenterLook),
        what: "recenter current camera (right stick pans; invert in Aircraft Actions)",
        keys: keys(&[], &[]), keys_label: "", pad: Some(PadInput::Button(11)), pad_label: "R3",
    },
    Binding {
        action: Action::Do(Command::TogglePause),
        what: "pause",
        keys: keys(&["KeyP"], &[]),
        keys_label: "P",
        pad: Some(PadInput::Button(9)),
        pad_label: "start",
    },
    Binding {
        action: Action::Do(Command::LevelTrim),
        what: "trim for level flight",
        keys: keys(&["Equal"], &[]),
        keys_label: "=",
        pad: Some(PadInput::Button(10)),
        pad_label: "L3",
    },
    Binding {
        action: Action::Do(Command::StartOnRunway),
        what: "start afresh on runway",
        keys: keys(&[], &[]),
        keys_label: "pause menu",
        pad: Some(PadInput::Button(8)),
        pad_label: "View (Select)",
    },
    Binding {
        action: Action::Do(Command::StartInAir),
        what: "start on final",
        keys: keys(&[], &[]),
        keys_label: "pause menu",
        pad: None,
        pad_label: "pause menu",
    },
    Binding {
        action: Action::Do(Command::ToggleGear),
        what: "gear up, down",
        keys: keys(&["KeyU"], &[]),
        keys_label: "U",
        pad: None,
        pad_label: "Aircraft Actions",
    },
    Binding {
        action: Action::Do(Command::ToggleAirbrake),
        what: "airbrake out, in",
        keys: keys(&["KeyV"], &[]),
        keys_label: "V",
        pad: None,
        pad_label: "Aircraft Actions",
    },
    Binding {
        action: Action::Do(Command::ToggleFuel),
        what: "fuel off, on",
        keys: keys(&["KeyK"], &[]),
        keys_label: "K",
        pad: None,
        pad_label: "X / Aircraft Actions",
    },
    Binding {
        action: Action::Do(Command::ToggleExteriorLights),
        what: "position and anticollision lights off, on",
        keys: keys(&["KeyN"], &[]),
        keys_label: "N",
        pad: None,
        pad_label: "X / Aircraft Actions",
    },
    Binding {
        action: Action::Do(Command::ToggleLandingLights),
        what: "landing and taxi lights off, on",
        keys: keys(&["KeyH"], &[]),
        keys_label: "H",
        pad: None,
        pad_label: "X / Aircraft Actions",
    },
    Binding {
        action: Action::Do(Command::Menu(Menu::Loading)),
        what: "weight and balance",
        keys: keys(&["KeyB"], &[]),
        keys_label: "B",
        pad: None,
        pad_label: "Start / Weight & balance",
    },
    Binding {
        action: Action::Do(Command::Menu(Menu::Weather)),
        what: "weather and time of day",
        keys: keys(&["KeyO"], &[]),
        keys_label: "O",
        pad: None,
        pad_label: "Start / Weather or Time",
    },
    Binding {
        action: Action::Do(Command::Menu(Menu::Aircraft)),
        what: "choose the aircraft",
        keys: keys(&["KeyL"], &[]),
        keys_label: "L",
        pad: None,
        pad_label: "Start / Aircraft",
    },
    Binding {
        action: Action::Do(Command::Menu(Menu::Airport)),
        what: "choose the airport",
        keys: keys(&["KeyI"], &[]),
        keys_label: "I",
        pad: None,
        pad_label: "Start / Airport",
    },
    Binding {
        action: Action::Do(Command::ToggleHelp),
        what: "show, hide these keys",
        keys: keys(&["?"], &[]),
        keys_label: "?",
        pad: None,
        pad_label: "pause menu",
    },
    Binding {
        action: Action::Do(Command::ToggleSound),
        what: "sound off, on",
        keys: keys(&["KeyJ"], &[]),
        keys_label: "J",
        pad: None,
        pad_label: "Start / Sound",
    },
    Binding {
        action: Action::Do(Command::SetUpPad),
        what: "set up a gamepad",
        keys: keys(&["KeyM"], &[]),
        keys_label: "M",
        pad: None,
        pad_label: "Start / Controls / Gamepad",
    },
    Binding {
        action: Action::Do(Command::ToggleFullscreen),
        what: "full screen on, off",
        keys: keys(&["KeyY"], &[]),
        keys_label: "Y",
        pad: None,
        pad_label: "Start / Full screen",
    },
];

/// The help panel's rows, a cell at a time: keys, what they do, and
/// between the two the gamepad's control when a pad is connected.
pub fn help(with_pad: bool) -> Vec<Vec<&'static str>> {
    let bindings = BINDINGS.iter().map(|b| (b.keys_label, b.pad_label, b.what));
    let mouse = MOUSE.iter().map(|&(mouse, what)| (mouse, "", what));
    bindings
        .chain(mouse)
        .map(|(keys, pad, what)| [Some(keys), with_pad.then_some(pad), Some(what)].into_iter().flatten().collect())
        .collect()
}

/// The mouse's bindings, for the help (`mouse.rs`): it has no gamepad
/// column.
pub const MOUSE: &[(&str, &str)] = &[
    ("click the picture", "fly by mouse"),
    ("mouse", "pitch, roll"),
    ("click", "centre the stick"),
    ("wheel", "trim (toward you: nose up)"),
    ("Shift / right button + mouse", "look"),
    ("Shift + wheel", "throttle"),
    ("Esc", "let go of the mouse"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_has_a_gamepad_column_only_with_a_pad() {
        let without = help(false);
        let with = help(true);
        assert!(BINDINGS.iter().all(|b| !b.pad_label.is_empty()), "every action needs a Deck button or menu route");
        assert_eq!(without.len(), BINDINGS.len() + MOUSE.len());
        assert!(without.iter().all(|row| row.len() == 2));
        assert!(with.iter().all(|row| row.len() == 3));
        assert!(with.contains(&vec!["R F", "R1 L1 (tap/hold; double tap full/idle)", "throttle up, down"]));
        assert!(without.contains(&vec!["Space", "brakes"]));
    }

    #[test]
    fn nothing_is_bound_twice() {
        let keys: Vec<&str> = BINDINGS
            .iter()
            .flat_map(|b| b.keys.positive.iter().chain(b.keys.negative).copied())
            .collect();
        let pad: Vec<String> = BINDINGS
            .iter()
            .flat_map(|b| match b.pad {
                Some(PadInput::Axis(axis)) => vec![format!("axis {axis}")],
                Some(PadInput::Buttons { positive, negative }) => {
                    vec![format!("button {positive}"), format!("button {negative}")]
                }
                Some(PadInput::Button(button)) => vec![format!("button {button}")],
                None => vec![],
            })
            .collect();
        for (i, key) in keys.iter().enumerate() {
            assert!(!keys[i + 1..].contains(key), "{key} is bound twice");
        }
        for (i, control) in pad.iter().enumerate() {
            assert!(!pad[i + 1..].contains(control), "{control} is bound twice");
        }
    }
}
