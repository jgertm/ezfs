//! Hold the delivered exterior to its real beachfront position and silhouette.
use glam::DVec3;
use landmark::plan::Plan;
#[test]
fn linda_mar_exterior_at_every_delivered_level() {
    let s: serde_json::Value = delivered::json("pacifica.survey.json");
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let ground: DVec3 = serde_json::from_value(s["ground"].clone()).unwrap();
    let entry = delivered::landmark("Pacifica Taco Bell Cantina");
    let at = geodesy::from_ecef(plan.position(ground));
    assert!((at.lat.to_degrees() - 37.597188).abs() < 0.00001);
    assert!((at.lon.to_degrees() + 122.503750).abs() < 0.00001);
    assert_eq!(entry.levels.len(), 2);
    for level in &entry.levels {
        let mesh = delivered::mesh(level);
        assert!(mesh.indices.len() > 300);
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
        assert!((top - 8.3).abs() < 0.02, "projecting posts: {top}");
        assert!(
            points
                .iter()
                .any(|(m, p)| *m == 70 && p.x < -10. && (p.z - 1.).abs() < 0.02),
            "ocean deck west of building"
        );
        assert!(points.iter().any(|(m, _)| *m == 24), "ocean glazing");
        assert!(points.iter().any(|(m, _)| *m == 71), "violet bell signs");
        assert!(points.iter().all(
            |(_, p)| plan.position(ground + *p).distance(entry.centre.into()) <= entry.radius + 0.1
        ));
    }
}

#[test]
fn mapped_restaurant_is_owned_by_the_landmark() {
    let map: serde_json::Value = delivered::json("pacifica_map.osm.json");
    let way = map["ways"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == 1292202052_i64)
        .unwrap();
    assert_eq!(way["tags"]["name"], "Taco Bell Cantina");
    let ownership: serde_json::Value = delivered::json("pacifica.ownership.json");
    assert_eq!(ownership["osm_ways"], serde_json::json!([1292202052_i64]));
}
