//! Touch: two thumbs on a phone or tablet held in landscape, turned into
//! a gamepad. Pure functions over plain data; the page
//! (`app/src/touch.rs`) feeds it pointer events and reads back a `Pad`
//! in the standard layout once a frame, which goes in with the real
//! pads (`gamepad::poll`): so the flight, the Aircraft Actions list and
//! every menu are worked by touch through the same code as by a pad.
//!
//! One input for each function, and what a thumb does goes by where it
//! is, never by which thumb came first. The left side is the stick
//! alone: a thumb down anywhere in its zone (`STICK_ZONE`) is the stick,
//! centred where it landed. Everything else is on the right, around the
//! right thumb: the pedals (YAW, a slider along the bottom, 12 mm to
//! full rudder either way from where the thumb lands, sprung to centre),
//! a throttle strip on its outer edge (dragged, from where the
//! throttle is, and left there), a brake under the thumb (a thumb that
//! starts on it may slide sideways to steer), the d-pad and the pad's
//! face buttons. A thumb keeps the control it started on wherever it
//! slides. A drag on the sky, away from both sides, pans the view as the
//! right stick does.
//!
//! Sizes are physical: millimetres from each lower corner of the safe
//! area, at `px_per_mm` CSS pixels a millimetre of the screen, not shares
//! of it, so that a thumb travels as far on a tablet as on a phone.
//! `reach` checks that every control is inside both thumbs' arcs.

use crate::Pad;

pub mod view;

/// What a touch control is. The face buttons and the d-pad are the
/// standard layout's buttons (`bindings.rs`), named for what they do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    /// The bottom face button: the brakes while flying, OK in a menu.
    Brake,
    /// The right face button: back, in a menu. Shown only there.
    Back,
    /// The left face button: Aircraft Actions.
    Actions,
    /// The top face button: the camera.
    View,
    /// The right stick pressed: recentre the view.
    Recenter,
    /// Start: the pause menu.
    Pause,
    /// d-pad: trim nose down, up; flaps up, down; in a menu, focus and
    /// adjust.
    Up,
    Down,
    Left,
    Right,
    /// The throttle strip.
    Throttle,
    /// Trim for level flight at this power: L3 (`Command::LevelTrim`).
    Level,
    /// The rudder and nose wheel: a horizontal slider along the bottom
    /// of the right side, sprung to centre (the pedals).
    Yaw,
    /// Full screen on and off: the page's own, not a pad button
    /// (`Command::ToggleFullscreen`).
    Fullscreen,
    /// The gear lever, up or down (`Command::ToggleGear`), where the
    /// aircraft's gear retracts: no pad button.
    Gear,
}

/// Every touch control.
pub const CONTROLS: [Control; 15] = [
    Control::Brake, Control::Back, Control::Actions, Control::View, Control::Recenter, Control::Pause, Control::Up, Control::Down,
    Control::Left, Control::Right, Control::Throttle, Control::Level, Control::Yaw, Control::Fullscreen, Control::Gear,
];

/// The words on the stick's zone, the left side's pad.
pub const STICK_LABEL: &str = "PITCH · ROLL";

impl Control {
    /// The standard-layout button the control presses, if it is one.
    pub fn button(self) -> Option<usize> {
        Some(match self {
            Control::Brake => 0,
            Control::Back => 1,
            Control::Actions => 2,
            Control::View => 3,
            Control::Pause => 9,
            Control::Recenter => 11,
            Control::Level => 10,
            Control::Up => 12,
            Control::Down => 13,
            Control::Left => 14,
            Control::Right => 15,
            Control::Throttle | Control::Yaw | Control::Fullscreen | Control::Gear => return None,
        })
    }

    /// The control's name on the page (`data-control`).
    pub fn name(self) -> &'static str {
        match self {
            Control::Brake => "brake",
            Control::Back => "back",
            Control::Actions => "actions",
            Control::View => "view",
            Control::Recenter => "recenter",
            Control::Pause => "pause",
            Control::Up => "up",
            Control::Down => "down",
            Control::Left => "left",
            Control::Right => "right",
            Control::Throttle => "throttle",
            Control::Yaw => "yaw",
            Control::Level => "level",
            Control::Fullscreen => "fullscreen",
            Control::Gear => "gear",
        }
    }

    /// Its label: what it does in a mode. Flying, the d-pad trims and
    /// sets the flaps; working a list or a menu, it moves and adjusts.
    pub fn label(self, mode: Mode) -> &'static str {
        let flying = mode == Mode::Flight;
        match self {
            Control::Brake if flying => "BRAKE",
            Control::Brake => "OK",
            Control::Back => "BACK",
            // What closes the list or the menu open says so.
            Control::Actions if mode == Mode::Actions => "CLOSE",
            Control::Pause if mode == Mode::Menu => "RESUME",
            // The rest of the aircraft: lights, fuel, the other trims.
            Control::Actions => "MORE",
            Control::View => "VIEW",
            Control::Recenter => "LOOK\nAHEAD",
            Control::Pause => "PAUSE",
            // The pitch trim's pair, the upper key nose down as the stick
            // pushed up is: the words carry it, the order agrees.
            Control::Up if flying => "TRIM\nDN",
            Control::Down if flying => "TRIM\nUP",
            Control::Level => "TRIM\nLEVEL",
            Control::Left if flying => "FLAPS\nUP",
            Control::Right if flying => "FLAPS\nDN",
            Control::Up => "▲",
            Control::Down => "▼",
            // The page's font has ▲ and ▼, not ◀ and ▶.
            Control::Left => "<",
            Control::Right => ">",
            Control::Throttle => "POWER",
            Control::Yaw => "< YAW >",
            Control::Fullscreen => "FULL\nSCREEN",
            Control::Gear => "GEAR",
        }
    }
}

/// Whether a control is the way out of the list or menu open: drawn at
/// full strength while it is, never faint (`lit`'s are besides).
pub fn closes(control: Control, mode: Mode) -> bool {
    matches!((control, mode), (Control::Actions, Mode::Actions) | (Control::Pause, Mode::Menu) | (Control::Back, Mode::Menu))
}

/// Which thumb.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// A rectangle in CSS pixels of the viewport, y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Rect {
    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
    pub fn overlaps(&self, other: &Rect) -> bool {
        self.left < other.right && other.left < self.right && self.top < other.bottom && other.top < self.bottom
    }
    pub fn width(&self) -> f64 {
        self.right - self.left
    }
    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }
}

/// The safe area's insets, CSS pixels (`env(safe-area-inset-*)`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

/// A button's side, millimetres. 7.6 mm is Material Design's least
/// touch target, 48 dp at 160 dp an inch ("Accessibility basics: touch
/// targets", m3.material.io); Apple's is 44 pt, 6.9 mm on a phone at
/// 163 pt an inch (Human Interface Guidelines, "Buttons").
pub const BUTTON: f64 = 7.6;
/// From one button's edge to the next's, millimetres.
pub const PITCH: f64 = 8.4;

/// What the controls are for: flying, flying with the Aircraft Actions
/// list open (its d-pad and OK besides), or working a menu, when the
/// flight is held and only what works the menu is shown. A mode is never
/// hidden: the list or the menu it is for is on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Flight,
    Actions,
    Menu,
}

