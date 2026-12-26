//! What the learner reads: `lessons.md`, in the format of the first-flight
//! tutorial's script (`session::tutorial::parse`).

use std::sync::OnceLock;

use combat::Combat;
use session::tutorial::{self, Family, Section};

use crate::plan::Hint;
use crate::run::{Fault, Run};

pub const SCRIPT: &str = include_str!("lessons.md");

fn script() -> &'static [Section] {
    static SECTIONS: OnceLock<Vec<Section>> = OnceLock::new();
    SECTIONS.get_or_init(|| tutorial::parse(SCRIPT).expect("lessons.md"))
}

/// The words of a section for a family of input.
pub fn words(id: &str, family: Family) -> &'static str {
    let section = script().iter().find(|s| s.id == id).unwrap_or_else(|| panic!("lessons.md has no section {id}"));
    tutorial::said(section, family).unwrap_or_else(|| panic!("lessons.md: {id} has no words for {family:?}"))
}

/// The section of a hint.
pub fn hint(hint: Hint) -> &'static str {
    match hint {
        Hint::Stall => "hint-stall",
        Hint::Close => "hint-close",
        Hint::Fast => "hint-fast",
        Hint::Far => "hint-far",
        Hint::Fire => "hint-fire",
        Hint::Slow => "hint-slow",
        Hint::Harder => "hint-harder",
    }
}

/// The section of what went wrong.
fn fault(fault: Fault) -> &'static str {
    match fault {
        Fault::Overshot => "again-overshot",
        Fault::Beaten => "again-beaten",
        Fault::Hit => "again-hit",
        Fault::Crashed => "again-crashed",
        Fault::Stalled => "again-stalled",
        Fault::Lost => "again-lost",
    }
}

/// What the panel says now; nothing in a repetition that goes well.
pub fn sentence(run: &Run, family: Family) -> &'static str {
    let id = match (run.fault, run.hint) {
        (Some(f), _) if run.again > 0.0 => fault(f),
        _ if run.won > 0.0 => "good",
        (_, Some(h)) => hint(h),
        _ if !run.says() => return "",
        _ => run.step().id,
    };
    words(id, family)
}

/// What is said at the end of a lesson: of the free fight, how it went.
pub fn ended(run: &Run, combat: &Combat, family: Family) -> String {
    if !run.fights() {
        return words("end", family).to_string();
    }
    let time = combat.time() as u32;
    let numbers = [("{time}", format!("{}:{:02}", time / 60, time % 60)), ("{hits}", combat.hits.to_string()), ("{rounds}", combat.fired.to_string()), ("{taken}", combat.taken.to_string())];
    numbers.iter().fold(words("fight-done", family).to_string(), |s, (name, number)| s.replace(name, number))
}

/// Every section, by its id, with its words for a family.
pub fn all(family: Family) -> impl Iterator<Item = (&'static str, &'static str)> {
    script().iter().map(move |s| (s.id.as_str(), words(&s.id, family)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::LESSONS;

    const FAMILIES: [Family; 5] = [Family::Keys, Family::Mouse, Family::Pad, Family::Stick, Family::Touch];

    #[test]
    fn every_string_there_is_has_words_that_name_controls_the_game_has() {
        let hints = LESSONS.iter().flat_map(|l| l.steps).flat_map(|s| s.hints).map(|&h| hint(h));
        let faults = [Fault::Overshot, Fault::Hit, Fault::Beaten, Fault::Crashed, Fault::Stalled, Fault::Lost].map(fault);
        let steps = LESSONS.iter().flat_map(|l| l.steps.iter().map(|s| s.id).chain([l.id]));
        let used: Vec<&str> = steps.chain(hints).chain(faults).chain(["end", "good", "fight-done"]).collect();
        for family in FAMILIES {
            for id in &used {
                assert!(!words(id, family).is_empty(), "{id}");
            }
            for (id, words) in all(family) {
                assert!(used.contains(&id), "nothing shows {id}");
                for name in tutorial::keycaps(words) {
                    assert!(tutorial::names_a_control(name, family), "{id} for {family:?}: [{name}] names no control the game has");
                }
            }
        }
    }
}
