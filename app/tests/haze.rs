//! The haze in front of distant land, as the page draws it from its
//! table (render/shaders/aerial_perspective.wgsl), against the same haze
//! marched at each pixel (`haze-truth=on`, render/shaders/terrain.wgsl,
//! `HAZE_TRUTH`). The table holds rays in fixed directions and
//! distances; the land's vertices read it. Each bin of directions
//! (`view_fixed::probe`) is a ratio, the table's luminance over the
//! truth's. A row of bins between 0.5° and 6.5° below level is held to
//! the truth: the median of its ratios within `TOLERANCE` of 1.
//!
//! Bins where the two pictures are the same are left out: there the sky
//! or open water is drawn, which reads the table in both. The sea's
//! haze is held by tests/water.rs. A headless test cannot check this:
//! the haze is in the pixels the GPU draws.
//!
//! Three places, by day: the Santa Cruz Mountains from over the Bay, the
//! mountains from above their ridges, Mount Diablo from the south west,
//! 900 m up, and the Sierra Nevada from 12 km over the Central Valley.

use crate::page;
use crate::view_fixed::{self, ELEVATION, SIZE};

use std::collections::BTreeMap;
use std::path::Path;
use std::{env, io};

use browser::Chrome;

/// How far the median ratio of a row may stray from 1: 2%. Rows stray by
/// up to 0.8%; with the table's rays stopped at the sea-level sphere,
/// land just beyond where they met it was 4.8% dark (2026-12-07).
const TOLERANCE: f64 = 0.02;

/// The fewest bins a row needs to be held to the tolerance.
const ROW: usize = 8;

#[test]
fn the_haze_over_distant_land_is_the_marched_haze() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(SIZE.0, SIZE.1, browser::Renderer::of_test()?)?;
    let mut worst = (0.0f64, String::new());
    for (view, place) in [
        ("over the Bay", "lat=37.62&lon=-122.30&agl=300&heading=225"),
        ("over the ridges", "lat=37.33&lon=-122.2&agl=300&heading=300"),
        ("Mount Diablo", "lat=37.8&lon=-122.02&agl=900&heading=62"),
        ("12 km up", "lat=37.6&lon=-121.0&agl=12000&heading=90"),
    ] {
        let query = format!("camera=cockpit&{place}&pitch=0&bank=0&{}", page::DAY);
        let table = view_fixed::probe(chrome, server.port, &query)?;
        let truth = view_fixed::probe(chrome, server.port, &format!("{query}&haze-truth=on"))?;
        let mut rows: BTreeMap<i64, Vec<f64>> = BTreeMap::new();
        for (key, a) in &truth {
            let Some(b) = table.get(key) else { continue };
            let elevation = key.1 as f64 * ELEVATION;
            if a == b || !(-6.5..-0.5).contains(&elevation) {
                continue;
            }
            // Rows of half a degree.
            rows.entry((elevation * 2.0).floor() as i64).or_default().push(view_fixed::mean(b) / view_fixed::mean(a));
        }
        let mut held = 0;
        for (row, mut ratios) in rows {
            if ratios.len() < ROW {
                continue;
            }
            ratios.sort_by(f64::total_cmp);
            let median = ratios[ratios.len() / 2];
            held += 1;
            println!("{view}: {:.1}° down, {} bins, median {median:.4}, from {:.4} to {:.4}", -row as f64 / 2.0, ratios.len(), ratios[0], ratios[ratios.len() - 1]);
            if (median - 1.0).abs() > worst.0 {
                worst = ((median - 1.0).abs(), format!("{view}: {:.1} degrees down, {} bins, median ratio {median:.4}", -row as f64 / 2.0, ratios.len()));
            }
        }
        assert!(held >= 4, "{view}: only {held} rows compared");
    }
    println!("the most: {:.2}%, {}", 100.0 * worst.0, worst.1);
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "{problems:?}");
    assert!(worst.0 <= TOLERANCE, "{:.2}%: {}", 100.0 * worst.0, worst.1);
    Ok(())
}
