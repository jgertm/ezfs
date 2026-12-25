//! The geoid's tiles at a new place, on a link that is slow: they are
//! asked for before the rest of the world's, and what is pressed while
//! they are awaited does not end the program.
//!
//! A tile that does not come is a named pipe in its place, which another
//! thread's read of it waits for.

use std::path::Path;

use headless::{Sim, fill, flight, frames, menu, pause, press, start_over, text, until};

fn pipe(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let path = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0, "{}", std::io::Error::last_os_error());
}

/// Flies on, `done` asked after each frame, for 60 s at the most.
fn wait(sim: &mut Sim, what: &str, done: impl Fn(&Sim) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !done(sim) {
        assert!(std::time::Instant::now() < deadline, "{what} did not come");
        frames(sim, 1);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn a_new_place_does_not_wait_for_the_rest_of_the_sea() {
    let over = std::path::PathBuf::from(std::env::var("TEST_TMPDIR").expect("a directory")).join("over");
    // The first of the rest, off Baja California, and New York's own.
    let (first, york) = ("assets/geoid/tiles/10_03.geoid", "assets/geoid/tiles/13_10.geoid");
    pipe(&over.join(first));
    pipe(&over.join(york));
    headless::prepare_aside();
    app::native::load_wide();
    let sim = &mut start_over(&format!("?date=2026-04-20&time=17:30&{}", headless::PLAIN), headless::SMALL, over.clone());
    wait(sim, "the picture", |sim| sim.completed());
    press(sim, "KeyI", "i");
    fill(sim, "airport-code", "KJFK");
    wait(sim, "the airport", |sim| pause(sim)["airport"]["name"].as_str().is_some_and(|n| n.contains("KENNEDY")));
    press(sim, "KeyP", "p");
    wait(sim, "the menu's end", |sim| menu(sim).is_empty());

    // The autopilot's key and the trim's, sea level not there.
    press(sim, "Backslash", "\\");
    press(sim, "Equal", "=");
    frames(sim, 5);
    let tile = std::fs::read(york).expect("New York's tile");
    std::thread::spawn({
        let york = over.join(york);
        move || std::fs::write(york, tile).unwrap()
    });
    wait(sim, "New York", |sim| flight(sim)["airport"] == "KJFK" && text(sim, "warning").is_empty());
    until(sim, 60, "its runway", |sim| flight(sim)["on_ground"] == true && flight(sim)["crashed"] == false);
    // The first of the rest may come now: its reader waits for it.
    std::thread::spawn(move || std::fs::write(over.join(first), b"late"));
    frames(sim, 60);
}
