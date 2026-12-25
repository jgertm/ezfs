//! The aircraft of a picture that shows none is a file that nothing makes
//! again: the game must still read it.

#[test]
fn the_game_reads_the_stand_in() {
    let text = std::fs::read_to_string("comparisons/stand_in/flight.json").unwrap();
    if let Err(e) = sim::Aircraft::from_json(&text) {
        panic!("comparisons/stand_in/flight.json: {e}");
    }
}