/// Where each control is, millimetres from the lower outer corner of the
/// safe area: inward from the side's edge, up from the bottom. The left
/// side's; the right side's is its mirror image but for the d-pad's left
/// and right, which keep their order on the screen. A grid of `PITCH`,
/// columns from the edge, rows from the bottom, laid out so that every
/// control is inside the thumbs' arcs on the devices of the reach test
/// (`reach`, and the test of it below), with the whole side 50 mm high,
/// the height left of a 4.7-inch iPhone in landscape under Safari's bar.
///
/// Flying, a side is the throttle strip on its outer edge, the brakes
/// under the thumb, the pad above them, VIEW and CTR above the pad, ACT,
/// MENU and FULL above those: three columns, 24 mm, and nothing over the
/// middle of the screen. Trim and flaps are in Aircraft Actions (ACT); a
/// tablet, with room beside the pad, has them as a d-pad there too, and
/// works the list with them; a phone with the list open has the d-pad
/// above the pad (`LIST`). A menu has the d-pad,
/// OK and BACK where the pad was, and MENU where it always is.
const fn cell(column: f64, row: f64, columns: f64) -> [f64; 4] {
    [column * PITCH, row * PITCH, column * PITCH + (columns - 1.0) * PITCH + BUTTON, row * PITCH + BUTTON]
}
/// Clear of the thumb's base, below it: `reach::NEAREST`.
const THROTTLE: [f64; 4] = [0.0, 27.6, BUTTON, 5.0 * PITCH + BUTTON];
/// The pedals: the bottom row of the right side, three columns, where
/// the right thumb rests.
const YAW: [f64; 4] = [PITCH, 0.0, 3.0 * PITCH + BUTTON, BUTTON];
/// The pitch trim on every device, beside the brakes, the thumb's
/// nearest keys: TRIM UP under TRIM DN, TRIM LEVEL beside them. With a
/// list open the pair is its ▲ ▼.
const TRIMS: [(Control, [f64; 4]); 3] = [
    (Control::Level, cell(1.0, 2.0, 1.0)),
    (Control::Down, cell(2.0, 1.0, 1.0)),
    (Control::Up, cell(2.0, 2.0, 1.0)),
];
const FLIGHT: &[(Control, [f64; 4])] = &[
    (Control::Throttle, THROTTLE),
    (Control::Yaw, YAW),
    (Control::Brake, cell(1.0, 1.0, 1.0)),
    TRIMS[0],
    TRIMS[1],
    TRIMS[2],
    (Control::View, cell(1.0, 3.0, 1.0)),
    (Control::Recenter, cell(2.0, 3.0, 1.0)),
    (Control::Gear, cell(3.0, 3.0, 1.0)),
    (Control::Actions, cell(1.0, 4.0, 1.0)),
    (Control::Pause, cell(1.0, 5.0, 1.0)),
    (Control::Fullscreen, cell(2.0, 5.0, 1.0)),
];
/// The d-pad beside the pad: flaps up and down below, trim above.
/// The flaps on every device: FLAPS DN (d-pad right) under FLAPS UP
/// (left), as the lever moves, beside the trims. Named the other way
/// round here: the right side swaps the d-pad's left and right
/// (`Layout::new`). With a list open a phone's d-pad works it, and these
/// are not shown; a tablet's are its ◄ ►.
const SHORTCUTS: &[(Control, [f64; 4])] = &[
    (Control::Left, cell(3.0, 1.0, 1.0)),
    (Control::Right, cell(3.0, 2.0, 1.0)),
];
/// A phone with the Aircraft Actions list open: the d-pad over the pad,
/// where VIEW and CTR were, beside ACT and MENU, so that the list has the
/// middle of the screen.
const LIST: &[(Control, [f64; 4])] = &[
    (Control::Throttle, THROTTLE),
    (Control::Yaw, YAW),
    (Control::Brake, cell(1.0, 1.0, 1.0)),
    TRIMS[0],
    TRIMS[1],
    TRIMS[2],
    (Control::Left, cell(1.0, 3.0, 1.0)),
    (Control::Right, cell(2.0, 3.0, 1.0)),
    (Control::Actions, cell(1.0, 4.0, 1.0)),
    (Control::Pause, cell(1.0, 5.0, 1.0)),
];
const MENU: &[(Control, [f64; 4])] = &[
    (Control::Brake, cell(1.0, 0.0, 2.0)),
    (Control::Left, cell(1.0, 1.0, 1.0)),
    (Control::Right, cell(2.0, 1.0, 1.0)),
    (Control::Down, cell(1.0, 2.0, 1.0)),
    (Control::Back, cell(2.0, 2.0, 1.0)),
    (Control::Up, cell(1.0, 3.0, 1.0)),
    (Control::Pause, cell(1.0, 5.0, 1.0)),
];
/// Where the safe area is less than `SHORT` high, as Safari's toolbar
/// leaves an iPhone in landscape (280 CSS pixels, 46 mm), every control is
/// in five rows: FULL beside the pad, MENU beside ACT, the throttle strip
/// shorter (it is dragged, not reached along), and with the list open its
/// ▲ ▼ beside the pad.
pub const SHORT: f64 = 6.0 * PITCH + 1.6;
const THROTTLE_SHORT: [f64; 4] = [0.0, 27.6, BUTTON, 4.0 * PITCH + BUTTON];
const FLIGHT_SHORT: &[(Control, [f64; 4])] = &[
    (Control::Throttle, THROTTLE_SHORT),
    (Control::Yaw, YAW),
    (Control::Brake, cell(1.0, 1.0, 1.0)),
    TRIMS[0],
    TRIMS[1],
    TRIMS[2],
    (Control::Fullscreen, cell(3.0, 4.0, 1.0)),
    (Control::View, cell(1.0, 3.0, 1.0)),
    (Control::Recenter, cell(2.0, 3.0, 1.0)),
    (Control::Gear, cell(3.0, 3.0, 1.0)),
    (Control::Actions, cell(1.0, 4.0, 1.0)),
    (Control::Pause, cell(2.0, 4.0, 1.0)),
];
const LIST_SHORT: &[(Control, [f64; 4])] = &[
    (Control::Throttle, THROTTLE_SHORT),
    (Control::Yaw, YAW),
    (Control::Brake, cell(1.0, 1.0, 1.0)),
    TRIMS[0],
    TRIMS[1],
    TRIMS[2],
    (Control::Left, cell(1.0, 3.0, 1.0)),
    (Control::Right, cell(2.0, 3.0, 1.0)),
    (Control::Actions, cell(1.0, 4.0, 1.0)),
    (Control::Pause, cell(2.0, 4.0, 1.0)),
];
const MENU_SHORT: &[(Control, [f64; 4])] = &[
    (Control::Brake, cell(1.0, 0.0, 2.0)),
    (Control::Left, cell(1.0, 1.0, 1.0)),
    (Control::Right, cell(2.0, 1.0, 1.0)),
    (Control::Down, cell(1.0, 2.0, 1.0)),
    (Control::Back, cell(2.0, 2.0, 1.0)),
    (Control::Up, cell(1.0, 3.0, 1.0)),
    (Control::Pause, cell(1.0, 4.0, 1.0)),
];

/// The pad, drawn as a faint ring: where the thumb rests. Any touch on a
/// side that is on none of its buttons is on the pad.
pub const PAD: [f64; 4] = [PITCH, PITCH, 2.0 * PITCH + BUTTON, 2.0 * PITCH + BUTTON];
/// The stick, the left side's one control: a ring the stick's travel
/// across (`STICK_TRAVEL` each way), centred 20 mm in and 20 mm up from
/// the safe area's lower left corner, where the thumb rests; any thumb
/// down in `STICK_ZONE` takes it, centred where it landed. Above and
/// beyond the zone the sky is the left thumb's to look about with.
pub const STICK: [f64; 4] = [20.0 - STICK_TRAVEL, 20.0 - STICK_TRAVEL, 20.0 + STICK_TRAVEL, 20.0 + STICK_TRAVEL];
pub const STICK_ZONE: [f64; 4] = [0.0, 0.0, 20.0 + STICK_TRAVEL, 40.0];

/// The controls of a mode, on a tablet or not, in a short safe area or
/// not. With the list open there is no CTR: its button, R3, applies the
/// list's row then, as a pad's right stick's click does
/// (`session::actions::input`).
/// A phone upright: two columns of keys, so that the stick has room
/// beside them. YAW two cells long; the flaps in the second column over
/// the trims, FLAPS DN under FLAPS UP (named the other way round, as
/// `SHORTCUTS`), and LOOK AHEAD at the top in CTR's place. GEAR and FULL
/// SCREEN are in Aircraft Actions and the pause menu.
const YAW_UPRIGHT: [f64; 4] = [PITCH, 0.0, 2.0 * PITCH + BUTTON, BUTTON];
const UPRIGHT: &[(Control, [f64; 4])] = &[
    (Control::Throttle, THROTTLE),
    (Control::Yaw, YAW_UPRIGHT),
    (Control::Brake, cell(1.0, 1.0, 1.0)),
    TRIMS[0],
    TRIMS[1],
    TRIMS[2],
    (Control::Left, cell(2.0, 3.0, 1.0)),
    (Control::Right, cell(2.0, 4.0, 1.0)),
    (Control::Recenter, cell(2.0, 5.0, 1.0)),
    (Control::View, cell(1.0, 3.0, 1.0)),
    (Control::Actions, cell(1.0, 4.0, 1.0)),
    (Control::Pause, cell(1.0, 5.0, 1.0)),
];

pub fn design(mode: Mode, tablet: bool, short: bool, upright: bool) -> Vec<(Control, [f64; 4])> {
    match mode {
        Mode::Menu if short => MENU_SHORT.to_vec(),
        Mode::Actions if short && !tablet => LIST_SHORT.to_vec(),
        Mode::Flight if short && !tablet => FLIGHT_SHORT.iter().chain(SHORTCUTS).copied().collect(),
        Mode::Flight if upright && !tablet => UPRIGHT.to_vec(),
        // Upright with the list open: its d-pad over the pad, YAW two
        // cells long.
        Mode::Actions if upright && !tablet => LIST.iter().map(|&(c, r)| (c, if c == Control::Yaw { YAW_UPRIGHT } else { r })).collect(),
        Mode::Flight => FLIGHT.iter().chain(SHORTCUTS).copied().collect(),
        Mode::Menu => MENU.to_vec(),
        Mode::Actions if tablet => FLIGHT.iter().chain(SHORTCUTS).copied().filter(|&(c, _)| c != Control::Recenter).collect(),
        Mode::Actions => LIST.to_vec(),
    }
}

/// Whether a screen is a tablet's: its short side 768 CSS pixels or
/// more (`px_per_mm`). The screen's, not the viewport's: an iPad in
/// Safari, its bars shown, is a tablet still.
pub fn is_tablet(screen: Screen) -> bool {
    screen.width.min(screen.height) >= 768.0
}

/// How far the controls keep from what is between them, millimetres.
pub const GAP: f64 = 3.0;

