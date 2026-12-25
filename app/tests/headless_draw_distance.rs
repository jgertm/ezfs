//! How far out the houses are drawn, by the tiles of buildings chosen
//! (`app::buildings`, `building::lod`): a tile of level 11 or finer
//! holds every house, level 10 only blocks taller than
//! their tolerance (`building::lod::LOW_LEFT_OUT`). The tiles are chosen
//! by the picture's pixels times the reach (`render::scale::REACH`),
//! so the houses reach out with it.
//!
//! Near Byron, at the east edge of the bay's towns, a Steam Deck's
//! 1280 by 720 picture from the cockpit at pattern height.

use serde_json::Value;
use sim::geodesy::{self, Geodetic};

/// The Deck's picture in Gaming Mode.
const DECK: (u32, u32) = (1280, 720);

/// Byron's airport, C83, looking north-west to Brentwood at pattern
/// height, by day.
const BYRON: &str = "paused&still&trace-buildings&camera=cockpit&hide-aircraft&lat=37.8284&lon=-121.6258&agl=300&heading=330&pitch=-3&date=2026-11-29&time=20:00";

/// The finest level of buildings' tiles that holds blocks no taller
/// than their tolerance: `building::lod::LOW_LEFT_OUT`.
const LOW_LEFT_OUT: u32 = 10;

/// A tile of buildings drawn: its level, how far its middle is from the
/// eye, m, and how many parts it holds.
struct Drawn {
    level: u32,
    distance: f64,
    parts: u64,
}

/// The tiles of buildings the settled picture draws.
fn drawn(sim: &app::native::Sim) -> Vec<Drawn> {
    let trace: Value = serde_json::from_str(&sim.body("data-buildings-trace").expect("trace-buildings publishes its trace")).expect("the trace is JSON");
    let eye: Vec<f64> = trace["eye"].as_array().expect("eye").iter().map(|v| v.as_f64().unwrap()).collect();
    let eye = glam::DVec3::new(eye[0], eye[1], eye[2]);
    let parts = |id: &Value| {
        trace["nodes"].as_array().unwrap().iter().find(|n| n["id"] == *id).and_then(|n| n["parts"].as_u64()).unwrap_or(0)
    };
    trace["draws"]
        .as_array()
        .expect("draws")
        .iter()
        .map(|id| {
            let (level, x, y) = (id[0].as_u64().unwrap() as u32, id[1].as_f64().unwrap(), id[2].as_f64().unwrap());
            let size = 180.0 / f64::from(1u32 << level);
            let middle = geodesy::to_ecef(Geodetic::from_degrees((y + 0.5) * size - 90.0, (x + 0.5) * size - 180.0, 0.0));
            Drawn { level, distance: middle.distance(eye), parts: parts(id) }
        })
        .collect()
}

/// The farthest middle of a tile that holds houses, m.
fn houses_reach(drawn: &[Drawn]) -> f64 {
    drawn.iter().filter(|d| d.level > LOW_LEFT_OUT && d.parts > 0).map(|d| d.distance).fold(0.0, f64::max)
}

/// The tiles by level: how many, the nearest and farthest, and their
/// parts.
fn table(what: &str, drawn: &[Drawn]) {
    println!("{what}: houses to {:.1} km", houses_reach(drawn) / 1000.0);
    for level in 10..=16 {
        let at: Vec<&Drawn> = drawn.iter().filter(|d| d.level == level).collect();
        if at.is_empty() {
            continue;
        }
        let near = at.iter().map(|d| d.distance).fold(f64::INFINITY, f64::min);
        let far = at.iter().map(|d| d.distance).fold(0.0, f64::max);
        let parts: u64 = at.iter().map(|d| d.parts).sum();
        println!("  level {level}: {:3} tiles, {:5.1} to {:5.1} km, {parts} parts", at.len(), near / 1000.0, far / 1000.0);
    }
}

fn settle(sim: &mut app::native::Sim, query: &str) {
    sim.set_scene(&format!("?{query}")).expect("the scene");
    headless::until(sim, 900, "a complete picture", |sim| sim.body("data-settled").as_deref() == Some("true"));
}

/// At the farthest reach the houses are drawn further out
/// (`render::scale::REACH`).
#[test]
fn the_houses_reach_out_with_the_reach() {
    let mut sim = headless::settled(&format!("{BYRON}&reach=1"), DECK);
    let near = drawn(&sim);
    table("reach 1", &near);
    settle(&mut sim, &format!("{BYRON}&reach=1.25"));
    let far = drawn(&sim);
    table("reach 1.25", &far);
    let (near, far) = (houses_reach(&near), houses_reach(&far));
    assert!(near > 5000.0, "a district ends near Byron where it is still seen: {near:.0} m");
    assert!(far >= 1.1 * near, "at a reach of 1.25 the houses reach {far:.0} m, against {near:.0} m");
}

