//! What the touch controls show: for a layout, the thumbs on it and the
//! state of the flight, each control's place, label and state, the
//! POWER slider's handle and value, YAW's knob, and the stick's ring and
//! knob. Plain data, no page: the page (`app/src/touch.rs`) writes it to
//! its elements as it is, and the tests read it without a browser.

use crate::Duty;

use super::{Control, Layout, Mode, Rect, Role, STICK_LABEL, Side, Touch, closes, lit};

/// What the controls show besides the thumbs: the flight's state that a
/// control displays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    /// What the controls are for (`mode_of`).
    pub mode: Mode,
    /// The throttle, 0 to 1.
    pub throttle: f64,
    /// The parking brake is set: BRAKE says PARK, in amber.
    pub parked: bool,
    /// The page can go full screen: FULL is shown.
    pub fullscreen_available: bool,
    /// The page is full screen: FULL SCREEN is on.
    pub fullscreen: bool,
    /// The autopilot holds: MORE, whose long press engages it, is on.
    pub autopilot: bool,
    /// The view is turned away from straight ahead: CENTRE VIEW is shown.
    pub looking: bool,
    /// The gear retracts: GEAR is shown, and says where the lever is
    /// (up: `Some(true)`).
    pub gear: Option<bool>,
    /// What the pilot is at: in combat BRAKE is FIRE.
    pub duty: Duty,
    /// The aircraft is a helicopter: POWER is its collective, FLAPS its twist
    /// grip, and it has no brakes.
    pub helicopter: bool,
}

impl Status {
    /// Whether a control of the layout is shown, and so takes a thumb:
    /// FULL SCREEN where the page can go full screen, CENTRE VIEW while
    /// the view is turned, GEAR where the gear retracts.
    pub fn shows(&self, control: Control) -> bool {
        match control {
            Control::Fullscreen => self.fullscreen_available,
            Control::Recenter => self.looking,
            Control::Gear => self.gear.is_some(),
            Control::Brake => !self.helicopter || self.mode != Mode::Flight,
            _ => true,
        }
    }
}

/// A control as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub side: Side,
    pub control: Control,
    pub rect: Rect,
    /// Its label: words on one or two lines, or the throttle's setting.
    pub label: String,
    /// A thumb on it or near it, or the way out of the open list or menu.
    pub lit: bool,
    /// A thumb holds it.
    pub down: bool,
    /// Its state is on: full screen, the parking brake. Drawn amber.
    pub on: bool,
    /// What only a slider has.
    pub slider: Option<Slider>,
}

/// The sliders' moving parts, CSS pixels within the control.
#[derive(Clone, Debug, PartialEq)]
pub enum Slider {
    /// POWER: the fill and the handle at `setting`, 0 to 100; its value
    /// with its top at `value_top` from the control's top; `word` above
    /// the slot.
    Power { setting: f64, value_top: f64, word: &'static str },
    /// YAW: the knob `offset` from the centre line, to the stop at the
    /// pedals' travel either way.
    Yaw { offset: f64 },
}

/// The stick's knob: its ring centred where the thumb landed, the
/// stick's travel across, and the knob where the thumb is, to the ring's
/// edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knob {
    pub ring: Rect,
    pub at: (f64, f64),
}

/// Everything the touch controls show.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// The controls shown, each once; a control not here is hidden.
    pub controls: Vec<Shown>,
    /// The stick's ring at rest, and its label; none in a menu.
    pub ring: Option<(Rect, &'static str)>,
    /// A thumb is on the stick: the resting ring is hidden.
    pub ring_touched: bool,
    /// The stick's knob, while a thumb is on it.
    pub knob: Option<Knob>,
}

impl View {
    /// The control shown at a side, if it is.
    pub fn get(&self, side: Side, control: Control) -> Option<&Shown> {
        self.controls.iter().find(|c| c.side == side && c.control == control)
    }
}

