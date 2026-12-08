//! One heavy piece of scenery work a frame while the flight is flown.
//!
//! A tile of buildings takes tens of milliseconds to decode and as long
//! again to make its mesh, and a page has one thread: several that came
//! between two frames made the next frame late by all of them. A task
//! waits here before each such piece (`heavy`). While the flight is
//! flown one of them goes on each frame, in the order they came; a page
//! that waits for its picture, a paused flight and a start hold none
//! back (`frame`).
//!
//! It also counts what each frame of a flight flown did of the work
//! that is given out a little at a time (`Work`, `tally`), for the test
//! that holds a frame to its share (tests/headless_frame_work.rs).

pub use crate::fetch::MARCH_WORK;
pub use crate::heightfield::{FRAME_WORK, REACH};
/// The heights of a whole heightfield.
pub const HEIGHTS: usize = 2 * render::HEIGHTFIELD_SIZE * render::HEIGHTFIELD_SIZE;
use std::cell::RefCell;
use std::task::{Poll, Waker};

/// What one frame of a flight flown did, or the most any did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Work {
    /// The pieces of heavy work that went on (`heavy`).
    pub pieces: u32,
    /// The heights and cells of the shadows' heightfield worked out
    /// (`heightfield::Building::advance`).
    pub heights: usize,
    /// How far the camera was from where the heightfield drawn with was
    /// made about, m.
    pub adrift: f64,
}

/// The frames of a flight flown so far: how many, the most any of them
/// did of each kind of work, and all they did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub frames: u32,
    pub most: Work,
    pub pieces: u32,
    pub heights: usize,
}

#[derive(Default)]
struct Turn {
    /// What the frame has done so far, and the frames before it.
    work: Work,
    tally: Tally,
    /// Whether the last frame was of a flight flown.
    flown: bool,
    /// Whether this frame's piece has been taken.
    taken: bool,
    waiting: Vec<Waker>,
    /// The numbers given to the pieces that wait, and the next to go.
    given: u64,
    next: u64,
}

thread_local! {
    static TURN: RefCell<Turn> = RefCell::new(Turn::default());
}

/// A frame begins: of a flight flown, with `flown`, and then one piece
/// of work may go on in it.
pub fn frame(flown: bool) {
    let waiting = TURN.with(|turn| {
        let mut turn = turn.borrow_mut();
        let work = std::mem::take(&mut turn.work);
        if turn.flown {
            let tally = &mut turn.tally;
            tally.frames += 1;
            tally.most = Work { pieces: tally.most.pieces.max(work.pieces), heights: tally.most.heights.max(work.heights), adrift: tally.most.adrift.max(work.adrift) };
            tally.pieces += work.pieces;
            tally.heights += work.heights;
        }
        turn.flown = flown;
        turn.taken = false;
        std::mem::take(&mut turn.waiting)
    });
    for waker in waiting {
        waker.wake();
    }
}

/// Ends when the work that waits for it may go on.
pub async fn heavy() {
    let number = TURN.with(|turn| {
        let mut turn = turn.borrow_mut();
        turn.given += 1;
        turn.given - 1
    });
    std::future::poll_fn(|context| {
        TURN.with(|turn| {
            let mut turn = turn.borrow_mut();
            // In the order they came, one a frame; all of them where
            // nothing is held back.
            if !turn.flown || (!turn.taken && number <= turn.next) {
                turn.taken = true;
                turn.work.pieces += 1;
                turn.next = turn.next.max(number + 1);
                return Poll::Ready(());
            }
            turn.waiting.push(context.waker().clone());
            Poll::Pending
        })
    })
    .await
}

/// Heights or cells of the heightfield worked out in this frame.
pub fn heights(count: usize) {
    TURN.with(|turn| turn.borrow_mut().work.heights += count);
}

/// The camera is this far from where its heightfield was made about, m.
pub fn adrift(distance: f64) {
    TURN.with(|turn| turn.borrow_mut().work.adrift = distance);
}

/// The frames of a flight flown before this one.
pub fn tally() -> Tally {
    TURN.with(|turn| turn.borrow().tally)
}
