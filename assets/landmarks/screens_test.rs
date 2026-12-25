//! A scoreboard, a screen and a bank of lamps stand on something: at every
//! venue, the drawn mesh goes on from the display down to the ground that
//! the page draws.
use glam::{DVec2, DVec3};
use landmark::plan::Plan;
use landmark_ground::{Ground, blocks};
use serde_json::Value;
use std::{fs, path::PathBuf};

/// The largest gap in the mesh that is not air, m.
const JOINT: f64 = 0.6;
/// How far beside a display its support can stand, m.
const REACH: f64 = 1.5;

/// The lowest and the highest point of a triangle inside a box in plan.
fn within([low, high]: [DVec2; 2], triangle: [DVec3; 3]) -> Option<[f64; 2]> {
    let mut shape = triangle.to_vec();
    for (axis, limit) in [(DVec2::X, high.x), (DVec2::NEG_X, -low.x), (DVec2::Y, high.y), (DVec2::NEG_Y, -low.y)] {
        let over = |p: &DVec3| p.truncate().dot(axis) - limit;
        let mut kept = Vec::new();
        for (a, b) in shape.iter().zip(shape.iter().cycle().skip(1)) {
            let (u, v) = (over(a), over(b));
            if u <= 0. {
                kept.push(*a);
            }
            if (u < 0. && v > 0.) || (u > 0. && v < 0.) {
                kept.push(a.lerp(*b, u / (u - v)));
            }
        }
        shape = kept;
    }
    let z = shape.iter().map(|p| p.z);
    (!shape.is_empty()).then(|| [z.clone().fold(f64::INFINITY, f64::min), z.fold(f64::NEG_INFINITY, f64::max)])
}

/// The displays of a survey: each outline with its lowest edge.
fn displays(survey: &Value) -> Vec<(Vec<DVec2>, f64)> {
    let mut out: Vec<(Vec<DVec2>, f64)> = Vec::new();
    for screen in survey["screens"].as_array().into_iter().flatten() {
        out.push((serde_json::from_value(screen[0].clone()).unwrap(), screen[1].as_f64().unwrap()));
    }
    for bank in survey["banks"].as_array().into_iter().flatten() {
        out.push((serde_json::from_value(bank["outline"].clone()).unwrap(), bank["bottom"].as_f64().unwrap()));
    }
    if let Some(screen) = survey["terraces"]["screen"].as_array() {
        let ends = screen[..2].iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect();
        out.push((ends, screen[2].as_f64().unwrap()));
    }
    out
}

#[test]
fn a_display_stands_on_something_at_every_venue() {
    let set = fs::read_dir("assets/terrain").unwrap().map(|e| e.unwrap().path()).collect::<Vec<PathBuf>>();
    let ground = Ground::new(&blocks(&set), 13).unwrap();
    let (mut count, mut faults) = (0, Vec::new());
    for file in fs::read_dir("assets/landmarks").unwrap() {
        let path = file.unwrap().path();
        if !path.to_string_lossy().ends_with(".survey.json") {
            continue;
        }
        let survey: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let (name, plan): (String, Plan) = (serde_json::from_value(survey["name"].clone()).unwrap(), serde_json::from_value(survey["plan"].clone()).unwrap());
        let mesh = delivered::mesh(&delivered::landmark(&name).levels[0]);
        let at: Vec<DVec3> = delivered::points(&mesh, &plan).collect();
        for (outline, bottom) in displays(&survey) {
            count += 1;
            let area = [outline.iter().copied().reduce(DVec2::min).unwrap() - REACH, outline.iter().copied().reduce(DVec2::max).unwrap() + REACH];
            let centre = outline.iter().sum::<DVec2>() / outline.len() as f64;
            let g = geodesy::from_ecef(plan.position(centre.extend(bottom)));
            let height = ground.height(g.lat.to_degrees(), g.lon.to_degrees()).unwrap();
            let floor = plan.of_geodetic(geodesy::Geodetic { height, ..g }).z;
            let mut spans: Vec<[f64; 2]> = mesh.indices.chunks_exact(3).filter_map(|t| within(area, [t[0], t[1], t[2]].map(|i| at[i as usize]))).collect();
            spans.sort_by(|a, b| b[1].total_cmp(&a[1]));
            let mut low = bottom;
            for [from, to] in spans {
                if to + JOINT >= low {
                    low = low.min(from);
                }
            }
            println!("{name}: a display {:.1} m above the ground stands on the mesh down to {:.1} m", bottom - floor, low - floor);
            if low - floor > JOINT {
                faults.push(format!("{name}: the display at {centre:.0} hangs {:.1} m above the ground, with nothing below {:.1} m", bottom - floor, low - floor));
            }
        }
    }
    assert!(count >= 14, "{count} displays: the surveys of some venues are missing");
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
