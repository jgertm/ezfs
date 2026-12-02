//! Setting a gamepad up: finding its layout by asking.
//!
//! The page asks for each control the bindings use, one at a time ("push
//! the left stick to the right, and let go"), and feeds a snapshot of
//! the pad, as the browser reports it, to `advance` every frame. What
//! moved while a control was asked for is that control. At the end
//! `layout` is the pad's `Layout`, which the page saves.
//!
//! A control is taken when it has been let go of again, not when it
//! first moves. That way the pad is at rest when the next one is asked
//! for, and where an axis rests is seen rather than assumed: an analogue
//! trigger rests at -1 on many pads, a hat far from 0, and browsers
//! report 0 for an axis that has not moved yet whatever it rests at.

use std::collections::{BTreeMap, BTreeSet};

use crate::bindings::{BINDINGS, PadInput};
use crate::gamepad::{PRESSED, Pad, name};
use crate::layout::{Layout, Source, Stick, finite};

/// A control of the standard layout, by its number there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    /// A stick axis, asked for in its positive direction: right, or back.
    Axis(usize),
    Button(usize),
}

/// How the page asks for each axis and button of the standard layout.
const AXES: [&str; 4] = [
    "Push the left stick to the right",
    "Pull the left stick back, toward you",
    "Push the right stick to the right",
    "Pull the right stick back, toward you",
];
const BUTTONS: [&str; 17] = [
    "Press the bottom face button",
    "Press the right face button",
    "Press the left face button",
    "Press the top face button",
    "Press the left shoulder button (L1)",
    "Press the right shoulder button (R1)",
    "Press the left trigger (L2) all the way",
    "Press the right trigger (R2) all the way",
    "Press select (back, minus)",
    "Press start (menu, plus)",
    "Press the left stick in",
    "Press the right stick in",
    "Press the d-pad up",
    "Press the d-pad down",
    "Press the d-pad left",
    "Press the d-pad right",
    "Press home",
];

/// One thing the setup asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub control: Control,
    /// What to do, and what the simulator uses the control for.
    pub ask: &'static str,
    pub what: &'static str,
}

/// Everything the bindings use, in the table's order.
pub fn steps() -> Vec<Step> {
    let step = |control, what| Step {
        control,
        ask: match control {
            Control::Axis(axis) => AXES.get(axis).copied().unwrap_or("Move that axis"),
            Control::Button(button) => BUTTONS.get(button).copied().unwrap_or("Press that button"),
        },
        what,
    };
    BINDINGS
        .iter()
        .flat_map(|binding| {
            let controls = match binding.pad {
                Some(PadInput::Axis(axis)) => vec![Control::Axis(axis)],
                Some(PadInput::Buttons { positive, negative }) => {
                    vec![Control::Button(positive), Control::Button(negative)]
                }
                Some(PadInput::Button(button)) => vec![Control::Button(button)],
                None => vec![],
            };
            controls.into_iter().map(move |control| step(control, binding.what))
        })
        .collect()
}

/// What moved on the pad, in the pad's own numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Raw {
    Button(usize),
    /// An axis, where it rests and where it was taken to.
    Axis { axis: usize, rest: f64, full: f64 },
}

/// An axis this far from where it was, of its travel of 2, has moved. A
/// stick brushed while a button is pressed stays under it; one step of a
/// hat, 4/7 between neighbouring directions in Chrome, is over it.
const MOVED: f64 = 0.4;

/// An axis that changed less than this since the last snapshot is still.
const STILL: f64 = 0.02;

/// An axis that is away from where it was.
#[derive(Clone, Debug, Default, PartialEq)]
struct Excursion {
    /// Its values while away.
    samples: Vec<f64>,
    /// The least and the greatest value it has had since it left.
    low: f64,
    high: f64,
    /// For how many snapshots it has not moved.
    still_for: u32,
    /// Where it came to rest afterwards.
    rest: Option<f64>,
}

impl Excursion {
    /// Whether the axis has been well to both sides of 0 after starting
    /// from exactly 0. That is an axis the browser had not seen move: it
    /// reported 0, whatever the axis rested at, and the first movement
    /// showed where it really was. A trigger that rests at -1 and has
    /// never been touched goes 0, -1, up to +1 while pressed, and back
    /// to -1. Where it started says nothing of where it rests.
    fn was_unseen(&self, base: f64) -> bool {
        base == 0.0 && self.low < -MOVED && self.high > MOVED
    }
}

