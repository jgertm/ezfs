//! What a start in a dense place fetches before its picture settles: the
//! web page pays this on every start (`//app:headless`).
//!
//! And what the program says of a file that it cannot read. The failures are the whole program's: no other test here
//! may make one.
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

/// A tile of roads in a format that the program does not read, as the data of
/// another build has: the picture is without its roads and its street lights,
/// and looks whole. The program that flies hears which file, and why.
#[test]
fn a_tile_that_cannot_be_read_is_said() {
    const TILE: &str = "assets/roads/roads_8_81_181/13/2620/5815.road";
    let over = std::path::PathBuf::from(std::env::var("TEST_TMPDIR").expect("TEST_TMPDIR")).join("other-build");
    let file = over.join(TILE);
    std::fs::create_dir_all(file.parent().expect("a directory")).expect("the directory");
    std::fs::write(&file, [b"FSRD".as_slice(), &[0; 64]].concat()).expect("the tile");
    let mut sim = headless::start_over(&format!("?paused&still&date=2026-04-20&time=18:30&lat=37.7599&lon=-122.4223&agl=350&heading=27"), DECK, over);
    headless::until(&mut sim, 900, "the scene", |sim| sim.body("data-settled").as_deref() == Some("true"));
    let failures = app::native::failures();
    assert!(!failures.is_empty() && failures.iter().all(|f| f.starts_with(TILE) && f.contains("unsupported format version 0")), "{failures:#?}");
}
