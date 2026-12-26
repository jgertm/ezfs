//! What every control does, in words: the rows of the help, and the name
//! of the control for each on the device in hand. The names are those of
//! the devices' files (`device`), which the controls themselves are read
//! by, so the two cannot disagree.

use crate::device::{Control, Device, At, Kind, Own, doing, gamepad, keyboard, mouse};
use crate::function::{Duty, Function, active};
use crate::gamepad::Pad;

/// What a row is about, and the functions that do it: in groups, the one
/// that says most first. The first group a device has is named.
pub struct Row {
    pub what: &'static str,
    pub does: &'static [&'static [Function]],
}

const fn row(what: &'static str, does: &'static [&'static [Function]]) -> Row {
    Row { what, does }
}

pub const ROWS: &[Row] = {
    use Function::*;
    &[
        row("pitch (S, stick back: nose up)", &[&[Pitch], &[NoseDown, NoseUp]]),
        row("roll", &[&[Roll], &[RollLeft, RollRight]]),
        row("pan camera horizontally", &[&[LookX], &[LookLeft, LookRight]]),
        row("pan camera vertically", &[&[LookY], &[LookUp, LookDown]]),
        row("close Aircraft Actions", &[&[Back]]),
        row("rudder, nose wheel", &[&[Yaw], &[YawLeft, YawRight]]),
        row("throttle up, down", &[&[Throttle], &[ThrottleDown, ThrottleUp]]),
        row("trim nose down, up", &[&[TrimDown, TrimUp]]),
        row("aileron trim left, right", &[&[RollTrimLeft, RollTrimRight]]),
        row("rudder trim left, right", &[&[YawTrimLeft, YawTrimRight]]),
        row("flaps up a notch", &[&[FlapsUp]]),
        row("flaps down a notch", &[&[FlapsDown]]),
        row("brakes", &[&[Brake]]),
        row("camera: chase / cockpit / ground observer", &[&[Camera]]),
        row("Aircraft Actions (right stick or D-pad select/change, R3 or A apply, B close)", &[&[Actions]]),
        row("autopilot: wings level, altitude hold", &[&[Autopilot]]),
        row("recenter current camera (right stick pans)", &[&[LookAhead]]),
        row("pause", &[&[Pause]]),
        row("trim for level flight", &[&[LevelTrim]]),
        row("start afresh on runway", &[&[StartOnRunway]]),
        row("start on final", &[&[StartInAir]]),
        row("gear up, down", &[&[GearUp, GearDown], &[Gear]]),
        row("airbrake out, in", &[&[AirbrakeOut, AirbrakeIn], &[Airbrake]]),
        row("fuel off, on", &[&[Fuel]]),
        row("position and anticollision lights off, on", &[&[ExteriorLights]]),
        row("landing and taxi lights off, on", &[&[LandingLights]]),
        row("weight and balance", &[&[WeightAndBalance]]),
        row("weather and time of day", &[&[Weather]]),
        row("choose the aircraft", &[&[Aircraft]]),
        row("choose the airport", &[&[Airport]]),
        row("show, hide these keys", &[&[Help]]),
        row("sound off, on", &[&[Sound]]),
        row("set up a gamepad", &[&[SetUpGamepad]]),
        row("full screen on, off", &[&[FullScreen]]),
    ]
};

/// What a row says for a helicopter, where that is something else; None
/// where a helicopter has none of it.
const HELICOPTER: &[(&str, Option<&str>)] = &[
    ("pitch (S, stick back: nose up)", Some("cyclic fore and aft (S, stick back: nose up)")),
    ("roll", Some("cyclic left and right")),
    ("rudder, nose wheel", Some("pedals")),
    ("throttle up, down", Some("collective up, down")),
    ("trim nose down, up", Some("cyclic rests forward, aft")),
    ("aileron trim left, right", Some("cyclic rests left, right")),
    ("rudder trim left, right", Some("pedals rest left, right")),
    ("flaps up a notch", Some("twist grip open")),
    ("flaps down a notch", Some("twist grip closed")),
    ("trim for level flight", Some("cyclic rests where it is")),
    ("autopilot: wings level, altitude hold", None),
    ("brakes", None),
    ("gear up, down", None),
    ("airbrake out, in", None),
    ("pitch, roll", Some("cyclic")),
    ("trim (toward you: nose up)", Some("cyclic rests aft (toward you), forward")),
    ("throttle", Some("collective")),
];

/// Those of Air Combat, before the rest.
pub const COMBAT: &[Row] = &[
    row("fire (on the ground: brakes)", &[&[Function::Fire]]),
    row("next target", &[&[Function::NextTarget]]),
    row("camera: chase / cockpit / locked on the target / ground observer", &[&[Function::Camera]]),
    row("locked view on, off", &[&[Function::LockedView]]),
    row("new round", &[&[Function::NewRound]]),
];

impl Row {
    pub fn functions(&self) -> impl Iterator<Item = Function> {
        self.does.iter().flat_map(|group| group.iter().copied())
    }

    /// Whether combat has a control of the row on a keyboard or a
    /// gamepad, or a row of its own: the row is then gone, on both.
    fn gives_way(&self) -> bool {
        COMBAT.iter().any(|own| own.functions().any(|f| self.functions().any(|g| f == g))) ||
        [keyboard(), gamepad()].iter().flat_map(|d| &d.controls).any(|c| {
            c.does.iter().any(|f| f.is_combat()) && self.functions().any(|f| c.does.contains(&f))
        })
    }
}

/// The rows at a duty.
pub fn rows(duty: Duty) -> impl Iterator<Item = &'static Row> {
    let over = if duty == Duty::Combat { COMBAT } else { &[] };
    over.iter().chain(ROWS.iter().filter(move |row| duty == Duty::Flight || !row.gives_way()))
}

