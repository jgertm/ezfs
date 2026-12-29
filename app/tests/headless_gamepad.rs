//! A gamepad flies the simulator: one in the standard layout, then one
//! that is not, which the setup has to find the layout of. The pads are
//! given as the Gamepad API reports them (`Sim::set_pads`); everything
//! after that is the simulator's own: the setup, the bindings, the
//! controls, the readouts.

use app::native::{hold_clock, skip_clock};
use headless::{json, menu, press};
use input::Pad;
use serde_json::Value;

const QUERY: &str = "?still&date=2026-04-20&time=17:30";
const ODD: &str = "Odd Pad (Vendor: 1234 Product: abcd)";

/// A frame, a sixtieth of a second or more after the one before: a fast
/// machine draws many in less, and the controls move with the time.
fn frames(sim: &mut headless::Sim, n: usize) {
    for _ in 0..n {
        skip_clock(1000.0 / 60.0);
        sim.fly();
    }
}

/// Such frames until `done` says so; panics after `most` of them.
fn until(sim: &mut headless::Sim, most: usize, what: &str, done: impl Fn(&headless::Sim) -> bool) {
    for _ in 0..most {
        if done(sim) {
            return;
        }
        frames(sim, 1);
    }
    panic!("{what}: not after {most} frames");
}

/// The clock is held from here on: how far a stick or a trigger goes is the
/// test's, not the machine's.
fn open(query: &str) -> headless::Sim {
    let mut sim = headless::start(query, headless::SMALL);
    headless::until(&mut sim, 600, "a complete picture", |sim| sim.body("data-settled").as_deref() == Some("true"));
    hold_clock();
    sim
}

fn controls(sim: &headless::Sim) -> Value {
    json(sim, "data-controls")
}

fn flight(sim: &headless::Sim) -> Value {
    json(sim, "data-flight")
}

fn text(sim: &headless::Sim, id: &str) -> String {
    sim.text(id).unwrap_or_default()
}

/// How many cells the first row of the help panel has.
fn help_columns(sim: &headless::Sim) -> usize {
    text(sim, "help-rows").split("</tr>").next().unwrap_or("").matches("<td").count()
}

/// The pad as it is now, to the simulator, and the frames that take it.
fn give(sim: &mut headless::Sim, pad: &mut Pad) {
    pad.timestamp += 1.0;
    sim.set_pads(vec![pad.clone()]);
    frames(sim, 2);
}

/// The standard pad changed by `change`, and given.
fn with(sim: &mut headless::Sim, pad: &mut Pad, change: impl Fn(&mut Pad)) {
    change(pad);
    give(sim, pad);
}

/// A pad the browser does not report in the standard layout, in the
/// style of D-input: sticks on axes 0, 1, 2 and 5, with the left one's
/// second axis the other way up; analogue triggers on axes 3 and 4 that
/// rest at -1 and are buttons 8 and 9 too; the d-pad as a hat on axis 9,
/// with the values Chrome gives one.
fn odd() -> Pad {
    Pad { index: 1, id: ODD.into(), mapping: String::new(), timestamp: 0.0, axes: vec![0.0, 0.0, 0.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 9.0 / 7.0], buttons: vec![0.0; 15], ..Default::default() }
}

/// What the setup asks for, and how the odd pad answers: the axes and
/// buttons held, and the axes' values at rest.
const ANSWERS: &[(&str, &[(usize, f64, f64)], &[usize])] = &[
    ("Push the left stick to the right", &[(0, 1.0, 0.0)], &[]),
    ("Pull the left stick back", &[(1, -1.0, 0.0)], &[]),
    ("Push the right stick to the right", &[(2, 1.0, 0.0)], &[]),
    ("Pull the right stick back", &[(5, 1.0, 0.0)], &[]),
    ("Press the left trigger", &[(3, 1.0, -1.0)], &[8]),
    ("Press the right trigger", &[(4, 1.0, -1.0)], &[9]),
    ("Press the d-pad up", &[(9, -1.0, 9.0 / 7.0)], &[]),
    ("Press the d-pad down", &[(9, 1.0 / 7.0, 9.0 / 7.0)], &[]),
    ("Press the d-pad left", &[(9, 5.0 / 7.0, 9.0 / 7.0)], &[]),
    ("Press the d-pad right", &[(9, -3.0 / 7.0, 9.0 / 7.0)], &[]),
    ("Press the bottom face button", &[], &[1]),
    ("Press the top face button", &[], &[4]),
    ("Press the left face button", &[], &[3]),
    ("Press the Start button", &[], &[11]),
    ("Press the Select button", &[], &[10]),
    ("Press the left shoulder button", &[], &[6]),
    ("Press the right shoulder button", &[], &[7]),
    ("Press the left stick (L3)", &[], &[13]),
    ("Press the right stick (R3)", &[], &[14]),
];

