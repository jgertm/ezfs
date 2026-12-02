//! Check every delivered warehouse against the pinned inventory and footprint.
use landmark_format::{index::Entry, mesh::Model, plan::Plan};
use serde_json::Value;
use std::{collections::BTreeMap, fs};

#[test]
fn all_nine_counties_deliver_one_warehouse_per_operating_location() {
    let inventory: Value = serde_json::from_str(include_str!("costco/inventory.json")).unwrap();
    let warehouses = inventory["warehouses"].as_array().unwrap();
    assert_eq!(warehouses.len(), 34);
    let expected: BTreeMap<&str, u64> = [
        ("Alameda", 7),
        ("Contra Costa", 5),
        ("Marin", 1),
        ("Napa", 1),
        ("San Francisco", 1),
        ("San Mateo", 5),
        ("Santa Clara", 9),
        ("Solano", 3),
        ("Sonoma", 2),
    ]
    .into();
    let mut counties = BTreeMap::new();
    let mut business = vec![];
    let mut ids = std::collections::BTreeSet::new();
    for w in warehouses {
        let id = w["id"].as_str().unwrap();
        assert!(ids.insert(id));
        *counties
            .entry(w["county"].as_str().unwrap())
            .or_insert(0u64) += 1;
        if w["kind"] == "Business Center" {
            business.push(id);
        }
        let name = format!("assets/landmarks/costco_{id}");
        let entry: Entry =
            serde_json::from_slice(&fs::read(format!("{name}.landmark.json")).unwrap()).unwrap();
        assert!(entry.name.contains(&format!("#{id}")));
        let survey: Value =
            serde_json::from_slice(&fs::read(format!("{name}.survey.json")).unwrap()).unwrap();
        let plan: Plan = serde_json::from_value(survey["plan"].clone()).unwrap();
        let own: Value =
            serde_json::from_slice(&fs::read(format!("{name}.ownership.json")).unwrap()).unwrap();
        let ways: Vec<i64> = w["footprint"]["osm_way"].as_i64().into_iter().collect();
        assert_eq!(own["osm_ways"], serde_json::json!(ways));
        assert_eq!(own["osm_relations"], serde_json::json!([]));
        assert_eq!(entry.levels.len(), 3);
        let mut previous = u64::MAX;
        for level in &entry.levels {
            let bytes = fs::read(&level.path).unwrap();
            let model = Model::decode(&bytes).unwrap();
            let mesh = model.mesh();
            assert!(!mesh.vertices.is_empty());
            for material in [72, 73] {
                let visible = mesh.vertices.iter().any(|v| v.material == material);
                assert_eq!(
                    visible,
                    level.tolerance <= 2.,
                    "{id}: red and blue wordmark strokes must survive together until the sign LOD cutoff"
                );
            }
            assert_eq!(level.triangles, mesh.indices.len() as u64 / 3);
            assert!(level.triangles <= previous, "{id}: levels must get cheaper");
            previous = level.triangles;
            assert!(level.triangles < 3000, "{id}: warehouse triangle budget");
            assert!(bytes.len() < 100_000, "{id}: compressed warehouse budget");
            for vertex in &mesh.vertices {
                let world = mesh.origin + vertex.position.as_dvec3();
                assert!(world.is_finite());
                assert!(world.distance(entry.centre.into()) <= entry.radius + 0.02);
            }
            // Every mapped corner must reach the delivered roof at every LOD.
            // This detects axis swaps, dropped annexes and generic box replacements.
            let roof = survey["measurements"]["base_ellipsoid_m"].as_f64().unwrap()
                + w["footprint"]["height_m"].as_f64().unwrap();
            for point in w["footprint"]["outline"].as_array().unwrap() {
                let geo = geodesy::Geodetic::from_degrees(
                    point[1].as_f64().unwrap(),
                    point[0].as_f64().unwrap(),
                    0.,
                );
                let xy = plan.of(geodesy::to_ecef(geo)).truncate();
                let target = plan.position(xy.extend(roof));
                assert!(
                    mesh.indices.chunks_exact(3).any(|tri| (0..3).any(|i| {
                        let a = mesh.origin + mesh.vertices[tri[i] as usize].position.as_dvec3();
                        let b = mesh.origin
                            + mesh.vertices[tri[(i + 1) % 3] as usize].position.as_dvec3();
                        let delta = b - a;
                        let t = if delta.length_squared() > 0. {
                            (target - a).dot(delta) / delta.length_squared()
                        } else {
                            0.
                        };
                        target.distance(a + delta * t.clamp(0., 1.)) < 0.35
                    })),
                    "{id}: mapped corner omitted"
                );
            }
        }
    }
    assert_eq!(counties, expected);
    business.sort();
    assert_eq!(business, ["654", "823", "848"]);
    let vallejo = warehouses.iter().find(|w| w["id"] == "1684").unwrap();
    assert_eq!(vallejo["address"], "860 ADMIRAL CALLAGHAN LANE");
    assert_eq!(vallejo["opening_date"], "2026-11-06");
    assert!(
        vallejo["footprint"]["verification"]
            .as_str()
            .unwrap()
            .starts_with("provisional")
    );
}