/// How far a thumb moves the stick to its stop, and the
/// pedals, millimetres from where it landed. The pad's own deadzone
/// (`gamepad::STICK_DEADZONE`, `TRIGGER_DEADZONE`) is 0.12 of these:
/// 1.4 mm for the stick.
pub const STICK_TRAVEL: f64 = 12.0;
pub const PEDAL_TRAVEL: f64 = 12.0;
/// How far the view turns for a millimetre of a drag on the sky: 1.5
/// degrees, so that a thumb's comfortable 60 mm turns it 90 degrees.
pub const LOOK_PER_MM: f64 = 1.5;
/// How far a thumb drags the throttle from idle to full, millimetres.
pub const THROTTLE_TRAVEL: f64 = 30.0;

/// The whole screen, as the page has it: `screen.width` and
/// `screen.height` in CSS pixels, and `devicePixelRatio`, the device's
/// pixels a CSS pixel (0 where unknown).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Screen {
    pub width: f64,
    pub height: f64,
    pub ratio: f64,
}

/// Screens whose size is known, by their short and long sides in CSS
/// pixels and their pixel ratio: CSS pixels an inch. Each is the
/// model's pixels an inch over its pixels a CSS pixel, from its "Tech
/// Specs", "Display" (apple.com, support.apple.com). The Plus models of
/// the 6 to the 8 draw 3 pixels a CSS pixel and scale the picture to
/// their 1080 by 1920 panel: 401 ppi times 414 / 1080. Two models with
/// one size and ratio and a different density: the lower kept, the
/// other noted.
const SCREENS: &[(f64, f64, f64, f64)] = &[
    // iPhone 5s, SE (1st generation): 326 ppi at 2.
    (320.0, 568.0, 2.0, 163.0),
    // iPhone 6 to 8, SE (2nd and 3rd generation): 326 ppi at 2.
    (375.0, 667.0, 2.0, 163.0),
    // iPhone 6 Plus to 8 Plus: 401 ppi on a 1080-pixel short side.
    (414.0, 736.0, 3.0, 401.0 * 414.0 / 1080.0),
    // iPhone X, XS, 11 Pro: 458 ppi at 3 (12 mini and 13 mini: 476).
    (375.0, 812.0, 3.0, 458.0 / 3.0),
    // iPhone XR, 11: 326 ppi at 2.
    (414.0, 896.0, 2.0, 163.0),
    // iPhone XS Max, 11 Pro Max: 458 ppi at 3.
    (414.0, 896.0, 3.0, 458.0 / 3.0),
    // iPhone 12, 12 Pro, 13, 13 Pro, 14: 460 ppi at 3.
    (390.0, 844.0, 3.0, 460.0 / 3.0),
    // iPhone 12 Pro Max, 13 Pro Max, 14 Plus: 458 ppi at 3.
    (428.0, 926.0, 3.0, 458.0 / 3.0),
    // iPhone 14 Pro, 15, 15 Pro, 16: 460 ppi at 3.
    (393.0, 852.0, 3.0, 460.0 / 3.0),
    // iPhone 14 Pro Max, 15 Plus, 15 Pro Max, 16 Plus: 460 ppi at 3.
    (430.0, 932.0, 3.0, 460.0 / 3.0),
    // iPhone 16 Pro: 460 ppi at 3.
    (402.0, 874.0, 3.0, 460.0 / 3.0),
    // iPhone 16 Pro Max: 460 ppi at 3.
    (440.0, 956.0, 3.0, 460.0 / 3.0),
    // iPad mini (6th generation and A17 Pro): 326 ppi at 2.
    (744.0, 1133.0, 2.0, 163.0),
];

/// CSS pixels a millimetre on a screen: from `SCREENS` where it is
/// known. Else a browser's CSS pixel on a phone or a tablet is Android's
/// dp, 1/160 inch ("Support different pixel densities",
/// developer.android.com), and on an iPad other than the mini 1/132
/// inch (264 ppi at 2, apple.com): told apart by the screen's short
/// side, 768 or more a tablet's (`is_tablet`).
pub fn px_per_mm(screen: Screen) -> f64 {
    let (short, long) = (screen.width.min(screen.height), screen.width.max(screen.height));
    let known = SCREENS.iter().find(|&&(s, l, r, _)| s == short && l == long && r == screen.ratio).map(|&(_, _, _, per_inch)| per_inch);
    let per_inch = known.unwrap_or(if is_tablet(screen) { 132.0 } else { 160.0 });
    per_inch / 25.4
}

/// Where everything is on a viewport, in a mode.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub width: f64,
    pub height: f64,
    /// CSS pixels a millimetre.
    pub mm: f64,
    pub mode: Mode,
    pub tablet: bool,
    /// The safe area less than `SHORT` high.
    pub short: bool,
    /// Taller than wide: the menus, the list and the instruments go
    /// above the sides, not between them.
    pub portrait: bool,
    pub insets: Insets,
    pub controls: Vec<(Side, Control, Rect)>,
    /// The pads, where there are: not in a menu.
    pub pads: Vec<(Side, Rect)>,
    /// Where a touch is a side's rather than the sky's: its controls and
    /// its pad, and between them.
    pub sides: Vec<(Side, Rect)>,
    /// The stick's travel from centre to stop, mm: `STICK_TRAVEL`, or the
    /// player's (`tuning::Tuning::stick`).
    pub stick_travel: f64,
}

impl Layout {
    /// On a screen whose size is not known: the viewport taken for it.
    pub fn new(width: f64, height: f64, insets: Insets, mode: Mode) -> Layout {
        Layout::on(Screen { width, height, ratio: 0.0 }, width, height, insets, mode)
    }

    /// On `screen`, whose size and kind (`px_per_mm`, `is_tablet`) the
    /// controls take, in a viewport `width` by `height`.
    pub fn on(screen: Screen, width: f64, height: f64, insets: Insets, mode: Mode) -> Layout {
        let mm = px_per_mm(screen);
        let tablet = is_tablet(screen);
        let place = |side: Side, [x0, y0, x1, y1]: [f64; 4]| {
            let (top, bottom) = (height - insets.bottom - y1 * mm, height - insets.bottom - y0 * mm);
            match side {
                Side::Left => Rect { left: insets.left + x0 * mm, right: insets.left + x1 * mm, top, bottom },
                Side::Right => Rect { left: width - insets.right - x1 * mm, right: width - insets.right - x0 * mm, top, bottom },
            }
        };
        let short = (height - insets.top - insets.bottom) / mm < SHORT;
        let portrait = height > width;
        let design = design(mode, tablet, short, portrait);
        // Every control on the right: the left is the stick alone.
        let side = Side::Right;
        let controls: Vec<(Side, Control, Rect)> = design
            .iter()
            .map(|&(control, at)| {
                let mirrored = match control {
                    Control::Left => Control::Right,
                    Control::Right => Control::Left,
                    _ => control,
                };
                (side, mirrored, place(side, at))
            })
            .collect();
        let pads: Vec<(Side, Rect)> = if mode == Mode::Menu { Vec::new() } else { vec![(Side::Left, place(Side::Left, STICK))] };
        // A side's zone: the columns of its pad and its buttons above it,
        // and, beside the pad, the rows of its d-pad where it has one.
        let beside = design.iter().filter(|(_, r)| r[0] >= 3.0 * PITCH).map(|(_, r)| r[2]).fold(0.0, f64::max);
        let top = design.iter().filter(|(_, r)| r[0] < 3.0 * PITCH).map(|(_, r)| r[3]).fold(0.0, f64::max);
        let mut zones = vec![[0.0, 0.0, 2.0 * PITCH + BUTTON, top]];
        if beside > 0.0 {
            zones.push([0.0, 0.0, beside, 2.0 * PITCH + BUTTON]);
        }
        let sides = if mode == Mode::Menu {
            Vec::new()
        } else {
            std::iter::once((Side::Left, place(Side::Left, STICK_ZONE))).chain(zones.iter().map(|&r| (Side::Right, place(Side::Right, r)))).collect()
        };
        Layout { width, height, mm, mode, tablet, short, portrait, insets, controls, pads, sides, stick_travel: STICK_TRAVEL }
    }

    /// The control under a point, of those shown.
    pub fn control_at(&self, at: (f64, f64), shown: &dyn Fn(Control) -> bool) -> Option<(Side, Control)> {
        self.controls
            .iter()
            .filter(|(_, control, _)| shown(*control))
            .find(|(_, _, rect)| rect.contains(at))
            .map(|&(side, control, _)| (side, control))
    }

    /// The side a point is on, if it is on one: on its pad, or among its
    /// buttons.
    pub fn side_at(&self, at: (f64, f64)) -> Option<Side> {
        self.sides.iter().find(|(_, rect)| rect.contains(at)).map(|&(side, _)| side)
    }

    pub fn rect(&self, side: Side, control: Control) -> Rect {
        self.controls.iter().find(|(s, c, _)| *s == side && *c == control).map(|&(_, _, r)| r).unwrap()
    }

    pub fn pad(&self, side: Side) -> Option<Rect> {
        self.pads.iter().find(|(s, _)| *s == side).map(|&(_, r)| r)
    }

