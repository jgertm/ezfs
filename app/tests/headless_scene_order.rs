//! A scene is complete, and is drawn from the same data, whichever scene
//! the program drew before it.

/// The Deck's picture, which the pictures of the comparisons have.
const DECK: (u32, u32) = (1280, 720);

const SCENE: &str = "paused&still&camera=cockpit&hide-aircraft&date=2026-04-20&time=18:30";

/// Two landmarks beside San José's airport, each with it in sight.
const PAYPAL_PARK: &str = "lat=37.3526526&lon=-121.9239052&agl=117&heading=211&pitch=-31";
const SAP_CENTER: &str = "lat=37.3319133&lon=-121.8996119&agl=121&heading=305&pitch=-33";

/// Of an airport's pavement a scene keeps the levels that the one before
/// it loaded, so that it judges the rest chunk by chunk, not the airport
/// as a whole (`Landmarks::pavement`, `far_covers`).
#[test]
fn an_airport_in_sight_of_two_scenes_is_complete_in_both() {
    let mut sim = headless::settled(&format!("{SCENE}&{PAYPAL_PARK}"), DECK);
    sim.set_scene(&format!("?{SCENE}&{SAP_CENTER}")).expect("the scene");
    for _ in 0..900 {
        headless::frames(&mut sim, 1);
        if sim.body("data-settled").as_deref() == Some("true") {
            return;
        }
    }
    panic!("the second scene waits for {:?}", sim.unfinished());
}

/// The land's colour is that of the scene's own date. A flight blends it
/// again only when the date has moved by half a day.
#[test]
fn the_land_is_blended_for_the_date_of_each_scene() {
    let scene = |time: &str| format!("paused&still&{}&lat=37.4&lon=-122.1&agl=500&date=2026-04-20&time={time}", headless::PLAIN);
    let blended = |sim: &headless::Sim| sim.land_blended().expect("land");
    let own = blended(&headless::settled(&scene("17:30"), headless::SMALL));
    let mut sim = headless::settled(&scene("21:00"), headless::SMALL);
    assert_ne!(blended(&sim), own);
    sim.set_scene(&format!("?{}", scene("17:30"))).expect("the scene");
    headless::frames(&mut sim, 1);
    assert_eq!(blended(&sim), own);
}
