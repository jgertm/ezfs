//! The lessons as data. A step holds one idea and one or two sentences, and
//! ends when the geometry shows that it is done.

use glam::DVec2;

use crate::script::{COMMITS, Script};

/// How many times a manoeuvre is flown, and how many of those with the mark
/// and the lines. The rest are the free try.
pub const REPS: usize = 5;
pub const GUIDED: usize = 3;

/// Where a step starts: the player behind the enemy, both level. The side
/// is the one that the enemy turns to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    /// How far behind, in ranges of the guns' convergence and in radii of
    /// the enemy's turn: the sum.
    pub ranges: f64,
    pub radii: f64,
    /// And so much more, m, for a distance that the source gives.
    pub far: f64,
    /// How far back round the enemy's circle, rad, on the heading there.
    pub round: f64,
    /// How far to the side, in the same radii, and how far off that heading
    /// the player's nose is to it, rad.
    pub aside: f64,
    pub turned: f64,
    /// The player's speed as a share of the enemy's, as far as the airframe
    /// has it (`Limits::fast`).
    pub speed: f64,
}

impl Start {
    /// The player's place from the enemy, ahead and to the side that it
    /// turns to, m, by where the guns meet and the enemy's turn's radius:
    /// round the circle, then straight back along the way there.
    pub fn place(&self, converge: f64, radius: f64) -> DVec2 {
        let back = self.ranges * converge + self.radii * radius + self.far;
        let (sin, cos) = self.round.sin_cos();
        DVec2::new(-radius * sin - back * cos, radius * (1.0 - cos + self.aside) + back * sin)
    }
}

/// What ends a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Done {
    /// This near, in ranges of the guns' convergence.
    Near(f64),
    /// Nearer than this share of the distance that the lesson starts at.
    Closed(f64),
    /// So far below the enemy, in radii of its turn, or as fast as it.
    Dipped(f64),
    /// Behind the enemy, this near, in radii of its turn.
    Caught(f64),
    /// The enemy ahead: the player no farther round from its tail than this,
    /// rad.
    Ahead(f64),
    /// The same, and the enemy before the nose in range, held for this long, s.
    Before(f64),
    /// The enemy shot down.
    Down,
    /// The nose up out of the turn: enough height won, or the closure gone.
    Risen,
    /// Behind the enemy, in range and as fast as it, held for this long, s,
    /// the nose no farther off it than this, rad.
    Behind(f64, f64),
    /// The enemy before the nose, and the player behind its wings.
    Turned,
    /// The attacker near enough to turn hard (`script::COMMITS`).
    Comes,
    /// The attacker past, after a hard turn (`crate::broke`).
    Passed,
}

/// Where the learner is shown to fly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Guide {
    /// Along the enemy's path, behind it.
    Trail,
    /// Ahead of the enemy, inside its turn.
    Lead,
    /// Behind the enemy on its path, as near as it is for now.
    Lag,
    /// Round the best turn that the aircraft holds.
    Round,
    /// Under the enemy, inside its turn.
    Low,
    /// High over the far side of an enemy that has turned back.
    Over,
    /// Slowly, across behind the enemy each time that the paths cross.
    Weave,
    /// To the enemy's tail, from ahead of it.
    Meet,
    /// Straight on, the attacker behind.
    Wait,
    /// The hardest turn there is, to the side that the enemy is on.
    Break,
    /// Back to the way that the enemy goes, then behind it.
    Back,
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
    /// Pulled so hard that the speed is gone.
    Slow,
    /// Not turning hard enough.
    Harder,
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
    /// How many times it is flown: `REPS`, or once.
    pub reps: usize,
    /// Whether the coach (`crate::coach`) speaks in it.
    pub coached: bool,
    /// The guided steps, and last the free try.
    pub steps: &'static [Step],
}

