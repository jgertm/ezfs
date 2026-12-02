//! Published height, mapped footprint and visibility bounds of the delivered tower.
use glam::DVec3;
use landmark::{index::Entry, mesh::Model, plan::Plan};
use landmark_ground::Ground;
use std::{fs, path::PathBuf};

fn json(path: &str) -> serde_json::Value {
    serde_json::from_slice(&fs::read(format!("assets/landmarks/{path}")).unwrap()).unwrap()
}

#[test]
fn delivered_tower_matches_the_campus_site_and_published_height() {
    let survey = json("berkeley.survey.json");
    let plan: Plan = serde_json::from_value(survey["plan"].clone()).unwrap();
    let ground: DVec3 = serde_json::from_value(survey["ground"].clone()).unwrap();
    let entry: Entry = serde_json::from_value(json("berkeley.landmark.json")).unwrap();
    assert_eq!(entry.levels.len(), 3);
    assert!(
        entry
            .levels
            .windows(2)
            .all(|pair| pair[0].triangles > pair[1].triangles)
    );
    assert!(entry.thickness >= 93.5736);
    // UC Berkeley's map links to this pin. It points about 33 m northwest
    // of the tower: independently check the mapped footprint below too.
    let university_pin =
        geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.872332, -122.257964, 0.));
    assert!(plan.of(university_pin).truncate().length() < 40.);
    let map = json("berkeley_map.osm.json");
    let way = map["ways"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == 24024507_i64)
        .unwrap();
    assert_eq!(way["tags"]["name"], "Sather Tower");
    let outline: Vec<[f64; 2]> = way["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| {
            let n = map["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|n| n["id"] == *id)
                .unwrap();
            plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
                n["lat"].as_f64().unwrap(),
                n["lon"].as_f64().unwrap(),
                0.,
            )))
            .truncate()
            .to_array()
        })
        .collect();
    assert!(landmark::plan::inside(&outline, glam::DVec2::ZERO));
    assert_eq!(
        json("berkeley.ownership.json")["osm_ways"],
        serde_json::json!([24024507])
    );
    let terrain = Ground::new(
        &[PathBuf::from("assets/terrain/bay_area_ground_8_82_181")],
        13,
    )
    .unwrap();
    let height = terrain.height(37.8720577, -122.2578158).unwrap();
    assert!((height - ground.z).abs() < 0.01);
    for level in &entry.levels {
        let mesh = Model::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .mesh();
        assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
        let points: Vec<_> = mesh
            .vertices
            .iter()
            .map(|v| {
                let world = mesh.origin + v.position.as_dvec3();
                assert!(world.distance(entry.centre.into()) <= entry.radius + 0.01);
                plan.of(world) - ground
            })
            .collect();
        let top = points.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
        assert!(
            (top - 307. * 0.3048).abs() < 0.01,
            "published 307 ft: {top}"
        );
        assert!(
            points.iter().any(|p| (p.z - 200. * 0.3048).abs() < 0.01),
            "published 200-foot observation floor"
        );
        // The belfry has actual gaps, not an opaque building box. No
        // horizontal cap crosses its interior between sill and arch spring.
        for tri in mesh.indices.chunks_exact(3) {
            let p = [
                points[tri[0] as usize],
                points[tri[1] as usize],
                points[tri[2] as usize],
            ];
            let centre = (p[0] + p[1] + p[2]) / 3.;
            assert!(
                !(centre.z > 62. && centre.z < 67. && centre.truncate().length() < 3.),
                "blocked belfry"
            );
        }
        assert!(
            mesh.vertices.iter().any(|v| v.material == 41),
            "pyramidal metal roof"
        );
        assert!(mesh.vertices.iter().any(|v| v.material == 7), "clock hands");
    }
}
