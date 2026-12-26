//! What a control can do: one list, for every kind of device. The files
//! in `input/devices/` give each control its functions by the names here,
//! in kebab case (`nose-up`), and `device` reads them.
//!
//! A control can have several functions. Which of them counts depends on
//! what the pilot is at (`Duty`), so that a control never does two things
//! at once: `active`.

use serde::{Deserialize, Serialize};

/// One-shot actions, triggered when a key or button goes down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    LevelTrim,
    StartOnRunway,
    StartInAir,
    /// Air Combat: makes the next target the current one, and starts a
    /// new round (`combat`).
    NextTarget,
    NewRound,
    /// Air Combat: locks the cockpit's view on the target, from any
    /// camera, or lets it go.
    ToggleLockedView,
    ToggleCamera,
    RecenterLook,
    /// Opens or closes the Aircraft Actions list: a short press of its
    /// button (`press`), on release.
    ToggleActions,
    /// Engages or disconnects the autopilot, the wing leveller
    /// (`session::autopilot`): a long press of the Actions button
    /// (`press`), or a control of its own.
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
    /// The same two put where a lever is that has a place for each.
    SetGear { up: bool },
    SetAirbrake { out: bool },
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

/// What the pilot is at, which decides what a control does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Duty {
    #[default]
    Flight,
    /// In the air in Air Combat. On the ground the controls are a
    /// flight's: the trigger is the brakes.
    Combat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Function {
    // An axis's. Positive is back, right, right pedal, the view to the
    // right and down, and more power.
    Pitch,
    Roll,
    Yaw,
    LookX,
    LookY,
    Throttle,

    // Held.
    NoseUp,
    NoseDown,
    RollLeft,
    RollRight,
    YawLeft,
    YawRight,
    LookLeft,
    LookRight,
    LookUp,
    LookDown,
    ThrottleUp,
    ThrottleDown,
    /// Nose up and nose down.
    TrimUp,
    TrimDown,
    RollTrimLeft,
    RollTrimRight,
    YawTrimLeft,
    YawTrimRight,
    Brake,
    /// While it is held, the mouse turns the view.
    Look,

    // Pressed: `command`.
    LevelTrim,
    StartOnRunway,
    StartInAir,
    Camera,
    LookAhead,
    /// The Aircraft Actions list; held, the autopilot.
    Actions,
    Autopilot,
    Pause,
    Help,
    SetUpGamepad,
    FlapsUp,
    FlapsDown,
    Fuel,
    Gear,
    GearUp,
    GearDown,
    Airbrake,
    AirbrakeOut,
    AirbrakeIn,
    Sound,
    ExteriorLights,
    LandingLights,
    WeightAndBalance,
    Weather,
    Aircraft,
    Airport,
    FullScreen,
    /// Puts the mouse's stick in the middle.
    CentreStick,

    // In Air Combat.
    Fire,
    NextTarget,
    NewRound,
    LockedView,

    // In the menus and the Aircraft Actions list.
    Select,
    /// Select, in the list only.
    Apply,
    Back,
    Up,
    Down,
    Left,
    Right,
}

/// The functions of the menus and the list.
pub const MENU: [Function; 7] = [Function::Select, Function::Apply, Function::Back, Function::Up, Function::Down, Function::Left, Function::Right];

impl Function {
    /// An axis's: a control that has a position.
    pub fn is_axis(self) -> bool {
        matches!(self, Function::Pitch | Function::Roll | Function::Yaw | Function::LookX | Function::LookY | Function::Throttle)
    }

    pub fn is_combat(self) -> bool {
        matches!(self, Function::Fire | Function::NextTarget | Function::NewRound | Function::LockedView)
    }

    /// The command it gives when its control goes down, if it gives one.
    pub fn command(self) -> Option<Command> {
        Some(match self {
            Function::LevelTrim => Command::LevelTrim,
            Function::StartOnRunway => Command::StartOnRunway,
            Function::StartInAir => Command::StartInAir,
            Function::Camera => Command::ToggleCamera,
            Function::LookAhead => Command::RecenterLook,
            Function::Actions => Command::ToggleActions,
            Function::Autopilot => Command::ToggleAutopilot,
            Function::Pause => Command::TogglePause,
            Function::Help => Command::ToggleHelp,
            Function::SetUpGamepad => Command::SetUpPad,
            Function::FlapsUp => Command::FlapsUp,
            Function::FlapsDown => Command::FlapsDown,
            Function::Fuel => Command::ToggleFuel,
            Function::Gear => Command::ToggleGear,
            Function::GearUp => Command::SetGear { up: true },
            Function::GearDown => Command::SetGear { up: false },
            Function::Airbrake => Command::ToggleAirbrake,
            Function::AirbrakeOut => Command::SetAirbrake { out: true },
            Function::AirbrakeIn => Command::SetAirbrake { out: false },
            Function::Sound => Command::ToggleSound,
            Function::ExteriorLights => Command::ToggleExteriorLights,
            Function::LandingLights => Command::ToggleLandingLights,
            Function::WeightAndBalance => Command::Menu(Menu::Loading),
            Function::Weather => Command::Menu(Menu::Weather),
            Function::Aircraft => Command::Menu(Menu::Aircraft),
            Function::Airport => Command::Menu(Menu::Airport),
            Function::FullScreen => Command::ToggleFullscreen,
            Function::NextTarget => Command::NextTarget,
            Function::NewRound => Command::NewRound,
            Function::LockedView => Command::ToggleLockedView,
            _ => return None,
        })
    }
}

/// Those of a control's functions that count at a duty. In combat a
/// control that has a function there has no other. The menus' count
/// always: a menu asks for them, and holds the flight's back.
pub fn active(does: &[Function], duty: Duty) -> impl Iterator<Item = Function> + '_ {
    let fights = duty == Duty::Combat && does.iter().any(|f| f.is_combat());
    does.iter().copied().filter(move |f| MENU.contains(f) || f.is_combat() == fights)
}

/// Two functions that move one thing either way, and the axis of a pad
/// that does the same (`gamepad::Pad::axes`).
#[derive(Clone, Copy, Debug)]
pub struct Pair {
    pub more: Function,
    pub less: Function,
    pub axis: Option<usize>,
}

const fn pair(less: Function, more: Function, axis: Option<usize>) -> Pair {
    Pair { more, less, axis }
}

pub const ROLL: Pair = pair(Function::RollLeft, Function::RollRight, Some(0));
pub const PITCH: Pair = pair(Function::NoseDown, Function::NoseUp, Some(1));
pub const LOOK_X: Pair = pair(Function::LookLeft, Function::LookRight, Some(2));
pub const LOOK_Y: Pair = pair(Function::LookUp, Function::LookDown, Some(3));
pub const YAW: Pair = pair(Function::YawLeft, Function::YawRight, Some(4));
pub const THROTTLE: Pair = pair(Function::ThrottleDown, Function::ThrottleUp, None);
pub const TRIM: Pair = pair(Function::TrimDown, Function::TrimUp, None);
pub const ROLL_TRIM: Pair = pair(Function::RollTrimLeft, Function::RollTrimRight, None);
pub const YAW_TRIM: Pair = pair(Function::YawTrimLeft, Function::YawTrimRight, None);
