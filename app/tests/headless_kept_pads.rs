//! The tuning of a gamepad and of the mouse, the automatic rudder, and that
//! the first-flight tutorial is completed are there again in the next run of the native program (app/src/native/gamepad.rs).

use headless::{PLAIN, SMALL, Sim, action, choose, focus_row, frames, key, menu, pad, pause, resume, settled, tap, until};

const ID: &str = "Fake Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)";

/// A run of the program, on its Gamepad screen: flown by the pad, or by
/// the mouse.
fn run(mouse: bool) -> Sim {
    let mut sim = settled(&format!("?still&date=2026-04-20&time=17:30&{PLAIN}"), SMALL);
    let s = &mut sim;
    if mouse {
        assert!(s.mouse_may_capture());
        s.mouse_captured();
        s.mouse_moved(60.0, 0.0);
        frames(s, 3);
        key(s, "Escape");
        frames(s, 2);
    } else {
        tap(s, &mut pad(ID, "standard"), 2);
    }
    key(s, "Escape");
    for screen in ["Controls", "Gamepad"] {
        until(s, 600, "the menu", |sim| !menu(sim).is_empty());
        choose(s, screen);
        until(s, 600, screen, |sim| menu(sim) == screen);
    }
    sim
}

fn has(sim: &Sim, row: &str) -> bool {
    pause(sim)["rows"].as_array().is_some_and(|rows| rows.iter().any(|r| r == row))
}

#[test]
fn the_next_run_has_the_tuning_of_the_last() {
    let file = std::path::PathBuf::from(std::env::var("TEST_TMPDIR").expect("TEST_TMPDIR")).join("data/controls.json");
    app::native::keep_pads_in(file.clone());
    let kept = |what: &str| {
        let began = std::time::Instant::now();
        while !std::fs::read_to_string(&file).is_ok_and(|text| text.contains(what)) {
            assert!(began.elapsed().as_secs() < 20, "{what} was not kept in {}", file.display());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let mut sim = run(false);
    focus_row(&mut sim, "Invert pitch");
    key(&mut sim, "Enter");
    assert!(has(&sim, "Invert pitch   on"));
    kept(ID);
    drop(sim);

    let mut sim = run(true);
    focus_row(&mut sim, "Travel");
    key(&mut sim, "ArrowRight");
    assert!(has(&sim, "Travel   450 px"));
    kept("mouse");
    // From Aircraft Actions, in flight.
    resume(&mut sim);
    assert!(!sim.address().contains("auto-rudder"));
    action(&mut sim, "AutoRudder");
    assert!(sim.address().contains("&auto-rudder=on"));
    kept("auto-rudder");
    drop(sim);

    assert!(has(&run(false), "Invert pitch   on"));
    let sim = run(true);
    assert!(has(&sim, "Travel   450 px") && sim.address().contains("&auto-rudder=on"));
    drop(sim);

    // The tutorial's prompt, in each run until the last step is done.
    let offered = |sim: &Sim| sim.body("data-tutorial").is_some_and(|t| t.contains("offer"));
    let visit = |more: &str| settled(&format!("?offer&{more}date=2026-04-20&time=17:30&{PLAIN}"), SMALL);
    for _ in 0..2 {
        let mut sim = visit("");
        until(&mut sim, 60, "the prompt", offered);
        assert!(!std::fs::read_to_string(&file).unwrap().contains("tutorial"), "kept before the tutorial is completed");
    }
    let mut sim = visit("tutorial=menu&");
    until(&mut sim, 600, "the last step", |sim| sim.body("data-tutorial").is_some_and(|t| t.contains("\"menu\"")));
    key(&mut sim, "Escape");
    until(&mut sim, 60, "the menu", |sim| menu(sim) == "Paused");
    resume(&mut sim);
    until(&mut sim, 600, "the end", |sim| sim.body("data-tutorial").is_some_and(|t| t.contains("ended")));
    kept("tutorial");
    app::native::skip_clock(5000.0);
    until(&mut sim, 60, "the end's line gone", |sim| sim.body("data-tutorial").is_none());
    drop(sim);
    let mut sim = visit("");
    frames(&mut sim, 5);
    assert!(sim.body("data-tutorial").is_none(), "the prompt after the tutorial is completed");
}
