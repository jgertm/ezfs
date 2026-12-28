//! The first-flight tutorial flown from START to the end as the words
//! say, from Palo Alto to a stop at San Carlos, by careful learners of each input family (`learner`).
//! The sloppy learners are in headless_tutorial_sloppy.rs: a test of
//! their own, so each test's learners have a core each.

mod learner;

use learner::{Hands, Style, finish, fly};

#[test]
fn a_learner_at_the_keyboard_flies_the_whole_tutorial() {
    fly(Hands::Keys, Style::Careful);
}

#[test]
fn a_learner_with_a_pad_flies_the_whole_tutorial() {
    fly(Hands::Pad, Style::Careful);
}

#[test]
fn a_learner_with_the_mouse_flies_the_whole_tutorial() {
    fly(Hands::Mouse, Style::Careful);
}

#[test]
fn a_learner_on_a_touch_screen_flies_the_whole_tutorial() {
    fly(Hands::Touch, Style::Careful);
}

/// Flown to its end from an address of another place: the address is then
/// for San Carlos, so that a reload resumes the flight there.
#[test]
fn a_tutorial_ended_leaves_an_address_of_its_flight() {
    let mut sim = headless::start(&format!("?airport=KHWD&runway=28L&lat=37.51&lon=-122.25&wind=270,30&tutorial=land&stepped=30&landmarks=off&buildings=none&roads=off&{}", headless::PLAIN), (320, 100));
    finish(&mut sim, Hands::Keys, Style::Careful, "land");
    let after = sim.address();
    assert!(after.contains("airport=KSQL") && after.contains("runway=30") && after.contains("wind=270"), "{after}");
    assert!(!after.contains("lat=") && !after.contains("tutorial"), "{after}");
}
