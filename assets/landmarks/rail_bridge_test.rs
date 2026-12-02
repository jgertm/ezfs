//! Verify the meshes served to the page. Each through span has a single wide
//! horizontal deck sweep; measure those independently of the survey summary.
use geodesy::Geodetic;
use landmark_format::{index::Index, mesh::Model, plan::Plan};
use std::fs;
#[test]
fn surviving_decks_match_the_engineering_elevation_and_open_draws() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    // Schneider, ASCE Proceedings 39, fig. 2: 180 ft bearing to bearing,
    // six times, plus a 310 ft draw. Go et al., AREMA 2009: Newark 182 ft.
    // Bearings (within two degrees) measured along the independent orthophotos.
    for (name, lat, lon, bearing, ft, fixed, hae) in [
        (
            "Dumbarton Rail Bridge",
            37.49758,
            -122.10974,
            137.,
            310.,
            6,
            -26.19,
        ),
        (
            "Newark Slough Rail Bridge",
            37.51338,
            -122.08215,
            177.,
            182.,
            0,
            -27.85,
        ),
    ] {
        let entry = index.landmarks.iter().find(|e| e.name == name).unwrap();
        let plan = Plan::at(Geodetic::from_degrees(lat, lon, 0.));
        for level in &entry.levels {
            let bytes = fs::read(&level.path).unwrap();
            let model = Model::decode(&bytes).unwrap();
            assert_eq!(level.bytes, bytes.len() as u64);
            assert_eq!(level.triangles, model.mesh().indices.len() as u64 / 3);
            let mut main = 0;
            let mut fixed_count = 0;
            for sweep in &model.sweeps {
                if sweep.rings.len() != 2 {
                    continue;
                }
                let r = &sweep.rings[0];
                if !(9.0..11.).contains(&(r.half[0] * 2.)) || r.half[1] * 2. != 0.75 {
                    continue;
                }
                let [a, b] =
                    [r, &sweep.rings[1]].map(|r| plan.of(model.origin + r.anchor.as_dvec3()));
                let v = (b - a).truncate();
                if v.length() < 1. {
                    continue;
                }
                let mid = (a + b) / 2.;
                // Include the half deck thickness in the rail elevation. The paired 2025
                // lidar strip measured these elevations, independently of mesh decoding.
                assert!((geodesy::from_ecef(plan.position(mid)).height + 0.375 - hae).abs() < 0.2);
                if mid.truncate().length() < 6. {
                    assert!(
                        (v.length() - ft * 0.3048).abs() < 2.,
                        "{name}: swing {}",
                        v.length()
                    );
                    assert!((v.x.atan2(v.y).to_degrees().rem_euclid(180.) - bearing).abs() < 2.);
                    main += 1;
                } else {
                    assert!((v.length() - 180. * 0.3048).abs() < 2.);
                    fixed_count += 1;
                }
            }
            assert_eq!((main, fixed_count), (1, fixed));
        }
    }
}

/// A second flight over the surviving west approach in a different datum.
/// Compare its 5 m deck medians to the actual top surface in the nearest mesh.
#[test]
fn west_approach_matches_the_independent_usgs_survey() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let bridge = index
        .landmarks
        .iter()
        .find(|e| e.name == "Dumbarton Rail Bridge")
        .unwrap();
    let model = Model::decode(&fs::read(&bridge.levels[0].path).unwrap()).unwrap();
    let plan = Plan::at(Geodetic::from_degrees(37.4904, -122.1204, 0.));
    let sections: serde_json::Value = serde_json::from_slice(
        &fs::read("assets/landmarks/rail_independent.section.json").unwrap(),
    )
    .unwrap();
    let mut errors = Vec::new();
    for row in sections["profile"].as_array().unwrap() {
        let at = plan.of(geodesy::to_ecef(Geodetic::from_degrees(
            row[0].as_f64().unwrap(),
            row[1].as_f64().unwrap(),
            row[2].as_f64().unwrap(),
        )));
        for sweep in &model.sweeps {
            if sweep.rings.len() != 2 || sweep.rings[0].half[1] != 0.5 {
                continue;
            }
            let [a, b] = [&sweep.rings[0], &sweep.rings[1]]
                .map(|r| plan.of(model.origin + r.anchor.as_dvec3()));
            let ab = (b - a).truncate();
            if ab.length() < 100. {
                continue;
            }
            let t = (at - a).truncate().dot(ab) / ab.length_squared();
            let centre = a.lerp(b, t);
            if (0.0..=1.0).contains(&t)
                && (centre - at).truncate().length() <= f64::from(sweep.rings[0].half[0])
            {
                errors.push((centre.z + 0.5 - at.z).abs());
                break;
            }
        }
    }
    errors.sort_by(f64::total_cmp);
    assert!(errors.len() >= 10, "only {} matched stations", errors.len());
    let median = errors[errors.len() / 2];
    eprintln!(
        "2010 independent west approach: {} stations, median absolute difference {median:.3} m",
        errors.len()
    );
    assert!(median < 0.4, "2010 deck difference {median} m");
}

/// The 1998 fire removed the western wooden deck. The orthophoto still
/// shows isolated pile heads between the bank and the surviving approach.
#[test]
fn burned_crossing_has_pile_heads_and_open_water() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "Dumbarton Rail Bridge")
        .unwrap();
    let shore = Geodetic::from_degrees(37.4872327, -122.1252719, 0.);
    let plan = Plan::at(shore);
    let end = plan
        .of(geodesy::to_ecef(Geodetic::from_degrees(
            37.4904201,
            -122.1204627,
            0.,
        )))
        .truncate();
    let axis = end.normalize();
    for (i, level) in entry.levels.iter().enumerate() {
        let model = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
        let mut heads = 0;
        for sweep in &model.sweeps {
            let a = plan.of(model.origin + sweep.rings.first().unwrap().anchor.as_dvec3());
            let b = plan.of(model.origin + sweep.rings.last().unwrap().anchor.as_dvec3());
            let mid = ((a + b) * 0.5).truncate();
            if (5.0..end.length() - 3.).contains(&mid.dot(axis)) && mid.dot(axis.perp()).abs() < 9.
            {
                assert!(
                    (a - b).truncate().length() < 0.1,
                    "deck across the burned trestle"
                );
                if (b.z - a.z).abs() > 1. {
                    heads += 1;
                }
            }
        }
        if i == 0 {
            assert!(heads >= 20, "only {heads} standing pile heads");
        }
    }
}
