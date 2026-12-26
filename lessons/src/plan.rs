//! The lessons as data. A step holds one idea and one or two sentences, and
//! ends when the geometry shows that it is done.

use crate::script::Script;

/// How many times a lesson is flown, and how many of those with the mark
/// and the lines. The rest are the free try.
pub const REPS: usize = 5;
pub const GUIDED: usize = 3;

/// Where a step starts: the player behind the enemy, both level on one
/// heading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    /// How far behind, in ranges of the guns' convergence and in radii of
    /// the enemy's turn: the sum.
    pub ranges: f64,
    pub radii: f64,
    /// The player's speed as a share of the enemy's, as far as the airframe
    /// has it (`Limits::fast`).
    pub speed: f64,
}

/// What ends a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Done {
    /// This near, in ranges of the guns' convergence.
    Near(f64),
    /// The enemy shot down.
    Down,
    /// The nose up out of the turn: enough height won, or the closure gone.
    Risen,
    /// Behind the enemy, in range, nose near it and as fast as it, held
    /// (`run::HOLDS`).
    Behind,
}

/// Where the learner is shown to fly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Guide {
    /// Along the enemy's path, behind it.
    Trail,
    /// The enemy, with the sight.
    Aim,
    /// High over the way behind the enemy.
    High,
    /// Down again from there, to behind the enemy, as the speed goes.
    Down,
    None,
}

/// What the words say instead while it is so; the first that holds counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    /// The wing has let go.
    Stall,
    /// Too near to go on.
    Close,
    /// Coming on too fast.
    Fast,
    /// Falling behind.
    Far,
    /// In range, and the trigger alone.
    Fire,
}

#[derive(Clone, Copy, Debug)]
pub struct Step {
    /// Its section in lessons.md.
    pub id: &'static str,
    /// Where it starts; None goes on from the step before, and a mistake
    /// then starts that one again.
    pub start: Option<Start>,
    pub script: Script,
    /// The enemy turns right, or left; a repetition may turn it round.
    pub right: bool,
    pub guide: Guide,
    pub done: Done,
    pub hints: &'static [Hint],
}

#[derive(Clone, Copy, Debug)]
pub struct Lesson {
    /// Its name in the address, and its section in lessons.md.
    pub id: &'static str,
    /// The guided steps, and last the free try.
    pub steps: &'static [Step],
}

const TRAIL: Start = Start { ranges: 2.6, radii: 0.0, speed: 1.15 };
/// So fast and so near that a turn after the enemy, however hard, flies out
/// past it (`tests/flown.rs`).
const HOT: Start = Start { ranges: 0.0, radii: 1.8, speed: 1.9 };

pub const LESSONS: &[Lesson] = &[
    Lesson {
        id: "guns",
        steps: &[
            Step { id: "guns-1", start: Some(TRAIL), script: Script::Gentle, right: true, guide: Guide::Trail, done: Done::Near(1.6), hints: &[Hint::Stall, Hint::Far] },
            Step { id: "guns-2", start: None, script: Script::Gentle, right: true, guide: Guide::Aim, done: Done::Down, hints: &[Hint::Stall, Hint::Close, Hint::Fast, Hint::Far, Hint::Fire] },
            Step { id: "guns-3", start: Some(TRAIL), script: Script::Turns, right: false, guide: Guide::None, done: Done::Down, hints: &[Hint::Stall, Hint::Close, Hint::Far] },
        ],
    },
    Lesson {
        id: "high-yo-yo",
        steps: &[
            Step { id: "high-yo-yo-1", start: Some(HOT), script: Script::Turns, right: true, guide: Guide::High, done: Done::Risen, hints: &[Hint::Stall] },
            Step { id: "high-yo-yo-2", start: None, script: Script::Turns, right: true, guide: Guide::Down, done: Done::Behind, hints: &[Hint::Stall, Hint::Fast, Hint::Far] },
            Step { id: "high-yo-yo-3", start: Some(HOT), script: Script::Turns, right: false, guide: Guide::None, done: Done::Behind, hints: &[Hint::Stall, Hint::Far] },
        ],
    },
];

/// The lesson an address names.
pub fn named(id: &str) -> Option<usize> {
    LESSONS.iter().position(|l| l.id == id)
}
