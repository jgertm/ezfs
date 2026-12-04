//! Touch: two thumbs on a phone or tablet held in landscape, turned into
//! a gamepad. Pure functions over plain data; the page
//! (`app/src/touch.rs`) feeds it pointer events and reads back a `Pad`
//! in the standard layout once a frame, which goes in with the real
//! pads (`gamepad::poll`): so the flight, the Aircraft Actions list and
//! every menu are worked by touch through the same code as by a pad.
//!
//! The two sides are mirror images and have no modes. Which role a thumb
//! takes goes by order: the first thumb down on either side's pad, away
//! from its buttons, is the stick, centred where it landed; a thumb
//! down on a pad while the stick is held is the pedals, sprung to
//! centre. Each side has a throttle strip on its outer edge (dragged,
//! from where the throttle is, and left there), a brake under the
//! thumb (a thumb that starts on it may slide sideways to steer), a
//! d-pad and the pad's face buttons. A thumb keeps the control it
//! started on wherever it slides. A drag on the sky, away from both
//! sides, pans the view as the right stick does.
//!
//! Sizes are physical: millimetres from each lower corner of the safe
//! area, at `px_per_mm` CSS pixels a millimetre, not shares of the
//! screen, so that a thumb travels as far on a tablet as on a phone.
//! `reach` checks that every control is inside both thumbs' arcs.

use crate::Pad;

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
    /// Full screen on and off: the page's own, not a pad button
    /// (`Command::ToggleFullscreen`).
    Fullscreen,
}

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
            Control::Up => 12,
            Control::Down => 13,
            Control::Left => 14,
            Control::Right => 15,
            Control::Throttle | Control::Fullscreen => return None,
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
            Control::Fullscreen => "fullscreen",
        }
    }

    /// Its label: what it does now, with a menu open or not.
    pub fn label(self, menu: bool) -> &'static str {
        match (self, menu) {
            (Control::Brake, false) => "BRAKE",
            (Control::Brake, true) => "OK",
            (Control::Back, _) => "BACK",
            (Control::Actions, _) => "ACT",
            (Control::View, _) => "VIEW",
            (Control::Recenter, _) => "CTR",
            (Control::Pause, _) => "MENU",
            (Control::Up, false) => "TRIM ▼",
            (Control::Down, false) => "TRIM ▲",
            (Control::Left, false) => "FLAP ▲",
            (Control::Right, false) => "FLAP ▼",
            (Control::Up, true) => "▲",
            (Control::Down, true) => "▼",
            // The page's font has ▲ and ▼, not ◀ and ▶.
            (Control::Left, true) => "<",
            (Control::Right, true) => ">",
            (Control::Throttle, _) => "THR",
            (Control::Fullscreen, _) => "FULL",
        }
    }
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

