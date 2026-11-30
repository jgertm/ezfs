//! The bridges' and buildings' arenas over a flight of several places in
//! one page: the views of the board's shard that failed on the Mac on
//! 2026-11-30, set one after another in one loaded page as the board sets
//! them (`window.flightsimScene`). There the page panicked: the arena of
//! the bridges' and buildings' vertices had grown past WebGPU's largest
//! buffer, 256 MiB ("Buffer size (272552512) exceeds the max buffer size
//! limit", `CreateBuffer "bridges"`). A user flying from San Francisco to
//! San Jose and back would meet the same. `VIEWS` (views of
//! gallery/scoreboard.json) says which, in order. At the user's canvas,
//! 3024 by 1724: the page chooses its tiles by the picture's pixels.

use std::path::Path;

use serde_json::Value;

#[test]
fn a_flight_of_several_places_keeps_its_arenas_within_webgpu_s_limits() {
    let board: Value = serde_json::from_str(&std::fs::read_to_string(std::env::var("BOARD").expect("BOARD")).expect("the board")).expect("JSON");
    let views = std::env::var("VIEWS").expect("VIEWS");
    let query = |name: &str| -> String {
        let view = board["scenes"].as_array().expect("scenes").iter().find(|v| v["name"] == name).unwrap_or_else(|| panic!("no view {name}"));
        format!("{}&still", view["query"].as_str().expect("a query"))
    };
    let server = gallery::serve(Path::new(&std::env::var("SERVER").expect("SERVER")), &[]).expect("the server");
    let (mut chrome, _) = gallery::launch(3024, 1724, browser::Renderer::of_test().expect("a renderer")).expect("Chrome");
    for (i, name) in views.split(',').enumerate() {
        let picture = if i == 0 { gallery::draw(&mut chrome, &server, &query(name)) } else { gallery::draw_next(&mut chrome, &server, &query(name)) };
        let problems = gallery::problems(&chrome);
        println!(
            "{name}: {} MiB drawn from, {:.1} s; {}",
            picture.as_ref().map_or(0, |p| p.counts.memory_mib),
            picture.as_ref().map_or(0.0, |p| p.seconds),
            if problems.is_empty() { "fine".to_string() } else { format!("{problems:?}") }
        );
        assert!(problems.is_empty() && picture.is_ok(), "after {name}: {problems:#?} {:?}", picture.err());
    }
}
