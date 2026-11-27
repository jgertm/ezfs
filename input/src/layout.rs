//! Layouts: where the controls of the standard layout are on a pad that
//! the browser does not report in it.
//!
//! A `Layout` says, for each axis and button of the standard layout
//! (`bindings.rs` has the numbers), which of the pad's own axes or
//! buttons it is. It is plain data and is kept as JSON: the page saves
//! the layout its setup finds (`setup.rs`), and `KNOWN` below is a table
//! of such layouts for pads we have data for.

use serde::{Deserialize, Serialize};

use crate::gamepad::Pad;

/// A stick axis of the standard layout: one of the pad's axes, turned
/// round where the pad counts the other way.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stick {
    pub axis: usize,
    pub invert: bool,
}

/// A button of the standard layout, as the pad reports it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    /// One of the pad's buttons.
    Button(usize),
    /// One of its axes, pressed as far as the axis is from `rest` toward
    /// `full`: an analogue trigger, which rests at -1 on many pads, or
    /// one direction of a d-pad that is reported as two axes.
    Axis { axis: usize, rest: f64, full: f64 },
    /// One direction of a d-pad reported as a hat: a single axis with a
    /// value of its own for each of the eight directions and another at
    /// rest. Pressed while the axis is within `within` of any of `at`:
    /// the direction itself and the two diagonals beside it.
    Hat { axis: usize, at: Vec<f64>, within: f64 },
}

/// Where the standard layout's axes and buttons are on a pad, by their
/// numbers in the standard layout. `None`, or past the end: not on this
/// pad, or not set up; it reads as at rest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub axes: Vec<Option<Stick>>,
    pub buttons: Vec<Option<Source>>,
}

