//! A frame of a flight flown does a bounded share of the work that
//! comes with new ground: a heavy piece of it (a tile of the ground or
//! of the scenery decoded, or a mesh made) and a part of the shadows'
//! heightfield for each sixtieth of a second it lasts (`app::turn`).
//!
//! The flight is at Mach 2 at 150 m over San Francisco, where the
//! buildings' tiles come fastest, at 60 frames a second and at 30, the
//! Steam Deck's. The work is counted, not timed: the count is the same
//! on any machine. On the bench worker a piece is 40 ms at most and
//! the heightfield's part 3 ms.

use app::turn;
use headless::loaded;

const DAY: &str = "date=2026-04-20&time=17:30";

/// Mach 2 at sea level, m/s.
const SPEED: f64 = 686.0;

/// The flight's length, s: 6.9 km, over three of the heightfield's
/// reaches.
const SECONDS: u32 = 10;

/// Flies the flight at `rate` frames a second and holds each frame to
/// `shares` shares of the work.
fn flown(rate: u32, shares: u32) -> turn::Tally {
    assert_eq!(turn::shares_of(1.0 / rate as f64), shares);
    let query = format!("?lat=37.78&lon=-122.50&agl=150&heading=110&speed={SPEED}&carried&stepped={rate}&{DAY}");
    let sim = &mut loaded(&query, headless::SMALL);
    let before = sim.work();
    let frames = SECONDS * rate;
    for _ in 0..frames {
        sim.steps(1);
        sim.fly();
    }
    let work = sim.work();
    eprintln!("frame work at {rate} frames a second: {work:?} after {before:?}");
    assert!(work.frames - before.frames >= frames - 1, "{} frames of {frames} were of a flight flown", work.frames - before.frames);

    // A piece a share, and there were pieces to hold back.
    assert!(work.most.pieces <= shares, "a frame did {} heavy pieces", work.most.pieces);
    assert!(work.pieces - before.pieces >= 20, "only {} heavy pieces in the flight", work.pieces - before.pieces);

    // A part of the heightfield a share: the last cell of a frame may
    // be a march upwind over it.
    let most = turn::FRAME_WORK * shares as usize + turn::MARCH_WORK + 1;
    assert!(work.most.heights <= most, "a frame worked out {} heights and cells, over {most}", work.most.heights);
    // Three whole ones at least were made: 131,072 heights each.
    assert!(work.heights - before.heights >= 3 * turn::HEIGHTS, "{} heights worked out, under three heightfields", work.heights - before.heights);

    // The heightfield drawn with was made about a point no further
    // back than its reach and two seconds of flight: 3.3 km of the
    // 7.7 km to the fine level's edge.
    let furthest = turn::REACH + 2.0 * SPEED;
    assert!(work.most.adrift <= furthest, "the heightfield was made {:.0} m back, over {furthest:.0} m", work.most.adrift);
    assert!(work.most.adrift > turn::REACH, "the heightfield was never left behind: {:.0} m", work.most.adrift);
    work
}

#[test]
fn a_frame_at_mach_2_does_one_piece_and_a_part_of_the_heightfield() {
    let work = flown(60, 1);
    // The pieces that wait are done within two fifths of a second.
    assert!(work.most.waiting <= 24, "{} pieces waited", work.most.waiting);
}

/// At 30 frames a second a frame has two shares: as much is done in a
/// second, and no more waits than at 60.
#[test]
fn a_frame_at_mach_2_and_30_frames_a_second_does_two() {
    let work = flown(30, 2);
    assert!(work.most.waiting <= 20, "{} pieces waited", work.most.waiting);
}
