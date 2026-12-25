//! One heavy piece of scenery work a frame while the flight is flown.
//!
//! A tile of buildings takes tens of milliseconds to decode and as long
//! again to make its mesh, and a tile of the ground about 15 ms of the
//! Steam Deck to decode, and a page has one thread: several that came
//! between two frames made the next frame late by all of them. A task
//! waits here before each such piece (`heavy`). While the flight is
//! flown one of them goes on for each sixtieth of a second of frame
//! (`shares_of`), in the order they came; a page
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
    /// The pieces of heavy work that waited when the frame began.
    pub waiting: usize,
}

/// The time a frame's share of the work is for, s: a frame of a display
/// at 60 a second. A longer frame has as many shares as it is of these,
/// `MOST_SHARES` at most, so that as much is done in a second at any
/// frame rate.
pub const SHARE_TIME: f64 = 1.0 / 60.0;
pub const MOST_SHARES: u32 = 4;
/// The frames whose shortest gives a frame its shares (`frame`): the
/// rate of the display, which one long frame among them is not, so that
/// a frame after a long one does no more work for it.
pub const PACE_FRAMES: usize = 8;

/// The shares of a frame `dt` seconds long.
pub fn shares_of(dt: f64) -> u32 {
    ((dt / SHARE_TIME).round() as u32).clamp(1, MOST_SHARES)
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
    /// The frame's shares (`shares_of`), and the pieces it may still
    /// take, one a share.
    shares: u32,
    left: u32,
    /// The last `PACE_FRAMES` frames' times, s.
    recent: std::collections::VecDeque<f64>,
    waiting: Vec<Waker>,
}

thread_local! {
    static TURN: RefCell<Turn> = RefCell::new(Turn::default());
}

/// A frame of `dt` seconds begins: of a flight flown, with `flown`, and
/// then a piece of work for each of its shares may go on in it, in the
/// order they came.
pub fn frame(flown: bool, dt: f64) {
    let waiting = TURN.with(|turn| {
        let mut turn = turn.borrow_mut();
        let work = std::mem::take(&mut turn.work);
        if turn.flown {
            let tally = &mut turn.tally;
            tally.frames += 1;
            tally.most = Work {
                pieces: tally.most.pieces.max(work.pieces),
                heights: tally.most.heights.max(work.heights),
                adrift: tally.most.adrift.max(work.adrift),
                waiting: tally.most.waiting.max(work.waiting),
            };
            tally.pieces += work.pieces;
            tally.heights += work.heights;
        }
        turn.flown = flown;
        if turn.recent.len() == PACE_FRAMES {
            turn.recent.pop_front();
        }
        turn.recent.push_back(dt);
        turn.shares = shares_of(turn.recent.iter().copied().fold(f64::INFINITY, f64::min));
        turn.left = turn.shares;
        turn.work.waiting = turn.waiting.len();
        std::mem::take(&mut turn.waiting)
    });
    for waker in waiting {
        waker.wake();
    }
}

/// The frame does a heavy piece itself: the ground's mesh, in a page. It
/// takes one of the frame's shares, and a task that waits for it goes on in
/// a later frame.
pub fn take() {
    TURN.with(|turn| {
        let mut turn = turn.borrow_mut();
        turn.left = turn.left.saturating_sub(1);
        turn.work.pieces += 1;
    });
}

/// Ends when the work that waits for it may go on.
pub async fn heavy() {
    std::future::poll_fn(|context| {
        TURN.with(|turn| {
            let mut turn = turn.borrow_mut();
            // One a share, those that waited first as they are woken;
            // all of them where nothing is held back.
            if !turn.flown || turn.left > 0 {
                turn.left = turn.left.saturating_sub(1);
                turn.work.pieces += 1;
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

/// The shares of this frame of a flight flown (`shares_of`).
pub fn shares() -> u32 {
    TURN.with(|turn| turn.borrow().shares.max(1))
}