/// How many snapshots an axis that was unseen has to hold still for
/// before that is taken for its rest: longer than anyone holds a trigger
/// down who was asked to press it and let go, about three quarters of a
/// second.
const SETTLED: u32 = 45;

/// A setup under way.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    /// The pad being set up: the browser's id and number for it.
    pub id: String,
    pub index: u32,
    pub steps: Vec<Step>,
    /// What was found for the steps so far; `None` for one skipped.
    pub found: Vec<Option<Raw>>,
    /// The step that already has what was just offered for this one.
    pub clash: Option<usize>,
    /// The pad when the current step began.
    base_axes: Vec<f64>,
    base_buttons: Vec<bool>,
    /// What has left that since.
    moved: BTreeMap<usize, Excursion>,
    pressed: BTreeSet<usize>,
    /// The axes a snapshot ago.
    last_axes: Vec<f64>,
}

fn axes(pad: &Pad) -> Vec<f64> {
    pad.axes.iter().map(|&value| finite(value)).collect()
}

fn buttons(pad: &Pad) -> Vec<bool> {
    pad.buttons.iter().map(|&value| value > PRESSED).collect()
}

/// Starts setting up `pad`, as the browser reports it, at rest.
pub fn begin(pad: &Pad) -> Setup {
    Setup {
        id: pad.id.clone(),
        index: pad.index,
        steps: steps(),
        found: Vec::new(),
        clash: None,
        base_axes: axes(pad),
        base_buttons: buttons(pad),
        moved: BTreeMap::new(),
        pressed: BTreeSet::new(),
        last_axes: axes(pad),
    }
}

/// Begins the current step again, from the pad as it is.
fn afresh(setup: Setup, pad: &Pad) -> Setup {
    Setup {
        base_axes: axes(pad),
        base_buttons: buttons(pad),
        moved: BTreeMap::new(),
        pressed: BTreeSet::new(),
        last_axes: axes(pad),
        ..setup
    }
}

impl Setup {
    /// Whether every step has been answered or skipped.
    pub fn done(&self) -> bool {
        self.found.len() >= self.steps.len()
    }
}

/// Where an excursion went: the value it was taken to.
///
/// A stick or a trigger sweeps through its travel, and its far end is
/// what counts. A hat jumps between a few values; a thumb rolling onto
/// the d-pad may touch a diagonal on the way, which can lie further from
/// rest than the direction meant, so there the value held longest wins.
fn extent(samples: &[f64], base: f64) -> f64 {
    let far = |a: &f64, b: &f64| (a - base).abs().total_cmp(&(b - base).abs());
    let bin = |value: f64| (value * 20.0).round() as i64;
    let mut held: BTreeMap<i64, (usize, f64)> = BTreeMap::new();
    for &sample in samples {
        let entry = held.entry(bin(sample)).or_insert((0, sample));
        entry.0 += 1;
    }
    if held.len() <= 2 {
        let most = held.values().map(|(count, _)| *count).max().unwrap_or(0);
        let longest = held.values().filter(|(count, _)| *count == most).map(|(_, value)| *value);
        longest.max_by(far).unwrap_or(base)
    } else {
        samples.iter().copied().max_by(far).unwrap_or(base)
    }
}

/// Whether two answers are the same control: the same button, or the
/// same axis taken the same way. The four directions of a hat are one
/// axis taken to four places.
fn same(a: &Raw, b: &Raw) -> bool {
    match (a, b) {
        (Raw::Button(a), Raw::Button(b)) => a == b,
        (Raw::Axis { axis: a, full: to_a, .. }, Raw::Axis { axis: b, full: to_b, .. }) => {
            a == b && (to_a - to_b).abs() < MOVED / 2.0
        }
        _ => false,
    }
}

