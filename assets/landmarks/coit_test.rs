//! Check the delivered tower against the independent 2010 Golden Gate survey.
use landmark::{index::Index, mesh::PlacedLevel, plan::Plan};
use std::fs;

#[test]
fn tower_above_telegraph_hill() {
    let survey: serde_json::Value =
        serde_json::from_slice(&fs::read("assets/landmarks/coit.survey.json").unwrap()).unwrap();
    let plan: Plan = serde_json::from_value(survey["plan"].clone()).unwrap();
    let high = survey["ground"].as_f64().unwrap();

    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "Coit Tower")
        .unwrap();
    assert!(survey["mapped_offset"].as_f64().unwrap() < 1.5);
    assert_eq!(survey["shafts"][0]["flutes"], 24);
    assert_eq!(survey["arches"].as_array().unwrap().len(), 16);
    let section = &survey["shafts"][0];
    let x = section["centre"][0].as_f64().unwrap();
    let y = section["centre"][1].as_f64().unwrap();
    // The 2010 crown bounds centre is E 552307.010, N 4184054.726 in
    // UTM 10 NAD83(NSRS2007); NADCON5 gives this NAD83(2011) position.
    let reference = geodesy::nad83_to_wgs84(geodesy::Geodetic::from_degrees(
        37.802375996,
        -122.405823961,
        0.,
    ));
    let offset = plan.of(geodesy::to_ecef(reference));
    assert!(
        (offset.x - x).hypot(offset.y - y) < 0.8,
        "2010 to 2025 crown position"
    );
    for level in &entry.levels {
        let mesh = PlacedLevel::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .model
            .mesh();
        let cap = mesh
            .vertices
            .iter()
            .map(|v| plan.of(mesh.origin + v.position.as_dvec3()).z)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!((cap - high - survey["height"].as_f64().unwrap()).abs() < 0.05);
        for tier in survey["towers"][0]["openings"].as_array().unwrap() {
            let cut = high + tier[1].as_f64().unwrap() + 0.5;
            assert!(
                mesh.indices.chunks_exact(3).any(|tri| {
                    let z = std::array::from_fn::<_, 3, _>(|i| {
                        plan.of(mesh.origin + mesh.vertices[tri[i] as usize].position.as_dvec3())
                            .z
                    });
                    z.iter().any(|&h| h < cut) && z.iter().any(|&h| h > cut)
                }),
                "gallery at {cut} m has lost every pier at tolerance {}",
                level.tolerance
            );
        }
        // The shaft is a solid, not a collection of short fading strips.
        // Its faces must carry their vertical extent to the renderer's
        // subpixel coverage calculation, even though this prism has caps.
        let bottom = section["bottom"].as_f64().unwrap();
        let top = section["top"].as_f64().unwrap();
        let mut shaft_faces = 0;
        for tri in mesh.indices.chunks_exact(3) {
            let vertices = std::array::from_fn::<_, 3, _>(|i| &mesh.vertices[tri[i] as usize]);
            let z = vertices.map(|v| plan.of(mesh.origin + v.position.as_dvec3()).z);
            if z.iter().any(|&h| h < bottom + 1.) && z.iter().any(|&h| h > top - 1.) {
                shaft_faces += 1;
                assert!(
                    vertices
                        .iter()
                        .all(|v| v.reach as f64 >= 0.49 * (top - bottom)),
                    "solid shaft fades as a short strip at tolerance {}",
                    level.tolerance
                );
                let [a, b, c] = vertices.map(|v| v.position);
                let normal = vertices[0].normal + vertices[1].normal + vertices[2].normal;
                assert!((b - a).cross(c - a).dot(normal) > 0., "shaft winding");
            }
        }
        assert!(shaft_faces >= 6, "shaft survives every LOD");
        // Independent 2010 NOAA Golden Gate lidar, tile 1020: summit
        // 143.301 m NAVD88, terrace median 91.141 m. Surveyed fifteen
        // years apart, both elevations use the same vertical datum.
        // https://noaa-nos-coastal-lidar-pds.s3.amazonaws.com/laz/geoid18/5007/index.html
        assert!(
            (cap - high - (143.301 - 91.141)).abs() < 0.25,
            "above plaza: {} m",
            cap - high
        );
    }
}
