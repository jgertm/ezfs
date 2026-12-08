//! The first-flight tutorial flown from START to the end as the words
//! say, by careful learners at the keyboard and with a pad (`learner`).
//! The sloppy learners are in headless_tutorial_sloppy.rs: a test of
//! their own, so each test's learners have a core each.

mod learner;

use learner::{Hands, Style, fly};

#[test]
fn a_learner_at_the_keyboard_flies_the_whole_tutorial() {
    fly(Hands::Keys, Style::Careful);
}

#[test]
fn a_learner_with_a_pad_flies_the_whole_tutorial() {
    fly(Hands::Pad, Style::Careful);
}
