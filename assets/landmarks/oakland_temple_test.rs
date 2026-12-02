//! Delivered landmark silhouette, placement, bounds and narrow replacement ownership.
use glam::DVec3;
use landmark::{index::Index, mesh::Model, plan::Plan};
use std::fs;
#[test]
fn temple_delivered_at_all_levels() {
    let s: serde_json::Value =
        serde_json::from_slice(&fs::read("assets/landmarks/oakland_temple.survey.json").unwrap())
            .unwrap();
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let ground: DVec3 = serde_json::from_value(s["ground"].clone()).unwrap();
    let at = geodesy::from_ecef(plan.position(ground));
    assert!((at.lat.to_degrees() - 37.80777).abs() < 0.000001);
    assert!((at.lon.to_degrees() + 122.19910).abs() < 0.000001);
    // Hillside, not Bay water or an accidental feet/metres conversion.
    assert!(
        at.height > 150. && at.height < 230.,
        "ellipsoid height {}",
        at.height
    );
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "Oakland California Temple")
        .unwrap();
    assert_eq!(entry.levels.len(), 3);
    for level in &entry.levels {
        let mesh = Model::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .mesh();
        assert!(level.triangles < 5000);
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
        let top = points
            .iter()
            .map(|(_, p)| p.z)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            (top - 51.816).abs() < 0.03,
            "170 foot central finial: {top}"
        );
        let mut corners = std::collections::BTreeSet::new();
        for (_, p) in &points {
            if (p.z - 29.2608).abs() < 0.03 {
                corners.insert((p.x > 0., p.y > 0.));
            }
            assert!(plan.position(ground + *p).distance(entry.centre.into()) < entry.radius + 0.1);
            assert!(p.is_finite());
        }
        assert_eq!(corners.len(), 4, "four 96 foot corner tips");
        assert!(points.iter().any(|(m, _)| *m == 88));
        assert!(points.iter().any(|(m, _)| *m == 89));
        assert!(
            points.iter().any(|(_, p)| p.y > 65.),
            "mapped north wings retained"
        );
    }
    let owned: serde_json::Value = serde_json::from_slice(
        &fs::read("assets/landmarks/oakland_temple.ownership.json").unwrap(),
    )
    .unwrap();
    assert_eq!(owned["osm_ways"], serde_json::json!([52391545, 894014037]));
    assert!(
        !owned["osm_ways"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(52391566)),
        "visitors center remains generic"
    );
}