pub const BEHIND: Start = Start { ranges: 0.0, radii: 0.0, far: 0.0, round: 0.0, aside: 0.0, turned: 0.0, speed: 1.0 };
const TRAIL: Start = Start { ranges: 2.6, speed: 1.15, ..BEHIND };
/// So fast and so near that a turn after the enemy, however hard, flies out
/// past it (`tests/flown.rs`).
const HOT: Start = Start { radii: 1.8, speed: 1.9, ..BEHIND };
/// Behind and outside an enemy that turns.
const OUTSIDE: Start = Start { ranges: 1.5, radii: 0.8, speed: 1.7, ..BEHIND };
/// Across the circle from it, nobody ahead.
const ACROSS: Start = Start { round: 2.6, speed: 1.0, ..BEHIND };
/// Too far round behind an enemy that is as fast.
const LATE: Start = Start { round: 1.4, speed: 0.7, ..BEHIND };
/// Near behind it, inside its turn, and too fast.
const NEAR: Start = Start { ranges: 1.2, radii: 0.4, round: 0.5, speed: 1.7, ..BEHIND };
/// Beside it.
const BESIDE: Start = Start { aside: 0.6, speed: 1.1, ..BEHIND };
/// Head-on, a little to the side.
const AHEAD: Start = Start { radii: -4.0, aside: 1.3, turned: std::f64::consts::PI, speed: 1.0, ..BEHIND };
/// Head-on, and far.
const FAR: Start = Start { radii: -6.0, aside: 0.5, turned: std::f64::consts::PI, speed: 1.2, ..BEHIND };
/// Ahead of its guns, slower than it, a little across its way.
const HUNTED: Start = Start { far: -1.5 * COMMITS.0, turned: -0.5, speed: 0.8, ..BEHIND };

