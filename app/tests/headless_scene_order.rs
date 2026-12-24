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
    then(&mut sim, &format!("{SCENE}&{SAP_CENTER}"));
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

/// The program asks for the pages of the land's index ahead of the one that
/// lists them. Those over the ocean are not there, which is no failure: only a
/// file that has to be there is. Here the page that lists them never comes.
#[test]
fn a_page_asked_for_ahead_may_not_be_there() {
    const LISTS: &str = "assets/land/bay_area_7_40_90/7/40/90.page";
    let mut sim = headless::try_start_without(&format!("?{SCENE}&lat=37.762&lon=-122.516&agl=240&heading=90&pitch=-28"), DECK, LISTS).expect("a start");
    headless::frames(&mut sim, 60);
    let failures = app::native::failures();
    assert!(!failures.is_empty() && failures.iter().all(|f| f.starts_with(LISTS)), "{failures:#?}");
}

/// The program at a second scene, complete.
fn then(sim: &mut headless::Sim, scene: &str) {
    sim.set_scene(&format!("?{scene}")).expect("the scene");
    for _ in 0..900 {
        headless::frames(sim, 1);
        if sim.body("data-settled").as_deref() == Some("true") {
            return;
        }
    }
    panic!("the second scene waits for {:?}", sim.unfinished());
}

/// The landmarks and the tiles of buildings and bridges, as drawn.
fn drawn(sim: &headless::Sim) -> (Vec<(Option<String>, u64)>, Vec<u64>) {
    let casting = sim.renderer().shadow_casting().expect("a frame drawn");
    let mut landmarks: Vec<_> = casting.landmarks.iter().map(|l| (sim.landmark_path((l.key >> 8) as usize), l.key & 0xff)).collect();
    landmarks.dedup();
    let mut tiles: Vec<u64> = casting.tiles.iter().map(|t| t.key).collect();
    tiles.dedup();
    (landmarks, tiles)
}

/// What a scene draws comes in the same order after another scene as in a
/// program of its own: where two surfaces meet, the order says which one
/// is seen. The list of landmarks comes in pages, in another order each
/// time, and the first scene has the second's pages come late.
#[test]
fn the_landmarks_are_drawn_in_the_same_order_after_another_scene() {
    let scene = format!("{SCENE}&{SAP_CENTER}");
    let (own, _) = drawn(&headless::settled(&scene, DECK));
    let mut sim = headless::settled(&format!("{SCENE}&lat=37.81&lon=-122.56&agl=450&heading=95"), DECK);
    then(&mut sim, &scene);
    assert!(own.len() > 20, "{} landmarks", own.len());
    assert_eq!(drawn(&sim).0, own);
}

/// The tiles of buildings are ordered from the camera. Two scenes that
/// draw the same tiles have an order each, though they are 90 m apart: a
/// flight keeps its order for that long (`REORDERED`).
#[test]
fn the_buildings_are_drawn_in_the_same_order_after_another_scene() {
    let scene = |lat: f64| format!("{SCENE}&landmarks=off&lamps=off&roads=off&lat={lat}&lon=-121.89&agl=1500&heading=0&pitch=-89");
    let (_, own) = drawn(&headless::settled(&scene(37.3464), headless::SMALL));
    let mut sim = headless::settled(&scene(37.3456), headless::SMALL);
    let (_, former) = drawn(&sim);
    let sorted = |tiles: &[u64]| tiles.iter().copied().collect::<std::collections::BTreeSet<_>>();
    assert!(sorted(&former) == sorted(&own) && former != own, "{former:x?} and {own:x?} are the same tiles in another order");
    then(&mut sim, &scene(37.3464));
    assert_eq!(drawn(&sim).1, own);
}

/// The lights are on the ground that the scene draws, not on what the
/// scene before it left loaded.
#[test]
fn the_lights_stand_on_the_same_ground_after_another_scene() {
    let scene = "paused&still&camera=cockpit&hide-aircraft&lat=37.9265&lon=-122.4185&agl=300&heading=48&pitch=-13&date=2026-06-15&time=07:00";
    let own = headless::settled(scene, DECK).lamps_drawn();
    let mut sim = headless::settled(&format!("{SCENE}&{SAP_CENTER}"), DECK);
    then(&mut sim, scene);
    let after = sim.lamps_drawn();
    assert!(own.len() > 1000 && after.len() == own.len(), "{} and {} lights", own.len(), after.len());
    let moved = own.iter().zip(&after).filter(|(a, b)| a != b).count();
    assert_eq!(moved, 0, "of {} lights", own.len());
}

/// The first frame of a night after a day has its lights. A still's
/// exposure is read from it.
#[test]
fn the_first_frame_of_a_night_after_a_day_has_its_lights() {
    let scene = |time: &str| format!("{SCENE}&{SAP_CENTER}").replace("time=18:30", time);
    let mut sim = headless::settled(&scene("time=20:00"), DECK);
    let day = sim.lamps_drawn().len();
    sim.set_scene(&format!("?{}", scene("time=07:00"))).expect("the scene");
    while !sim.completed() {
        headless::frames(&mut sim, 1);
    }
    let first = sim.lamps_drawn().len();
    then(&mut sim, &scene("time=07:00"));
    let night = sim.lamps_drawn().len();
    assert!(night > day + 1000, "{night} lights by night, {day} by day");
    assert_eq!(first, night);
}

/// The first scene that a program draws has the haze that later ones
/// have, which hides the glare of the far lights.
#[test]
fn the_first_scene_has_the_glare_that_a_later_one_has() {
    let scene = "paused&still&camera=cockpit&hide-aircraft&lat=37.8&lon=-122.25&agl=900&heading=300&date=2026-06-21&time=04:30";
    let mut sim = headless::settled(scene, DECK);
    let own = sim.body("data-glare");
    then(&mut sim, &format!("{SCENE}&{SAP_CENTER}"));
    then(&mut sim, scene);
    assert!(own.is_some());
    assert_eq!(own, sim.body("data-glare"));
}