    /// Where the menus, the Aircraft Actions list and the instruments
    /// go, clear of the controls by `GAP`, CSS pixels: in landscape the
    /// column between the sides, the whole height of the safe area; in
    /// portrait the band above them, the whole width.
    /// A band `height` CSS pixels tall at the top of the safe area,
    /// clear of each control and pad that reaches into it: in landscape
    /// the controls hang from the bottom, so the top is wider than the
    /// column between them (`panel`). Upright, the column itself.
    pub fn band(&self, height: f64) -> Rect {
        let panel = self.panel();
        if self.portrait {
            return panel;
        }
        let bottom = self.insets.top + height;
        let gap = GAP * self.mm;
        let (mut left, mut right) = (self.insets.left, self.width - self.insets.right);
        let all = self.controls.iter().map(|&(s, _, r)| (s, r)).chain(self.pads.iter().copied());
        for (side, r) in all.filter(|(_, r)| r.top < bottom) {
            match side {
                Side::Left => left = left.max(r.right),
                Side::Right => right = right.min(r.left),
            }
        }
        Rect { left: left + gap, right: right - gap, top: self.insets.top, bottom }
    }

    pub fn panel(&self) -> Rect {
        let all: Vec<(Side, Rect)> = self.controls.iter().map(|&(s, _, r)| (s, r)).chain(self.pads.iter().copied()).collect();
        let gap = GAP * self.mm;
        if self.portrait {
            let top = all.iter().map(|(_, r)| r.top).fold(self.height - self.insets.bottom, f64::min);
            Rect { left: self.insets.left + gap, right: self.width - self.insets.right - gap, top: self.insets.top, bottom: top - gap }
        } else {
            let (mut left, mut right) = (self.insets.left, self.width - self.insets.right);
            for (side, r) in all {
                match side {
                    Side::Left => left = left.max(r.right),
                    Side::Right => right = right.min(r.left),
                }
            }
            Rect { left: left + gap, right: right - gap, top: self.insets.top, bottom: self.height - self.insets.bottom }
        }
    }
}

/// What a thumb is doing: the control it went down on, kept until it
/// lifts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    /// The stick, centred where the thumb landed.
    Stick { from: (f64, f64) },
    /// The pedals, centred where the thumb landed.
    Pedals { from: (f64, f64) },
    /// The brakes; sliding sideways steers, as the pedals do.
    Brake { from: (f64, f64) },
    /// The throttle, where it was when the thumb landed.
    Throttle { from: f64, y: f64 },
    /// The view, turned by the drag: where the thumb was when a frame
    /// last turned it.
    Look { last: (f64, f64) },
    Button(Control),
    /// Nothing: a touch on the pad with stick and pedals both held, or
    /// one the page let through to a menu.
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finger {
    pub id: i32,
    pub role: Role,
    pub at: (f64, f64),
    /// Whether a frame has seen it: a tap shorter than a frame still
    /// presses its button for one.
    pub seen: bool,
}

/// Every thumb on the screen, and what the page needs to know besides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Touch {
    pub fingers: Vec<Finger>,
    /// Buttons tapped and let go before a frame saw them.
    pub taps: Vec<Control>,
    /// The throttle a strip sets, while a thumb is on one.
    pub throttle: Option<f64>,
}

/// What the page is showing when a thumb goes down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Context {
    /// In a menu the sky flies nothing, and a tap on it goes to the menu;
    /// with a list open the brakes' button is OK.
    pub mode: Mode,
    /// Where the throttle is.
    pub throttle: f64,
}

/// A thumb goes down: it takes the control under it.
pub fn down(touch: &Touch, layout: &Layout, id: i32, at: (f64, f64), context: Context, shown: &dyn Fn(Control) -> bool) -> Touch {
    let held = |wanted: fn(&Role) -> bool| touch.fingers.iter().any(|f| wanted(&f.role));
    let role = match layout.control_at(at, shown) {
        Some((_, Control::Throttle)) => Role::Throttle { from: context.throttle, y: at.1 },
        Some((_, Control::Brake)) if context.mode == Mode::Flight => Role::Brake { from: at },
        Some((_, Control::Yaw)) if !held(|r| matches!(r, Role::Pedals { .. })) => Role::Pedals { from: at },
        Some((_, Control::Yaw)) => Role::Nothing,
        Some((_, control)) => Role::Button(control),
        None if context.mode == Mode::Menu => Role::Nothing,
        // A thumb on the left is the stick, on YAW the pedals: what a
        // thumb does goes by where it is, never by which came first.
        None => match layout.side_at(at) {
            Some(Side::Left) if !held(|r| matches!(r, Role::Stick { .. })) => Role::Stick { from: at },
            Some(_) => Role::Nothing,
            None => Role::Look { last: at },
        },
    };
    let mut next = touch.clone();
    next.fingers.retain(|f| f.id != id);
    next.fingers.push(Finger { id, role, at, seen: false });
    next
}

/// A thumb moves. One that is not down (released by a cancel) does
/// nothing.
pub fn moved(touch: &Touch, layout: &Layout, id: i32, at: (f64, f64)) -> Touch {
    let mut next = touch.clone();
    if let Some(finger) = next.fingers.iter_mut().find(|f| f.id == id) {
        finger.at = at;
        if let Role::Throttle { from, y } = finger.role {
            next.throttle = Some((from + (y - at.1) / (THROTTLE_TRAVEL * layout.mm)).clamp(0.0, 1.0));
        }
    }
    next
}

/// A thumb lifts. Returns, besides, the control it let go of, if it was
/// a button: full screen is asked for as a touch ends (browsers allow it
/// then, not as one starts).
pub fn up(touch: &Touch, id: i32) -> (Touch, Option<Control>) {
    let mut next = touch.clone();
    let Some(i) = next.fingers.iter().position(|f| f.id == id) else { return (next, None) };
    let finger = next.fingers.remove(i);
    if matches!(finger.role, Role::Throttle { .. }) && !next.fingers.iter().any(|f| matches!(f.role, Role::Throttle { .. })) {
        next.throttle = None;
    }
    let control = match finger.role {
        Role::Button(control) => Some(control),
        Role::Brake { .. } => Some(Control::Brake),
        _ => None,
    };
    if let Some(control) = control.filter(|_| !finger.seen) {
        next.taps.push(control);
    }
    (next, control)
}

/// Every thumb let go: on a cancel, a turn of the screen, the page
/// hidden or out of focus, or a menu opening. Stick, pedals and brakes
/// centre and come off; the throttle and the trims stay where they are,
/// because they are not held.
pub fn release(_: &Touch) -> Touch {
    Touch::default()
}

/// Ids of the standard layout's buttons, as many as it has.
const BUTTONS: usize = 17;

/// The pad the thumbs make, this frame, in the standard layout, and the
/// touch with every thumb seen. `ground`: the aircraft is on its wheels.
///
/// With one thumb on the stick and none on the pedals, the stick's roll
/// also steers on the ground, as the pedals would: one thumb can taxi.
/// In the air it does not, and the rudder is left alone, so the
/// aircraft flies as it is, an assist to the input and nothing in the
/// flight model.
/// How far a drag on the sky turns the view: the scene follows the
/// thumb, a fixed angle a millimetre, and stays where it is let go.
/// Radians of yaw (right positive) and pitch (up positive) for a thumb
/// moved from `from` to `to`, CSS pixels at `mm` a millimetre: dragged
/// right, the scene moves right, the view turns left; dragged down, the
/// view turns up.
pub fn look(from: (f64, f64), to: (f64, f64), mm: f64) -> (f64, f64) {
    let per_px = LOOK_PER_MM.to_radians() / mm;
    (-(to.0 - from.0) * per_px, (to.1 - from.1) * per_px)
}

/// How far a control lights up around a thumb, millimetres from its edge.
pub const NEAR: f64 = 6.0;

/// The controls a thumb is on or near, drawn at full strength; the rest
/// are faint. A thumb turning the view lights nothing.
pub fn lit(touch: &Touch, layout: &Layout) -> Vec<(Side, Control)> {
    let reach = NEAR * layout.mm;
    let near = |r: &Rect, (x, y): (f64, f64)| {
        let dx = (r.left - x).max(x - r.right).max(0.0);
        let dy = (r.top - y).max(y - r.bottom).max(0.0);
        dx.hypot(dy) <= reach
    };
    layout
        .controls
        .iter()
        .filter(|(_, _, rect)| touch.fingers.iter().any(|f| !matches!(f.role, Role::Look { .. } | Role::Nothing) && near(rect, f.at)))
        .map(|&(side, control, _)| (side, control))
        .collect()
}