/// A number the browser reported, or 0 where it is none.
pub fn finite(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

/// An axis that rests further from 0 than this cannot be at exactly 0
/// by being at rest: see `pressed`.
const UNSEEN: f64 = 0.5;

/// How far a button of the standard layout is pressed, 0..1, on a pad as
/// the browser reports it.
pub fn pressed(source: &Source, raw: &Pad) -> f64 {
    let axis = |i: usize| finite(raw.axes.get(i).copied().unwrap_or(0.0));
    match source {
        Source::Button(index) => finite(raw.buttons.get(*index).copied().unwrap_or(0.0)).clamp(0.0, 1.0),
        // A browser reports exactly 0 for an axis it has not yet seen
        // move, wherever the axis rests. For a trigger that rests at an
        // end of its travel that would read as half pressed from the
        // moment the page loads until the trigger is first touched, so
        // exactly 0 is taken for rest there. A trigger passing through
        // the middle reads as released for at most a frame.
        Source::Axis { axis: index, rest, .. } if rest.abs() > UNSEEN && axis(*index) == 0.0 => 0.0,
        Source::Axis { axis: index, rest, full } if full != rest => {
            ((axis(*index) - rest) / (full - rest)).clamp(0.0, 1.0)
        }
        Source::Axis { .. } => 0.0,
        // The same holds for a hat, whose rest is beyond the end of its
        // range: until it first moves the browser reports 0, which can
        // lie within reach of one of its directions (down, at 1/7, on a
        // hat of eight positions), and would read as that direction held.
        // No position of a hat is at exactly 0 unless the layout says so.
        Source::Hat { axis: index, at, .. } if axis(*index) == 0.0 && !at.contains(&0.0) => 0.0,
        Source::Hat { axis: index, at, within } => {
            let value = axis(*index);
            at.iter().any(|at| (value - at).abs() <= *within) as u8 as f64
        }
    }
}

/// A pad in the standard layout, from the pad as the browser reports it.
pub fn apply(layout: &Layout, raw: &Pad) -> Pad {
    let axis = |stick: &Option<Stick>| {
        stick.map_or(0.0, |stick| {
            let value = finite(raw.axes.get(stick.axis).copied().unwrap_or(0.0)).clamp(-1.0, 1.0);
            if stick.invert { -value } else { value }
        })
    };
    Pad {
        axes: layout.axes.iter().map(axis).collect(),
        buttons: layout
            .buttons
            .iter()
            .map(|source| source.as_ref().map_or(0.0, |source| pressed(source, raw)))
            .collect(),
        ..raw.clone()
    }
}

/// A pad whose layout we know without asking.
pub struct Known {
    /// The entry is for pads whose id, as the browser gives it, contains
    /// this. An id names the pad and its USB ids but not the operating
    /// system or how the pad is connected, which can change what the
    /// browser reports: say in `source` what the entry was read on. A
    /// layout the user sets up on the page goes before this table.
    pub id_contains: &'static str,
    /// Where the layout comes from: who read it, from what, on which
    /// browser and system.
    pub source: &'static str,
    /// The layout as JSON, as the page saves it and as its `?pad`
    /// readout shows it once the pad has been set up there.
    pub layout: &'static str,
}

/// Layouts of pads that browsers do not report in the standard layout.
///
/// To add one: set the pad up on the page (M), open the page with `?pad`
/// and copy the id and the saved layout from the readout into an entry.
///
/// An entry holds for the browser and system it was read on: another
/// browser may name the pad differently, which then does not match, or
/// number its axes differently.
pub const KNOWN: &[Known] = &[Known {
    // Firefox's form of the id: vendor, product, name.
    id_contains: "2dc8-301b-8BitDo Ultimate 2C Wireless",
    source: "the owner's ?pad readout after setting the pad up, Firefox 160 on macOS, 2026-11-25, \
             with the triggers' ends exchanged: the setup of that day took a trigger held down for \
             its rest. They rest at -1 and go to +1, on axes 6 (left) and 5 (right); the d-pad is \
             a hat on axis 0, of which only up and down were asked for. Left and right are where a \
             hat of eight places has them, in sevenths of the axis from up at -1 clockwise: right at \
             -3/7 and left at 5/7, each taken only when the hat is square on it, so a diagonal \
             while trimming moves neither the gear nor the airbrake.",
    layout: r#"{"axes":[{"axis":1,"invert":false},{"axis":2,"invert":false},{"axis":3,"invert":false},null],
        "buttons":[{"Button":0},{"Button":1},{"Button":3},{"Button":4},{"Button":6},{"Button":7},
        {"Axis":{"axis":6,"rest":-1.0,"full":1.0}},{"Axis":{"axis":5,"rest":-1.0,"full":1.0}},
        {"Button":10},{"Button":11},null,null,
        {"Hat":{"axis":0,"at":[-1.0],"within":0.2857142857142857}},
        {"Hat":{"axis":0,"at":[0.1428571428571428],"within":0.2857142857142857}},
        {"Hat":{"axis":0,"at":[0.7142857142857142],"within":0.1}},
        {"Hat":{"axis":0,"at":[-0.4285714285714286],"within":0.1}},null]}"#,
}];

