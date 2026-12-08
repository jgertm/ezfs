//! The first-flight tutorial flown from the climb to the end by sloppy
//! learners, one for each family of input (`learner`). They turn on far
//! past the change asked for, never quite level the wings, level off at
//! 600 or 1500 ft after an overshoot, and on a pad or touch tap the
//! Actions button before they hold it. They finish with no TRY AGAIN.

mod learner;

use learner::{Hands, Style, fly};

#[test]
fn a_sloppy_learner_at_the_keyboard_makes_no_mistake() {
    fly(Hands::Keys, Style::Sloppy { overshoot: 50.0, bank: 12.0, level: 600.0 });
}

#[test]
fn a_sloppy_learner_with_the_mouse_makes_no_mistake() {
    fly(Hands::Mouse, Style::Sloppy { overshoot: 40.0, bank: -10.0, level: 1500.0 });
}

#[test]
fn a_sloppy_learner_with_a_pad_makes_no_mistake() {
    fly(Hands::Pad, Style::Sloppy { overshoot: 45.0, bank: 15.0, level: 1500.0 });
}

#[test]
fn a_sloppy_learner_on_touch_makes_no_mistake() {
    fly(Hands::Touch, Style::Sloppy { overshoot: 40.0, bank: 10.0, level: 600.0 });
}
