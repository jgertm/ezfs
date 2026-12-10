//! The addresses the simulator asks its site for (`//app:asked_addresses`,
//! headless/asked.rs), as a publish holds the release to them: the
//! flights finish, and the list has the pause menu's map's index and
//! tiles, the tiles by label. A publish builds the same list; a flight
//! that cannot finish stops the publish.

#[test]
fn the_flights_ask_for_the_map() {
    let path = std::env::var("ASKED").expect("ASKED is set by the build");
    let asked = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let lines: Vec<&str> = asked.lines().collect();
    assert!(lines.iter().any(|a| a.starts_with("assets/chart/tiles/index.json")), "no chart index in {path}");
    let tiles = lines.iter().filter(|a| a.starts_with("assets/chart/tiles/") && a.contains(".chart?v=")).count();
    assert!(tiles > 0, "no chart tile by label in {path}");
}
