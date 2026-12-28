//! The pause menu, driven as a pilot drives it: keys, a gamepad and the
//! pointer in; the menu's state out (`data-pause`, `data-menu`,
//! `data-weather`, the address).

use headless::{act, button, choose, fill, focus_row, frames, json, key, menu, pad, pause, pick, tap, until};
use serde_json::{Value, json};

const QUERY: &str = "?scale=off&still&pixels=320x200&date=2026-04-20&time=17:30&wind=0,0";

fn open() -> headless::Sim {
    let mut sim = headless::start(&format!("{QUERY}&{}", headless::PLAIN), (640, 480));
    until(&mut sim, 600, "a complete picture", |sim| sim.body("data-settled").as_deref() == Some("true"));
    sim
}

fn weather(sim: &headless::Sim) -> Value {
    json(sim, "data-weather")
}

/// What is changed on a screen is staged: the flight has none of it
/// until the first row applies it, all at once, and the address says
/// it. Discard drops what is staged.
#[test]
fn changes_are_staged_across_screens_and_committed_on_resume() {
    let mut sim = open();
    let before = weather(&sim);
    key(&mut sim, "Escape");
    assert_eq!(menu(&sim), "Paused");
    choose(&mut sim, "Weather");
    key(&mut sim, "ArrowDown");
    key(&mut sim, "ArrowRight");
    assert_eq!(pause(&sim)["fields"]["wind-speed"], "1");
    key(&mut sim, "Escape");
    choose(&mut sim, "Time");
    choose(&mut sim, "Noon");
    key(&mut sim, "Escape");
    choose(&mut sim, "Weight & balance");
    key(&mut sim, "ArrowRight");
    key(&mut sim, "Escape");
    choose(&mut sim, "Credits");
    key(&mut sim, "ArrowDown");
    key(&mut sim, "Escape");
    assert_eq!(weather(&sim), before);
    // The flight's clock stands while the menu is open.
    let frozen = json(&sim, "data-flight")["utc"].clone();
    frames(&mut sim, 20);
    assert_eq!(json(&sim, "data-flight")["utc"], frozen);
    choose(&mut sim, "Weather");
    assert_eq!(pause(&sim)["fields"]["wind-speed"], "1");
    pick(&mut sim, "weather-preset", "Coastal marine layer");
    assert_eq!(pause(&sim)["fields"]["marine"], "427,300");
    pick(&mut sim, "weather-preset", "Scattered cumulus");
    assert_eq!(pause(&sim)["fields"]["clouds"], "SCT035CU/065");
    assert_eq!(pause(&sim)["fields"]["marine"], "none");
    pick(&mut sim, "weather-preset", "High scattered cirrus");
    assert_eq!(pause(&sim)["fields"]["clouds"], "SCT250CI/300");
    pick(&mut sim, "weather-preset", "Clear and calm");
    assert_eq!(pause(&sim)["fields"]["marine"], "none");
    assert_eq!(pause(&sim)["fields"]["wind-speed"], "0");
    assert_eq!(weather(&sim), before);
    key(&mut sim, "Escape");
    // What is staged is counted on the first row: the weather, the
    // time and the loading.
    assert_eq!(pause(&sim)["rows"][0], "Apply changes and resume");
    choose(&mut sim, "Apply changes and resume");
    until(&mut sim, 600, "the menu closed", |sim| menu(sim).is_empty());
    let after = weather(&sim);
    // The address says what was applied (app/src/settings.rs), the
    // switches that are not settings kept as they were.
    let now = sim.address();
    assert!(
        now.starts_with(&format!("?scale=off&still&pixels=320x200&{}&date=", headless::PLAIN))
            && now.contains("&wind=0,0&temperature=18&pressure=1013&visibility=80&aerosol=continental-clean&load="),
        "{QUERY} became {now}"
    );
    assert_ne!(after, before);
    key(&mut sim, "Escape");
    choose(&mut sim, "Weather");
    key(&mut sim, "ArrowRight");
    key(&mut sim, "Escape");
    choose(&mut sim, "Discard");
    assert_eq!(weather(&sim), after);
    choose(&mut sim, "Resume");
    until(&mut sim, 600, "the menu closed", |sim| menu(sim).is_empty());
    assert_eq!(weather(&sim), after);
}