pub fn sample(touch: &Touch, layout: &Layout, ground: bool, index: u32, timestamp: f64) -> (Touch, Pad, (f64, f64)) {
    let mut axes = vec![0.0; 4];
    let mut buttons = vec![0.0; BUTTONS];
    let mm = layout.mm;
    let deflection = |(x0, y0): (f64, f64), (x1, y1): (f64, f64), travel: f64| {
        let (dx, dy) = ((x1 - x0) / (travel * mm), (y1 - y0) / (travel * mm));
        let length = dx.hypot(dy);
        if length > 1.0 { (dx / length, dy / length) } else { (dx, dy) }
    };
    let pedal = |buttons: &mut Vec<f64>, x: f64| {
        let x = x.clamp(-1.0, 1.0);
        buttons[6] = (-x).max(0.0);
        buttons[7] = x.max(0.0);
    };
    let mut pedals = false;
    let mut steer = None;
    let mut turned = (0.0, 0.0);
    for finger in &touch.fingers {
        match finger.role {
            Role::Stick { from } => {
                let (x, y) = deflection(from, finger.at, layout.stick_travel);
                axes[0] = x;
                axes[1] = y;
            }
            Role::Look { last } => {
                let (yaw, pitch) = look(last, finger.at, mm);
                turned.0 += yaw;
                turned.1 += pitch;
            }
            Role::Pedals { from } => {
                pedal(&mut buttons, (finger.at.0 - from.0) / (PEDAL_TRAVEL * mm));
                pedals = true;
            }
            Role::Brake { from } => {
                buttons[0] = 1.0;
                steer = Some((finger.at.0 - from.0) / (PEDAL_TRAVEL * mm));
            }
            Role::Button(control) => {
                if let Some(b) = control.button() {
                    buttons[b] = 1.0;
                }
            }
            Role::Throttle { .. } | Role::Nothing => {}
        }
    }
    for control in &touch.taps {
        if let Some(b) = control.button() {
            buttons[b] = 1.0;
        }
    }
    let stick_held = touch.fingers.iter().any(|f| matches!(f.role, Role::Stick { .. }));
    if !pedals {
        if let Some(x) = steer {
            pedal(&mut buttons, x);
        } else if ground && stick_held {
            pedal(&mut buttons, axes[0]);
        }
    }
    let next = Touch {
        fingers: touch
            .fingers
            .iter()
            .map(|f| Finger {
                seen: true,
                role: match f.role {
                    Role::Look { .. } => Role::Look { last: f.at },
                    role => role,
                },
                ..*f
            })
            .collect(),
        taps: Vec::new(),
        throttle: touch.throttle,
    };
    let pad = Pad { index, id: ID.into(), mapping: "standard".into(), timestamp, axes, buttons, tuning: Default::default() };
    (next, pad, turned)
}

/// The touch pad's id, as a gamepad's: it names it in the HUD.
pub const ID: &str = "touch";

/// Thumb reach: the property that no control asks the hand to move.
///
/// A thumb turns about its base, the carpometacarpal joint, which in a
/// two-handed landscape grip is beside the screen's lower outer corner,
/// off the screen: `PIVOT`, millimetres from that corner, outward and
/// up. Its tip reaches the glass no further than `FARTHEST` from there,
/// and no nearer than `NEAREST`, where it is folded into the palm.
///
/// `FARTHEST`: thumb length (to the tip from the base of the thumb) in
/// Coppola et al., "Tablet form factors and swipe gesture designs affect
/// thumb biomechanics and performance during two-handed use", Applied
/// Ergonomics 69 (2018), Table 1: 9.7 ± 1.0 cm for women. Its 5th
/// percentile, 9.7 - 1.645 × 1.0, is 8.1 cm; less 1 cm for a thumb that
/// presses with its pad, not its nail, and is not straight, 7 cm.
/// `NEAREST` and `PIVOT` are this design's assumptions, not measured:
/// they want trying on a real hand (README, Controls, "Touch").
pub mod reach {
    use super::*;

    pub const PIVOT: (f64, f64) = (-15.0, 10.0);
    /// The least room for a menu, CSS pixels wide and high: rows of some
    /// 25 characters, five of them, and the instruments in rows of four.
    pub const PANEL: (f64, f64) = (200.0, 150.0);
    pub const FARTHEST: f64 = 70.0;
    pub const NEAREST: f64 = 22.0;

    /// A device: its viewport in CSS pixels, how big a CSS pixel is, in
    /// millimetres, and its safe area.
    #[derive(Clone, Copy, Debug)]
    pub struct Device {
        pub name: &'static str,
        pub width: f64,
        pub height: f64,
        pub mm_per_px: f64,
        pub insets: Insets,
        /// The whole screen, as the page has it.
        pub screen: Screen,
    }

    /// Real devices in landscape. CSS pixels a millimetre from each
    /// one's pixels an inch over its device pixel ratio (apple.com
    /// "Tech Specs"; store.google.com; samsung.com), and the safe area
    /// iOS and Android report in landscape. Each also with the browser's
    /// bar over the top where it has one: the controls hang from the
    /// bottom, so the bar only takes height.
    pub fn devices() -> Vec<Device> {
        let mm = |per_inch: f64| 25.4 / per_inch;
        let bottom = |b: f64| Insets { bottom: b, ..Insets::default() };
        let sides = |s: f64, b: f64| Insets { left: s, right: s, bottom: b, top: 0.0 };
        vec![
            // 4.7-inch, 326 ppi at 2: a small phone.
            Device { name: "iPhone SE", width: 667.0, height: 375.0, mm_per_px: mm(163.0), insets: Insets::default(), screen: Screen { width: 375.0, height: 667.0, ratio: 2.0 } },
            Device { name: "iPhone SE in Safari", width: 667.0, height: 325.0, mm_per_px: mm(163.0), insets: Insets::default(), screen: Screen { width: 375.0, height: 667.0, ratio: 2.0 } },
            // 6.7-inch, 460 ppi at 3, a notch each side in landscape.
            Device { name: "iPhone 15 Pro Max", width: 932.0, height: 430.0, mm_per_px: mm(460.0 / 3.0), insets: sides(59.0, 21.0), screen: Screen { width: 430.0, height: 932.0, ratio: 3.0 } },
            Device { name: "iPhone 15 Pro Max in Safari", width: 932.0, height: 380.0, mm_per_px: mm(460.0 / 3.0), insets: sides(59.0, 21.0), screen: Screen { width: 430.0, height: 932.0, ratio: 3.0 } },
            // 6.2-inch, 428 ppi at 2.625, the camera's cutout one side.
            Device { name: "Pixel 8", width: 915.0, height: 412.0, mm_per_px: mm(428.0 / 2.625), insets: sides(24.0, 0.0), screen: Screen { width: 412.0, height: 915.0, ratio: 2.625 } },
            // 8.3-inch, 326 ppi at 2: an iPad by its points, a phone's.
            Device { name: "iPad mini", width: 1133.0, height: 744.0, mm_per_px: mm(163.0), insets: bottom(20.0), screen: Screen { width: 744.0, height: 1133.0, ratio: 2.0 } },
            // 11-inch and 13-inch, 264 ppi at 2.
            Device { name: "iPad Pro 11-inch in Safari", width: 1210.0, height: 760.0, mm_per_px: mm(132.0), insets: bottom(20.0), screen: Screen { width: 834.0, height: 1210.0, ratio: 2.0 } },
            Device { name: "iPad Pro 11-inch", width: 1210.0, height: 834.0, mm_per_px: mm(132.0), insets: bottom(20.0), screen: Screen { width: 834.0, height: 1210.0, ratio: 2.0 } },
            Device { name: "iPad Pro 13-inch", width: 1376.0, height: 1032.0, mm_per_px: mm(132.0), insets: bottom(20.0), screen: Screen { width: 1032.0, height: 1376.0, ratio: 2.0 } },
            // 11-inch, 274 ppi at 2.
            Device { name: "Galaxy Tab S9", width: 1280.0, height: 800.0, mm_per_px: mm(137.0), insets: Insets::default(), screen: Screen { width: 800.0, height: 1280.0, ratio: 2.0 } },
            // 6.1-inch, 460 ppi at 3, the notch a side in landscape: as
            // Safari leaves it, the toolbar showing (844 by 280, measured
            // on the user's iPhone, 2026-12-05), and from the home screen,
            // the whole screen with its home indicator.
            Device { name: "iPhone 14 in Safari", width: 844.0, height: 280.0, mm_per_px: mm(460.0 / 3.0), insets: sides(47.0, 0.0), screen: Screen { width: 390.0, height: 844.0, ratio: 3.0 } },
            Device { name: "iPhone 14 from the home screen", width: 844.0, height: 390.0, mm_per_px: mm(460.0 / 3.0), insets: sides(47.0, 21.0), screen: Screen { width: 390.0, height: 844.0, ratio: 3.0 } },
            // The same in portrait: under Safari's bars, and whole, the
            // status bar's 47 and the home indicator's 34 kept clear.
            Device { name: "iPhone 14 upright in Safari", width: 390.0, height: 699.0, mm_per_px: mm(460.0 / 3.0), insets: Insets { top: 47.0, ..Insets::default() }, screen: Screen { width: 390.0, height: 844.0, ratio: 3.0 } },
            Device { name: "iPhone 14 upright from the home screen", width: 390.0, height: 844.0, mm_per_px: mm(460.0 / 3.0), insets: Insets { top: 47.0, bottom: 34.0, ..Insets::default() }, screen: Screen { width: 390.0, height: 844.0, ratio: 3.0 } },
            Device { name: "iPhone SE upright from the home screen", width: 375.0, height: 667.0, mm_per_px: mm(163.0), insets: Insets { top: 20.0, ..Insets::default() }, screen: Screen { width: 375.0, height: 667.0, ratio: 2.0 } },
            Device { name: "iPhone SE upright in Safari", width: 375.0, height: 553.0, mm_per_px: mm(163.0), insets: Insets { top: 20.0, ..Insets::default() }, screen: Screen { width: 375.0, height: 667.0, ratio: 2.0 } },
        ]
    }

