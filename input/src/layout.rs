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

/// How far a button of the standard layout is pressed, 0..1, on a pad as
/// the browser reports it.
pub fn pressed(source: &Source, raw: &Pad) -> f64 {
    let axis = |i: usize| finite(raw.axes.get(i).copied().unwrap_or(0.0));
    match source {
        Source::Button(index) => finite(raw.buttons.get(*index).copied().unwrap_or(0.0)).clamp(0.0, 1.0),
        Source::Axis { axis: index, rest, full } if full != rest => {
            ((axis(*index) - rest) / (full - rest)).clamp(0.0, 1.0)
        }
        Source::Axis { .. } => 0.0,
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
/// There is none yet. The 8BitDo Ultimate 2C Wireless over Bluetooth on
/// macOS in Chrome is such a pad, but all that is known of it so far is
/// what a wrong guess made of it, which does not pin its axes down.
pub const KNOWN: &[Known] = &[];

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
        assert_eq!(pressed(&trigger, &raw(&[0.0], &[])), 0.5);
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