/// Where each control is, millimetres from the lower outer corner of the
/// safe area: inward from the side's edge, up from the bottom. The left
/// side's; the right side's is its mirror image but for the d-pad's left
/// and right, which keep their order on the screen. A grid of `PITCH`,
/// columns from the edge, rows from the bottom, laid out so that every
/// control is inside the thumbs' arcs on the devices of the reach test
/// (`reach`, and the test of it below), with the whole side 50 mm high,
/// the height left of a 4.7-inch iPhone in landscape under Safari's bar.
const fn cell(column: f64, row: f64, columns: f64) -> [f64; 4] {
    [column * PITCH, row * PITCH, column * PITCH + (columns - 1.0) * PITCH + BUTTON, row * PITCH + BUTTON]
}
pub const DESIGN: &[(Control, [f64; 4])] = &[
    (Control::Brake, cell(1.0, 0.0, 2.0)),
    (Control::Actions, cell(3.0, 0.0, 1.0)),
    (Control::Down, cell(4.0, 0.0, 1.0)),
    (Control::Up, cell(4.0, 1.0, 1.0)),
    (Control::View, cell(3.0, 1.0, 1.0)),
    (Control::Recenter, cell(3.0, 2.0, 1.0)),
    (Control::Left, cell(1.0, 4.0, 1.0)),
    (Control::Right, cell(2.0, 4.0, 1.0)),
    (Control::Pause, cell(1.0, 5.0, 1.0)),
    (Control::Fullscreen, cell(2.0, 5.0, 1.0)),
    // Clear of the thumb's base, below it: `reach::NEAREST`.
    (Control::Throttle, [0.0, 27.6, BUTTON, 5.0 * PITCH + BUTTON]),
    // Over the middle of the pad, where nothing else is; only with a
    // menu open, when the pad flies nothing.
    (Control::Back, [12.4, 16.6, 20.4, 24.6]),
];
/// The pad, drawn as a ring: where the thumb rests. Any touch on a side
/// that is on none of its buttons is on the pad.
pub const PAD: [f64; 4] = [PITCH, PITCH, 2.0 * PITCH + BUTTON, 3.0 * PITCH + BUTTON];
/// A side, of two rectangles: the rows of the brake and the d-pad's
/// upper and lower buttons the whole width, and above them the columns
/// left of the d-pad. The rest of the screen is sky.
pub const SIDE: [[f64; 4]; 2] = [
    [0.0, 0.0, 4.0 * PITCH + BUTTON, 2.0 * PITCH + BUTTON],
    [0.0, 0.0, 3.0 * PITCH + BUTTON, 5.0 * PITCH + BUTTON],
];

/// How far a thumb moves the stick or the view to its stop, and the
/// pedals, millimetres from where it landed. The pad's own deadzone
/// (`gamepad::STICK_DEADZONE`, `TRIGGER_DEADZONE`) is 0.12 of these:
/// 1.4 mm for the stick.
pub const STICK_TRAVEL: f64 = 12.0;
pub const PEDAL_TRAVEL: f64 = 12.0;
pub const LOOK_TRAVEL: f64 = 15.0;
/// How far a thumb drags the throttle from idle to full, millimetres.
pub const THROTTLE_TRAVEL: f64 = 30.0;

/// CSS pixels a millimetre. A browser's CSS pixel is not the CSS
/// standard's 1/96 inch on a phone or tablet: it is Android's dp,
/// 1/160 inch ("Support different pixel densities",
/// developer.android.com), Apple's point on an iPhone or an iPad mini,
/// 1/163 inch, and on every other iPad 1/132 inch (each model's
/// "Display" specification, apple.com, divided by its scale of 2).
/// The page cannot ask the screen's size, so it tells the two apart by
/// the viewport's short side: 768 or more is a full-size iPad (744 is
/// the mini's) or an Android tablet, which `reach` is also tested on.
pub fn px_per_mm(width: f64, height: f64) -> f64 {
    let per_inch = if width.min(height) >= 768.0 { 132.0 } else { 160.0 };
    per_inch / 25.4
}

/// Where everything is on a viewport.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub width: f64,
    pub height: f64,
    /// CSS pixels a millimetre.
    pub mm: f64,
    pub controls: Vec<(Side, Control, Rect)>,
    pub pads: [(Side, Rect); 2],
    pub sides: Vec<(Side, Rect)>,
}

impl Layout {
    pub fn new(width: f64, height: f64, insets: Insets) -> Layout {
        let mm = px_per_mm(width, height);
        let place = |side: Side, [x0, y0, x1, y1]: [f64; 4]| {
            let (top, bottom) = (height - insets.bottom - y1 * mm, height - insets.bottom - y0 * mm);
            match side {
                Side::Left => Rect { left: insets.left + x0 * mm, right: insets.left + x1 * mm, top, bottom },
                Side::Right => Rect { left: width - insets.right - x1 * mm, right: width - insets.right - x0 * mm, top, bottom },
            }
        };
        let mut controls = Vec::new();
        for side in [Side::Left, Side::Right] {
            for &(control, design) in DESIGN {
                let mirrored = match (side, control) {
                    (Side::Right, Control::Left) => Control::Right,
                    (Side::Right, Control::Right) => Control::Left,
                    _ => control,
                };
                controls.push((side, mirrored, place(side, design)));
            }
        }
        let sides = [Side::Left, Side::Right].into_iter().flat_map(|s| SIDE.iter().map(move |&r| (s, r))).map(|(s, r)| (s, place(s, r))).collect();
        let pad = |s| (s, place(s, PAD));
        Layout { width, height, mm, controls, pads: [pad(Side::Left), pad(Side::Right)], sides }
    }