/// Takes one more snapshot of the pad, as the browser reports it.
///
/// A step is answered by whatever left its place and came back: for a
/// stick axis, the axis that went furthest; for a button, likewise an
/// axis if one moved, and otherwise the button that went down. An axis
/// goes before a button because a trigger or d-pad that is reported as
/// both says more as an axis. The axes of sticks already found are not
/// buttons, so a stick leaned on while a button is pressed is not taken
/// for it. An answer already given to an earlier step is refused, and
/// `clash` says to which.
pub fn advance(setup: Setup, pad: &Pad) -> Setup {
    if setup.done() {
        return setup;
    }
    let mut setup = setup;
    let now = axes(pad);
    let down = buttons(pad);
    // A trigger that is a button as well is not let go of while the
    // button is down, wherever its axis is holding still.
    let holding = setup.pressed.iter().any(|&button| down.get(button).copied().unwrap_or(false))
        || down.iter().enumerate().any(|(button, down)| *down && !setup.base_buttons.get(button).copied().unwrap_or(false));
    for (axis, &value) in now.iter().enumerate() {
        let base = setup.base_axes.get(axis).copied().unwrap_or(0.0);
        let still = (value - setup.last_axes.get(axis).copied().unwrap_or(value)).abs() < STILL;
        let away = (value - base).abs() > MOVED;
        match setup.moved.get_mut(&axis) {
            Some(excursion) if excursion.rest.is_none() => {
                excursion.low = excursion.low.min(value);
                excursion.high = excursion.high.max(value);
                excursion.still_for = if still { excursion.still_for + 1 } else { 0 };
                let full = extent(&excursion.samples, base);
                if excursion.was_unseen(base) {
                    // Its rest is where it stays once it is let go of.
                    if excursion.still_for >= SETTLED && !holding {
                        excursion.rest = Some(value);
                    }
                } else if (value - full).abs() > (full - base).abs() / 2.0 {
                    // Back, or at least half of the way and staying there.
                    excursion.rest = still.then_some(value);
                } else if away && excursion.samples.len() < 4096 {
                    excursion.samples.push(value);
                }
            }
            Some(_) => {}
            None if away => {
                let moved = Excursion { samples: vec![value], low: value, high: value, still_for: 0, rest: None };
                setup.moved.insert(axis, moved);
            }
            None => {}
        }
    }
    for (button, _) in down.iter().enumerate().filter(|(_, down)| **down) {
        if !setup.base_buttons.get(button).copied().unwrap_or(false) {
            setup.pressed.insert(button);
        }
    }
    setup.last_axes = now;

    let nothing = setup.moved.is_empty() && setup.pressed.is_empty();
    let let_go = setup.moved.values().all(|excursion| excursion.rest.is_some())
        && setup.pressed.iter().all(|&button| !down.get(button).copied().unwrap_or(false));
    if nothing || !let_go {
        return setup;
    }

    let step = setup.found.len();
    let sticks: Vec<usize> = setup
        .found
        .iter()
        .zip(&setup.steps)
        .filter_map(|(found, step)| match (found, step.control) {
            (Some(Raw::Axis { axis, .. }), Control::Axis(_)) => Some(*axis),
            _ => None,
        })
        .collect();
    let for_button = matches!(setup.steps[step].control, Control::Button(_));
    let axis = setup
        .moved
        .iter()
        .filter(|(axis, _)| !(for_button && sticks.contains(axis)))
        .map(|(&axis, excursion)| {
            let base = setup.base_axes.get(axis).copied().unwrap_or(0.0);
            let rest = excursion.rest.unwrap_or(base);
            // An axis that was unseen went to the end of its travel
            // that is furthest from where it turned out to rest.
            let full = if excursion.was_unseen(base) {
                if (excursion.high - rest).abs() > (excursion.low - rest).abs() { excursion.high } else { excursion.low }
            } else {
                extent(&excursion.samples, base)
            };
            (Raw::Axis { axis, rest, full }, (full - rest).abs().max((full - base).abs()))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(raw, _)| raw);
    let button = setup.pressed.first().map(|&button| Raw::Button(button));
    let answer = if for_button { axis.or(button) } else { axis };

    let clash = answer
        .as_ref()
        .and_then(|answer| setup.found.iter().position(|found| found.as_ref().is_some_and(|found| same(found, answer))));
    match answer {
        Some(answer) if clash.is_none() => {
            setup.found.push(Some(answer));
            setup.clash = None;
        }
        // Something else was touched, or something already taken: ask again.
        _ => setup.clash = clash,
    }
    afresh(setup, pad)
}

/// Leaves the current step's control out of the layout.
pub fn skip(setup: Setup, pad: &Pad) -> Setup {
    if setup.done() {
        return setup;
    }
    let mut setup = setup;
    setup.found.push(None);
    setup.clash = None;
    afresh(setup, pad)
}

/// The layout a setup has found so far.
pub fn layout(setup: &Setup) -> Layout {
    let mut layout = Layout { axes: vec![None; 4], buttons: vec![None; 17] };
    let mut on_axes: Vec<(usize, usize, f64, f64)> = Vec::new();
    for (step, found) in setup.steps.iter().zip(&setup.found) {
        match (step.control, found) {
            (Control::Axis(standard), Some(Raw::Axis { axis, rest, full })) if standard < layout.axes.len() => {
                layout.axes[standard] = Some(Stick { axis: *axis, invert: full < rest });
            }
            (Control::Button(standard), Some(raw)) if standard < layout.buttons.len() => {
                layout.buttons[standard] = Some(match *raw {
                    Raw::Button(button) => Source::Button(button),
                    Raw::Axis { axis, rest, full } => {
                        on_axes.push((standard, axis, rest, full));
                        Source::Axis { axis, rest, full }
                    }
                });
            }
            _ => {}
        }
    }
    // Buttons on one axis, all to the same side of where it rests, are
    // the directions of a hat: an axis from rest to one of them passes
    // the others, so each is pressed at its own value and nowhere else.
    for &(standard, axis, rest, full) in &on_axes {
        let mut directions: Vec<f64> = on_axes
            .iter()
            .filter(|other| other.1 == axis && (other.3 - other.2).signum() == (full - rest).signum())
            .map(|other| other.3)
            .collect();
        if directions.len() < 2 {
            continue;
        }
        directions.sort_by(f64::total_cmp);
        let gaps: Vec<f64> = directions.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let narrowest = gaps.iter().copied().fold(f64::INFINITY, f64::min);
        let step = gaps.iter().sum::<f64>() / gaps.len() as f64;
        // All four directions, evenly spaced: the diagonals lie half way
        // between neighbours, and the one between the last and the first
        // direction half a step past either end.
        let even = directions.len() == 4 && gaps.iter().all(|gap| (gap - step).abs() < step / 4.0);
        let at = if even {
            let (first, last) = (directions[0], directions[3]);
            let mut at = vec![full, full - step / 2.0, full + step / 2.0];
            if full == first {
                at.push(last + step / 2.0);
            }
            if full == last {
                at.push(first - step / 2.0);
            }
            at
        } else {
            vec![full]
        };
        let within = if even { step / 6.0 } else { narrowest / 4.0 };
        layout.buttons[standard] = Some(Source::Hat { axis, at, within });
    }
    layout
}

/// What the page shows while a pad is being set up. `saved`: whether the
/// pad has a saved layout that could be forgotten.
pub fn panel(setup: &Setup, saved: bool) -> String {
    let Some(step) = setup.steps.get(setup.found.len()) else {
        return String::new();
    };
    let clash = setup
        .clash
        .and_then(|clash| setup.steps.get(clash))
        .map(|other| format!("That one is already taken: \"{}\". Another?\n", other.ask))
        .unwrap_or_default();
    let forget = if saved { " · Backspace forgets the saved layout" } else { "" };
    format!(
        "Setting up {} · {} of {}\n{}, and let go.\nfor: {}\n{clash}View+A skips · View+B cancels · View+X forgets · Enter skips this one · Esc cancels{forget}",
        name(&setup.id),
        setup.found.len() + 1,
        setup.steps.len(),
        step.ask,
        step.what,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::apply;

    /// A hat's values in Chrome, clockwise from up, and at rest.
    const HAT: [f64; 8] = [-1.0, -5.0 / 7.0, -3.0 / 7.0, -1.0 / 7.0, 1.0 / 7.0, 3.0 / 7.0, 5.0 / 7.0, 1.0];
    const HAT_REST: f64 = 9.0 / 7.0;

    /// A pad in the style of D-input: the sticks on axes 0, 1, 2 and 5,
    /// analogue triggers on 3 and 4 that rest at -1 and are buttons 8
    /// and 9 as well, the d-pad as a hat on axis 9.
    fn resting() -> Pad {
        let mut axes = vec![0.0; 10];
        (axes[3], axes[4], axes[9]) = (-1.0, -1.0, HAT_REST);
        Pad {
            index: 2,
            id: "Odd Pad (Vendor: 1234 Product: abcd)".into(),
            axes,
            buttons: vec![0.0; 15],
            ..Pad::default()
        }
    }

    fn with(axes: &[(usize, f64)], buttons: &[usize]) -> Pad {
        let mut pad = resting();
        for &(axis, value) in axes {
            pad.axes[axis] = value;
        }
        for &button in buttons {
            pad.buttons[button] = 1.0;
        }
        pad
    }

    /// Holds a control for a few snapshots and lets go of it.
    fn act(setup: Setup, held: &Pad) -> Setup {
        let snapshots = [held, held, held, &resting(), &resting()];
        snapshots.into_iter().fold(setup, advance)
    }

    /// The step being asked for.
    fn asked(setup: &Setup) -> Control {
        setup.steps[setup.found.len()].control
    }

    /// Answers every step the way the pad of `resting` would.
    fn walk_through() -> Setup {
        let mut setup = begin(&resting());
        while !setup.done() {
            let held = match asked(&setup) {
                Control::Axis(0) => with(&[(0, 1.0)], &[]),
                // Up is positive on this pad's left stick: back is -1.
                Control::Axis(1) => with(&[(1, -1.0)], &[]),
                Control::Axis(2) => with(&[(2, 1.0)], &[]),
                Control::Axis(3) => with(&[(5, 1.0)], &[]),
                Control::Button(6) => with(&[(3, 1.0)], &[8]),
                Control::Button(7) => with(&[(4, 1.0)], &[9]),
                Control::Button(12) => with(&[(9, HAT[0])], &[]),
                Control::Button(13) => with(&[(9, HAT[4])], &[]),
                Control::Button(14) => with(&[(9, HAT[6])], &[]),
                Control::Button(15) => with(&[(9, HAT[2])], &[]),
                Control::Button(0) => with(&[], &[1]),
                Control::Button(3) => with(&[], &[4]),
                Control::Button(9) => with(&[], &[11]),
                Control::Button(8) => with(&[], &[10]),
                Control::Button(2) => with(&[], &[3]),
                Control::Button(1) => with(&[], &[0]),
                Control::Button(4) => with(&[], &[6]),
                Control::Button(5) => with(&[], &[7]),
                Control::Button(10) => with(&[], &[12]),
                Control::Button(11) => with(&[], &[13]),
                other => panic!("{other:?} is not asked for by the bindings this test knows"),
            };
            let before = setup.found.len();
            setup = act(setup, &held);
            assert_eq!(setup.found.len(), before + 1, "{:?}", setup.steps[before]);
        }
        setup
    }

    #[test]
    fn every_bound_control_is_asked_for_once() {
        let steps = steps();
        let bound: usize = BINDINGS
            .iter()
            .map(|binding| match binding.pad {
                Some(PadInput::Buttons { .. }) => 2,
                Some(_) => 1,
                None => 0,
            })
            .sum();
        assert_eq!(steps.len(), bound);
        for (i, step) in steps.iter().enumerate() {
            assert!(steps[i + 1..].iter().all(|other| other.control != step.control));
        }
        assert_eq!(steps[0].control, Control::Axis(1));
        assert_eq!(steps[0].ask, "Pull the left stick back, toward you");
    }

    #[test]
    fn a_walk_through_finds_the_layout() {
        let layout = layout(&walk_through());
        assert_eq!(layout.axes[0], Some(Stick { axis: 0, invert: false }));
        assert_eq!(layout.axes[1], Some(Stick { axis: 1, invert: true }));
        assert_eq!(layout.axes[2], Some(Stick { axis: 2, invert: false }));
        assert_eq!(layout.axes[3], Some(Stick { axis: 5, invert: false }));
        // The triggers are the axes, from where they rest, not the buttons.
        assert_eq!(layout.buttons[6], Some(Source::Axis { axis: 3, rest: -1.0, full: 1.0 }));
        assert_eq!(layout.buttons[7], Some(Source::Axis { axis: 4, rest: -1.0, full: 1.0 }));
        assert_eq!(layout.buttons[0], Some(Source::Button(1)));
        assert_eq!(layout.buttons[9], Some(Source::Button(11)));
        assert_eq!(layout.buttons[4], Some(Source::Button(6)));
        assert_eq!(layout.buttons[10], Some(Source::Button(12)));
        // Nothing is bound to home, so it is not asked for.
        assert_eq!(layout.buttons[16], None);

        // And the pad reads as a standard one.
        let pad = apply(&layout, &with(&[(1, -0.5), (0, 0.25), (4, 0.5), (9, HAT[0])], &[1, 10]));
        assert_eq!(pad.axes, [0.25, 0.5, 0.0, 0.0]);
        assert_eq!((pad.buttons[6], pad.buttons[7]), (0.0, 0.75));
        assert_eq!((pad.buttons[12], pad.buttons[13]), (1.0, 0.0));
        assert_eq!((pad.buttons[0], pad.buttons[8], pad.buttons[9]), (1.0, 1.0, 0.0));
        let rest = apply(&layout, &resting());
        assert!(rest.axes.iter().chain(&rest.buttons).all(|&value| value == 0.0), "{rest:?}");
    }

    /// A setup that asks for the four directions of the d-pad and nothing else.
    fn d_pad() -> Setup {
        let step = |button| Step { control: Control::Button(button), ask: BUTTONS[button], what: "" };
        Setup { steps: vec![step(12), step(13), step(14), step(15)], ..begin(&resting()) }
    }

    #[test]
    fn a_hat_gives_four_directions_and_their_diagonals() {
        let mut setup = d_pad();
        for direction in [0, 4, 6, 2] {
            setup = act(setup, &with(&[(9, HAT[direction])], &[]));
        }
        assert!(setup.done());
        let layout = layout(&setup);
        let pressed = |value: f64| {
            let pad = apply(&layout, &with(&[(9, value)], &[]));
            [pad.buttons[12], pad.buttons[13], pad.buttons[14], pad.buttons[15]].map(|b| b == 1.0)
        };
        // Up, down, left, right, as f32 would carry them.
        let exact = |i: usize| HAT[i] as f32 as f64;
        assert_eq!(pressed(exact(0)), [true, false, false, false]);
        assert_eq!(pressed(exact(1)), [true, false, false, true]);
        assert_eq!(pressed(exact(2)), [false, false, false, true]);
        assert_eq!(pressed(exact(3)), [false, true, false, true]);
        assert_eq!(pressed(exact(4)), [false, true, false, false]);
        assert_eq!(pressed(exact(5)), [false, true, true, false]);
        assert_eq!(pressed(exact(6)), [false, false, true, false]);
        assert_eq!(pressed(exact(7)), [true, false, true, false]);
        assert_eq!(pressed(HAT_REST as f32 as f64), [false; 4]);
        assert_eq!(pressed(0.0), [false; 4]);
    }

    #[test]
    fn a_diagonal_touched_on_the_way_is_not_the_direction() {
        // Rolling onto "right" over "up and right", which is further from rest.
        let (diagonal, right) = (with(&[(9, HAT[1])], &[]), with(&[(9, HAT[2])], &[]));
        let snapshots = [&diagonal, &right, &right, &right, &resting(), &resting()];
        let setup = snapshots.into_iter().fold(d_pad(), advance);
        assert_eq!(setup.found, [Some(Raw::Axis { axis: 9, rest: HAT_REST, full: HAT[2] })]);
    }

    #[test]
    fn a_d_pad_on_two_axes_stays_two_axes() {
        // Axes 6 and 7, at rest in the middle.
        let mut setup = d_pad();
        for (axis, value) in [(7, -1.0), (7, 1.0), (6, -1.0), (6, 1.0)] {
            setup = act(setup, &with(&[(axis, value)], &[]));
        }
        let layout = layout(&setup);
        assert_eq!(layout.buttons[12], Some(Source::Axis { axis: 7, rest: 0.0, full: -1.0 }));
        assert_eq!(layout.buttons[13], Some(Source::Axis { axis: 7, rest: 0.0, full: 1.0 }));
        let pad = apply(&layout, &with(&[(7, 1.0), (6, -1.0)], &[]));
        assert_eq!(pad.buttons[12..16], [0.0, 1.0, 1.0, 0.0]);
    }

    #[test]
    fn a_trigger_the_browser_has_not_seen_move_is_found_at_its_rest() {
        // Browsers report 0 for an axis until it first moves; this one
        // rests at -1.
        let unseen = with(&[(4, 0.0)], &[]);
        let step = Step { control: Control::Button(7), ask: BUTTONS[7], what: "" };
        let setup = Setup { steps: vec![step], ..begin(&unseen) };
        let press = [0.3, 0.8, 1.0, 1.0, 0.4, -0.5];
        let travel = press.into_iter().chain([-1.0; 60]);
        let setup = travel.fold(setup, |setup, value| advance(setup, &with(&[(4, value)], &[])));
        assert_eq!(setup.found, [Some(Raw::Axis { axis: 4, rest: -1.0, full: 1.0 })]);
    }

    #[test]
    fn an_unseen_trigger_held_down_is_not_taken_to_rest_there() {
        // As the 8BitDo Ultimate 2C's did: the first report puts the
        // axis at its rest, -1; it is pressed to +1 and held for a
        // while, with its button down, and let go.
        let unseen = with(&[(4, 0.0)], &[]);
        let step = Step { control: Control::Button(7), ask: BUTTONS[7], what: "" };
        let setup = Setup { steps: vec![step.clone()], ..begin(&unseen) };
        let rising = [-0.99, -0.6, 0.2, 0.9].map(|value| with(&[(4, value)], &[9]));
        let held = vec![with(&[(4, 1.0)], &[9]); 120];
        let falling = [0.3, -0.7].map(|value| with(&[(4, value)], &[]));
        let rested = vec![with(&[(4, -1.0)], &[]); 60];
        let setup = rising.iter().chain(&held).fold(setup, advance);
        assert_eq!(setup.found, [], "taken while still held down");
        let setup = falling.iter().chain(&rested).fold(setup, advance);
        assert_eq!(setup.found, [Some(Raw::Axis { axis: 4, rest: -1.0, full: 1.0 })]);

        // And without a button to say so, a short hold is told from rest
        // by how long it lasts.
        let setup = Setup { steps: vec![step], ..begin(&unseen) };
        let pressed = [-0.99, 0.2, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0].map(|value| with(&[(4, value)], &[]));
        let setup = pressed.iter().chain(&rested).fold(setup, advance);
        assert_eq!(setup.found, [Some(Raw::Axis { axis: 4, rest: -1.0, full: 1.0 })]);
    }

    #[test]
    fn nothing_is_taken_until_it_is_let_go_of() {
        let held = with(&[], &[5]);
        let setup = (0..50).fold(d_pad(), |setup, _| advance(setup, &held));
        assert!(setup.found.is_empty());
        assert_eq!(advance(setup, &resting()).found, [Some(Raw::Button(5))]);
        // A button already down when the setup begins is not an answer.
        let setup = Setup { steps: d_pad().steps, ..begin(&held) };
        let setup = [&held, &resting(), &resting()].into_iter().fold(setup, advance);
        assert!(setup.found.is_empty());
    }

    #[test]
    fn a_stick_is_not_a_button_and_a_button_is_not_a_stick() {
        let mut setup = begin(&resting());
        // Asked for a stick, a button answers: asked again.
        assert!(matches!(asked(&setup), Control::Axis(_)));
        setup = act(setup, &with(&[], &[3]));
        assert!(setup.found.is_empty());
        // The four stick axes, then a button pressed with a stick leaned on.
        for axis in [1, 0, 2, 5] {
            setup = act(setup, &with(&[(axis, 1.0)], &[]));
        }
        assert!(matches!(asked(&setup), Control::Button(_)));
        setup = act(setup, &with(&[(0, 0.9)], &[6]));
        assert_eq!(setup.found.last(), Some(&Some(Raw::Button(6))));
    }

    #[test]
    fn what_is_already_taken_is_refused() {
        let mut setup = d_pad();
        setup = act(setup, &with(&[], &[5]));
        setup = act(setup, &with(&[], &[5]));
        assert_eq!((setup.found.len(), setup.clash), (1, Some(0)));
        assert!(panel(&setup, false).contains("already taken: \"Press the d-pad up\""));
        setup = act(setup, &with(&[], &[6]));
        assert_eq!((setup.found.len(), setup.clash), (2, None));
    }

    #[test]
    fn a_step_can_be_skipped() {
        let mut setup = d_pad();
        setup = skip(setup, &resting());
        setup = act(setup, &with(&[], &[5]));
        assert_eq!(setup.found, [None, Some(Raw::Button(5))]);
        let layout = layout(&setup);
        assert_eq!((&layout.buttons[12], &layout.buttons[13]), (&None, &Some(Source::Button(5))));
    }

    #[test]
    fn the_panel_says_what_to_do() {
        let setup = begin(&resting());
        let text = panel(&setup, true);
        assert!(text.starts_with("Setting up Odd Pad · 1 of 20\nPull the left stick back, toward you, and let go.\nfor: pitch"), "{text}");
        assert!(text.ends_with("Enter skips this one · Esc cancels · Backspace forgets the saved layout"));
        assert!(panel(&setup, false).ends_with("Esc cancels"));
        assert_eq!(panel(&walk_through(), false), "");
    }
}