pub const LESSONS: &[Lesson] = &[
    Lesson {
        id: "guns",
        reps: REPS,
        coached: false,
        steps: &[
            Step { id: "guns-1", start: Some(TRAIL), script: Script::Gentle, right: true, guide: Guide::Trail, done: Done::Near(1.6), hints: &[Hint::Stall, Hint::Far] },
            Step { id: "guns-2", start: None, script: Script::Gentle, right: true, guide: Guide::Aim, done: Done::Down, hints: &[Hint::Stall, Hint::Close, Hint::Fast, Hint::Far, Hint::Fire] },
            Step { id: "guns-3", start: Some(TRAIL), script: Script::Turns, right: false, guide: Guide::None, done: Done::Down, hints: &[Hint::Stall, Hint::Close, Hint::Far] },
        ],
    },
    Lesson {
        id: "pursuit",
        reps: REPS,
        coached: true,
        steps: &[
            Step { id: "pursuit-1", start: Some(OUTSIDE), script: Script::Turns, right: true, guide: Guide::Lead, done: Done::Closed(0.55), hints: &[Hint::Stall] },
            Step { id: "pursuit-2", start: None, script: Script::Turns, right: true, guide: Guide::Lag, done: Done::Behind(6.0, 1.1), hints: &[Hint::Stall] },
            Step { id: "pursuit-3", start: Some(OUTSIDE), script: Script::Turns, right: false, guide: Guide::None, done: Done::Behind(6.0, 1.1), hints: &[Hint::Stall] },
        ],
    },
    Lesson {
        id: "turn",
        reps: REPS,
        coached: false,
        steps: &[
            Step { id: "turn-1", start: Some(ACROSS), script: Script::Chased, right: true, guide: Guide::Round, done: Done::Turned, hints: &[Hint::Stall, Hint::Slow, Hint::Harder] },
            Step { id: "turn-2", start: Some(ACROSS), script: Script::Chased, right: false, guide: Guide::None, done: Done::Turned, hints: &[Hint::Stall, Hint::Slow, Hint::Harder] },
        ],
    },
    Lesson {
        id: "break",
        reps: REPS,
        coached: false,
        steps: &[
            Step { id: "break-1", start: Some(HUNTED), script: Script::Attacks, right: true, guide: Guide::Wait, done: Done::Comes, hints: &[] },
            Step { id: "break-2", start: None, script: Script::Attacks, right: true, guide: Guide::Break, done: Done::Passed, hints: &[Hint::Stall, Hint::Harder] },
            Step { id: "break-3", start: None, script: Script::Attacks, right: true, guide: Guide::Back, done: Done::Before(1.5), hints: &[Hint::Stall] },
            Step { id: "break-4", start: Some(HUNTED), script: Script::Attacks, right: false, guide: Guide::None, done: Done::Before(1.5), hints: &[Hint::Stall, Hint::Harder] },
        ],
    },
    Lesson {
        id: "high-yo-yo",
        reps: REPS,
        coached: false,
        steps: &[
            Step { id: "high-yo-yo-1", start: Some(HOT), script: Script::Turns, right: true, guide: Guide::High, done: Done::Risen, hints: &[Hint::Stall] },
            Step { id: "high-yo-yo-2", start: None, script: Script::Turns, right: true, guide: Guide::Down, done: Done::Behind(2.0, 0.6), hints: &[Hint::Stall, Hint::Fast, Hint::Far] },
            Step { id: "high-yo-yo-3", start: Some(HOT), script: Script::Turns, right: false, guide: Guide::None, done: Done::Behind(2.0, 0.6), hints: &[Hint::Stall, Hint::Far] },
        ],
    },
    Lesson {
        id: "low-yo-yo",
        reps: REPS,
        coached: true,
        steps: &[
            Step { id: "low-yo-yo-1", start: Some(LATE), script: Script::Runs, right: true, guide: Guide::Low, done: Done::Dipped(0.4), hints: &[Hint::Stall] },
            Step { id: "low-yo-yo-2", start: None, script: Script::Runs, right: true, guide: Guide::Low, done: Done::Closed(0.7), hints: &[Hint::Stall] },
            Step { id: "low-yo-yo-3", start: None, script: Script::Runs, right: true, guide: Guide::Trail, done: Done::Caught(0.85), hints: &[Hint::Stall] },
            Step { id: "low-yo-yo-4", start: Some(LATE), script: Script::Runs, right: false, guide: Guide::None, done: Done::Caught(0.85), hints: &[Hint::Stall] },
        ],
    },
    Lesson {
        id: "barrel-roll",
        reps: REPS,
        coached: false,
        steps: &[
            Step { id: "barrel-roll-1", start: Some(NEAR), script: Script::Reverses, right: true, guide: Guide::Over, done: Done::Risen, hints: &[Hint::Stall] },
            Step { id: "barrel-roll-2", start: None, script: Script::Reverses, right: true, guide: Guide::Down, done: Done::Behind(1.5, 0.8), hints: &[Hint::Stall, Hint::Fast, Hint::Far] },
            Step { id: "barrel-roll-3", start: Some(NEAR), script: Script::Reverses, right: false, guide: Guide::None, done: Done::Behind(1.5, 0.8), hints: &[Hint::Stall, Hint::Far] },
        ],
    },
    Lesson {
        id: "scissors",
        reps: REPS,
        coached: false,
        steps: &[
            Step { id: "scissors-1", start: Some(BESIDE), script: Script::Weaves, right: true, guide: Guide::Weave, done: Done::Ahead(0.9), hints: &[Hint::Stall] },
            Step { id: "scissors-2", start: None, script: Script::Weaves, right: true, guide: Guide::Trail, done: Done::Before(1.5), hints: &[Hint::Stall] },
            Step { id: "scissors-3", start: Some(BESIDE), script: Script::Weaves, right: false, guide: Guide::None, done: Done::Before(1.5), hints: &[Hint::Stall] },
        ],
    },
    Lesson {
        id: "merge",
        reps: REPS,
        coached: false,
        steps: &[
            Step { id: "merge-1", start: Some(AHEAD), script: Script::Meets, right: true, guide: Guide::Meet, done: Done::Ahead(0.9), hints: &[Hint::Stall] },
            Step { id: "merge-2", start: None, script: Script::Meets, right: true, guide: Guide::Trail, done: Done::Before(1.5), hints: &[Hint::Stall, Hint::Fast] },
            Step { id: "merge-3", start: Some(AHEAD), script: Script::Meets, right: false, guide: Guide::None, done: Done::Before(1.5), hints: &[Hint::Stall, Hint::Harder] },
        ],
    },
    Lesson {
        id: "fight",
        reps: 1,
        coached: false,
        steps: &[Step { id: "fight-1", start: Some(FAR), script: Script::Fights, right: true, guide: Guide::None, done: Done::Down, hints: &[Hint::Stall] }],
    },
];

/// The lesson an address names.
pub fn named(id: &str) -> Option<usize> {
    LESSONS.iter().position(|l| l.id == id)
}