/// What the controls for a row are called: a pair by its two ways,
/// `A3 ↑ ↓`; nothing if there are none.
fn names<'a>(controls: &[&'a Control], row: &Row) -> Option<String> {
    row.does.iter().find_map(|group| {
        let names: Option<Vec<&'a str>> = group.iter().map(|&f| doing(controls.iter().copied(), f).map(|c| c.name.as_str())).collect();
        let names = names?;
        let (&one, &other) = (names.first()?, names.last()?);
        Some(match (one.rsplit_once(' '), other.rsplit_once(' ')) {
            _ if one == other => one.to_string(),
            (Some((control, _)), Some((same, way))) if control == same => format!("{one} {way}"),
            _ => format!("{one} {other}"),
        })
    })
}

/// A row's controls on a keyboard or a gamepad, as its file says it.
pub fn label(device: &Device, row: &Row) -> String {
    let own = || names(&device.controls.iter().collect::<Vec<_>>(), row);
    row.functions().find_map(|f| device.labels.get(&f).cloned()).or_else(own).unwrap_or_default()
}

/// A row's controls on the pad that flies.
fn on_pad(own: &Own, row: &Row) -> String {
    let standard = label(gamepad(), row);
    let controls: Vec<&Control> = own.axes.iter().chain(own.buttons()).copied().collect();
    if own.kind != Kind::Joystick {
        // A throttle beside a gamepad adds its own to the gamepad's.
        let added: Vec<&Control> = own.axes.iter().chain(own.buttons.iter().skip(gamepad().buttons().count())).copied().collect();
        return match names(&added, row) {
            Some(own) => format!("{standard} / {own}"),
            None => standard,
        };
    }
    // A joystick has its own names, and the menus for the rest.
    let hold = || row.functions().any(|f| f == Function::Autopilot).then(|| own.name(Function::Actions).map(|n| format!("hold {n}")))?;
    names(&controls, row).or_else(hold).unwrap_or_else(|| {
        if row.functions().any(|f| f == Function::StartOnRunway) {
            "pause menu".into()
        } else if row.functions().any(|f| doing(&gamepad().controls, f).is_some()) {
            String::new()
        } else if standard.starts_with("X / ") {
            "Aircraft Actions".into()
        } else {
            standard.replacen("Start", own.name(Function::Pause).unwrap_or("Start"), 1)
        }
    })
}

/// The help panel's rows, a cell at a time: keys, what they do, and
/// between the two the control of the pad that flies, if one does. In the
/// words of a `helicopter`, or of an aeroplane.
pub fn help(duty: Duty, pad: Option<&Pad>, helicopter: bool) -> Vec<Vec<String>> {
    let device = rows(duty).map(|r| (label(keyboard(), r), pad.map(|pad| on_pad(&pad.own, r)), r.what.to_string()));
    let mouse = with_mouse(duty).into_iter().map(|(control, what)| (control, pad.map(|_| String::new()), what.to_string()));
    let said = |(keys, pad, what): (String, Option<String>, String)| {
        let other = HELICOPTER.iter().find(|(of, _)| helicopter && *of == what);
        Some((keys, pad, other.map_or(Some(what.as_str()), |(_, says)| *says)?.to_string()))
    };
    device.chain(mouse).filter_map(said).map(|(keys, pad, what)| [Some(keys), pad, Some(what)].into_iter().flatten().collect()).collect()
}