/// The layout `table` has for a pad with this id, if any.
pub fn known_in(table: &[Known], id: &str) -> Option<Layout> {
    table
        .iter()
        .find(|known| id.contains(known.id_contains))
        .and_then(|known| serde_json::from_str(known.layout).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(axes: &[f64], buttons: &[f64]) -> Pad {
        Pad {
            id: "Odd Pad (Vendor: 1234 Product: abcd)".into(),
            axes: axes.to_vec(),
            buttons: buttons.to_vec(),
            ..Pad::default()
        }
    }

    #[test]
    fn a_layout_moves_axes_and_buttons_to_their_standard_places() {
        let layout = Layout {
            axes: vec![Some(Stick { axis: 1, invert: false }), Some(Stick { axis: 0, invert: true }), None],
            buttons: vec![Some(Source::Button(2)), None, Some(Source::Button(9))],
        };
        let pad = apply(&layout, &raw(&[0.5, -0.25], &[0.0, 0.0, 1.0]));
        assert_eq!(pad.axes, [-0.25, -0.5, 0.0]);
        assert_eq!(pad.buttons, [1.0, 0.0, 0.0]);
        assert_eq!(pad.id, "Odd Pad (Vendor: 1234 Product: abcd)");
    }

    #[test]
    fn an_axis_can_be_a_button() {
        // A trigger that rests at -1.
        let trigger = Source::Axis { axis: 0, rest: -1.0, full: 1.0 };
        assert_eq!(pressed(&trigger, &raw(&[-1.0], &[])), 0.0);
        assert_eq!(pressed(&trigger, &raw(&[0.001], &[])), 0.5005);
        // Exactly 0 is an axis the browser has not seen move yet: the
        // trigger is not half pressed, it has not been touched.
        assert_eq!(pressed(&trigger, &raw(&[0.0], &[])), 0.0);
        // The same for one that rests at the other end.
        let upside_down = Source::Axis { axis: 0, rest: 1.0, full: -1.0 };
        assert_eq!(pressed(&upside_down, &raw(&[0.0], &[])), 0.0);
        assert_eq!(pressed(&upside_down, &raw(&[1.0], &[])), 0.0);
        assert_eq!(pressed(&upside_down, &raw(&[-1.0], &[])), 1.0);
        assert_eq!(pressed(&trigger, &raw(&[1.0], &[])), 1.0);
        // D-pad up on an axis that has down at its other end.
        let up = Source::Axis { axis: 0, rest: 0.0, full: -1.0 };
        assert_eq!(pressed(&up, &raw(&[-1.0], &[])), 1.0);
        assert_eq!(pressed(&up, &raw(&[1.0], &[])), 0.0);
        // What is not a number, or not there, is at rest.
        assert_eq!(pressed(&up, &raw(&[f64::NAN], &[])), 0.0);
        assert_eq!(pressed(&Source::Button(3), &raw(&[], &[])), 0.0);
    }

    #[test]
    fn a_hat_is_pressed_at_its_values_only() {
        let up = Source::Hat { axis: 0, at: vec![-1.0, -0.714, 1.0], within: 0.1 };
        for (value, expected) in [(-1.0, 1.0), (-0.7143, 1.0), (1.0, 1.0), (-0.4286, 0.0), (0.7143, 0.0), (1.2857, 0.0)] {
            assert_eq!(pressed(&up, &raw(&[value], &[])), expected, "{value}");
        }
    }

    #[test]
    fn a_hat_the_browser_has_not_seen_move_is_released() {
        // The Ultimate 2C's d-pad down: within reach of 0.
        let down = Source::Hat { axis: 0, at: vec![0.1428571428571428], within: 0.2857142857142857 };
        assert_eq!(pressed(&down, &raw(&[0.0], &[])), 0.0);
        assert_eq!(pressed(&down, &raw(&[0.1428571428571428], &[])), 1.0);
        assert_eq!(pressed(&down, &raw(&[1.2857142857142856], &[])), 0.0);
        // A hat with a position at 0 keeps it.
        let middle = Source::Hat { axis: 0, at: vec![0.0], within: 0.1 };
        assert_eq!(pressed(&middle, &raw(&[0.0], &[])), 1.0);
    }

    #[test]
    fn a_layout_survives_being_saved() {
        let layout = Layout {
            axes: vec![Some(Stick { axis: 3, invert: true }), None],
            buttons: vec![
                Some(Source::Button(1)),
                None,
                Some(Source::Axis { axis: 4, rest: -1.0, full: 1.0 }),
                Some(Source::Hat { axis: 9, at: vec![-1.0, 1.0], within: 0.1 }),
            ],
        };
        let json = serde_json::to_string(&layout).expect("JSON");
        assert_eq!(serde_json::from_str::<Layout>(&json).expect("a layout"), layout);
    }

    #[test]
    fn the_table_is_looked_up_by_a_part_of_the_id() {
        let table = [Known {
            id_contains: "Vendor: 1234 Product: abcd",
            source: "made up for this test",
            layout: r#"{"axes":[{"axis":2,"invert":false}],"buttons":[{"Button":4}]}"#,
        }];
        let layout = known_in(&table, &raw(&[], &[]).id).expect("an entry");
        assert_eq!(layout.axes, [Some(Stick { axis: 2, invert: false })]);
        assert_eq!(layout.buttons, [Some(Source::Button(4))]);
        assert_eq!(known_in(&table, "Another Pad"), None);
    }

    #[test]
    fn every_entry_of_the_table_is_a_layout() {
        for known in KNOWN {
            assert!(!known.id_contains.is_empty() && !known.source.is_empty());
            serde_json::from_str::<Layout>(known.layout).expect(known.id_contains);
        }
    }
}
