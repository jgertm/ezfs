//! Compare the baked inventory with FAA obstacle positions and a 2021 lidar
//! flight over USWTDB case 3054044. Returns near the nacelle independently
//! measure where the constructed turbine stands and its height on the terrain.
#[path = "src/datum.rs"]
#[allow(dead_code)]
mod datum;
#[path = "src/lidar.rs"]
#[allow(dead_code)]
mod lidar;

use serde::Deserialize;
use std::{collections::BTreeMap, env, fs, path::PathBuf};

#[derive(Deserialize)]
struct Turbine {
    id: u32,
    project: String,
    lat: f64,
    lon: f64,
    ground: f64,
    height: f64,
    diameter: f64,
}

#[test]
fn project_counts_and_surveyed_towers() {
    let turbines: Vec<Turbine> =
        serde_json::from_slice(&fs::read(env::var("TURBINES").unwrap()).unwrap()).unwrap();
    let mut counts = BTreeMap::new();
    for t in &turbines {
        *counts.entry(t.project.as_str()).or_insert(0) += 1;
    }
    // USWTDB v9.1 in the Bay Area box: all but the two turbines of
    // "unknown Solano County", which it gives no size or FAA number for.
    assert_eq!(
        counts,
        BTreeMap::from([
            ("Anheuser-Busch Fairfield", 2),
            ("Buena Vista", 38),
            ("Diablo Winds", 31),
            ("Golden Hills", 48),
            ("Golden Hills North", 20),
            ("High Winds", 90),
            ("McEvoy Ranch", 1),
            ("Montezuma", 16),
            ("Montezuma Winds II", 34),
            ("Patterson Pass", 1),
            ("Patterson Wind", 5),
            ("Safeway Tracy", 2),
            ("Shiloh II", 75),
            ("Shiloh III", 50),
            ("Shiloh IV", 50),
            ("Shiloh Wind Project", 106),
            ("Solano IV Repower", 19),
            ("Solano Phase 3", 55),
            ("Solano Phase IIA", 8),
            ("Solano Wind Project", 21),
            ("Summit Wind Repowering", 23),
            ("Superior Farms", 1),
            ("Teichert Aggregates", 1),
            ("Vasco (repower)", 34),
            ("unknown Alameda County", 19),
            ("unknown Merced County", 25),
        ])
    );
    // Mulqueeney Ranch, which the inventory does not size: from the FAA's
    // 499 ft to the blade tip (06-323927), within the Draft Subsequent
    // EIR's table 2-2, hub 80 to 86 m and rotor 120 to 136 m.
    let m = turbines.iter().find(|t| t.id == 3148928).unwrap();
    assert!((m.height + m.diameter / 2. - 499. * 0.3048).abs() < 0.01);
    assert!((80.0..86.0).contains(&m.height) && (120.0..=136.0).contains(&m.diameter));
    let case = |id| turbines.iter().find(|t| t.id == id).unwrap();
    // The FAA's 06-020764, 06-038238 and 06-038398, WGS 84.
    for (id, lat, lon, height, diameter) in [
        (3036014, 37.7962583, -121.644025, 55., 61.4),
        (3054044, 37.71063611, -121.65455278, 80., 100.),
        (3054021, 37.71030278, -121.63620000, 80., 100.),
    ] {
        let t = case(id);
        let distance = ((t.lat - lat) * 111_100.).hypot((t.lon - lon) * 88_100.);
        assert!(distance < 25., "{id}: {distance} m from FAA position");
        assert!((t.height - height).abs() < 0.01 && (t.diameter - diameter).abs() < 0.01);
    }
    let t = case(3054044);
    let paths: Vec<PathBuf> = env::var("USGS")
        .unwrap()
        .split_whitespace()
        .map(PathBuf::from)
        .collect();
    let region = source::Bounds {
        south: 37.71052,
        west: -121.65467,
        north: 37.71075,
        east: -121.65440,
    };
    let (survey, _) = lidar::selected(
        &paths,
        &PathBuf::from(env::var("GEOID18").unwrap()),
        region,
        &|_| true,
        &|_, _, _| true,
    )
    .unwrap();
    let count = survey
        .returns
        .iter()
        .filter(|r| {
            let distance = ((r.lat.to_degrees() - t.lat) * 111_100.)
                .hypot((r.lon.to_degrees() - t.lon) * 88_100.);
            distance < 10. && (r.height - t.ground - t.height).abs() < 4.
        })
        .count();
    assert!(
        count > 40,
        "only {count} lidar returns at the modelled nacelle"
    );
}
