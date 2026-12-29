//! Each label of the touch controls stays inside the frame of its control: in
//! each language, on each device, in each mode, and for each
//! aircraft. What an aircraft changes of the labels is in `Status`: whether it
//! is a helicopter and whether its gear retracts. The test has all of them.

use std::collections::BTreeSet;

use input::Duty;
use input::touch::view::{Letters, Status, letters, view};
use input::touch::{Control, Layout, Mode, Rect, Touch, reach};

fn statuses(mode: Mode) -> Vec<Status> {
    let mut all = Vec::new();
    for gear in [None, Some(false), Some(true)] {
        for duty in [Duty::default(), Duty::Combat] {
            for bits in 0..4 {
                let (helicopter, parked) = (bits & 1 != 0, bits & 2 != 0);
                all.push(Status { mode, gear, duty, helicopter, parked, throttle: 1.0, looking: true, fullscreen_available: true, ..Status::default() });
            }
        }
    }
    all
}

#[test]
fn every_label_stays_in_its_control() {
    let mut faults = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let languages = std::env::var("LANGUAGES").expect("LANGUAGES is set by the build");
    for path in std::iter::once("English").chain(languages.split(' ')) {
        let catalogue = (path != "English").then(|| std::fs::read_to_string(path).unwrap());
        lang::set(catalogue.as_deref().map(|c| (path, c))).unwrap();
        for d in reach::devices() {
            for mode in [Mode::Flight, Mode::Actions, Mode::Menu] {
                let layout = Layout::on(d.screen, d.width, d.height, d.insets, mode);
                for status in statuses(mode) {
                    for c in view(&layout, &Touch::default(), &status).controls {
                        let said = lang::say_as("touch", &c.label);
                        seen.insert(c.control.name());
                        if letters(&said, &c.rect).is_none() {
                            faults.insert(format!("{path}, {}: {said:?} in {:.1} by {:.1}", d.name, c.rect.width(), c.rect.height()));
                        }
                    }
                }
            }
        }
    }
    lang::set(None).unwrap();
    assert!(faults.is_empty(), "labels leave their controls:\n{}", faults.into_iter().collect::<Vec<_>>().join("\n"));
    for c in [Control::Gear, Control::Brake, Control::Actions, Control::Level, Control::Left, Control::Fullscreen, Control::Recenter, Control::Back] {
        assert!(seen.contains(c.name()), "{} was not shown", c.name());
    }
}

/// The word that is too wide for a button of an iPad.
#[test]
fn a_word_of_eight_letters_does_not_fit_an_ipad_s_button() {
    let button = Rect { left: 0.0, top: 0.0, right: 39.5, bottom: 39.5 };
    assert_eq!(letters("FAHRWERK\nUNTEN", &button), None);
    assert!(letters("KLAPPEN\nHOCH", &button).is_some());
    assert_eq!(letters("ACTIONS", &button), Some(Letters::Smaller));
}