/// How a label is written in its control: `web/page.html` has a class for each
/// but the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Letters {
    /// At 11 CSS pixels.
    Plain,
    /// The letters one font pixel closer.
    Closer,
    /// At 10 CSS pixels.
    Small,
    /// At 10 CSS pixels, and closer.
    Smaller,
}

/// The largest letters with which `label` stays inside the frame of a control
/// at `rect`; none if it does not fit. A letter of Departure Mono is 7/11 of
/// the size wide, 2/11 of it the space to the next one. A browser can round
/// that width down, but not each does.
pub fn letters(label: &str, rect: &Rect) -> Option<Letters> {
    /// The frame, one CSS pixel at each side.
    const FRAME: f64 = 2.0;
    const LINE_HEIGHT: f64 = 1.18;
    let wide = label.lines().map(|line| line.chars().count()).max().unwrap_or(0) as f64;
    let high = label.lines().count() as f64;
    let fits = |size: f64, closer: f64| {
        let width = wide * size * 7.0 / 11.0 - (wide - 1.0) * closer - size * 2.0 / 11.0;
        width <= rect.width() - FRAME && high * size * LINE_HEIGHT <= rect.height() - FRAME
    };
    let all = [(Letters::Plain, 11.0, 0.0), (Letters::Closer, 11.0, 1.0), (Letters::Small, 10.0, 0.0), (Letters::Smaller, 10.0, 1.0)];
    all.into_iter().find(|&(_, size, closer)| fits(size, closer)).map(|(l, ..)| l)
}

/// The height of a line of the labels, CSS pixels: the POWER value's
/// place keeps clear of its handle by it.
const LINE: f64 = 13.0;

/// What the controls show for a layout, the thumbs on it and the flight.
pub fn view(layout: &Layout, touch: &Touch, status: &Status) -> View {
    let mode = status.mode;
    let near = lit(touch, layout);
    let held: Vec<Control> = touch
        .fingers
        .iter()
        .filter_map(|f| match f.role {
            Role::Button(c) => Some(c),
            Role::Brake { .. } => Some(Control::Brake),
            Role::Throttle { .. } => Some(Control::Throttle),
            Role::Pedals { .. } => Some(Control::Yaw),
            _ => None,
        })
        .collect();
    let pedals = touch.fingers.iter().find_map(|f| match f.role {
        Role::Pedals { from } => Some(f.at.0 - from.0),
        _ => None,
    });
    let word = |control: Control| match control {
        Control::Throttle if status.helicopter => "COLL",
        Control::Level if status.helicopter => "TRIM\nHERE",
        Control::Left if status.helicopter && mode != Mode::Menu => "GRIP\nOPEN",
        Control::Right if status.helicopter && mode != Mode::Menu => "GRIP\nCLOSE",
        _ => control.label(mode),
    };
    let setting = (status.throttle * 100.0).round();
    let controls = layout
        .controls
        .iter()
        .filter(|(_, c, _)| status.shows(*c))
        .map(|&(side, control, rect)| {
            let is_lit = near.contains(&(side, control)) || closes(control, mode);
            let parking = control == Control::Brake && mode == Mode::Flight && status.parked;
            let label = match control {
                Control::Throttle => format!("{setting:.0}"),
                Control::Gear => format!("GEAR\n{}", if status.gear == Some(true) { "UP" } else { "DOWN" }),
                Control::Brake if status.duty == Duty::Combat && mode == Mode::Flight => "FIRE".to_string(),
                _ if parking => format!("{}\nPARK", control.label(mode)),
                _ => word(control).to_string(),
            };
            let slider = match control {
                Control::Throttle => {
                    let y = rect.height() * (1.0 - setting / 100.0);
                    let value_top = if held.contains(&Control::Throttle) {
                        y
                    } else if y + 4.0 + LINE <= rect.height() {
                        y + 4.0
                    } else {
                        y - 4.0 - LINE
                    };
                    Some(Slider::Power { setting, value_top, word: word(control) })
                }
                Control::Yaw => {
                    let reach = super::PEDAL_TRAVEL * layout.mm;
                    Some(Slider::Yaw { offset: pedals.unwrap_or(0.0).clamp(-reach, reach) })
                }
                _ => None,
            };
            Shown {
                side,
                control,
                rect,
                label,
                lit: is_lit || (control == Control::Yaw && pedals.is_some()),
                down: held.contains(&control) && near.contains(&(side, control)),
                on: (control == Control::Fullscreen && status.fullscreen) || parking || (control == Control::Actions && status.autopilot),
                slider,
            }
        })
        .collect();
    let stick = touch.fingers.iter().find_map(|f| match f.role {
        Role::Stick { from } => Some((from, f.at)),
        _ => None,
    });
    let travel = layout.stick_travel * layout.mm;
    let knob = stick.map(|((x0, y0), (x, y))| {
        let (dx, dy) = (x - x0, y - y0);
        let scale = if dx == 0.0 && dy == 0.0 { 1.0 } else { (travel / dx.hypot(dy)).min(1.0) };
        Knob { ring: Rect { left: x0 - travel, top: y0 - travel, right: x0 + travel, bottom: y0 + travel }, at: (x0 + dx * scale, y0 + dy * scale) }
    });
    View {
        controls,
        ring: layout.pad(Side::Left).map(|r| (r, STICK_LABEL)),
        ring_touched: stick.is_some_and(|(from, _)| layout.side_at(from) == Some(Side::Left)),
        knob,
    }
}

