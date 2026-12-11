//! What the buildings' reach costs at each step (`app::reach`,
//! `render::scale`, "Reach"), from the tiles a settled picture would
//! draw: the city's cost at full detail is the budget, and sparse
//! country reaches further than a city for it.
//!
//! The picture is settled at the farthest step, so that the tiles of
//! every step are known; the costs are read from
//! `data-buildings-cost`.

use serde_json::Value;

/// A Steam Deck's picture in Gaming Mode.
const DECK: (u32, u32) = (1280, 800);

const FARTHEST: &str = "2.5";

/// Over the middle of San Francisco at 450 m, looking north-north-east
/// over SoMa to the Financial District: the city the budget is.
const CITY: &str = "paused&still&trace-buildings&camera=cockpit&hide-aircraft&lat=37.7700&lon=-122.4050&agl=450&heading=20&pitch=-5&date=2026-11-29&time=20:00";

/// Over Byron at 300 m, looking north-west to Brentwood.
const BRENTWOOD: &str = "paused&still&trace-buildings&camera=cockpit&hide-aircraft&lat=37.8284&lon=-121.6258&agl=300&heading=330&pitch=-3&date=2026-11-29&time=20:00";

/// Over the farms of the Central Valley west of Tracy at 300 m, looking
/// east.
const VALLEY: &str = "paused&still&trace-buildings&camera=cockpit&hide-aircraft&lat=37.7900&lon=-121.5200&agl=300&heading=90&pitch=-3&date=2026-11-29&time=20:00";

/// Over Palo Alto at 450 m.
const PALO_ALTO: &str = "paused&still&trace-buildings&camera=cockpit&hide-aircraft&lat=37.4743&lon=-122.1389&agl=450&heading=300&pitch=-3&date=2026-11-29&time=20:00";

/// The cost at each step: the share of the budget, as the page says it.
fn shares(cost: &Value) -> Vec<f64> {
    cost["steps"].as_array().expect("steps").iter().map(|s| s["share"].as_f64().unwrap_or(f64::INFINITY)).collect()
}

/// The farthest step under `room` of the budget.
fn farthest_under(shares: &[f64], room: f64) -> usize {
    shares.iter().rposition(|&s| s <= room).unwrap_or(0)
}

fn settle(sim: &mut app::native::Sim, query: &str) -> Value {
    sim.set_scene(&format!("?{query}")).expect("the scene");
    headless::until(sim, 900, "a complete picture", |sim| sim.body("data-settled").as_deref() == Some("true"));
    headless::json(sim, "data-buildings-cost")
}

fn table(name: &str, cost: &Value) {
    println!("{name}: {} rows, the air lets {:.2} be seen", cost["pixels"], cost["seen"].as_f64().unwrap_or(f64::NAN));
    for s in cost["steps"].as_array().unwrap() {
        println!(
            "  reach {:.3}: {:5} tiles, {:8} triangles, {:7.1} kB, {:.2} of the budget",
            s["reach"].as_f64().unwrap(),
            s["tiles"],
            s["triangles"],
            s["bytes"].as_f64().unwrap() / 1e3,
            s["share"].as_f64().unwrap_or(f64::INFINITY)
        );
    }
}

/// The city at full detail is the budget, and takes no step out; the
/// country past Byron and the farms of the valley go to the farthest.
#[test]
fn sparse_country_reaches_further_than_the_city() {
    let mut sim = headless::start(&format!("{CITY}&reach=1"), DECK);
    let city = settle(&mut sim, &format!("{CITY}&reach=1"));
    table("city", &city);
    let city = shares(&city);
    assert!((0.9..=1.1).contains(&city[0]), "the city at full detail is the budget: {city:?}");
    assert_eq!(farthest_under(&city, render::scale::REACH_ROOM), 0, "the city takes no step out: {city:?}");
    for (name, query) in [("Brentwood", BRENTWOOD), ("valley", VALLEY)] {
        let cost = settle(&mut sim, &format!("{query}&reach={FARTHEST}"));
        table(name, &cost);
        let shares = shares(&cost);
        assert_eq!(farthest_under(&shares, render::scale::REACH_ROOM), render::scale::REACH.len() - 1, "{name}: {shares:?}");
    }
}

/// The costs at each step, over the city at pictures of 720 to 2160
/// rows and over the other places on a Deck: a measure for `reach::CITY`,
/// not a test.
/// `bazelisk test //app:headless_reach_test --test_arg=--ignored --test_arg=--nocapture --test_output=all`.
#[test]
#[ignore]
fn costs() {
    for size in [(1280, 720), (1280, 800), (1920, 1080), (2560, 1440), (3840, 2160)] {
        let mut sim = headless::start(&format!("{CITY}&reach=1"), size);
        let cost = settle(&mut sim, &format!("{CITY}&reach={FARTHEST}"));
        table(&format!("city at {}x{}", size.0, size.1), &cost);
    }
    let mut sim = headless::start(&format!("{CITY}&reach=1"), DECK);
    for (name, query) in [("Brentwood", BRENTWOOD), ("valley", VALLEY), ("Palo Alto", PALO_ALTO)] {
        let cost = settle(&mut sim, &format!("{query}&reach={FARTHEST}"));
        table(name, &cost);
    }
}