/// The triangles that each pass of the settled picture draws.
fn triangles(sim: &mut app::native::Sim) -> Vec<(String, u64)> {
    headless::until(sim, 900, "the picture's counts", |sim| sim.body("data-stats").is_some());
    let stats = headless::json(sim, "data-stats");
    let passes = stats["passes"].as_array().expect("passes");
    passes.iter().map(|p| (p["name"].as_str().expect("a name").to_string(), p["triangles"].as_u64().expect("triangles"))).collect()
}

/// A view without buildings, over Lake Tahoe, draws the same after a view
/// with buildings as in a new simulator.
#[test]
fn the_buildings_of_the_view_before_are_not_drawn() {
    let tahoe = BYRON.replace("lat=37.8284&lon=-121.6258", "lat=39.0&lon=-120.03");
    let alone = triangles(&mut headless::settled(&tahoe, DECK));
    let mut sim = headless::settled(BYRON, DECK);
    assert!(!drawn(&sim).is_empty(), "no buildings drawn near Byron");
    settle(&mut sim, &tahoe);
    assert!(drawn(&sim).is_empty(), "buildings at Lake Tahoe");
    assert_eq!(triangles(&mut sim), alone);
}

/// Whether each tile of buildings that the picture draws is held, by the
/// trace of the last frame.
fn whole(sim: &app::native::Sim) -> bool {
    let trace: Value = serde_json::from_str(&sim.body("data-buildings-trace").expect("trace-buildings publishes its trace")).expect("the trace is JSON");
    let held: std::collections::HashSet<String> = trace["nodes"].as_array().expect("nodes").iter().filter(|n| n["gpu"] == true).map(|n| n["id"].to_string()).collect();
    let draws = trace["draws"].as_array().expect("draws");
    !draws.is_empty() && draws.iter().all(|id| held.contains(&id.to_string()))
}

/// With room for the buildings of one view and not of two, the second view
/// refuses tiles, and has them all once the first's have gone.
#[test]
fn a_tile_with_no_room_comes_when_there_is() {
    let santa_rosa = BYRON.replace("lat=37.8284&lon=-121.6258", "lat=38.4400&lon=-122.7100");
    let mut sim = headless::settled(&format!("{BYRON}&buildings=room:40"), DECK);
    assert!(whole(&sim), "no room for one view");
    sim.set_scene(&format!("?{santa_rosa}")).expect("the scene");
    let refused = std::cell::Cell::new(false);
    headless::until(&mut sim, 900, "a complete picture", |sim| {
        refused.set(refused.get() || sim.renderer().refuses_bridges());
        sim.body("data-settled").as_deref() == Some("true")
    });
    assert!(refused.get(), "room for both views: nothing was tested");
    headless::frames(&mut sim, 3);
    assert!(!sim.renderer().refuses_bridges());
    assert!(whole(&sim), "a tile is still a hole");
}

/// A window as wide as three 4K screens in a row, wider than WebGPU's
/// default limits allow a texture to be.
#[test]
fn a_window_may_be_wider_than_a_page() {
    let mut sim = headless::start(&format!("{}&detail=0.01", headless::PLAIN), headless::SMALL);
    sim.draw_every_frame();
    sim.resize(11520, 2160);
    headless::frames(&mut sim, 3);
    assert_eq!(sim.renderer().size(), (11520, 2160));
}

/// The tables for views near Byron and over Palo Alto, without the
/// reach and at each of its steps: a measure, not a test.
/// `bazelisk test //app:headless_draw_distance_test --test_arg=--ignored --test_arg=--nocapture --test_output=all`.
#[test]
#[ignore]
fn views() {
    let views = [
        ("Byron, 300 m, to Brentwood", BYRON.to_string()),
        ("Byron, 1200 m, to Brentwood", BYRON.replace("agl=300", "agl=1200")),
        ("Byron, 300 m, to Tracy", BYRON.replace("heading=330", "heading=120")),
        ("Palo Alto, 450 m", "paused&still&trace-buildings&camera=cockpit&hide-aircraft&lat=37.4743&lon=-122.1389&agl=450&heading=300&pitch=-3&date=2026-11-29&time=20:00".to_string()),
    ];
    let mut sim = headless::start(&format!("{}&reach=1", views[0].1), DECK);
    for (name, query) in &views {
        for reach in ["1", "1.1", "1.2", "1.25"] {
            settle(&mut sim, &format!("{query}&reach={reach}"));
            table(&format!("{name}, reach {reach}"), &drawn(&sim));
        }
    }
}
