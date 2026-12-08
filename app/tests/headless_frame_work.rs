//! A frame of a flight flown does a bounded share of the work that
//! comes with new ground: one heavy piece of scenery (a tile decoded
//! or its mesh made) and a part of the shadows' heightfield.
//!
//! The flight is at Mach 2 at 150 m over San Francisco, where the
//! buildings' tiles come fastest. The work is counted, not timed
//! (`app::turn`): the count is the same on any machine. On the bench
//! worker a piece is 40 ms at most and the heightfield's part 3 ms.

use app::turn;
use headless::loaded;

const DAY: &str = "date=2026-04-20&time=17:30";

/// Mach 2 at sea level, m/s.
const SPEED: f64 = 686.0;

/// The frames flown: ten seconds, 6.9 km, over three of the
/// heightfield's reaches.
const FRAMES: u32 = 600;

#[test]
fn a_frame_at_mach_2_does_one_piece_and_a_part_of_the_heightfield() {
    let query = format!("?lat=37.78&lon=-122.50&agl=150&heading=110&speed={SPEED}&carried&stepped=60&{DAY}");
    let sim = &mut loaded(&query, headless::SMALL);
    let before = sim.work();
    for _ in 0..FRAMES {
        sim.steps(1);
        sim.fly();
    }
    let work = sim.work();
    eprintln!("frame work: {work:?} after {before:?}");
    assert!(work.frames - before.frames >= FRAMES - 1, "{} frames of {FRAMES} were of a flight flown", work.frames - before.frames);

    // One piece a frame, and there were pieces to hold back.
    assert!(work.most.pieces <= 1, "a frame did {} heavy pieces", work.most.pieces);
    assert!(work.pieces - before.pieces >= 20, "only {} heavy pieces in the flight", work.pieces - before.pieces);

    // A part of the heightfield a frame: the last cell of a frame may
    // be a march upwind over its share.
    let most = turn::FRAME_WORK + turn::MARCH_WORK + 1;
    assert!(work.most.heights <= most, "a frame worked out {} heights and cells, over {most}", work.most.heights);
    // Three whole ones at least were made: 131,072 heights each.
    assert!(work.heights - before.heights >= 3 * turn::HEIGHTS, "{} heights worked out, under three heightfields", work.heights - before.heights);

    // The heightfield drawn with was made about a point no further
    // back than its reach and two seconds of flight: 3.3 km of the
    // 7.7 km to the fine level's edge.
    let furthest = turn::REACH + 2.0 * SPEED;
    assert!(work.most.adrift <= furthest, "the heightfield was made {:.0} m back, over {furthest:.0} m", work.most.adrift);
    assert!(work.most.adrift > turn::REACH, "the heightfield was never left behind: {:.0} m", work.most.adrift);
}