#[test]
fn a_gamepad_flies_the_simulator() {
    let mut sim = open(&format!("{QUERY}&{}", headless::PLAIN));
    let sim = &mut sim;

    // Without a pad: the keys alone in the help panel, no pad named.
    frames(sim, 1);
    assert_eq!(help_columns(sim), 2);
    assert_eq!(text(sim, "pad"), "");

    // A pad appears: named on the HUD, and its controls in the help panel.
    let pad = &mut headless::pad("Fake Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)", "standard");
    give(sim, pad);
    assert_eq!(text(sim, "pad"), "Fake Pad");
    assert_eq!(help_columns(sim), 3);
    let help = text(sim, "help-rows");
    assert!(help.contains("left stick") && help.contains("R2 L2"), "{help}");

    // Left stick flies, right stick looks, trigger yaws and bumper opens power.
    with(sim, pad, |p| {
        p.axes[1] = 1.0;
        p.axes[0] = -1.0;
        p.axes[2] = 1.0;
        p.buttons[7] = 1.0;
        p.buttons[5] = 1.0;
    });
    until(sim, 120, "the pad's controls", |sim| {
        let c = controls(sim);
        c["pitch"] == 1.0 && c["roll"] == -1.0 && c["yaw"] == 1.0 && c["throttle"].as_f64().unwrap() > 0.05
    });
    assert_ne!(text(sim, "thr"), "0");

    // Everything let go of: the stick centres, the throttle stays.
    with(sim, pad, |p| {
        p.axes = vec![0.0; 4];
        p.buttons[7] = 0.0;
        p.buttons[5] = 0.0;
    });
    let left = controls(sim);
    for axis in ["pitch", "roll", "yaw"] {
        assert_eq!(left[axis].as_f64(), Some(0.0), "{axis} in {left}");
    }
    let throttle = left["throttle"].as_f64().expect("a throttle");
    assert!(throttle > 0.05, "{left}");
    frames(sim, 2);
    assert_eq!(controls(sim)["throttle"].as_f64(), Some(throttle));

    // The left bumper closes it again.
    with(sim, pad, |p| p.buttons[4] = 1.0);
    until(sim, 600, "the throttle closed", |sim| controls(sim)["throttle"] == 0.0);
    with(sim, pad, |p| p.buttons[4] = 0.0);

    // The bottom button holds the brakes; the d-pad trims, up for nose down.
    with(sim, pad, |p| {
        p.buttons[0] = 1.0;
        p.buttons[12] = 1.0;
    });
    until(sim, 60, "the brakes", |sim| text(sim, "brake") == "BRAKES");
    until(sim, 60, "the trim", |sim| controls(sim)["trim"].as_f64().unwrap() < 0.0);
    with(sim, pad, |p| {
        p.buttons[0] = 0.0;
        p.buttons[12] = 0.0;
    });
    until(sim, 60, "the brakes let go", |sim| text(sim, "brake").is_empty());

    the_right_stick_works_the_list(sim, pad);

    // Start pauses, once for as long as it is held, and again resumes.
    with(sim, pad, |p| p.buttons[9] = 1.0);
    assert_eq!(menu(sim), "Paused");
    frames(sim, 3);
    assert_eq!(menu(sim), "Paused");
    with(sim, pad, |p| p.buttons[9] = 0.0);
    assert_eq!(menu(sim), "Paused");
    with(sim, pad, |p| p.buttons[9] = 1.0);
    until(sim, 600, "the flight resumed", |sim| menu(sim).is_empty());
    with(sim, pad, |p| p.buttons[9] = 0.0);

    // Unplugged: gone from the HUD and from the help panel.
    sim.set_pads(vec![]);
    until(sim, 60, "no pad named", |sim| text(sim, "pad").is_empty());
    assert_eq!(help_columns(sim), 2);

    an_unknown_pad_is_set_up(sim);
    let saved = sim.layout(ODD).expect("the layout is kept");

    // With the address opened again the layout is still there, and
    // `?pad` shows the pad as it is reported.
    sim.set_scene(&format!("{QUERY}&{}&pad", headless::PLAIN)).expect("the scene");
    headless::until(sim, 600, "a complete picture", |sim| sim.body("data-settled").as_deref() == Some("true"));
    sim.set_layout(ODD, &saved);
    let pad = &mut odd();
    pad.axes[5] = 0.126;
    pad.buttons[7] = 1.0;
    sim.set_pads(vec![pad.clone()]);
    until(sim, 60, "the pad with its layout", |sim| text(sim, "pad") == "Odd Pad · your layout");
    until(sim, 60, "the pad as reported", |sim| text(sim, "pad-raw").contains("7 (1.00)"));
    let readout = text(sim, "pad-raw");
    for part in [
        "pad 1: Odd Pad (Vendor: 1234 Product: abcd)",
        "mapping: \"\" · layout: set up here",
        "axes (10): 0:+0.00  1:+0.00  2:+0.00  3:-1.00  4:-1.00  5:+0.13  6:+0.00  7:+0.00  8:+0.00  9:+1.29",
        "buttons down, of 15: 7 (1.00)",
        "saved layout: {\"axes\":[{\"axis\":0,\"invert\":false},{\"axis\":1,\"invert\":true}",
    ] {
        assert!(readout.contains(part), "{part} is not in:\n{readout}");
    }

    // M and Backspace forget the layout, and the pad no longer flies.
    press(sim, "KeyM", "m");
    until(sim, 60, "the setup's offer to forget", |sim| text(sim, "setup").contains("delete the saved layout"));
    press(sim, "Backspace", "Backspace");
    until(sim, 60, "the layout unknown", |sim| text(sim, "pad").contains("layout unknown"));
    assert_eq!(text(sim, "setup"), "");
    assert_eq!(sim.layout(ODD), None);
}

