//! The simulator starts and flies without a browser and without a GPU
//! (`//app:headless`): the default start is on the runway with the
//! parking brake set, and the scene loads to a complete picture.

#[test]
fn the_app_starts_on_the_runway_and_its_scene_loads() {
    let mut sim = headless::start("?date=2026-04-20&time=17:30", (1280, 800));
    let frames = headless::until(&mut sim, 600, "a complete picture", |sim| sim.body("data-settled").as_deref() == Some("true"));
    eprintln!("headless: complete after {frames} frames");
    let flight = headless::json(&sim, "data-flight");
    assert_eq!(flight["airport"], "KPAO", "{flight}");
    assert_eq!(flight["parking_brake"], true, "{flight}");
    assert_eq!(headless::json(&sim, "data-controls")["brake"], 1.0);
}
