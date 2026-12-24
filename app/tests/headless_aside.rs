//! The native program has other threads read the files and make the
//! ground's meshes. A fast flight over new ground then ends with a
//! complete picture, as it does with one thread.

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