    /// The control under a point, of those shown.
    pub fn control_at(&self, at: (f64, f64), menu: bool, shown: &dyn Fn(Control) -> bool) -> Option<(Side, Control)> {
        self.controls
            .iter()
            .filter(|(_, control, _)| visible(*control, menu) && shown(*control))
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
}

/// Whether a control is shown: Back only in a menu; in one only what
/// works it (the d-pad, OK, Back, and MENU to leave it), so that less of
/// the menu is behind the controls.
pub fn visible(control: Control, menu: bool) -> bool {
    match control {
        Control::Back => menu,
        Control::Throttle | Control::Actions | Control::View | Control::Recenter | Control::Fullscreen => !menu,
        _ => true,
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
    /// The view, as the right stick pans it.
    Look { from: (f64, f64) },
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
    /// A menu is open: the pad and the sky fly nothing, and Back shows.
    pub menu: bool,
    /// Where the throttle is.
    pub throttle: f64,
}

/// A thumb goes down: it takes the control under it.
pub fn down(touch: &Touch, layout: &Layout, id: i32, at: (f64, f64), context: Context, shown: &dyn Fn(Control) -> bool) -> Touch {
    let held = |wanted: fn(&Role) -> bool| touch.fingers.iter().any(|f| wanted(&f.role));
    let role = match layout.control_at(at, context.menu, shown) {
        Some((_, Control::Throttle)) => Role::Throttle { from: context.throttle, y: at.1 },
        Some((_, Control::Brake)) if !context.menu => Role::Brake { from: at },
        Some((_, control)) => Role::Button(control),
        None if context.menu => Role::Nothing,
        None if layout.side_at(at).is_some() => {
            if !held(|r| matches!(r, Role::Stick { .. })) {
                Role::Stick { from: at }
            } else if !held(|r| matches!(r, Role::Pedals { .. })) {
                Role::Pedals { from: at }
            } else {
                Role::Nothing
            }
        }
        None => Role::Look { from: at },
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
pub fn sample(touch: &Touch, layout: &Layout, ground: bool, index: u32, timestamp: f64) -> (Touch, Pad) {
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
    for finger in &touch.fingers {
        match finger.role {
            Role::Stick { from } => {
                let (x, y) = deflection(from, finger.at, STICK_TRAVEL);
                axes[0] = x;
                axes[1] = y;
            }
            Role::Look { from } => {
                let (x, y) = deflection(from, finger.at, LOOK_TRAVEL);
                axes[2] = x;
                axes[3] = y;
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
        fingers: touch.fingers.iter().map(|f| Finger { seen: true, ..*f }).collect(),
        taps: Vec::new(),
        throttle: touch.throttle,
    };
    let pad = Pad { index, id: ID.into(), mapping: "standard".into(), timestamp, axes, buttons };
    (next, pad)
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
                if (other_side, other) != (side, control) && rect.overlaps(&other_rect) && !(control == Control::Back || other == Control::Back) {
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

    /// Real devices in landscape. CSS pixels a millimetre from each
    /// one's pixels an inch over its device pixel ratio (apple.com
    /// "Tech Specs"; store.google.com; samsung.com), and the safe area
    /// iOS and Android report in landscape. Each also with the browser's
    /// bar over the top where it has one: the controls hang from the
    /// bottom, so the bar only takes height.
    fn devices() -> Vec<Device> {
        let mm = |per_inch: f64| 25.4 / per_inch;
        let bottom = |b: f64| Insets { bottom: b, ..Insets::default() };
        let sides = |s: f64, b: f64| Insets { left: s, right: s, bottom: b, top: 0.0 };
        vec![
            // 4.7-inch, 326 ppi at 2: a small phone.
            Device { name: "iPhone SE", width: 667.0, height: 375.0, mm_per_px: mm(163.0), insets: Insets::default() },
            Device { name: "iPhone SE in Safari", width: 667.0, height: 325.0, mm_per_px: mm(163.0), insets: Insets::default() },
            // 6.7-inch, 460 ppi at 3, a notch each side in landscape.
            Device { name: "iPhone 15 Pro Max", width: 932.0, height: 430.0, mm_per_px: mm(460.0 / 3.0), insets: sides(59.0, 21.0) },
            Device { name: "iPhone 15 Pro Max in Safari", width: 932.0, height: 380.0, mm_per_px: mm(460.0 / 3.0), insets: sides(59.0, 21.0) },
            // 6.2-inch, 428 ppi at 2.625, the camera's cutout one side.
            Device { name: "Pixel 8", width: 915.0, height: 412.0, mm_per_px: mm(428.0 / 2.625), insets: sides(24.0, 0.0) },
            // 8.3-inch, 326 ppi at 2: an iPad by its points, a phone's.
            Device { name: "iPad mini", width: 1133.0, height: 744.0, mm_per_px: mm(163.0), insets: bottom(20.0) },
            // 11-inch and 13-inch, 264 ppi at 2.
            Device { name: "iPad Pro 11-inch", width: 1210.0, height: 834.0, mm_per_px: mm(132.0), insets: bottom(20.0) },
            Device { name: "iPad Pro 13-inch", width: 1376.0, height: 1032.0, mm_per_px: mm(132.0), insets: bottom(20.0) },
            // 11-inch, 274 ppi at 2.
            Device { name: "Galaxy Tab S9", width: 1280.0, height: 800.0, mm_per_px: mm(137.0), insets: Insets::default() },
        ]
    }

    #[test]
    fn every_control_is_in_both_thumbs_reach_on_every_device() {
        let faults: Vec<String> = devices().iter().flat_map(|d| faults(d, &Layout::new(d.width, d.height, d.insets))).collect();
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }

    #[test]
    fn the_reach_test_finds_a_control_out_of_reach() {
        let d = devices()[0];
        let mut far = Layout::new(d.width, d.height, d.insets);
        far.controls[0].2.left += 200.0;
        far.controls[0].2.right += 200.0;
        assert!(faults(&d, &far).iter().any(|f| f.contains("mm from the thumb")));
    }

    #[test]
    fn sizes_are_millimetres_not_shares_of_the_screen() {
        let phone = Layout::new(667.0, 375.0, Insets::default());
        let big = Layout::new(932.0, 430.0, Insets::default());
        let size = |l: &Layout| l.rect(Side::Left, Control::Brake).width();
        assert_eq!(size(&phone), size(&big));
        // Bottom-left anchored, whatever the width.
        assert_eq!(phone.rect(Side::Left, Control::Brake).bottom, 375.0);
        assert_eq!(phone.rect(Side::Left, Control::Throttle).left, 0.0);
        assert_eq!(big.rect(Side::Right, Control::Throttle).right, 932.0);
    }

    const PHONE: (f64, f64) = (667.0, 375.0);

    fn layout() -> Layout {
        Layout::new(PHONE.0, PHONE.1, Insets::default())
    }
    fn all(_: Control) -> bool {
        true
    }
    fn centre(r: Rect) -> (f64, f64) {
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }
    fn pad_centre(l: &Layout, side: Side) -> (f64, f64) {
        centre(l.pads.iter().find(|(s, _)| *s == side).unwrap().1)
    }
    const FLYING: Context = Context { menu: false, throttle: 0.0 };
    fn frame(t: &Touch, l: &Layout, ground: bool) -> (Touch, Pad) {
        sample(t, l, ground, 99, 0.0)
    }
    fn offset((x, y): (f64, f64), dx: f64, dy: f64) -> (f64, f64) {
        (x + dx, y + dy)
    }

    #[test]
    fn the_first_thumb_on_either_pad_is_the_stick_centred_where_it_landed() {
        let l = layout();
        for side in [Side::Left, Side::Right] {
            let at = pad_centre(&l, side);
            let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
            assert_eq!(frame(&t, &l, false).1.axes, vec![0.0; 4], "{side:?}: it lands at centre");
            // A full deflection back and right: the pad's stick at its stops.
            let t = moved(&t, &l, 1, offset(at, STICK_TRAVEL * l.mm, STICK_TRAVEL * l.mm));
            let (_, pad) = frame(&t, &l, false);
            assert!((gamepad::stick(&pad, 0) - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.05, "{side:?} {:?}", pad.axes);
            assert!(gamepad::stick(&pad, 1) > 0.5);
            // Within the deadzone: nothing.
            let t = moved(&t, &l, 1, offset(at, 1.0 * l.mm, 0.0));
            assert_eq!(gamepad::stick(&frame(&t, &l, false).1, 0), 0.0);
            // Let go: centred.
            let (t, _) = up(&t, 1);
            assert_eq!(frame(&t, &l, false).1.axes, vec![0.0; 4]);
        }
    }

    #[test]
    fn the_second_thumb_on_a_pad_is_the_pedals_whichever_side() {
        let l = layout();
        for (first, second) in [(Side::Left, Side::Right), (Side::Right, Side::Left)] {
            let t = down(&Touch::default(), &l, 1, pad_centre(&l, first), FLYING, &all);
            let at = pad_centre(&l, second);
            let t = down(&t, &l, 2, at, FLYING, &all);
            let t = moved(&t, &l, 2, offset(at, PEDAL_TRAVEL * l.mm, -20.0));
            let (_, pad) = frame(&t, &l, false);
            assert_eq!(pad.buttons[6], 0.0);
            assert!((pad.buttons[7] - 1.0).abs() < 1e-9);
            assert_eq!(pad.axes[0], 0.0, "the pedals move no stick");
            let t = moved(&t, &l, 2, offset(at, -PEDAL_TRAVEL * l.mm / 2.0, 0.0));
            assert!((frame(&t, &l, false).1.buttons[6] - 0.5).abs() < 1e-9);
            // The stick lifts: the pedals stay pedals, and the next thumb
            // down is the stick.
            let (t, _) = up(&t, 1);
            let t = down(&t, &l, 3, pad_centre(&l, first), FLYING, &all);
            assert!(matches!(t.fingers.iter().find(|f| f.id == 3).unwrap().role, Role::Stick { .. }));
            assert!(matches!(t.fingers.iter().find(|f| f.id == 2).unwrap().role, Role::Pedals { .. }));
        }
    }

    #[test]
    fn one_thumb_steers_on_the_ground_and_leaves_the_rudder_in_the_air() {
        let l = layout();
        let at = pad_centre(&l, Side::Left);
        let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
        let t = moved(&t, &l, 1, offset(at, STICK_TRAVEL * l.mm, 0.0));
        assert_eq!(frame(&t, &l, true).1.buttons[7], 1.0);
        assert_eq!(frame(&t, &l, false).1.buttons[7], 0.0);
        // With a thumb on the pedals they have the rudder, on the ground too.
        let t = down(&t, &l, 2, pad_centre(&l, Side::Right), FLYING, &all);
        assert_eq!(frame(&t, &l, true).1.buttons[7], 0.0);
    }

    #[test]
    fn a_thumb_keeps_what_it_started_on_wherever_it_slides() {
        let l = layout();
        let at = pad_centre(&l, Side::Left);
        let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
        // Over a button and out into the sky: still the stick.
        let t = moved(&t, &l, 1, centre(l.rect(Side::Left, Control::View)));
        let t = moved(&t, &l, 1, (PHONE.0 / 2.0, 20.0));
        let (_, pad) = frame(&t, &l, false);
        assert_eq!(pad.buttons[3], 0.0);
        assert!(pad.axes[0] > 0.5 && pad.axes[1] < -0.5);
        // A button slid off still presses until it lifts.
        let t = down(&Touch::default(), &l, 1, centre(l.rect(Side::Right, Control::View)), FLYING, &all);
        let t = moved(&t, &l, 1, pad_centre(&l, Side::Right));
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
    fn the_throttle_strips_drag_from_where_it_is_and_stay() {
        let l = layout();
        for side in [Side::Left, Side::Right] {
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
        let l = layout();
        for control in [Control::View, Control::Pause, Control::Brake, Control::Up, Control::Actions, Control::Recenter] {
            for side in [Side::Left, Side::Right] {
                let t = down(&Touch::default(), &l, 1, centre(l.rect(side, control)), FLYING, &all);
                let (t, _) = up(&t, 1);
                let (t, pad) = frame(&t, &l, false);
                assert_eq!(pad.buttons[control.button().unwrap()], 1.0, "{side:?} {control:?}");
                assert_eq!(frame(&t, &l, false).1.buttons, vec![0.0; BUTTONS]);
            }
        }
        // Held over a frame: no second press after.
        let t = down(&Touch::default(), &l, 1, centre(l.rect(Side::Left, Control::View)), FLYING, &all);
        let (t, _) = frame(&t, &l, false);
        let (t, _) = up(&t, 1);
        assert_eq!(frame(&t, &l, false).1.buttons[3], 0.0);
    }

    #[test]
    fn the_d_pad_keeps_its_order_on_the_screen_on_both_sides() {
        let l = layout();
        for side in [Side::Left, Side::Right] {
            assert!(l.rect(side, Control::Left).right <= l.rect(side, Control::Right).left);
            assert!(l.rect(side, Control::Up).bottom <= l.rect(side, Control::Down).top);
        }
    }

    #[test]
    fn with_a_menu_open_the_pad_and_sky_fly_nothing_and_back_shows() {
        let l = layout();
        let menu = Context { menu: true, throttle: 0.0 };
        let t = down(&Touch::default(), &l, 1, (PHONE.0 / 2.0, 30.0), menu, &all);
        assert_eq!(t.fingers[0].role, Role::Nothing);
        for side in [Side::Left, Side::Right] {
            let back = centre(l.rect(side, Control::Back));
            assert_eq!(down(&Touch::default(), &l, 1, back, menu, &all).fingers[0].role, Role::Button(Control::Back));
            assert!(matches!(down(&Touch::default(), &l, 1, back, FLYING, &all).fingers[0].role, Role::Stick { .. }));
            // OK is the brake's button, pressed: no steering.
            let t = down(&Touch::default(), &l, 1, centre(l.rect(side, Control::Brake)), menu, &all);
            assert_eq!(t.fingers[0].role, Role::Button(Control::Brake));
        }
    }

    #[test]
    fn the_sky_looks_as_the_right_stick() {
        let l = layout();
        let at = (PHONE.0 / 2.0, 40.0);
        let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
        let t = moved(&t, &l, 1, offset(at, -LOOK_TRAVEL * l.mm, 0.0));
        assert_eq!(frame(&t, &l, false).1.axes, vec![0.0, 0.0, -1.0, 0.0]);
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
        let at = centre(l.rect(Side::Left, Control::Fullscreen));
        let t = down(&Touch::default(), &l, 1, at, FLYING, &|c| c != Control::Fullscreen);
        assert!(matches!(t.fingers[0].role, Role::Stick { .. }));
        let t = down(&Touch::default(), &l, 1, at, FLYING, &all);
        assert_eq!(up(&t, 1).1, Some(Control::Fullscreen));
    }
}
