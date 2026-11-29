//! The meshes served to the pilot against an independent map and dimensions.
use geodesy::Geodetic;
use landmark::{
    index::Index,
    mesh::{Model, material},
    osm::Extract,
    plan::Plan,
};
use std::fs;

#[test]
fn both_roofs_are_at_the_mapped_sites_and_have_the_published_dimensions() {
    let map = Extract::from_json(&fs::read_to_string("assets/landmarks/apple_park_map.osm.json").unwrap()).unwrap();
    let index = Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let e = index.landmarks.iter().find(|e| e.name == "Apple Park").unwrap();
    assert!(e.levels.windows(2).all(|p| p[0].triangles > p[1].triangles && p[0].bytes > p[1].bytes));
    // OSM outer way of Apple Park relation 5281838, and the theater's glass wall.
    for (way, diameter, reach) in [(518136497, 1560. * 0.3048, 260.), (491340789, 47., 30.)] {
        // Architectural Record, “Apple Turns 50,” April 2026 (main diameter).
        // Theater engineer: https://www.eocengineers.com/projects/steve-jobs-theater-293/
        let outline = map.line(map.way(way).unwrap()).unwrap();
        let middle = |select: fn(&(f64, f64)) -> f64| {
            (outline.iter().map(select).fold(f64::INFINITY, f64::min) + outline.iter().map(select).fold(f64::NEG_INFINITY, f64::max)) / 2.
        };
        let plan = Plan::at(Geodetic::from_degrees(middle(|p| p.0), middle(|p| p.1), 0.));
        for l in &e.levels {
            let bytes = fs::read(&l.path).unwrap();
            assert_eq!(bytes.len() as u64, l.bytes);
            let mesh = Model::decode(&bytes).unwrap().mesh();
            assert_eq!(mesh.indices.len() as u64 / 3, l.triangles);
            let mut radial = Vec::new();
            let mut heights = Vec::new();
            for v in mesh
                .vertices
                .iter()
                .filter(|v| matches!(v.material, material::CAMPUS_GLASS | material::THEATER_GLASS | material::PAINTED_METAL | material::PHOTOVOLTAIC))
            {
                let p = plan.of(mesh.origin + v.position.as_dvec3());
                let r = p.truncate().length();
                if r < reach {
                    heights.push(p.z);
                    if r > diameter / 2. - 5. {
                        radial.push(r);
                    }
                }
            }
            // Two-metre lidar cells; both sides of the diameter rounded.
            let max = radial.iter().copied().fold(0., f64::max);
            assert!((2. * max - diameter).abs() < 4., "way {way}: diameter {}", 2. * max);
            let h = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max) - heights.iter().copied().fold(f64::INFINITY, f64::min);
            if way == 518136497 {
                // Main roof from the 57 ft parapet to the 75 ft penthouse,
                // Cupertino approved grading/height diagram, sheet A1 (2013).
                assert!((57. * 0.3048..=75. * 0.3048 + 1.).contains(&h), "main roof height {h}");
            } else {
                assert!((7.0..9.).contains(&h), "theater roof height {h}");
            }
        }
    }
}