/// The pad's Start opens and closes the menu once a press, its d-pad
/// and faces move and choose, the pointer chooses the same rows, and a
/// layout the pilot set up maps other buttons to the same actions.
#[test]
fn gamepad_edges_and_pointer_share_focus() {
    let mut sim = open();
    let pad = &mut pad("test", "standard");
    button(&mut sim, pad, 9, true);
    assert_eq!(menu(&sim), "Paused");
    // Held, it does not close the menu again.
    button(&mut sim, pad, 9, true);
    assert_eq!(menu(&sim), "Paused");
    button(&mut sim, pad, 9, false);
    // The d-pad steps over the empty rows that part the groups.
    let aircraft_row = pause(&sim)["rows"].as_array().unwrap().iter().position(|r| r.as_str().unwrap().starts_with("Aircraft")).unwrap();
    tap(&mut sim, pad, 13);
    assert!(pause(&sim)["rows"][pause(&sim)["focus"].as_u64().unwrap() as usize].as_str().unwrap().starts_with("Mode"));
    tap(&mut sim, pad, 13);
    assert_eq!(pause(&sim)["focus"], aircraft_row);
    tap(&mut sim, pad, 0);
    assert_eq!(menu(&sim), "Aircraft");
    let options: Vec<usize> = pause(&sim)["actions"].as_array().unwrap().iter().enumerate().filter(|(_, a)| a["kind"] == "aircraft").map(|(i, _)| i).collect();
    // A row an aircraft: its speeds are beside the rows, not among them.
    assert_eq!(options[1], options[0] + 1, "a row an aircraft");
    tap(&mut sim, pad, 13);
    assert_eq!(pause(&sim)["focus"], options[1]);
    tap(&mut sim, pad, 12);
    assert_eq!(pause(&sim)["focus"], options[0]);
    tap(&mut sim, pad, 1);
    assert_eq!(menu(&sim), "Paused");
    assert_eq!(pause(&sim)["focus"], aircraft_row);
    // The pointer chooses the row under it, and the focus is remembered:
    // the Aircraft row, in the picture's pixels.
    let (x, y) = (55.0, 100.0);
    assert!(sim.pointer(x, y), "a click at {x}, {y}");
    frames(&mut sim, 1);
    assert_eq!(menu(&sim), "Aircraft");
    // The crumb at the upper left is the pointer's Back.
    assert!(sim.pointer(10.0, 8.0));
    frames(&mut sim, 1);
    assert_eq!(menu(&sim), "Paused");
    tap(&mut sim, pad, 9);
    assert_eq!(menu(&sim), "");
    // A layout set up maps the pad's own buttons to the same actions.
    let mut buttons: Vec<Value> = (0..17).map(|i| json!({"Button": i})).collect();
    for (action, physical) in [(9, 8), (0, 2), (1, 3), (12, 13), (13, 12)] {
        buttons[action] = json!({"Button": physical});
    }
    sim.set_layout("remapped", &json!({"axes": [], "buttons": buttons}).to_string());
    let pad = &mut headless::pad("remapped", "");
    tap(&mut sim, pad, 8);
    assert_eq!(menu(&sim), "Paused");
    tap(&mut sim, pad, 12);
    tap(&mut sim, pad, 12);
    assert_eq!(pause(&sim)["focus"], aircraft_row);
    tap(&mut sim, pad, 2);
    assert_eq!(menu(&sim), "Aircraft");
    tap(&mut sim, pad, 3);
    assert_eq!(menu(&sim), "Paused");
    tap(&mut sim, pad, 8);
    assert_eq!(menu(&sim), "");
}

/// The About row follows the About page's link, the flight staying
/// where it is.
#[test]
fn about_follows_the_about_page() {
    let mut sim = open();
    key(&mut sim, "Escape");
    choose(&mut sim, "About");
    assert_eq!(sim.take_links(), ["https://ezfs.fly/about/"]);
    // Exit, the last row, ends the program that drives the simulator.
    assert_eq!(pause(&sim)["rows"].as_array().unwrap().last().unwrap(), "Exit");
    assert!(!sim.ended());
    choose(&mut sim, "Exit");
    assert!(sim.ended());
    assert_eq!(menu(&sim), "Paused", "the flight is still here");
}

/// The About row shows the commit of a site that has one.
#[test]
fn about_shows_the_commit() {
    let over = std::path::PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("commit");
    std::fs::create_dir_all(over.join("web")).unwrap();
    std::fs::write(over.join("web/commit.txt"), "0123abcde\n").unwrap();
    let mut sim = headless::start_over(&format!("{QUERY}&{}", headless::PLAIN), (640, 480), over);
    frames(&mut sim, 1);
    key(&mut sim, "Escape");
    assert!(pause(&sim)["rows"].as_array().unwrap().iter().any(|r| r == "About   0123abcde"), "{}", pause(&sim)["rows"]);
}

/// A note belongs to the screen it was said on: an unknown airport code
/// is not still reported on Weather, nor the want of a gamepad on the
/// flight once the menu is closed.
#[test]
fn notes_belong_to_their_screen() {
    let mut sim = open();
    key(&mut sim, "Escape");
    choose(&mut sim, "Airport");
    until(&mut sim, 600, "the airports", |sim| pause(sim)["airports_ready"] == true);
    fill(&mut sim, "airport-code", "KXYZ");
    assert_ne!(pause(&sim)["note"], "", "an unknown code is reported");
    key(&mut sim, "Escape");
    choose(&mut sim, "Weather");
    assert_eq!(pause(&sim)["note"], "", "the airport's note on Weather");
    // A value stepped keeps its decimals, and no more: 5.5 km stepped
    // down is 5.0, to the step's multiple.
    fill(&mut sim, "visibility", "5.5");
    assert_eq!(pause(&sim)["fields"]["visibility"], "5.5");
    focus_row(&mut sim, "Visibility");
    key(&mut sim, "ArrowLeft");
    assert_eq!(pause(&sim)["fields"]["visibility"], "5.0");
    key(&mut sim, "Escape");
    // Back to the code it had, so that the flight can resume.
    choose(&mut sim, "Discard");
    choose(&mut sim, "Controls");
    choose(&mut sim, "Gamepad");
    until(&mut sim, 60, "the Gamepad screen", |sim| menu(sim) == "Gamepad");
    choose(&mut sim, "Set up gamepad");
    assert!(sim.text("setup").unwrap_or_default().contains("does not find a gamepad"), "the want of a pad is said");
    assert!(pause(&sim)["rows"].to_string().contains("does not find a gamepad"), "and shown: {}", pause(&sim)["rows"]);
    key(&mut sim, "Escape");
    until(&mut sim, 60, "the Controls screen", |sim| menu(sim) == "Controls");
    key(&mut sim, "Escape");
    until(&mut sim, 60, "the Paused screen", |sim| menu(sim) == "Paused");
    choose(&mut sim, "Resume");
    until(&mut sim, 600, "the menu closed", |sim| menu(sim).is_empty());
    frames(&mut sim, 3);
    assert_eq!(sim.text("setup").unwrap_or_default(), "", "the want of a pad stays on the flight");
    let _ = act;
}
