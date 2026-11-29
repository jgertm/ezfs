//! What a carve of the airports drawn from their records alone would
//! do: with no survey, it could only lay each runway on the straight line
//! between its ends' recorded heights. Against the terrain (`bay_area`),
//! for each runway: how far the recorded ends are from the ground there,
//! and how far the ground along the centreline is from the straight
//! line between its own ends, the shape such a carve would take away.
//! A count to read: `manual`.

use std::fs;
use std::path::PathBuf;

use landmark::airport::Airport;
use landmark_ground::Ground;

#[test]
fn record_ends_against_the_ground() {
    let mut dirs: Vec<PathBuf> = fs::read_dir("assets/terrain")
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir() && p.file_name().unwrap().to_str().unwrap().starts_with("bay_area_") && !p.file_name().unwrap().to_str().unwrap().starts_with("bay_area_ground") && !p.file_name().unwrap().to_str().unwrap().starts_with("bay_area_top"))
        .collect();
    dirs.sort();
    let ground = Ground::new(&dirs, 13).unwrap();
    let names: Vec<String> = std::env::var("RECORD_ONLY").unwrap().split(',').map(str::to_string).collect();
    let (mut worst_end, mut worst_shape) = (0.0f64, 0.0f64);
    for name in &names {
        let airport = Airport::from_json(&fs::read_to_string(format!("assets/airports/{name}_airport.airport.json")).unwrap()).unwrap();
        for runway in &airport.runways {
            let at = |p: [f64; 3]| {
                let g = geodesy::from_ecef(glam::DVec3::from_array(p));
                (g.lat.to_degrees(), g.lon.to_degrees())
            };
            let (a, b) = (at(runway.ends[0].position), at(runway.ends[1].position));
            let (ga, gb) = (ground.height(a.0, a.1).unwrap(), ground.height(b.0, b.1).unwrap());
            let ends = [runway.ends[0].height - ga, runway.ends[1].height - gb];
            let mut shape = 0.0f64;
            let n = 200;
            for k in 0..=n {
                let t = k as f64 / n as f64;
                let (lat, lon) = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
                let line = ga + t * (gb - ga);
                shape = shape.max((ground.height(lat, lon).unwrap() - line).abs());
            }
            println!("{name} {}: the record's ends {:+.2} and {:+.2} m from the ground; the ground {shape:.2} m from the line between its own ends at most", runway.id, ends[0], ends[1]);
            worst_end = worst_end.max(ends[0].abs()).max(ends[1].abs());
            worst_shape = worst_shape.max(shape);
        }
    }
    println!("at worst: ends {worst_end:.2} m from the ground, the ground {worst_shape:.2} m from a straight line");
}
