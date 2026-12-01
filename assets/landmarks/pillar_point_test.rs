//! Check the delivered coastal silhouette, including the coarse shadow mesh.
use landmark_format::{index::Index, mesh::Model, plan::Plan};
use std::fs;

#[test]
fn harbour_landmark_keeps_its_published_silhouette_at_each_level() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "Pillar Point dome")
        .expect("the regional index must deliver the harbour landmark");
    // USGS named cape, GNIS 234467. Half the rounding interval in each
    // coordinate bounds the error against the cape used for this skyline.
    let centre = geodesy::from_ecef(entry.centre.into());
    assert!((centre.lat.to_degrees() - 37.4988).abs() < 0.001);
    assert!((centre.lon.to_degrees() + 122.4980).abs() < 0.001);
    let plan = Plan::at(centre);
    let box_centre = plan.of(entry.centre.into());
    let half = entry
        .half
        .map(|axis| axis.iter().map(|a| a * a).sum::<f64>().sqrt());
    // Earlier independent visual review, CD-089-06, p. 9:
    // https://documents.coastal.ca.gov/reports/2006/12/F8d-12-2006.pdf#page=9
    let mut triangles = u64::MAX;
    assert_eq!(entry.levels.len(), 3);
    for level in &entry.levels {
        let bytes = fs::read(&level.path).unwrap();
        assert_eq!(level.bytes, bytes.len() as u64);
        let model = Model::decode(&bytes).unwrap();
        assert!((f64::from(model.tolerance) - level.tolerance).abs() < 1e-6);
        let mesh = model.mesh();
        let mut east = (f64::INFINITY, f64::NEG_INFINITY);
        let mut up = (f64::INFINITY, f64::NEG_INFINITY);
        for v in &mesh.vertices {
            let p = plan.of(mesh.origin + v.position.as_dvec3());
            let offset = p - box_centre;
            assert!(offset.length() <= entry.radius + 0.002);
            for (component, bound) in offset.to_array().into_iter().zip(half) {
                assert!(component.abs() <= bound + 0.002);
            }
            east = (east.0.min(p.x), east.1.max(p.x));
            up = (up.0.min(p.z), up.1.max(p.z));
        }
        assert!((east.1 - east.0 - 62. * 0.3048).abs() < 0.02);
        assert!((up.1 - up.0 - 109. * 0.3048).abs() < 0.02);
        assert_eq!(level.triangles, mesh.indices.len() as u64 / 3);
        assert!(level.triangles < triangles);
        triangles = level.triangles;
    }
}
