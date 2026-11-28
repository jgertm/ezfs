//! The meshes and lights served to the page against the FAA obstacle
//! survey and Scott Fybush's July 2005 site visit, which reports three
//! 315 ft self-supporting towers. https://www.fybush.com/sites/2005/site-051014.html
use geodesy::Geodetic;
use glam::DVec3;
use landmark::{index::Index, mesh::Model, plan::Plan};
use std::fs;

#[test]
fn three_lit_towers_stand_at_the_faa_sites() {
    const FT: f64 = 0.3048;
    // FAA DOF cycle 260802, south to north. Horizontal accuracy codes
    // 4,3,4 (250,100,250 ft); vertical D,C,D (50,20,50 ft).
    let sites = [
        ("06-238312", 30.27, 4.12, 317., 250., 50.),
        ("06-000111", 34.16, 5.78, 317., 100., 20.),
        ("06-238314", 39.00, 8.00, 314., 250., 50.),
    ];
    let index = Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index.landmarks.iter().find(|e| e.name == "KGO towers").unwrap();
    let levels: Vec<_> = entry
        .levels
        .iter()
        .map(|l| {
            let bytes = fs::read(&l.path).unwrap();
            assert_eq!(bytes.len() as u64, l.bytes);
            let mesh = Model::decode(&bytes).unwrap().mesh();
            assert_eq!(mesh.indices.len() as u64 / 3, l.triangles);
            mesh
        })
        .collect();
    assert!(entry.levels.last().unwrap().triangles < entry.levels[0].triangles);
    let lights = lights::Set::from_json(&fs::read_to_string("assets/landmarks/obstacles.lights.json").unwrap()).unwrap();
    for (id, lat_s, lon_s, height, horizontal, vertical) in sites {
        let at = Geodetic::from_degrees(37. + 31. / 60. + lat_s / 3600., -(122. + 6. / 60. + lon_s / 3600.), 0.);
        let plan = Plan::at(at);
        let lamps: Vec<_> = lights.lights.iter().filter(|l| l.what.contains(id)).collect();
        assert_eq!(lamps.len(), 2);
        let beacon = lamps.iter().find(|l| l.fixture == lights::Fixture::L864).unwrap();
        let midway = lamps.iter().find(|l| l.fixture == lights::Fixture::L810Flashing).unwrap();
        assert!(!beacon.ground && !midway.ground);
        let top = plan.of(DVec3::from_array(beacon.at));
        assert!(top.truncate().length() < horizontal * FT, "{id} horizontal offset");
        for mesh in &levels {
            let mut low = f64::INFINITY;
            let mut high = f64::NEG_INFINITY;
            for v in &mesh.vertices {
                let p = plan.of(mesh.origin + v.position.as_dvec3());
                if p.truncate().distance(top.truncate()) < 12.0 {
                    low = low.min(p.z);
                    high = high.max(p.z);
                }
            }
            assert!((high - low - height * FT).abs() < vertical * FT, "{id} FAA height {}", high - low);
            // The published 315 ft agrees within the most accurate
            // vertical class of these three FAA records.
            assert!((high - low - 315. * FT).abs() < 20. * FT);
            assert!((high - top.z).abs() < 0.5, "{id} beacon at top");
            assert!((plan.of(DVec3::from_array(midway.at)).z - (high + low) / 2.).abs() < 0.5);
        }
    }
}
