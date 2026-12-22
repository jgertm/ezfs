//! A scene is complete whichever scene the program drew before it. Of an
//! airport's pavement a scene keeps the levels that the one before it
//! loaded, so that it judges the rest chunk by chunk, not the airport as
//! a whole (`Landmarks::pavement`, `far_covers`).

/// The Deck's picture, which the pictures of the comparisons have.
const DECK: (u32, u32) = (1280, 720);

const SCENE: &str = "paused&still&camera=cockpit&hide-aircraft&date=2026-04-20&time=18:30";

/// Two landmarks beside San José's airport, each with it in sight.
const PAYPAL_PARK: &str = "lat=37.3526526&lon=-121.9239052&agl=117&heading=211&pitch=-31";
const SAP_CENTER: &str = "lat=37.3319133&lon=-121.8996119&agl=121&heading=305&pitch=-33";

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