/// A pad of unknown layout does not fly; the setup finds its layout by
/// asking, and then it does.
fn an_unknown_pad_is_set_up(sim: &mut headless::Sim) {
    let rest = odd();
    let pad = &mut odd();
    let show = |sim: &mut headless::Sim, pad: &Pad| {
        sim.set_pads(vec![pad.clone()]);
        frames(sim, 2);
    };
    show(sim, pad);
    until(sim, 60, "the pad named", |sim| text(sim, "pad") == "Odd Pad: layout unknown · M sets it up");
    // Stirred, it moves nothing and commands nothing.
    let before = controls(sim);
    pad.axes.fill(1.0);
    pad.buttons.fill(1.0);
    show(sim, pad);
    frames(sim, 1);
    *pad = rest.clone();
    show(sim, pad);
    assert_eq!(controls(sim), before);
    assert_eq!(text(sim, "warning"), "");
    assert_eq!(help_columns(sim), 2);

    // The setup asks for each control the bindings use; the pad answers,
    // except for one that is skipped.
    press(sim, "KeyM", "m");
    until(sim, 60, "the setup's first question", |sim| text(sim, "setup").starts_with("Set up Odd Pad · 1 / 20"));
    let mut asked = 0;
    loop {
        let question = text(sim, "setup");
        if question.is_empty() {
            break;
        }
        asked += 1;
        assert!(asked <= 20, "the setup does not end: {question}");
        if question.contains("Press the right face button") {
            press(sim, "Enter", "Enter");
        } else {
            let (_, axes, buttons) = ANSWERS.iter().find(|(ask, _, _)| question.contains(ask)).unwrap_or_else(|| panic!("no answer to: {question}"));
            for (axis, held, _) in *axes {
                pad.axes[*axis] = *held;
            }
            for b in *buttons {
                pad.buttons[*b] = 1.0;
            }
            show(sim, pad);
            *pad = rest.clone();
            show(sim, pad);
        }
        until(sim, 120, "the next question", |sim| text(sim, "setup") != question);
    }
    assert_eq!(asked, 20);
    until(sim, 60, "the pad with its layout", |sim| text(sim, "pad") == "Odd Pad · your layout");
    assert_eq!(help_columns(sim), 3);
    assert!(sim.layout(ODD).is_some());

    // And now it flies: stick back and left, the right trigger about
    // half way. Not at exactly 0, which is what a browser reports for
    // an axis it has not seen move, and is read as a trigger at rest.
    pad.axes[1] = -1.0;
    pad.axes[0] = -1.0;
    pad.axes[4] = 0.1;
    pad.buttons[7] = 1.0;
    show(sim, pad);
    until(sim, 120, "the odd pad's controls", |sim| {
        let c = controls(sim);
        let yaw = c["yaw"].as_f64().unwrap();
        c["pitch"] == 1.0 && c["roll"] == -1.0 && yaw > 0.25 && yaw < 0.35 && c["throttle"].as_f64().unwrap() > 0.02
    });
    // The trigger at its rest of -1 is let go of; its button is not the throttle.
    *pad = rest.clone();
    show(sim, pad);
    let throttle = controls(sim)["throttle"].as_f64().expect("a throttle");
    frames(sim, 2);
    let left = controls(sim);
    assert_eq!(left["throttle"].as_f64(), Some(throttle));
    assert_eq!((left["pitch"].as_f64(), left["roll"].as_f64()), (Some(0.0), Some(0.0)));
    // The hat trims, up for nose down, and at rest does nothing; a button brakes.
    let trim = left["trim"].as_f64().expect("a trim");
    pad.axes[9] = -1.0;
    pad.buttons[1] = 1.0;
    show(sim, pad);
    until(sim, 60, "the trim", |sim| controls(sim)["trim"].as_f64().unwrap() < trim);
    until(sim, 60, "the brakes", |sim| text(sim, "brake") == "BRAKES");
    *pad = rest.clone();
    show(sim, pad);
    let trim = controls(sim)["trim"].as_f64();
    frames(sim, 2);
    assert_eq!(controls(sim)["trim"].as_f64(), trim);
    // R3 recenters the camera and leaves the flight's trims alone.
    let roll_trim = controls(sim)["roll_trim"].as_f64();
    pad.buttons[14] = 1.0;
    show(sim, pad);
    assert_eq!(controls(sim)["roll_trim"].as_f64(), roll_trim);
    pad.buttons[14] = 0.0;
    show(sim, pad);
    // Start, where this pad has it, pauses.
    pad.buttons[11] = 1.0;
    show(sim, pad);
    assert_eq!(menu(sim), "Paused");
    pad.buttons[11] = 0.0;
    show(sim, pad);
}

