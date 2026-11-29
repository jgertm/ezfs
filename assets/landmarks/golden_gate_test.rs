//! Compare the meshes and lights loaded by the page with the FAA's two
//! bridge records, the District's centre span and the independent laser
//! observations of the top steelwork.
use lights::Photometry as _;
use geodesy::Geodetic;
use glam::DVec3;
use landmark::{index::Index, mesh::Model, plan::Plan};
use std::fs;
#[test]
fn suspended_structure_and_aviation_lights_agree_with_the_surveys() {
    let root =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let bridge = root
        .landmarks
        .iter()
        .find(|e| e.name == "Golden Gate Bridge")
        .unwrap();
    let obstacles: Vec<_> = root
        .lights
        .iter()
        .flat_map(|file| {
            lights::Set::from_json(&fs::read_to_string(&file.path).unwrap())
                .unwrap()
                .lights
        })
        .collect();
    let street =
        lights::Set::from_json(&fs::read_to_string(&bridge.lights.as_ref().unwrap().path).unwrap())
            .unwrap();
    assert_eq!(street.lights.len(), 128);
    // PNNL-21894, appendices D and E. The two tested lenses average 166.5 lm
    // into 90–100 degrees from nadir, averaged over both azimuth halves.
    let cd = 166.5 / (2. * std::f64::consts::PI * 10f64.to_radians().sin());
    for lamp in &street.lights {
        let lit = lamp
            .fixture
            .intensity(lights::Toward::from_degrees(0., 5.), 0., 0.);
        assert!((f64::from(lit.night.dot(lights::colour::LUMINANCE)) - cd).abs() < 0.1);
    }
    let survey: serde_json::Value =
        serde_json::from_slice(&fs::read("assets/bridges/golden_gate.profile.json").unwrap())
            .unwrap();
    let road: Vec<_> = survey["profile"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            geodesy::to_ecef(Geodetic::from_degrees(
                r[0].as_f64().unwrap(),
                r[1].as_f64().unwrap(),
                r[2].as_f64().unwrap(),
            ))
        })
        .collect();
    let mut tops = vec![];
    for (id, lat, lon, lidar_height) in [
        (
            "06-000771",
            37. + 48. / 60. + 50. / 3600.,
            -(122. + 28. / 60. + 40. / 3600.),
            227.256 - 74.666,
        ),
        (
            "06-000108",
            37. + 49. / 60. + 32. / 3600.,
            -(122. + 28. / 60. + 45. / 3600.),
            228.932 - 74.652,
        ),
    ] {
        // FAA DOF, verified records, both 3C (horizontal 100 ft,
        // vertical 20 ft). Laser heights are NAVD88 differences:
        // 99th percentile of the 12 m tower section minus median
        // carriageway height 15–20 m each side. Antennas are omitted.
        let plan = Plan::at(Geodetic::from_degrees(lat, lon, 0.));
        let lamps: Vec<_> = obstacles.iter().filter(|l| l.what.contains(id)).collect();
        assert_eq!(lamps.len(), 3);
        let beacon = lamps
            .iter()
            .map(|l| {
                assert!(!l.ground);
                assert_eq!(l.fixture, lights::Fixture::L864);
                DVec3::from_array(l.at)
            })
            .max_by(|a, b| plan.of(*a).z.total_cmp(&plan.of(*b).z))
            .unwrap();
        let top = plan.of(beacon);
        assert!(top.truncate().length() < 100. * 0.3048);
        let deck = road
            .iter()
            .map(|&p| plan.of(p))
            .min_by(|a, b| {
                a.truncate()
                    .distance(top.truncate())
                    .total_cmp(&b.truncate().distance(top.truncate()))
            })
            .unwrap();
        for level in &bridge.levels {
            let model = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
            let mesh = model.mesh();
            let height = mesh
                .vertices
                .iter()
                .map(|v| plan.of(mesh.origin + v.position.as_dvec3()))
                .filter(|p| p.truncate().distance(top.truncate()) < 30.)
                .map(|p| p.z)
                .fold(f64::NEG_INFINITY, f64::max);
            assert!(
                (height - top.z).abs() < 0.1,
                "{id} at {} m tolerance: tower {height}, beacon {}",
                level.tolerance,
                top.z
            );
            assert!((height - deck.z - lidar_height).abs() < 2.5);
        }
        tops.push(beacon);
    }
    // Bridge District: 4,200 ft between tower centres.
    let length = tops[0].distance(tops[1]);
    assert!((length - 4200. * 0.3048).abs() < 2.);

    // The District gives 144 m of centre-span sag and 50-foot panels.
    // Inspect the actual cable centreline where its chord crosses the
    // midpoint. The coarser polygonal approximation can miss the true
    // parabola by at most its stated tolerance.
    let frame = Plan::at(geodesy::from_ecef(tops[0]));
    let axis = (tops[1] - tops[0]) / length;
    let middle = (tops[0] + tops[1]) / 2.;
    let radius = (36.0 + 3.0 / 8.0) * 0.0254 / 2.0;
    for level in &bridge.levels {
        let model = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
        let mut sag = Vec::new();
        let mut hangers = Vec::new();
        for sweep in &model.sweeps {
            let rings = &sweep.rings;
            let start = model.origin + rings[0].anchor.as_dvec3();
            let end = model.origin + rings[rings.len() - 1].anchor.as_dvec3();
            let s = (start - middle).dot(axis);
            let e = (end - middle).dot(axis);
            if (f64::from(rings[0].half[0]) - radius).abs() < 0.0001 && s <= 0. && e > 0. {
                let crossing = start.lerp(end, -s / (e - s));
                sag.push((middle - crossing).dot(frame.up()) - radius);
            }
            let hanger_radius = (2.0 + 11.0 / 16.0) * 0.0254 / 2.;
            if (f64::from(rings[0].half[0]) - hanger_radius).abs() < 0.0001
                && s.abs() < length * 0.45
                && (start - middle).dot(axis.cross(frame.up())) > 0.
            {
                hangers.push(s);
            }
        }
        assert_eq!(sag.len(), 2, "both main cables cross the midpoint");
        for drop in sag {
            assert!(
                (144. - drop).abs() <= level.tolerance,
                "{} m sag at {} m tolerance",
                drop,
                level.tolerance
            );
        }
        if level.tolerance * 2. < 50. * 0.3048 {
            hangers.sort_by(f64::total_cmp);
            assert!(hangers.len() >= 74);
            for panel in hangers.windows(2) {
                assert!((panel[1] - panel[0] - 50. * 0.3048).abs() < 0.1);
            }
        }
    }
}
