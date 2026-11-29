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
fn slac_gallery_length_grade_and_width() {
    // SLAC metrologist Catherine Le Cocq's 3073.72 m, "History Bits";
    // The Stanford Two-Mile Accelerator, ch. 27, gives the 0.5% grade.
    let index = index();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "SLAC Klystron Gallery")
        .unwrap();
    for level in &entry.levels {
        let model = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
        let rings = &model.sweeps[0].rings;
        let plan = Plan::at(geodesy::from_ecef(model.origin));
        let mut ends =
            [&rings[0], rings.last().unwrap()].map(|r| plan.of(model.origin + r.anchor.as_dvec3()));
        ends.sort_by(|a, b| a.x.total_cmp(&b.x));
        // Independent class-six returns in a one-metre UTM slice at
        // 568850 E range from 4141125.398 to 4141135.458 N (NAD83(2011)).
        // The mapped centreline should run through the measured roof.
        let check = geodesy::nad83_to_wgs84(geodesy::Geodetic::from_degrees(
            37.414415093,
            -122.221959852,
            0.,
        ));
        let roof_centre = plan.of(geodesy::to_ecef(check)).truncate();
        let d = ends[1] - ends[0];
        let cross_track = (roof_centre - ends[0].truncate())
            .perp_dot(d.truncate().normalize())
            .abs();
        assert!(
            cross_track < 5.03,
            "mapped line {cross_track} m from lidar roof centre"
        );
        let length = d.truncate().length();
        eprintln!(
            "gallery {length:.2} m, end elevations differ by {:.2} m",
            d.z
        );
        assert!((length - 3073.72).abs() < 1.);
        assert!((d.z + length * 0.005).abs() < 0.5);
        let narrowest = rings
            .iter()
            .map(|r| 2. * r.half[0])
            .fold(f32::INFINITY, f32::min);
        // Includes sheet cladding around the 30-foot design width.
        assert!((narrowest - 30. * 0.3048).abs() < 1.);
    }
}
