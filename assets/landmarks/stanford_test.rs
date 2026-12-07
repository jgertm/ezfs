//! Delivered landmark levels against the university, the FAA and SLAC Metrology.
use landmark::{index::Index, mesh::Model, plan::Plan};
use std::fs;

fn index() -> Index {
    Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap()
}

#[test]
fn hoover_tower_height_and_beacon() {
    // Stanford's University Architect, "Hoover Tower", gives 285 feet.
    // FAA DOF 06-000412 places the monument at 37 25 39.41N, 122 10 01.06W.
    let survey: serde_json::Value =
        serde_json::from_slice(&fs::read("assets/landmarks/hoover.survey.json").unwrap()).unwrap();
    let plan: Plan = serde_json::from_value(survey["plan"].clone()).unwrap();
    assert_eq!(survey["arches"].as_array().unwrap().len(), 8);
    let base = survey["ground"].as_f64().unwrap();
    let fixes: serde_json::Value =
        serde_json::from_slice(&fs::read("assets/landmarks/hoover.positions.json").unwrap())
            .unwrap();
    let position: [f64; 3] = serde_json::from_value(fixes["06-000412"].clone()).unwrap();
    let beacon = plan.of(position.into());
    let reference = geodesy::Geodetic::from_degrees(
        37. + 25. / 60. + 39.41 / 3600.,
        -122. - 10. / 60. - 1.06 / 3600.,
        0.,
    );
    let offset = plan
        .of(geodesy::to_ecef(reference))
        .truncate()
        .distance(beacon.truncate());
    eprintln!("FAA horizontal offset {offset:.2} m");
    assert!(offset < 100. * 0.3048); // FAA horizontal code 3 (100 ft).
    let index = index();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "Hoover Tower")
        .unwrap();
    for level in &entry.levels {
        let mesh = Model::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .mesh();
        let top = mesh
            .vertices
            .iter()
            .map(|v| plan.of(mesh.origin + v.position.as_dvec3()).z)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            (top - base - 285. * 0.3048).abs() < 2.2,
            "{top} above local base {base}"
        );
        assert!((top - beacon.z).abs() < 0.01);
    }
}

#[test]
fn slac_gallery_length_line_and_width() {
    // The SLAC tunnel (landmark/tunnel/README.md) follows this survey of
    // the Klystron Gallery. SLAC metrologist Catherine Le Cocq's
    // 3073.72 m, "History Bits"; The Stanford Two-Mile Accelerator,
    // ch. 27, gives the 30 ft width.
    let survey: serde_json::Value =
        serde_json::from_str(&fs::read_to_string("assets/landmarks/klystron_gallery.survey.json").unwrap()).unwrap();
    let vector = |v: &serde_json::Value| -> [f64; 3] { [0, 1, 2].map(|i| v[i].as_f64().unwrap()) };
    let plan = &survey["plan"];
    let (origin, east, north) = (vector(&plan["origin"]), vector(&plan["east"]), vector(&plan["north"]));
    let part = &survey["parts"][0];
    let ends: Vec<[f64; 2]> = (0..2).map(|i| [0, 1].map(|j| part["ends"][i][j].as_f64().unwrap())).collect();
    // Independent class-six returns in a one-metre UTM slice at
    // 568850 E range from 4141125.398 to 4141135.458 N (NAD83(2011)).
    // The mapped centreline should run through the measured roof.
    let check = geodesy::to_ecef(geodesy::nad83_to_wgs84(geodesy::Geodetic::from_degrees(37.414415093, -122.221959852, 0.)));
    let local = [check.x - origin[0], check.y - origin[1], check.z - origin[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let roof = [dot(local, east), dot(local, north)];
    let d = [ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]];
    let length = d[0].hypot(d[1]);
    let cross_track = (((roof[0] - ends[0][0]) * d[1] - (roof[1] - ends[0][1]) * d[0]) / length).abs();
    eprintln!("gallery {length:.2} m, mapped line {cross_track:.2} m from the lidar roof centre");
    assert!(cross_track < 5.03, "mapped line {cross_track} m from lidar roof centre");
    assert!((length - 3073.72).abs() < 1.);
    let across: Vec<f64> = part["section"].as_array().unwrap().iter().map(|p| p[0].as_f64().unwrap()).collect();
    let width = across.iter().copied().fold(f64::NEG_INFINITY, f64::max) - across.iter().copied().fold(f64::INFINITY, f64::min);
    // Includes sheet cladding around the 30-foot design width.
    assert!((width - 30. * 0.3048).abs() < 1., "section {width} m wide");
}
