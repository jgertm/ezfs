//! The exposure of a flight whose scenery is still on its way. The no-op
//! device reads every picture as the darkest night: what the meter asks
//! for is far from the day's exposure that a flight starts with.

use app::native::{Fault, cut};
use headless::{Sim, start, until};

/// The exposure now, and the frame whose reading it is from: `data-exposure`.
fn exposure(sim: &Sim) -> Option<(f64, u64)> {
    let said = sim.body("data-exposure")?;
    let words: Vec<&str> = said.split_whitespace().collect();
    let frame = words.iter().position(|&word| word == "frame").expect("a frame") + 1;
    Some((words[0].parse().expect("an exposure"), words[frame].parse().expect("a number")))
}

/// A file that never comes does not keep the first picture at the
/// day's exposure, nor stop the exposure after it.
#[test]
fn the_exposure_waits_for_no_scenery() {
    // One set of lights, so that the others have the way to themselves.
    let gone = std::cell::OnceCell::new();
    cut(Some(Box::new(move |path| {
        let path = path.split('?').next().unwrap_or(path);
        (path.ends_with(".lights.json") && gone.get_or_init(|| path.to_string()) == path).then_some(Fault::Dropped)
    })));
    let sim = &mut start(&format!("?date=2026-12-26&time=00:45&{}", headless::PLAIN), headless::SMALL);
    until(sim, 900, "the picture shown", |sim| sim.marked("ready"));
    assert!(!sim.completed(), "all the scenery came");
    let (ev, read) = exposure(sim).expect("the first picture is shown at the day's exposure");
    assert!(ev < 5.0, "the first picture is shown at EV {ev}");
    until(sim, 3000, "the exposure goes on", |sim| exposure(sim).is_some_and(|(_, frame)| frame > read + 10));
    assert!(!sim.completed(), "all the scenery came");
    // Another time of day, as from the menu: its first reading at once.
    sim.set_scene(&format!("?date=2026-04-20&time=17:30&{}", headless::PLAIN)).expect("a scene");
    let cut = sim.renderer().frame();
    until(sim, 900, "a reading of the new scene", |sim| exposure(sim).is_some_and(|(_, frame)| frame >= cut));
    assert!(!sim.completed(), "all the scenery came");
}