    /// How far a point of the screen is from each thumb's base, mm.
    pub fn distance(device: &Device, side: Side, (x, y): (f64, f64)) -> f64 {
        let outward = match side {
            Side::Left => x,
            Side::Right => device.width - x,
        } * device.mm_per_px;
        let up = (device.height - y) * device.mm_per_px;
        (outward - PIVOT.0).hypot(up - PIVOT.1)
    }

    /// The nearest and farthest a rectangle is from a thumb's base, mm.
    pub fn span(device: &Device, side: Side, r: &Rect) -> (f64, f64) {
        let corners = [(r.left, r.top), (r.right, r.top), (r.left, r.bottom), (r.right, r.bottom)];
        let far = corners.iter().map(|&c| distance(device, side, c)).fold(0.0, f64::max);
        // The base is off the screen, so the nearest point is on the
        // rectangle's edge nearest it: clamp the base to the rectangle.
        let bx = match side {
            Side::Left => PIVOT.0 / device.mm_per_px,
            Side::Right => device.width - PIVOT.0 / device.mm_per_px,
        };
        let by = device.height - PIVOT.1 / device.mm_per_px;
        let near = distance(device, side, (bx.clamp(r.left, r.right), by.clamp(r.top, r.bottom)));
        (near, far)
    }

    /// What is out of a thumb's reach on a device, or overlaps, or is off
    /// the viewport: nothing, if the layout holds.
    pub fn faults(device: &Device, layout: &Layout) -> Vec<String> {
        let mut faults = Vec::new();
        let screen = Rect { left: 0.0, top: 0.0, right: device.width, bottom: device.height };
        for &(side, control, rect) in &layout.controls {
            let (near, far) = span(device, side, &rect);
            if near < NEAREST || far > FARTHEST {
                faults.push(format!("{}: {side:?} {control:?} is {near:.1} to {far:.1} mm from the thumb", device.name));
            }
            if rect.left < screen.left || rect.right > screen.right || rect.top < device.insets.top || rect.bottom > screen.bottom {
                faults.push(format!("{}: {side:?} {control:?} is off the safe area", device.name));
            }
            let size = rect.width().min(rect.height()) * device.mm_per_px;
            if size < 6.9 {
                faults.push(format!("{}: {side:?} {control:?} is {size:.1} mm", device.name));
            }
            for &(other_side, other, other_rect) in &layout.controls {
                if (other_side, other) != (side, control) && rect.overlaps(&other_rect) {
                    faults.push(format!("{}: {side:?} {control:?} overlaps {other_side:?} {other:?}", device.name));
                }
            }
        }
        for (side, pad) in &layout.pads {
            let (near, far) = span(device, *side, pad);
            if near < NEAREST || far > FARTHEST {
                faults.push(format!("{}: {side:?} pad is {near:.1} to {far:.1} mm from the thumb", device.name));
            }
        }
        for (side, rect) in &layout.sides {
            if layout.sides.iter().any(|(other, r)| other != side && r.overlaps(rect)) {
                faults.push(format!("{}: the two sides overlap", device.name));
            }
        }
        // Flying, nothing over the middle third of the screen.
        let third = Rect { left: device.width / 3.0, right: 2.0 * device.width / 3.0, top: 0.0, bottom: device.height };
        if layout.mode == Mode::Flight && !layout.portrait {
            for &(side, control, rect) in &layout.controls {
                if rect.overlaps(&third) {
                    faults.push(format!("{}: {side:?} {control:?} is over the middle third", device.name));
                }
            }
            for (side, pad) in &layout.pads {
                if pad.overlaps(&third) {
                    faults.push(format!("{}: the {side:?} pad is over the middle third", device.name));
                }
            }
        }
        // Clear of the controls, room for a menu, a list or the
        // instruments: `PANEL` CSS pixels at least each way.
        let panel = layout.panel();
        if panel.width() < PANEL.0 || panel.height() < PANEL.1 {
            faults.push(format!("{}: {:?} leaves {:.0} by {:.0} px for a menu", device.name, layout.mode, panel.width(), panel.height()));
        }
        for &(side, control, rect) in &layout.controls {
            if rect.overlaps(&panel) {
                faults.push(format!("{}: {side:?} {control:?} is over the menu's place", device.name));
            }
        }
        // Each thumb reaches a patch of sky, 6 mm square, to look about
        // with while the other flies.
        let patch = 6.0 / device.mm_per_px;
        let step = 1.0 / device.mm_per_px;
        for side in [Side::Left, Side::Right] {
            let sky = (0..(device.width / step) as usize).any(|i| {
                (0..(device.height / step) as usize).any(|j| {
                    let r = Rect { left: i as f64 * step, top: j as f64 * step, right: i as f64 * step + patch, bottom: j as f64 * step + patch };
                    r.right <= device.width
                        && r.bottom <= device.height
                        && !layout.sides.iter().any(|(_, s)| s.overlaps(&r))
                        && span(device, side, &r).1 <= FARTHEST
                })
            });
            if !sky {
                faults.push(format!("{}: the {side:?} thumb reaches no sky", device.name));
            }
        }
        faults
    }
}

#[cfg(test)]
mod tests {
    use super::reach::*;
    use super::*;
    use crate::gamepad;

    const MODES: [Mode; 3] = [Mode::Flight, Mode::Actions, Mode::Menu];

    #[test]
    fn every_control_is_in_both_thumbs_reach_on_every_device_in_every_mode() {
        let faults: Vec<String> = devices()
            .iter()
            .flat_map(|d| MODES.iter().flat_map(move |&mode| faults(d, &Layout::on(d.screen, d.width, d.height, d.insets, mode))))
            .collect();
        assert!(faults.is_empty(), "{}", faults.join("\\n"));
    }

    /// The size of a millimetre from the screen is each device's own, to
    /// 4 % (an Android tablet's or phone's from the fallback).
    #[test]
    fn a_millimetre_is_the_screens_own() {
        for d in devices() {
            let error = px_per_mm(d.screen) * d.mm_per_px - 1.0;
            assert!(error.abs() < 0.04, "{}: {:.1} % off", d.name, 100.0 * error);
        }
    }

    /// An iPad in Safari, its bars shown, has a phone's short side of
    /// viewport, and is laid out as the tablet it is: by its screen.
    #[test]
    fn an_ipad_in_safari_is_a_tablet() {
        let ipad = Screen { width: 834.0, height: 1210.0, ratio: 2.0 };
        let safari = Layout::on(ipad, 1210.0, 760.0, Insets::default(), Mode::Flight);
        let whole = Layout::on(ipad, 1210.0, 834.0, Insets::default(), Mode::Flight);
        assert!(safari.tablet);
        assert_eq!(safari.mm, whole.mm);
        assert_eq!(safari.mm, 132.0 / 25.4);
        assert!(!Layout::new(1210.0, 760.0, Insets::default(), Mode::Flight).tablet, "the viewport alone is a phone's");
    }

    #[test]
    fn the_reach_test_finds_a_control_out_of_reach() {
        let d = devices()[0];
        let mut far = Layout::on(d.screen, d.width, d.height, d.insets, Mode::Flight);
        far.controls[0].2.left -= 400.0;
        far.controls[0].2.right -= 400.0;
        assert!(faults(&d, &far).iter().any(|f| f.contains("mm from the thumb")));
        assert!(faults(&d, &far).iter().any(|f| f.contains("middle third")));
    }

    /// Every input but the stick is on the right: the pedals, throttle
    /// and brakes, the camera, the pause menu; trim, flaps and the rest
    /// through Aircraft Actions, which then shows its d-pad and OK there
    /// too. The left has the stick alone, in every mode.
    #[test]
    fn the_right_has_every_input_and_the_left_the_stick_alone() {
        for (w, h) in [(667.0, 375.0), (1210.0, 834.0)] {
            let side = Side::Right;
            let has = |mode, c| Layout::new(w, h, Insets::default(), mode).controls.iter().any(|&(s, k, _)| s == side && k == c);
            for c in [Control::Throttle, Control::Yaw, Control::Brake, Control::Up, Control::Down, Control::Level, Control::Left, Control::Right, Control::View, Control::Recenter, Control::Actions, Control::Pause, Control::Fullscreen] {
                assert!(has(Mode::Flight, c), "{w}: {c:?}");
            }
            for c in [Control::Up, Control::Down, Control::Left, Control::Right, Control::Brake, Control::Actions, Control::Throttle, Control::Yaw, Control::Pause] {
                assert!(has(Mode::Actions, c), "{w}: {c:?} with the list open");
            }
            // R3 is the list's then.
            assert!(!has(Mode::Actions, Control::Recenter), "{w}: CTR with the list open");
            for c in [Control::Up, Control::Down, Control::Left, Control::Right, Control::Brake, Control::Back, Control::Pause] {
                assert!(has(Mode::Menu, c), "{w}: {c:?} in a menu");
            }
            for mode in [Mode::Flight, Mode::Actions, Mode::Menu] {
                let l = Layout::new(w, h, Insets::default(), mode);
                assert!(l.controls.iter().all(|&(s, _, _)| s == Side::Right), "{w} {mode:?}: a control on the left");
            }
            let l = Layout::new(w, h, Insets::default(), Mode::Flight);
            assert!(l.pad(Side::Left).is_some() && l.pad(Side::Right).is_none(), "the stick's ring alone");
        }
        // A phone flies with fourteen controls, GEAR and LOOK AHEAD among
        // them where they show (`view::Status::shows`); a tablet the same.
        assert_eq!(Layout::new(667.0, 375.0, Insets::default(), Mode::Flight).controls.len(), 14);
        assert_eq!(Layout::new(1210.0, 834.0, Insets::default(), Mode::Flight).controls.len(), 14);
    }

