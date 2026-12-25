//! The native program has other threads read the files and make the
//! ground's meshes. A fast flight over new ground then ends with a
//! complete picture, as it does with one thread. So has the menu its map.

/// Mach 2 at sea level, m/s.
const SPEED: f64 = 686.0;

#[test]
fn a_flight_over_new_ground_is_complete_with_meshes_made_aside() {
    headless::prepare_aside();
    let query = format!("?lat=37.78&lon=-122.50&agl=600&heading=110&speed={SPEED}&carried&stepped=60&date=2026-04-20&time=17:30&{}", headless::PLAIN);
    let mut sim = headless::start(&query, headless::SMALL);
    let wait = |sim: &mut headless::Sim, what: &str| {
        for _ in 0..10_000 {
            sim.fly();
            if sim.completed() && sim.unfinished().is_empty() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("{what} waits for {:?}", sim.unfinished());
    };
    wait(&mut sim, "the start");
    let before = sim.work().frames;
    for _ in 0..600 {
        sim.steps(1);
        sim.fly();
    }
    assert!(sim.work().frames - before >= 590, "{} frames were flown", sim.work().frames - before);
    wait(&mut sim, "the end of the flight");
}

/// The menu's map is made on another thread, and is the one the frame
/// thread makes.
#[test]
fn the_menu_has_the_map_that_a_thread_made() {
    headless::prepare_aside();
    let mut sim = headless::start(&format!("?paused&date=2026-04-20&time=19:00&{}", headless::PLAIN), (1280, 800));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
    let mut opened = false;
    while std::time::Instant::now() < deadline {
        sim.fly();
        std::thread::sleep(std::time::Duration::from_millis(5));
        if !sim.completed() || !sim.unfinished().is_empty() {
            continue;
        }
        if !opened && headless::menu(&sim) != "Paused" {
            headless::key(&mut sim, "Escape");
        }
        opened = true;
        let map = sim.map();
        let count = |key: &str| map[key].as_u64().unwrap_or(0);
        if count("tiles") > 0 && count("tiles") == count("asked") && !map["current"].is_null() {
            assert_eq!(map["current"], true, "the thread's map is another");
            return;
        }
    }
    panic!("no map of all that has come: {}", sim.map());
}

/// The menu opened as soon as the flight is ready has the whole map long
/// before the far scenery is there.
#[test]
fn the_menu_has_its_map_before_the_scenery_is_complete() {
    headless::prepare_aside();
    let mut sim = headless::start("?date=2026-04-20&time=19:00", (3024, 1726));
    headless::until(&mut sim, 10_000, "ready", |sim| sim.marked("ready"));
    headless::key(&mut sim, "Escape");
    assert_eq!(headless::menu(&sim), "Paused");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !sim.completed() && std::time::Instant::now() < deadline {
        let map = sim.map();
        let count = |key: &str| map[key].as_u64().unwrap_or(0);
        if count("tiles") > 0 && count("tiles") == count("asked") {
            let labels = map["labels"].as_array().unwrap();
            assert!(["KPAO", "KSFO", "San Jose"].iter().all(|name| labels.iter().any(|l| l == name)), "{labels:?}");
            return;
        }
        sim.fly();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("no whole map before the scenery ({:?} to come): {}", sim.unfinished(), sim.map());
}