/// What the controls are for: a menu holds the flight, the Aircraft
/// Actions list open flies with it; the Gamepad screen flies, the stick
/// tried there and its rows tapped.
pub fn mode_of(tries_controls: bool, paused: bool, actions_open: bool) -> Mode {
    if tries_controls {
        Mode::Flight
    } else if paused {
        Mode::Menu
    } else if actions_open {
        Mode::Actions
    } else {
        Mode::Flight
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Insets, down, moved};
    use super::*;

    const PHONE: (f64, f64) = (667.0, 375.0);

    fn layout(mode: Mode) -> Layout {
        Layout::new(PHONE.0, PHONE.1, Insets::default(), mode)
    }

    fn centre(r: Rect) -> (f64, f64) {
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }

    fn all(_: Control) -> bool {
        true
    }

    #[test]
    fn every_control_of_the_layout_is_shown_once_with_its_label() {
        let l = layout(Mode::Flight);
        let v = view(&l, &Touch::default(), &Status { fullscreen_available: true, looking: true, gear: Some(false), ..Status::default() });
        assert_eq!(v.controls.len(), l.controls.len());
        assert!(v.controls.iter().all(|c| !c.label.is_empty()));
        assert_eq!(v.get(Side::Right, Control::Down).unwrap().label, "TRIM\nUP");
        assert!(v.ring.is_some() && v.knob.is_none() && !v.ring_touched);
    }

    #[test]
    fn the_keys_say_what_they_do() {
        let words = |mode| {
            let v = view(&layout(mode), &Touch::default(), &Status { mode, fullscreen_available: true, looking: true, ..Status::default() });
            [Control::Actions, Control::Pause, Control::View, Control::Recenter, Control::Fullscreen]
                .map(|c| v.get(Side::Right, c).map(|s| s.label.clone()).unwrap_or_default())
        };
        assert_eq!(words(Mode::Flight), ["ACTIONS", "PAUSE", "VIEW", "CENTRE\nVIEW", "FULL\nSCREEN"]);
        // The trims' and the flaps' pairs, the upper key of each as the
        // stick and the lever move.
        let v = view(&layout(Mode::Flight), &Touch::default(), &Status::default());
        let label = |c| v.get(Side::Right, c).unwrap().label.clone();
        assert_eq!([Control::Up, Control::Down, Control::Level, Control::Left, Control::Right].map(label), ["TRIM\nDN", "TRIM\nUP", "LEVEL\nTRIM", "FLAPS\nUP", "FLAPS\nDN"]);
        assert!(v.get(Side::Right, Control::Up).unwrap().rect.bottom <= v.get(Side::Right, Control::Down).unwrap().rect.top);
        assert!(v.get(Side::Right, Control::Left).unwrap().rect.bottom <= v.get(Side::Right, Control::Right).unwrap().rect.top);
        let menu = view(&layout(Mode::Menu), &Touch::default(), &Status { mode: Mode::Menu, ..Status::default() });
        assert_eq!(menu.get(Side::Right, Control::Pause).unwrap().label, "RESUME");
        let list = view(&layout(Mode::Actions), &Touch::default(), &Status { mode: Mode::Actions, ..Status::default() });
        assert_eq!(list.get(Side::Right, Control::Actions).unwrap().label, "CLOSE");
    }

    #[test]
    fn a_helicopter_has_a_collective_and_a_grip() {
        let v = view(&layout(Mode::Flight), &Touch::default(), &Status { helicopter: true, ..Status::default() });
        let label = |c| v.get(Side::Right, c).unwrap().label.clone();
        assert_eq!([Control::Level, Control::Left, Control::Right].map(label), ["TRIM\nHERE", "GRIP\nOPEN", "GRIP\nCLOSE"]);
        assert!(v.controls.iter().all(|c| c.control != Control::Brake));
        assert!(v.controls.iter().any(|c| matches!(c.slider, Some(Slider::Power { word: "COLL", .. }))));
    }

    #[test]
    fn look_ahead_only_while_the_view_is_turned() {
        let l = layout(Mode::Flight);
        assert!(view(&l, &Touch::default(), &Status::default()).get(Side::Right, Control::Recenter).is_none());
        assert!(view(&l, &Touch::default(), &Status { looking: true, ..Status::default() }).get(Side::Right, Control::Recenter).is_some());
        assert!(!Status::default().shows(Control::Recenter));
    }

    #[test]
    fn gear_only_where_it_retracts_and_says_where_the_lever_is() {
        let l = layout(Mode::Flight);
        assert!(view(&l, &Touch::default(), &Status::default()).get(Side::Right, Control::Gear).is_none());
        let up = view(&l, &Touch::default(), &Status { gear: Some(true), ..Status::default() });
        assert_eq!(up.get(Side::Right, Control::Gear).unwrap().label, "GEAR\nUP");
        let down = view(&l, &Touch::default(), &Status { gear: Some(false), ..Status::default() });
        assert_eq!(down.get(Side::Right, Control::Gear).unwrap().label, "GEAR\nDOWN");
        // Upright there is no room: the gear is in Aircraft Actions.
        let upright = Layout::new(390.0, 699.0, Insets::default(), Mode::Flight);
        assert!(view(&upright, &Touch::default(), &Status { gear: Some(false), ..Status::default() }).get(Side::Right, Control::Gear).is_none());
    }

    /// A phone upright: every key in two columns over YAW, two cells
    /// long, POWER at the edge; column 1 BRAKE, TRIM LEVEL, VIEW, MORE,
    /// PAUSE from the bottom, column 2 TRIM UP, TRIM DN, FLAPS DN, FLAPS
    /// UP, CENTRE VIEW; no GEAR and no FULL SCREEN, which are in Aircraft
    /// Actions and the pause menu.
    #[test]
    fn upright_the_keys_are_in_two_columns() {
        let upright = Layout::new(390.0, 699.0, Insets::default(), Mode::Flight);
        let all = Status { gear: Some(false), fullscreen_available: true, looking: true, ..Status::default() };
        let v = view(&upright, &Touch::default(), &all);
        let key = |c| v.get(Side::Right, c).unwrap_or_else(|| panic!("{c:?}"));
        let columns = |names: &[Control]| -> Vec<(String, f64)> { names.iter().map(|&c| (key(c).label.clone(), key(c).rect.bottom)).collect() };
        let one = columns(&[Control::Brake, Control::Level, Control::View, Control::Actions, Control::Pause]);
        let two = columns(&[Control::Down, Control::Up, Control::Right, Control::Left, Control::Recenter]);
        assert_eq!(one.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(), ["BRAKE", "LEVEL\nTRIM", "VIEW", "ACTIONS", "PAUSE"]);
        assert_eq!(two.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(), ["TRIM\nUP", "TRIM\nDN", "FLAPS\nDN", "FLAPS\nUP", "CENTRE\nVIEW"]);
        for column in [&one, &two] {
            assert!(column.windows(2).all(|w| w[1].1 < w[0].1), "bottom to top: {column:?}");
        }
        for (a, b) in one.iter().zip(&two) {
            assert!((a.1 - b.1).abs() < 0.01, "a row: {a:?} {b:?}");
        }
        // Column 2 is inward of column 1; YAW spans the two.
        assert!(key(Control::Down).rect.right <= key(Control::Brake).rect.left);
        let yaw = key(Control::Yaw).rect;
        assert!((yaw.left - key(Control::Down).rect.left).abs() < 0.01 && (yaw.right - key(Control::Brake).rect.right).abs() < 0.01);
        assert!(key(Control::Throttle).rect.left >= key(Control::Brake).rect.right);
        assert!(v.get(Side::Right, Control::Gear).is_none() && v.get(Side::Right, Control::Fullscreen).is_none());
    }

    #[test]
    fn more_is_on_while_the_autopilot_holds() {
        let l = layout(Mode::Flight);
        assert!(!view(&l, &Touch::default(), &Status::default()).get(Side::Right, Control::Actions).unwrap().on);
        assert!(view(&l, &Touch::default(), &Status { autopilot: true, ..Status::default() }).get(Side::Right, Control::Actions).unwrap().on);
    }

    #[test]
    fn full_screen_shows_only_where_the_page_can() {
        let l = layout(Mode::Flight);
        let without = view(&l, &Touch::default(), &Status::default());
        assert!(without.get(Side::Right, Control::Fullscreen).is_none());
        let on = view(&l, &Touch::default(), &Status { fullscreen_available: true, fullscreen: true, ..Status::default() });
        assert!(on.get(Side::Right, Control::Fullscreen).unwrap().on);
    }

    #[test]
    fn brake_is_fire_in_combat_and_does_not_steer() {
        let l = layout(Mode::Flight);
        let v = view(&l, &Touch::default(), &Status { duty: Duty::Combat, ..Status::default() });
        let key = v.get(Side::Right, Control::Brake).unwrap();
        assert_eq!(key.label, "FIRE");
        let (x, y) = centre(key.rect);
        let context = crate::touch::Context { duty: Duty::Combat, ..Default::default() };
        let held = moved(&down(&Touch::default(), &l, 1, (x, y), context, &all), &l, 1, (x - 12.0, y));
        let (_, pad, _) = crate::touch::sample(&held, &l, false, 0, 0.0);
        assert_eq!((pad.buttons[0], pad.buttons[6], pad.buttons[7]), (1.0, 0.0, 0.0));
        let keys = crate::Keys::new();
        let inputs = crate::Inputs { keys: &keys, pad: Some(&pad), pad_before: None, duty: Duty::Combat };
        assert!(crate::trigger(&inputs) && !crate::trigger(&inputs.at(Duty::Flight)));
    }

    #[test]
    fn brake_says_park_while_the_parking_brake_is_set() {
        let l = layout(Mode::Flight);
        let parked = view(&l, &Touch::default(), &Status { parked: true, ..Status::default() });
        let b = parked.get(Side::Right, Control::Brake).unwrap();
        assert_eq!((b.label.as_str(), b.on), ("BRAKE\nPARK", true));
        let free = view(&l, &Touch::default(), &Status::default());
        let b = free.get(Side::Right, Control::Brake).unwrap();
        assert_eq!((b.label.as_str(), b.on), ("BRAKE", false));
    }

    #[test]
    fn power_shows_its_setting_beside_its_handle() {
        let l = layout(Mode::Flight);
        let v = view(&l, &Touch::default(), &Status { throttle: 0.6, ..Status::default() });
        let p = v.get(Side::Right, Control::Throttle).unwrap();
        assert_eq!(p.label, "60");
        let Some(Slider::Power { setting, value_top, word }) = &p.slider else { panic!("{p:?}") };
        let handle = p.rect.height() * 0.4;
        assert_eq!((*setting, *word), (60.0, "THROTTLE"));
        assert!((value_top - (handle + 4.0)).abs() < 1e-9, "under the handle: {value_top} {handle}");
        // Idle, the handle at the foot, no room under it: over it.
        let v = view(&l, &Touch::default(), &Status { throttle: 0.0, ..Status::default() });
        let p = v.get(Side::Right, Control::Throttle).unwrap();
        let Some(Slider::Power { value_top, .. }) = &p.slider else { panic!() };
        assert!((value_top - (p.rect.height() - 4.0 - LINE)).abs() < 1e-9, "{value_top}");
    }

    #[test]
    fn yaw_s_knob_follows_the_thumb_to_its_stop_and_lights() {
        let l = layout(Mode::Flight);
        let at = centre(l.rect(Side::Right, Control::Yaw));
        let t = down(&Touch::default(), &l, 1, at, Default::default(), &all);
        let t = moved(&t, &l, 1, (at.0 - 100.0 * l.mm, at.1));
        let v = view(&l, &t, &Status::default());
        let y = v.get(Side::Right, Control::Yaw).unwrap();
        assert_eq!(y.slider, Some(Slider::Yaw { offset: -super::super::PEDAL_TRAVEL * l.mm }));
        assert!(y.lit);
    }

    #[test]
    fn the_stick_s_knob_stays_within_its_ring() {
        let l = layout(Mode::Flight);
        let at = centre(l.pad(Side::Left).unwrap());
        let t = down(&Touch::default(), &l, 1, at, Default::default(), &all);
        let t = moved(&t, &l, 1, (at.0 + 100.0 * l.mm, at.1));
        let v = view(&l, &t, &Status::default());
        let k = v.knob.unwrap();
        assert!(v.ring_touched);
        assert!((k.at.0 - (at.0 + l.stick_travel * l.mm)).abs() < 1e-9 && (k.at.1 - at.1).abs() < 1e-9);
    }

    #[test]
    fn the_way_out_of_a_list_or_menu_is_lit() {
        for (mode, control) in [(Mode::Actions, Control::Actions), (Mode::Menu, Control::Pause), (Mode::Menu, Control::Back)] {
            let v = view(&layout(mode), &Touch::default(), &Status { mode, ..Status::default() });
            assert!(v.get(Side::Right, control).unwrap().lit, "{mode:?} {control:?}");
        }
        assert!(view(&layout(Mode::Menu), &Touch::default(), &Status { mode: Mode::Menu, ..Status::default() }).ring.is_none());
    }

    #[test]
    fn a_held_key_is_down() {
        let l = layout(Mode::Flight);
        let t = down(&Touch::default(), &l, 1, centre(l.rect(Side::Right, Control::Up)), Default::default(), &all);
        let v = view(&l, &t, &Status::default());
        assert!(v.get(Side::Right, Control::Up).unwrap().down);
        assert!(!v.get(Side::Right, Control::Down).unwrap().down);
    }

    #[test]
    fn the_mode_follows_the_page() {
        assert_eq!(mode_of(false, false, false), Mode::Flight);
        assert_eq!(mode_of(false, false, true), Mode::Actions);
        assert_eq!(mode_of(false, true, true), Mode::Menu);
        assert_eq!(mode_of(true, true, false), Mode::Flight);
    }
}
