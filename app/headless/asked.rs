//! Writes every address the simulator asks its site for in two flights,
//! each as the page would fetch it, a line an address: a file by its
//! name, or by its label (`path?v=<label>`). `deploy publish` holds the
//! release to the list: the public site must serve each of them
//! (deploy/src/release.rs, `unserved`).
//!
//! The flights are a day start at the first airport, flown until the
//! clouds' noise and the whole geoid have come and paused until the
//! map's tiles have come, and a night flight low over a city, flown to its complete picture: terrain, land, roads,
//! bridges, buildings, landmarks and lights.

use std::path::PathBuf;

use clap::Parser;

#[derive(Parser)]
struct Cli {
    /// The file to write
    #[arg(long)]
    out: PathBuf,
}

const DAY: &str = "date=2026-04-20&time=17:30";
const NIGHT: &str = "date=2026-06-15&time=07:00";

fn main() {
    let cli = Cli::parse();
    app::native::record_asked();
    let window = (1280, 720);

    let mut day = headless::loaded(&format!("?stepped=60&{DAY}"), window);
    headless::until(&mut day, 900, "the clouds' noise", |sim| sim.body("data-cloud-noise").as_deref() == Some("there"));
    let tiles = |sim: &headless::Sim| sim.body("data-geoid-tiles").and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    for _ in 0..3000 {
        if tiles(&day) == 648 {
            break;
        }
        day.steps(1);
        day.fly();
    }
    assert_eq!(tiles(&day), 648, "the whole geoid");
    // The pause menu's map: its index and the chart tiles about the
    // airport. The map is there only with the menu open.
    headless::key(&mut day, "Escape");
    headless::until(&mut day, 600, "the map's tiles", |sim| sim.map()["tiles"].as_u64().unwrap_or(0) > 0);
    drop(day);

    let night = headless::loaded(&format!("?lat=37.79&lon=-122.40&agl=400&heading=300&speed=60&{NIGHT}"), window);
    drop(night);

    let asked = app::native::asked();
    assert!(asked.iter().any(|a| a.contains("?v=")), "no address by label");
    std::fs::write(&cli.out, asked.join("\n") + "\n").unwrap_or_else(|e| panic!("{}: {e}", cli.out.display()));
}
