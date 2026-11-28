//! What the page fetches for a scene, and how long until its picture is
//! complete: each scene of `SCENES` loaded in a page of its own, as from
//! a first visit, and the files it asked for counted by kind. Printed,
//! not tested: for comparing a change to what is fetched before and
//! after (README, "What is drawn"). In no suite:
//!
//!     bazelisk test //gallery:loading_test --test_output=all
//!
//! A page of its own for each scene, against the rule that a browser
//! test loads the page once: a scene set in a page already loaded finds
//! the files it shares with the one before in the browser's memory, and
//! it is the first visit that is measured.

use std::path::Path;
use std::{env, fs};

/// What a file is, by its address.
const KINDS: [(&str, &str); 7] = [
    ("terrain tiles", ".ter"),
    ("terrain and road index pages", ".page"),
    ("road tiles", ".road"),
    ("landmark meshes", ".lmk"),
    ("bridge tiles", ".brg"),
    ("sets of lights", ".lights.json"),
    ("everything", ""),
];

#[test]
fn what_each_scene_fetches() {
    let input = |name: &str| env::var(name).unwrap_or_else(|_| panic!("{name} is set by the build"));
    let scenes: serde_json::Value = serde_json::from_str(&fs::read_to_string(input("SCENES_JSON")).expect("the scenes")).expect("JSON");
    let wanted: Vec<String> = input("SCENES").split(',').map(String::from).collect();
    let server = gallery::serve(Path::new(&input("SERVER")), &[]).expect("the server");
    let (mut chrome, _) = gallery::launch(1280, 720, browser::Renderer::of_test().expect("a renderer")).expect("Chrome");
    // Room to note every file: the browser notes 250 by default.
    chrome.before_every_page("performance.setResourceTimingBufferSize(100000);").expect("the script");
    for name in &wanted {
        let scene = scenes["scenes"].as_array().expect("scenes").iter().find(|s| s["name"] == name.as_str()).unwrap_or_else(|| panic!("no scene {name}"));
        let query = scene["query"].as_str().expect("a query");
        gallery::draw(&mut chrome, &server, query).expect("the picture");
        let complete = chrome
            .evaluate("performance.getEntriesByName('flightsim:complete')[0]?.startTime / 1000")
            .expect("the mark");
        let paths = chrome
            .evaluate("performance.getEntriesByType('resource').map(e => new URL(e.name).pathname)")
            .expect("the files");
        let paths: Vec<&str> = paths.as_array().expect("a list").iter().filter_map(|p| p.as_str()).collect();
        let counts: Vec<String> = KINDS.iter().map(|(kind, end)| format!("{kind} {}", paths.iter().filter(|p| p.ends_with(end)).count())).collect();
        println!("{name}: complete at {:.2} s; {}", complete.as_f64().unwrap_or(f64::NAN), counts.join(", "));
    }
}
