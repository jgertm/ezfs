//! What the learner reads: `lessons.md`, in the format of the first-flight
//! tutorial's script (`session::tutorial::parse`).

use std::sync::OnceLock;

use combat::Combat;
use session::tutorial::{self, Family, Section};

use crate::coach::{Advice, Cost, Part};
use crate::plan::Hint;
use crate::run::{Fault, Run};

/// m, and m/s.
const FOOT: f64 = 0.3048;
const KNOT: f64 = 1852.0 / 3600.0;

/// How long a step's own words stand in the flight before the coach's, s.
const SAID: f64 = 2.0;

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
        Fault::Deep => "again-deep",
        Fault::Away => "again-away",
        Fault::Lost => "again-lost",
    }
}

/// The section of what the coach says.
fn advice(advice: Advice) -> &'static str {
    match advice {
        Advice::Good => "coach-good",
        Advice::Keep => "coach-keep",
        Advice::ThrottleBack => "coach-throttle-back",
        Advice::Climb => "coach-climb",
        Advice::FullThrottle => "coach-full-throttle",
        Advice::EaseForSpeed => "coach-ease-for-speed",
        Advice::LessBank => "coach-less-bank",
        Advice::NoseUp => "coach-nose-up",
        Advice::NoseDown => "coach-nose-down",
        Advice::TurnHarder => "coach-turn-harder",
        Advice::EaseTheTurn => "coach-ease-the-turn",
    }
}

/// The section of what cost the most.
fn cost(Cost(most): Cost) -> &'static str {
    match most.map(|(part, off)| (part, off.mean() > 0.0)) {
        None => "cost-none",
        Some((Part::Height, true)) => "cost-high",
        Some((Part::Height, false)) => "cost-low",
        Some((Part::Speed, true)) => "cost-fast",
        Some((Part::Speed, false)) => "cost-slow",
        Some((Part::Nose, true)) => "cost-ahead",
        Some((Part::Nose, false)) => "cost-behind",
    }
}

/// How much of a part, as the game's other numbers have it. `indicated`:
/// the airspeed that the instruments show, as a share of the true one.
pub fn amount(part: Part, value: f64, indicated: f64) -> String {
    let (value, unit) = match part {
        Part::Height => (value / FOOT, " FT"),
        Part::Speed => (value * indicated / KNOT, " KT"),
        Part::Nose => (value.to_degrees(), "°"),
    };
    // Whole, and not -0.
    format!("{:.0}{unit}", value.round() + 0.0)
}

/// The same, round: it is read at a glance.
fn round(part: Part, value: f64, indicated: f64) -> String {
    let (one, step) = match part {
        Part::Height => (FOOT, 50.0),
        Part::Speed => (KNOT / indicated, 5.0),
        Part::Nose => (1f64.to_radians(), 5.0),
    };
    amount(part, (value.abs() / one / step).round().max(1.0) * step * one, indicated)
}

/// What the panel says now, with the coach's numbers.
pub fn sentence(run: &Run, family: Family, indicated: f64) -> String {
    let coach = &run.coach;
    let stands = run.again > 0.0 || run.won > 0.0 || run.reads > 0.0;
    // After a repetition: as it ends, and while the next one waits.
    let tells = run.won > 0.0 || run.reads > 0.0 && (run.erred || !run.says());
    if let Some(Cost(most)) = run.cost.filter(|_| tells) {
        let first = if run.won > 0.0 { words("good", family) } else { "" };
        let (much, long) = most.map_or_else(Default::default, |(part, off)| (round(part, off.mean(), indicated), format!("{:.0}", off.time)));
        return format!("{first} {}", words(cost(Cost(most)), family).replace("{much}", &much).replace("{time}", &long)).trim().to_string();
    }
    match coach.advice.filter(|_| run.lesson().coached && !stands && run.hint.is_none() && (run.since > SAID || !run.says())) {
        Some(a) => words(advice(a), family).replace("{much}", &a.part().map_or_else(String::new, |p| round(p, coach.by, indicated))),
        None => said(run, family).to_string(),
    }
}

/// What the panel says without the coach; nothing in a repetition that goes well.
fn said(run: &Run, family: Family) -> &'static str {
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
        let faults = [Fault::Overshot, Fault::Hit, Fault::Beaten, Fault::Crashed, Fault::Stalled, Fault::Deep, Fault::Away, Fault::Lost].map(fault);
        let steps = LESSONS.iter().flat_map(|l| l.steps.iter().map(|s| s.id).chain([l.id]));
        let parts = [Part::Height, Part::Speed, Part::Nose];
        let costs = parts.iter().flat_map(|&p| [Cost::of(p, 1.0), Cost::of(p, -1.0)]).chain([Cost(None)]).map(cost);
        let coach = [Advice::Good, Advice::Keep, Advice::ThrottleBack, Advice::Climb, Advice::FullThrottle, Advice::EaseForSpeed, Advice::LessBank, Advice::NoseUp, Advice::NoseDown, Advice::TurnHarder, Advice::EaseTheTurn].map(advice);
        let used: Vec<&str> = steps.chain(hints).chain(faults).chain(coach).chain(costs).chain(["end", "good", "fight-done"]).collect();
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
