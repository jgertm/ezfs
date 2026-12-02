//! Delivered meshes, placement and footprint ownership against source references.
use glam::DVec3;
use landmark::{index::Index, mesh::Model, plan::Plan};
use std::fs;

#[test]
fn golden_gate_park_windmills_are_distinct_and_grounded() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let map: serde_json::Value =
        serde_json::from_slice(&fs::read("assets/landmarks/windmills_map.osm.json").unwrap())
            .unwrap();
    let terrain =
        landmark_ground::Ground::new(&["assets/terrain/bay_area_ground_8_81_181".into()], 13)
            .unwrap();
    for (id, name, way, lat, lon, cap, gallery, wall) in [
        (
            "dutch_windmill",
            "Dutch Windmill",
            287921407_i64,
            37.770440892,
            -122.509405798,
            22.86,
            9.2,
            74,
        ),
        (
            "murphy_windmill",
            "Murphy Windmill",
            287927026_i64,
            37.765001914,
            -122.508696783,
            28.96,
            11.5,
            76,
        ),
    ] {
        let survey: serde_json::Value = serde_json::from_slice(
            &fs::read(format!("assets/landmarks/{id}.survey.json")).unwrap(),
        )
        .unwrap();
        let plan: Plan = serde_json::from_value(survey["plan"].clone()).unwrap();
        let ground: DVec3 = serde_json::from_value(survey["ground"].clone()).unwrap();
        let at = geodesy::from_ecef(plan.position(ground));
        assert!(
            (at.lat.to_degrees() - lat).abs() < 1e-7 && (at.lon.to_degrees() - lon).abs() < 1e-7
        );
        assert!(
            (at.height - terrain.height(lat, lon).unwrap()).abs() < 0.01,
            "delivered dry ground"
        );
        assert!(terrain.water(lat, lon).unwrap() < 0.5);
        let entry = index.landmarks.iter().find(|e| e.name == name).unwrap();
        assert_eq!(entry.levels.len(), 2);
        assert!(
            entry
                .attribution
                .iter()
                .any(|a| a.contains("sfrecpark.org"))
        );
        let ownership: serde_json::Value = serde_json::from_slice(
            &fs::read(format!("assets/landmarks/{id}.ownership.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(ownership["osm_ways"], serde_json::json!([way]));
        let mapped = map["ways"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["id"] == way)
            .unwrap();
        assert_eq!(mapped["tags"]["name"], name);
        // Both mapped outlines include the gallery. The cottage and gardens
        // are deliberately absent from ownership and from the generated mesh.
        assert_eq!(ownership["osm_relations"], serde_json::json!([]));
        for level in &entry.levels {
            let mesh = Model::decode(&fs::read(&level.path).unwrap())
                .unwrap()
                .mesh();
            assert!(
                mesh.indices.len() / 3 < 3000,
                "small landmark triangle budget"
            );
            let points: Vec<_> = mesh
                .vertices
                .iter()
                .map(|v| {
                    (
                        v.material,
                        plan.of(mesh.origin + v.position.as_dvec3()) - ground,
                    )
                })
                .collect();
            let bearing = survey["rotation_degrees"].as_f64().unwrap().to_radians();
            let (sn, cs) = bearing.sin_cos();
            let hub = if id == "murphy_windmill" { 26.0 } else { 20.1 };
            let span = if id == "murphy_windmill" {
                34.7472
            } else {
                31.0896
            };
            let sail_radius = points
                .iter()
                .filter_map(|(_, p)| {
                    let x = p.x * cs + p.y * sn;
                    let y = -p.x * sn + p.y * cs;
                    ((x - 5.4).abs() < 0.001).then_some(y.hypot(p.z - hub))
                })
                .fold(0.0, f64::max);
            assert!(
                (2.0 * sail_radius - span).abs() < 0.02,
                "published tip-to-tip sail span"
            );
            assert!(points.iter().all(|(_, p)| p.is_finite()));
            let roof_top = points
                .iter()
                .filter(|(m, _)| *m == 75)
                .map(|(_, p)| p.z)
                .fold(f64::NEG_INFINITY, f64::max);
            assert!(
                (roof_top - cap).abs() < 0.01,
                "published tower height: {roof_top}"
            );
            assert!(points.iter().any(|(m, _)| *m == wall), "distinct cladding");
            assert!(
                points
                    .iter()
                    .any(|(m, p)| *m == 70 && (p.truncate().length() - gallery).abs() < 0.1),
                "mapped gallery extent"
            );
            assert!(
                points.iter().any(|(_, p)| (p.z + 1.).abs() < 0.01),
                "embedded terrain skirt"
            );
            assert!(
                points.iter().any(|(m, p)| *m == 54 && p.x < -5.),
                "ocean-facing sails"
            );
            assert!(points.iter().all(|(_, p)| {
                plan.position(ground + *p).distance(entry.centre.into()) <= entry.radius + 0.01
            }));
        }
    }
}