    #[test]
    fn sizes_are_millimetres_not_shares_of_the_screen() {
        let phone = Layout::new(667.0, 375.0, Insets::default(), Mode::Flight);
        let big = Layout::new(932.0, 430.0, Insets::default(), Mode::Flight);
        let size = |l: &Layout| l.rect(Side::Right, Control::Brake).width();
        assert_eq!(size(&phone), size(&big));
        assert!((size(&phone) - BUTTON * phone.mm).abs() < 1e-9);
        assert_eq!(phone.rect(Side::Right, Control::Yaw).bottom, 375.0);
        assert_eq!(phone.rect(Side::Right, Control::Throttle).right, 667.0);
        assert!((phone.pad(Side::Left).unwrap().width() - 2.0 * STICK_TRAVEL * phone.mm).abs() < 1e-9);
        assert_eq!(big.rect(Side::Right, Control::Throttle).right, 932.0);
    }

    #[test]
    fn short_and_upright_screens_have_their_layouts() {
        let short = Layout::new(844.0, 280.0, Insets { left: 47.0, right: 47.0, ..Insets::default() }, Mode::Flight);
        assert!(short.short && !short.portrait);
        assert!(short.controls.iter().all(|(_, _, r)| r.top >= 0.0));
        let upright = Layout::new(390.0, 699.0, Insets { top: 47.0, ..Insets::default() }, Mode::Flight);
        assert!(upright.portrait && !upright.short);
        // The menus above the sides, the whole width.
        let panel = upright.panel();
        assert!(panel.width() > 350.0 && panel.height() > 300.0, "{panel:?}");
        assert!(upright.controls.iter().all(|(_, _, r)| r.top >= panel.bottom));
    }

    const PHONE: (f64, f64) = (667.0, 375.0);

    fn layout() -> Layout {
        layout_in(Mode::Flight)
    }
    fn layout_in(mode: Mode) -> Layout {
        Layout::new(PHONE.0, PHONE.1, Insets::default(), mode)
    }
    fn all(_: Control) -> bool {
        true
    }
    fn centre(r: Rect) -> (f64, f64) {
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }
    fn pad_centre(l: &Layout, side: Side) -> (f64, f64) {
        centre(l.pad(side).unwrap())
    }
    const FLYING: Context = Context { mode: Mode::Flight, throttle: 0.0 };
    fn frame(t: &Touch, l: &Layout, ground: bool) -> (Touch, Pad) {
        let (t, pad, _) = sample(t, l, ground, 99, 0.0);
        (t, pad)
    }
    fn offset((x, y): (f64, f64), dx: f64, dy: f64) -> (f64, f64) {
        (x + dx, y + dy)
    }

