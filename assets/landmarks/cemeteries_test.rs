//! Built scenery retains its named real-world coverage, slopes and cheap LODs.
use glam::DVec2;
use landmark_format::plan::{Plan, inside};
use landmark_format::{
    index::Entry,
    mesh::{Mesh, Model},
};
use landmark_records::osm::Extract;
use std::fs;

#[test]
fn named_cemeteries_are_placed_on_their_hills() {
    for (stem, expected, lat, lon, relief) in [
        ("colma_cemeteries", 19, 37.68, -122.45, 30.),
        ("mountain_view_cemetery", 3, 37.84, -122.24, 80.),
    ] {
        let root = format!("assets/landmarks/{stem}");
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(format!("{root}.coverage.json")).unwrap()).unwrap();
        let names: std::collections::BTreeSet<_> = report["cemeteries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.len(), expected, "{names:?}");
        if stem == "mountain_view_cemetery" {
            assert_eq!(report["water_holes"], 3, "retain the three mapped ponds");
        }
        assert!(
            report["attribution"]
                .as_str()
                .unwrap()
                .contains("Open Database License")
        );
        let entry: Entry =
            serde_json::from_slice(&fs::read(format!("{root}.landmark.json")).unwrap()).unwrap();
        assert_eq!(entry.levels.len(), 4);
        let centre = geodesy::from_ecef(glam::DVec3::from_array(entry.centre));
        assert!((centre.lat.to_degrees() - lat).abs() < 0.03);
        assert!((centre.lon.to_degrees() - lon).abs() < 0.03);
        let map = Extract::from_json(&fs::read_to_string(format!("{root}_map.osm.json")).unwrap())
            .unwrap();
        let plan = Plan::at(centre);
        let mut ids = std::collections::BTreeSet::new();
        for r in &map.relations {
            if r.tags.get("landuse").is_some_and(|v| v == "cemetery") {
                for m in &r.members {
                    if m.role == "outer" {
                        ids.insert(m.id);
                    }
                }
            }
        }
        let outlines = map
            .ways
            .iter()
            .filter(|w| {
                ids.contains(&w.id) || w.tags.get("landuse").is_some_and(|v| v == "cemetery")
            })
            .map(|w| {
                assert_eq!(
                    w.nodes.first(),
                    w.nodes.last(),
                    "these source campuses have closed boundaries"
                );
                map.line(w)
                    .unwrap()
                    .iter()
                    .map(|&(lat, lon)| {
                        plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
                            lat, lon, 0.,
                        )))
                        .truncate()
                        .to_array()
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let ponds = map
            .ways
            .iter()
            .filter(|w| {
                w.tags.get("natural").is_some_and(|v| v == "water")
                    && w.nodes.first() == w.nodes.last()
            })
            .map(|w| {
                map.line(w)
                    .unwrap()
                    .iter()
                    .map(|&(lat, lon)| {
                        plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
                            lat, lon, 0.,
                        )))
                        .truncate()
                        .to_array()
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let in_grounds = |p: DVec2| {
            outlines.iter().any(|r| {
                inside(r, p)
                    || r.windows(2).any(|w| {
                        let a = DVec2::from_array(w[0]);
                        let d = DVec2::from_array(w[1]) - a;
                        p.distance(
                            a + d * ((p - a).dot(d) / d.length_squared().max(1e-12)).clamp(0., 1.),
                        ) < 10.
                    })
            })
        };
        let ownership: serde_json::Value =
            serde_json::from_slice(&fs::read(format!("{root}.ownership.json")).unwrap()).unwrap();
        let expected_ways = if stem == "mountain_view_cemetery" {
            vec![476181318, 476181319, 998050812]
        } else {
            vec![]
        };
        assert_eq!(ownership["osm_ways"], serde_json::json!(expected_ways));
        assert_eq!(ownership["osm_relations"], serde_json::json!([]));
        let mut prior_tomb_triangles = vec![usize::MAX; expected_ways.len()];
        let mut finest_triangles = 0;
        for (i, level) in entry.levels.iter().enumerate() {
            let bytes = fs::read(&level.path).unwrap();
            assert_eq!(index_digest(&bytes), level.digest);
            let model = Model::decode(&bytes).unwrap();
            for sweep in &model.sweeps {
                for ring in &sweep.rings {
                    if ring.half[0] == 0. {
                        assert_eq!(
                            ring.half,
                            [0., 0.],
                            "tips must retain adjacent panel extents in the thin-part filter"
                        );
                    }
                }
            }
            let mesh = model.mesh();
            assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
            assert!(
                // The farthest level is the lawns in large panels.
                level.triangles > if i == 3 { 400 } else { 1000 } && level.triangles < 100_000,
                "{} triangles",
                level.triangles
            );
            let monuments = report["levels"][i]["monuments"].as_array().unwrap();
            assert_eq!(monuments.len(), expected_ways.len());
            let mut offset = 0;
            for (j, monument) in monuments.iter().enumerate() {
                assert_eq!(monument["osm_way"], expected_ways[j]);
                let triangles = monument["triangles"].as_u64().unwrap() as usize;
                // The farthest level keeps the monuments of the level before it.
                if i == 3 {
                    assert_eq!(triangles, prior_tomb_triangles[j]);
                } else {
                    assert!(triangles < prior_tomb_triangles[j]);
                }
                prior_tomb_triangles[j] = triangles;
                let heights = [16.4..17.2, 10.2..10.4, 10.8..11.0];
                check_monument(&mesh, offset, triangles, monument, &heights[j]);
                offset += triangles;
            }
            assert!(offset <= [2400, 1850, 675, 675][i], "{offset} tomb triangles");
            if i == 0 {
                for triangle in mesh.indices.chunks_exact(3) {
                    if mesh.vertices[triangle[0] as usize].material != 57 {
                        continue;
                    }
                    let p = triangle
                        .iter()
                        .map(|&i| {
                            plan.of(model.origin + mesh.vertices[i as usize].position.as_dvec3())
                                .truncate()
                        })
                        .sum::<DVec2>()
                        / 3.;
                    assert!(
                        !ponds.iter().any(|r| inside(r, p)),
                        "lawn covered a mapped pond"
                    );
                }
            }
            let mut low = f64::INFINITY;
            let mut high = f64::NEG_INFINITY;
            for v in &mesh.vertices {
                let position = model.origin + v.position.as_dvec3();
                assert!(position.is_finite());
                assert!(v.normal.is_finite());
                if i == 0 {
                    assert!(
                        in_grounds(plan.of(position).truncate()),
                        "scenery spilled beyond source grounds: {position}"
                    );
                }

                let g = geodesy::from_ecef(position);
                assert!((g.lat.to_degrees() - lat).abs() < 0.05);
                assert!((g.lon.to_degrees() - lon).abs() < 0.06);
                low = low.min(g.height);
                high = high.max(g.height);
                assert!(g.height > -50. && g.height < 400.);
            }
            assert!(high - low > relief, "lost terrain relief: {}", high - low);
            if i == 0 {
                finest_triangles = level.triangles;
            }
            if i == 2 {
                assert!(level.triangles < finest_triangles);
                assert_eq!(report["levels"][i]["plot_rows"], 0);
            }
        }
        assert!(report["levels"][0]["plot_rows"].as_u64().unwrap() > 1000);
    }
}
fn index_digest(bytes: &[u8]) -> String {
    landmark_format::index::digest(bytes)
}

fn check_monument(
    mesh: &Mesh,
    first: usize,
    triangles: usize,
    monument: &serde_json::Value,
    height: &std::ops::Range<f64>,
) {
    let lat = monument["lat"].as_f64().unwrap();
    let lon = monument["lon"].as_f64().unwrap();
    let deck = monument["deck_height"].as_f64().unwrap();
    let plan = Plan::at(geodesy::Geodetic::from_degrees(lat, lon, 0.));
    let mut bottom = f64::INFINITY;
    let mut top = f64::NEG_INFINITY;
    for triangle in mesh.indices[3 * first..3 * (first + triangles)].chunks_exact(3) {
        let point = |i| {
            let vertex = &mesh.vertices[i as usize];
            let p = plan.of(mesh.origin + vertex.position.as_dvec3());
            assert!(p.truncate().length() < 10.);
            assert!(vertex.normal.is_normalized());
            bottom = bottom.min(p.z - deck);
            top = top.max(p.z - deck);
            p
        };
        let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(point);
        assert!(
            (b - a).cross(c - a).length() > 0.00001,
            "collapsed tomb face"
        );
    }
    assert!(
        height.contains(&top),
        "{} roof at {top} m",
        monument["name"]
    );
    assert!(
        (-12. ..-1.).contains(&bottom),
        "{} skirt at {bottom} m",
        monument["name"]
    );
}