/// The Aircraft Actions list, opened by the left face button, worked by
/// the right stick while the left stick flies: the stick moves the row,
/// R3 applies it, and the view moves neither then nor after the list is
/// closed with the stick still over, until the stick is let go.
fn the_right_stick_works_the_list(sim: &mut headless::Sim, pad: &mut Pad) {
    // A tap: the list opens as the button comes up (held, the button
    // is the autopilot's).
    with(sim, pad, |p| p.buttons[2] = 1.0);
    with(sim, pad, |p| p.buttons[2] = 0.0);
    until(sim, 60, "the list open", |sim| flight(sim)["actions"] == true);
    let view = flight(sim)["look"].clone();
    // The left stick held over: it flies the whole time.
    with(sim, pad, |p| p.axes[0] = -1.0);
    until(sim, 60, "the roll", |sim| controls(sim)["roll"] == -1.0);
    // Down a row at a time to the fuel's, the stick pushed and let go.
    for _ in 0..10 {
        let row = flight(sim)["actions_row"].clone();
        if row == "Fuel" {
            break;
        }
        with(sim, pad, |p| p.axes[3] = 1.0);
        until(sim, 60, "the next row", |sim| flight(sim)["actions_row"] != row);
        with(sim, pad, |p| p.axes[3] = 0.0);
    }
    assert_eq!(flight(sim)["actions_row"], "Fuel");
    assert_eq!(controls(sim)["roll"].as_f64(), Some(-1.0));
    // R3 on it: the fuel off.
    assert_eq!(controls(sim)["cutoff"], false);
    with(sim, pad, |p| p.buttons[11] = 1.0);
    until(sim, 60, "the fuel off", |sim| controls(sim)["cutoff"] == true);
    with(sim, pad, |p| p.buttons[11] = 0.0);
    // Right, on a switch: on, as it says.
    with(sim, pad, |p| p.axes[2] = 1.0);
    until(sim, 60, "the fuel on", |sim| controls(sim)["cutoff"] == false);
    assert_eq!(flight(sim)["look"], view, "the view moved with the list open");
    // B closes it with the stick still over: the view waits.
    with(sim, pad, |p| p.buttons[1] = 1.0);
    until(sim, 60, "the list closed", |sim| flight(sim)["actions"] == false);
    with(sim, pad, |p| p.buttons[1] = 0.0);
    frames(sim, 5);
    assert_eq!(flight(sim)["look"], view, "the view jumped as the list closed");
    // Let go and pushed again, it looks.
    with(sim, pad, |p| {
        p.axes[2] = 0.0;
        p.axes[0] = 0.0;
    });
    with(sim, pad, |p| p.axes[2] = 1.0);
    let before = view[0].as_f64().unwrap();
    until(sim, 60, "the view turned", |sim| flight(sim)["look"][0].as_f64().unwrap() > before);
    with(sim, pad, |p| p.axes[2] = 0.0);
}
