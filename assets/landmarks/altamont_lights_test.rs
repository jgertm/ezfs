//! Exercise the delivered fixtures and the same pulse/photometry the page uses.
use lights::{Fixture, Photometry, Set, Toward};
use std::{collections::BTreeMap, env, fs};

#[test]
fn projects_flash_together_then_drift_apart() {
    let file = env::var("OBSTACLES").unwrap();
    let set: Set = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    let mut projects = BTreeMap::new();
    for beacon in &set.lights {
        if let Fixture::TurbineL864 { rate } = beacon.fixture {
            projects.entry(rate).or_insert_with(Vec::new).push(beacon);
        }
    }
    // DOF R/W counts, in order of the six independent project clocks.
    assert_eq!(
        projects
            .iter()
            .map(|(rate, group)| (*rate, group.len()))
            .collect::<Vec<_>>(),
        [(28, 11), (29, 20), (30, 26), (31, 7), (32, 35), (33, 18)]
    );
    let lit = |utc| {
        projects
            .values()
            .map(|group| {
                let count = group
                    .iter()
                    .filter(|light| {
                        light
                            .fixture
                            .intensity(Toward::from_degrees(0., 2.), utc, light.phase.into())
                            .night
                            .max_element()
                            > 0.
                    })
                    .count();
                assert!(
                    count == 0 || count == group.len(),
                    "a project lost synchronism"
                );
                count
            })
            .sum::<usize>()
    };
    let start = 1_800_000_000.;
    assert_eq!(lit(start + 0.1), 117);
    // At half a minute the odd-rate clocks are opposite the even ones.
    assert_eq!(lit(start + 30.1), 72);
    assert_eq!(lit(start + 60.1), 117);
    assert_eq!(lit(start + 30.1), 72);
}

#[test]
fn delivered_meshes_put_each_hub_on_its_survey_and_disappear_at_the_bay() {
    use glam::{DVec3, Vec3};
    use landmark_format::{index::Entry, mesh::PlacedLevel};
    let entries: Vec<Entry> =
        serde_json::from_slice(&fs::read("assets/landmarks/altamont.entries.json").unwrap())
            .unwrap();
    let survey: Vec<serde_json::Value> =
        serde_json::from_slice(&fs::read("assets/landmarks/altamont.survey.json").unwrap())
            .unwrap();
    let kpao = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.46, -122.115, 120.));
    let mut count = 0;
    for entry in entries {
        // 2160 px vertical, 50 degree vertical FOV, closest possible sphere point.
        let pixels_per_metre =
            1080. / (25f64.to_radians().tan() * (kpao.distance(entry.centre()) - entry.radius));
        assert!(!entry.visible(pixels_per_metre));
        let model = PlacedLevel::decode(&fs::read(&entry.levels[0].path).unwrap()).unwrap();
        let sites: Vec<_> = survey
            .iter()
            .filter(|s| s["project"].as_str() == Some(&entry.name))
            .collect();
        assert_eq!(sites.len(), model.placements.len());
        let mesh = model.model.mesh();
        let tip = mesh
            .vertices
            .iter()
            .filter(|v| v.material == 79)
            .map(|v| v.position.y.hypot(v.position.z))
            .fold(0f32, f32::max);
        let base = mesh
            .vertices
            .iter()
            .map(|v| v.position.z)
            .fold(0f32, f32::min);
        for (placement, site) in model.placements.iter().zip(sites) {
            let number = |field: &str| site[field].as_f64().unwrap();
            let g = geodesy::Geodetic::from_degrees(
                number("lat"),
                number("lon"),
                number("ground") + number("height"),
            );
            let offset =
                model.model.origin + placement.point(Vec3::ZERO).as_dvec3() - geodesy::to_ecef(g);
            assert!(offset.length() < 0.005);
            assert!((f64::from(2. * tip) - number("diameter")).abs() < 0.01);
            assert!((f64::from(-base) - number("height")).abs() < 0.01);
            assert!(
                DVec3::from_array(entry.centre)
                    .distance(model.model.origin + placement.translation.as_dvec3())
                    + f64::from(tip)
                    < entry.radius + 0.01
            );
            count += 1;
        }
    }
    assert_eq!(count, 194);
}
