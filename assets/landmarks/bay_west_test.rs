//! Test the files the page streams against the HAER elevation, FAA records
//! and the measured limits of the western-crossing survey.
use geodesy::Geodetic;
use glam::DVec3;
use landmark::{index::Index, mesh::Model, plan::Plan};
use std::fs;
use terrain::Geoid;

#[test]
fn west_tower_geometry_and_lights_match_the_independent_records() {
    let root =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let bridge = root
        .landmarks
        .iter()
        .find(|e| e.name.contains("western crossing"))
        .unwrap();
    let sea = Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap();
    let faa: Vec<_> = root
        .lights
        .iter()
        .flat_map(|file| {
            lights::Set::from_json(&fs::read_to_string(&file.path).unwrap())
                .unwrap()
                .lights
        })
        .collect();
    let roadway =
        lights::Set::from_json(&fs::read_to_string(&bridge.lights.as_ref().unwrap().path).unwrap())
            .unwrap();
    assert!(roadway.lights.len() > 50);
    assert!(
        roadway
            .lights
            .iter()
            .all(|l| !l.ground && l.what == "roadway")
    );
    let w2: Vec<_> = faa
        .iter()
        .filter(|l| l.what.contains("06-000110"))
        .collect();
    assert!(w2.iter().all(|l| l.fixture == lights::Fixture::L864));
    let beacon = w2
        .iter()
        .map(|l| DVec3::from_array(l.at))
        .max_by(|a, b| {
            geodesy::from_ecef(*a)
                .height
                .total_cmp(&geodesy::from_ecef(*b).height)
        })
        .unwrap();
    // W6, 06-001194, explicitly has lighting code N.
    assert!(!faa.iter().any(|l| l.what.contains("06-001194")));
    for level in &bridge.levels {
        let model = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
        let mesh = model.mesh();
        for (i, (lat, lon)) in [
            (
                37. + 47. / 60. + 27. / 3600.,
                -(122. + 23. / 60. + 8. / 3600.),
            ),
            (
                37. + 48. / 60. + 20. / 3600.,
                -(122. + 22. / 60. + 11. / 3600.),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let frame = Plan::at(Geodetic::from_degrees(lat, lon, 0.));
            let top = mesh
                .vertices
                .iter()
                .map(|v| mesh.origin + v.position.as_dvec3())
                .filter(|&p| frame.of(p).truncate().length() < 100. * 0.3048)
                .max_by(|a, b| frame.of(*a).z.total_cmp(&frame.of(*b).z))
                .unwrap();
            let g = geodesy::from_ecef(top);
            let msl = g.height - sea.height(g.lat.to_degrees(), g.lon.to_degrees());
            if i == 1 {
                // FAA's W6 top is 463 ft MSL, accuracy C (20 ft).
                assert!(
                    (msl - 463. * 0.3048).abs() < 20. * 0.3048,
                    "W6 {msl:.2} m MSL"
                );
            } else {
                assert!((g.height - geodesy::from_ecef(beacon).height).abs() < 0.2);
            }
            // HAER CA-32, p. 18: outside towers 458 ft, including pier
            // above low water. Crown housings rise above the cable saddle.
            assert!(
                (msl - 458. * 0.3048).abs() < 20. * 0.3048,
                "tower {}: {msl:.2} m MSL",
                i + 1
            );
        }
        // A cable sweep spanning from W2 to W6 would cross the unsurveyed
        // central anchorage. Each of the four measured portions must stop first.
        let frame = Plan::at(Geodetic::from_degrees(37.790753, -122.385823, 0.));
        let direction = frame
            .of(geodesy::to_ecef(Geodetic::from_degrees(
                37.80562, -122.3699, 0.,
            )))
            .truncate()
            .normalize();
        let mut ranges = [[f64::INFINITY, f64::NEG_INFINITY]; 4];
        for sweep in &model.sweeps {
            if (f64::from(sweep.rings[0].half[0]) - 28.75 * 0.0254 / 2.).abs() > 0.0001 {
                continue;
            }
            let station = |r: &landmark::mesh::Ring| {
                frame
                    .of(model.origin + r.anchor.as_dvec3())
                    .truncate()
                    .dot(direction)
            };
            let a = station(&sweep.rings[0]);
            let b = station(sweep.rings.last().unwrap());
            let middle = (a + b) / 2.;
            let side = if middle < 0. {
                0
            } else if middle < 1000. {
                1
            } else if middle < 2165.7 {
                2
            } else {
                3
            };
            ranges[side][0] = ranges[side][0].min(a.min(b));
            ranges[side][1] = ranges[side][1].max(a.max(b));
            assert!(
                a.max(b) < 705. || a.min(b) > 1450.,
                "cable crosses the survey gap at {a}..{b}"
            );
        }
        // 25 m survey strips independently inspected on each side of the
        // towers. From W2 the last supported cable lies in the 650–675 m
        // strip; approaching W6 it reappears in the 1600–1650 m strip.
        // The outer anchorages are 1160 ft from their towers (Caltrans).
        assert!((-356. ..-340.).contains(&ranges[0][0]), "{ranges:?}");
        assert!((650. ..675.).contains(&ranges[1][1]), "{ranges:?}");
        assert!((1600. ..1650.).contains(&ranges[2][0]), "{ranges:?}");
        assert!(
            (350. ..356.).contains(&(ranges[3][1] - 2165.7)),
            "{ranges:?}"
        );
    }
}