/// The mouse's rows: it has no gamepad column.
fn with_mouse(duty: Duty) -> Vec<(String, &'static str)> {
    let named = |place: fn(&At) -> bool, f: &[Function]| {
        mouse().controls.iter().filter(|c| place(&c.at)).find(|c| active(&c.does, duty).any(|g| f.contains(&g))).map(|c| c.name.clone())
    };
    let button = |f| named(|at| matches!(at, At::Button(_)), &[f]);
    let wheel = |f: &[Function]| named(|at| matches!(at, At::Wheel { .. }), f);
    let look = [doing(&keyboard().controls, Function::Look).map(|c| c.name.clone()), button(Function::Look)];
    let look = look.into_iter().flatten().collect::<Vec<_>>().join(" / ");
    [
        (button(Function::Fire).filter(|_| duty == Duty::Combat), "fire"),
        (Some("click the picture".into()), "fly by mouse"),
        (Some("mouse".into()), "pitch, roll"),
        (button(Function::CentreStick), "centre the stick"),
        (wheel(&[Function::TrimUp, Function::TrimDown]), "trim (toward you: nose up)"),
        (Some(format!("{look} + mouse")), "look"),
        (wheel(&[Function::ThrottleUp, Function::ThrottleDown]), "throttle"),
        (Some("Esc".into()), "let go of the mouse"),
    ]
    .into_iter()
    .filter_map(|(control, what)| Some((control?, what)))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|c| c.to_string()).collect()
    }

    #[test]
    fn help_has_a_gamepad_column_only_with_a_pad() {
        let without = help(Duty::Flight, None, false);
        let with = help(Duty::Flight, Some(&Pad::default()), false);
        assert!(ROWS.iter().all(|r| !label(gamepad(), r).is_empty()), "every action needs a Deck button or menu route");
        assert_eq!(without.len(), ROWS.len() + with_mouse(Duty::Flight).len());
        assert!(without.iter().all(|row| row.len() == 2));
        assert!(with.iter().all(|row| row.len() == 3));
        for row in [
            ["R F", "R1 L1 (tap/hold; double tap full/idle)", "throttle up, down"],
            ["W S / ↑ ↓", "left stick ↕", "pitch (S, stick back: nose up)"],
            ["T G", "d-pad ↑ ↓", "trim nose down, up"],
            ["[ ]", "Aircraft Actions", "aileron trim left, right"],
            ["Shift / right button + mouse", "", "look"],
            ["Shift + wheel", "", "throttle"],
        ] {
            assert!(with.contains(&cells(&row)), "{row:?} is not in {with:?}");
        }
        assert!(without.contains(&cells(&["Space", "brakes"])));
    }

    #[test]
    fn a_helicopter_has_a_collective_and_no_flaps() {
        let aeroplane = help(Duty::Flight, Some(&Pad::default()), false);
        let helicopter = help(Duty::Flight, Some(&Pad::default()), true);
        for (of, says) in HELICOPTER {
            let has = |rows: &[Vec<String>], what: &str| rows.iter().any(|row| row.last().unwrap() == what);
            assert!(has(&aeroplane, of) && !has(&helicopter, of), "{of}");
            assert!(says.is_none_or(|says| has(&helicopter, says)), "{says:?}");
        }
    }

    /// What `COMBAT` takes the place of, and no more.
    #[test]
    fn combat_takes_the_brakes_the_lists_way_out_the_camera_and_the_runway() {
        let in_force: Vec<&str> = rows(Duty::Combat).map(|r| r.what).collect();
        let gone: Vec<&str> = ROWS.iter().map(|r| r.what).filter(|what| !in_force.contains(what)).collect();
        assert_eq!(gone, ["close Aircraft Actions", "brakes", "camera: chase / cockpit / ground observer", "start afresh on runway"]);
        assert_eq!(rows(Duty::Flight).count(), ROWS.len());
        let rows = help(Duty::Combat, Some(&Pad::default()), false);
        assert!(rows.contains(&cells(&["Space", "A", "fire (on the ground: brakes)"])));
        assert!(rows.contains(&cells(&["wheel click", "", "centre the stick"])), "{rows:?}");
        assert!(!rows.iter().any(|row| row.iter().any(|cell| cell == "brakes")), "{rows:?}");
        assert!(!help(Duty::Flight, Some(&Pad::default()), false).iter().flatten().any(|cell| cell.contains("fire")));
    }

    /// Nothing that a file can bind is missing from the help, but for what
    /// a menu and the mouse say themselves.
    #[test]
    fn every_function_has_a_row() {
        let own = [Function::Look, Function::CentreStick];
        for d in crate::device::devices() {
            for f in d.controls.iter().flat_map(|c| &c.does) {
                let told = ROWS.iter().chain(COMBAT).any(|r| r.functions().any(|g| g == *f));
                assert!(told || own.contains(f) || crate::function::MENU.contains(f), "{f:?}");
            }
        }
    }
}