    #[test]
    fn a_thumb_on_the_left_is_the_stick_centred_where_it_landed() {
        let l = layout();
        for side in [Side::Left] {
            let at = pad_centre(&l, side);
            let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
            assert_eq!(frame(&t, &l, false).1.axes, vec![0.0; 4], "{side:?}: it lands at centre");
            let t = moved(&t, &l, 1, offset(at, STICK_TRAVEL * l.mm, STICK_TRAVEL * l.mm));
            let (_, pad) = frame(&t, &l, false);
            assert!((gamepad::stick(&pad, 0) - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.05, "{side:?} {:?}", pad.axes);
            assert!(gamepad::stick(&pad, 1) > 0.5);
            let t = moved(&t, &l, 1, offset(at, 1.0 * l.mm, 0.0));
            assert_eq!(gamepad::stick(&frame(&t, &l, false).1, 0), 0.0);
            let (t, _) = up(&t, 1);
            assert_eq!(frame(&t, &l, false).1.axes, vec![0.0; 4]);
        }
    }

    /// What a thumb does goes by where it is: on YAW it is the pedals,
    /// first or second; on the left, the stick.
    #[test]
    fn a_thumb_on_yaw_is_the_pedals_whichever_came_first() {
        let l = layout();
        for right_first in [false, true] {
            let stick = (1, pad_centre(&l, Side::Left));
            let pedals = (2, centre(l.rect(Side::Right, Control::Yaw)));
            let (a, b) = if right_first { (pedals, stick) } else { (stick, pedals) };
            let t = down(&Touch::default(), &l, a.0, a.1, FLYING, &all);
            let t = down(&t, &l, b.0, b.1, FLYING, &all);
            assert!(matches!(t.fingers.iter().find(|f| f.id == 1).unwrap().role, Role::Stick { .. }), "right first: {right_first}");
            assert!(matches!(t.fingers.iter().find(|f| f.id == 2).unwrap().role, Role::Pedals { .. }), "right first: {right_first}");
            let at = pedals.1;
            let t = moved(&t, &l, 2, offset(at, PEDAL_TRAVEL * l.mm, -20.0));
            let (_, pad) = frame(&t, &l, false);
            assert_eq!(pad.buttons[6], 0.0);
            assert!((pad.buttons[7] - 1.0).abs() < 1e-9);
            assert_eq!(pad.axes[0], 0.0, "the pedals move no stick");
            let t = moved(&t, &l, 2, offset(at, -PEDAL_TRAVEL * l.mm / 2.0, 0.0));
            assert!((frame(&t, &l, false).1.buttons[6] - 0.5).abs() < 1e-9);
        }
        // A second thumb on YAW while the pedals are held does nothing,
        // and the left is never the pedals.
        let yaw = centre(l.rect(Side::Right, Control::Yaw));
        let t = down(&Touch::default(), &l, 1, yaw, FLYING, &all);
        let t = down(&t, &l, 2, offset(yaw, 10.0, 0.0), FLYING, &all);
        assert_eq!(t.fingers[1].role, Role::Nothing);
        let t = down(&Touch::default(), &l, 1, pad_centre(&l, Side::Left), FLYING, &all);
        let t = down(&t, &l, 2, offset(pad_centre(&l, Side::Left), 10.0, 0.0), FLYING, &all);
        assert_eq!(t.fingers[1].role, Role::Nothing);
    }

    /// YAW from where the thumb lands: half its travel is half rudder,
    /// past its end full, and let go it is centred again.
    #[test]
    fn yaw_springs_to_centre() {
        let l = layout();
        let at = centre(l.rect(Side::Right, Control::Yaw));
        let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
        let t = moved(&t, &l, 1, offset(at, PEDAL_TRAVEL * l.mm / 2.0, 0.0));
        assert!((frame(&t, &l, false).1.buttons[7] - 0.5).abs() < 1e-9);
        let t = moved(&t, &l, 1, offset(at, -2.0 * PEDAL_TRAVEL * l.mm, 30.0));
        assert_eq!(frame(&t, &l, false).1.buttons[6], 1.0, "a thumb that slides off YAW keeps it");
        let (t, _) = up(&t, 1);
        let (_, pad) = frame(&t, &l, false);
        assert_eq!((pad.buttons[6], pad.buttons[7]), (0.0, 0.0));
    }

    #[test]
    fn one_thumb_steers_on_the_ground_and_leaves_the_rudder_in_the_air() {
        let l = layout();
        let at = pad_centre(&l, Side::Left);
        let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
        let t = moved(&t, &l, 1, offset(at, STICK_TRAVEL * l.mm, 0.0));
        assert_eq!(frame(&t, &l, true).1.buttons[7], 1.0);
        assert_eq!(frame(&t, &l, false).1.buttons[7], 0.0);
        let t = down(&t, &l, 2, centre(l.rect(Side::Right, Control::Yaw)), FLYING, &all);
        assert_eq!(frame(&t, &l, true).1.buttons[7], 0.0);
    }

    #[test]
    fn a_thumb_keeps_what_it_started_on_wherever_it_slides() {
        let l = layout();
        let at = pad_centre(&l, Side::Left);
        let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
        let t = moved(&t, &l, 1, centre(l.rect(Side::Right, Control::View)));
        let t = moved(&t, &l, 1, (PHONE.0 / 2.0, 20.0));
        let (_, pad) = frame(&t, &l, false);
        assert_eq!(pad.buttons[3], 0.0);
        assert!(pad.axes[0] > 0.5 && pad.axes[1] < -0.5);
        let t = down(&Touch::default(), &l, 1, centre(l.rect(Side::Right, Control::View)), FLYING, &all);
        let t = moved(&t, &l, 1, pad_centre(&l, Side::Left));
        assert_eq!(frame(&t, &l, false).1.buttons[3], 1.0);
    }

    #[test]
    fn the_brake_steers_as_it_slides() {
        let l = layout();
        let at = centre(l.rect(Side::Right, Control::Brake));
        let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
        let t = moved(&t, &l, 1, offset(at, -PEDAL_TRAVEL * l.mm, 0.0));
        let (_, pad) = frame(&t, &l, false);
        assert_eq!((pad.buttons[0], pad.buttons[7]), (1.0, 0.0));
        assert!((pad.buttons[6] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn the_throttle_strip_drags_from_where_it_is_and_stays() {
        let l = layout();
        for side in [Side::Right] {
            let at = centre(l.rect(side, Control::Throttle));
            let context = Context { throttle: 0.4, ..FLYING };
            let t = down(&Touch::default(), &l, 1, at, context, &all);
            assert_eq!(t.throttle, None, "a touch alone moves nothing");
            let t = moved(&t, &l, 1, offset(at, 0.0, -THROTTLE_TRAVEL * l.mm / 2.0));
            assert!((t.throttle.unwrap() - 0.9).abs() < 1e-9);
            let t = moved(&t, &l, 1, offset(at, 30.0, -THROTTLE_TRAVEL * l.mm * 2.0));
            assert_eq!(t.throttle, Some(1.0));
            let (t, _) = up(&t, 1);
            assert_eq!(t.throttle, None, "the page keeps what it was set to");
        }
    }

    #[test]
    fn a_tap_shorter_than_a_frame_presses_for_one() {
        for (mode, controls) in [
            (Mode::Flight, &[Control::View, Control::Pause, Control::Brake, Control::Actions, Control::Recenter, Control::Up, Control::Down, Control::Level, Control::Left, Control::Right][..]),
            (Mode::Actions, &[Control::Up, Control::Down, Control::Left, Control::Right, Control::Brake][..]),
            (Mode::Menu, &[Control::Back, Control::Up, Control::Brake][..]),
        ] {
            let l = layout_in(mode);
            let context = Context { mode, throttle: 0.0 };
            for &control in controls {
                for side in [Side::Right] {
                    let t = down(&Touch::default(), &l, 1, centre(l.rect(side, control)), context, &all);
                    let (t, _) = up(&t, 1);
                    let (t, pad) = frame(&t, &l, false);
                    assert_eq!(pad.buttons[control.button().unwrap()], 1.0, "{mode:?} {side:?} {control:?}");
                    assert_eq!(frame(&t, &l, false).1.buttons, vec![0.0; BUTTONS]);
                }
            }
        }
        let l = layout();
        let t = down(&Touch::default(), &l, 1, centre(l.rect(Side::Right, Control::View)), FLYING, &all);
        let (t, _) = frame(&t, &l, false);
        let (t, _) = up(&t, 1);
        assert_eq!(frame(&t, &l, false).1.buttons[3], 0.0);
    }

    #[test]
    fn the_d_pad_keeps_its_order_on_the_screen() {
        for mode in [Mode::Actions, Mode::Menu] {
            let l = layout_in(mode);
            for side in [Side::Right] {
                assert!(l.rect(side, Control::Left).right <= l.rect(side, Control::Right).left, "{mode:?} {side:?}");
                assert!(l.rect(side, Control::Up).bottom <= l.rect(side, Control::Down).top, "{mode:?} {side:?}");
            }
        }
    }

    #[test]
    fn in_a_menu_the_sky_and_the_sides_go_to_the_menu() {
        let l = layout_in(Mode::Menu);
        let menu = Context { mode: Mode::Menu, throttle: 0.0 };
        let t = down(&Touch::default(), &l, 1, (PHONE.0 / 2.0, 30.0), menu, &all);
        assert_eq!(t.fingers[0].role, Role::Nothing);
        let t = down(&Touch::default(), &l, 1, (20.0, PHONE.1 - 150.0), menu, &all);
        assert_eq!(t.fingers[0].role, Role::Nothing);
        for side in [Side::Right] {
            let t = down(&Touch::default(), &l, 1, centre(l.rect(side, Control::Brake)), menu, &all);
            assert_eq!(t.fingers[0].role, Role::Button(Control::Brake), "OK, no steering");
        }
        assert!(l.pads.is_empty());
    }

    #[test]
    fn the_sky_turns_the_view_by_the_drag() {
        let l = layout();
        let at = (PHONE.0 / 2.0, 40.0);
        let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
        // 20 mm right, in two moves a frame apart: 30 degrees left, and
        // nothing more while the thumb is still.
        let t = moved(&t, &l, 1, offset(at, 10.0 * l.mm, 0.0));
        let (t, pad, first) = sample(&t, &l, false, 99, 0.0);
        let t = moved(&t, &l, 1, offset(at, 20.0 * l.mm, 0.0));
        let (t, _, second) = sample(&t, &l, false, 99, 0.0);
        let (_, _, still) = sample(&t, &l, false, 99, 0.0);
        assert!((first.0 + second.0 + 30f64.to_radians()).abs() < 1e-9, "{first:?} {second:?}");
        assert_eq!(still, (0.0, 0.0));
        assert_eq!(pad.axes, vec![0.0; 4], "no stick moves");
        // Down turns it up.
        assert!(look((0.0, 0.0), (0.0, l.mm), l.mm).1 > 0.0);
    }

    #[test]
    fn the_way_out_of_a_list_or_menu_says_so() {
        assert_eq!(Control::Actions.label(Mode::Flight), "MORE");
        assert_eq!(Control::Actions.label(Mode::Actions), "CLOSE");
        assert_eq!(Control::Pause.label(Mode::Flight), "PAUSE");
        assert_eq!(Control::Pause.label(Mode::Menu), "RESUME");
        assert!(closes(Control::Actions, Mode::Actions) && closes(Control::Pause, Mode::Menu) && closes(Control::Back, Mode::Menu));
        assert!(!closes(Control::Actions, Mode::Flight) && !closes(Control::Pause, Mode::Flight));
        // Every list and menu has its way out, on the right.
        for (w, h) in [(667.0, 375.0), (844.0, 280.0), (390.0, 699.0), (1210.0, 834.0)] {
            for mode in [Mode::Actions, Mode::Menu] {
                let l = Layout::new(w, h, Insets::default(), mode);
                for side in [Side::Right] {
                    assert!(l.controls.iter().any(|&(s, c, _)| s == side && closes(c, mode) && c != Control::Back), "{w}x{h} {mode:?} {side:?}");
                }
            }
        }
    }

    #[test]
    fn controls_light_near_a_thumb() {
        let l = layout();
        assert!(lit(&Touch::default(), &l).is_empty());
        let t = down(&Touch::default(), &l, 1, centre(l.rect(Side::Right, Control::View)), FLYING, &all);
        let near = lit(&t, &l);
        assert!(near.contains(&(Side::Right, Control::View)) && near.contains(&(Side::Right, Control::Recenter)), "{near:?}");
        assert!(!near.contains(&(Side::Right, Control::Pause)) && !near.contains(&(Side::Right, Control::Brake)), "far from the thumb: {near:?}");
        let t = down(&Touch::default(), &l, 1, centre(l.rect(Side::Right, Control::Brake)), FLYING, &all);
        let near = lit(&t, &l);
        assert!(near.contains(&(Side::Right, Control::Brake)) && !near.contains(&(Side::Right, Control::View)), "{near:?}");
        let t = down(&Touch::default(), &l, 1, (PHONE.0 / 2.0, 40.0), FLYING, &all);
        assert!(lit(&t, &l).is_empty(), "the sky lights nothing");
    }

    #[test]
    fn release_lets_go_of_everything_held_and_ignores_the_thumbs_after() {
        let l = layout();
        let t = down(&Touch::default(), &l, 1, pad_centre(&l, Side::Left), FLYING, &all);
        let t = down(&t, &l, 2, centre(l.rect(Side::Right, Control::Brake)), FLYING, &all);
        let t = release(&t);
        let t = moved(&t, &l, 1, (0.0, 0.0));
        let (t, control) = up(&t, 2);
        assert_eq!(control, None);
        let (_, pad) = frame(&t, &l, false);
        assert_eq!(pad.axes, vec![0.0; 4]);
        assert_eq!(pad.buttons, vec![0.0; BUTTONS]);
    }

    #[test]
    fn a_hidden_control_is_not_there() {
        let l = layout();
        let at = centre(l.rect(Side::Right, Control::Fullscreen));
        let t = down(&Touch::default(), &l, 1, at, FLYING, &|c| c != Control::Fullscreen);
        assert!(!matches!(t.fingers[0].role, Role::Button(_)));
        let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
        assert_eq!(up(&t, 1).1, Some(Control::Fullscreen));
    }
}
