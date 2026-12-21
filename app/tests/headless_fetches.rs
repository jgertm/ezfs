//! What a start in a dense place fetches before its picture settles: the
//! web page pays this on every start (`//app:headless`).
//!
//! The flight is the Deck's dense route, 750 ft over the west of San
//! Francisco at noon, heading 084 to downtown (`deck/flights/routes.json`).

use headless::settled;

/// The Steam Deck's screen.
const DECK: (u32, u32) = (1280, 800);

/// The pages of the landmark list a start may fetch, bytes: the 6.1 MB
/// this start fetched, with a margin of a quarter.
const PAGES: u64 = 7_600_000;

#[test]
fn a_dense_start_fetches_few_landmark_pages() {
    let sim = settled("?lat=37.771&lon=-122.47&heading=84&agl=229&speed=80&carried&hide-aircraft&date=2026-06-15&time=20:10", DECK);
    let fetched = sim.fetched();
    eprintln!("fetched before the picture settled, bytes: {fetched:?}");
    let pages = fetched.get("pages").copied().unwrap_or(0);
    assert!(pages > 0, "no landmark pages came");
    assert!(pages <= PAGES, "the landmark pages came to {pages} bytes, more than {PAGES}");
}
