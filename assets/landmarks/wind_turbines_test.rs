//! The delivered wind turbines and their lights, with the same pulse and
//! photometry the page uses.
use lights::{Fixture, Photometry, Set, Toward};
use std::{collections::BTreeMap, env, fs};

fn set() -> Set {
    serde_json::from_slice(&fs::read(env::var("OBSTACLES").unwrap()).unwrap()).unwrap()
}

fn on(light: &lights::Light, utc: f64) -> bool {
    light.fixture.intensity(Toward::from_degrees(0., 2.), utc, light.phase.into()).night.max_element() > 0.
}

/// The Altamont Pass lights: each on its own slow clock for 10 s, all
/// dark for 3 s, all lit together for one long flash, all dark for 3 s,
/// and again. Each dark part is dark all its length.
#[test]
fn altamont_scatters_pauses_and_lights_up_together() {
    let set = set();
    let altamont: Vec<_> = set
        .lights
        .iter()
        .filter(|l| matches!(l.fixture, Fixture::TurbineL864 { farm } if farm.cycle() > 0.))
        .collect();
    // The FAA's lit obstacle numbers there: Vasco Road to Mulqueeney Ranch.
    assert_eq!(altamont.len(), 136);
    let Fixture::TurbineL864 { farm } = altamont[0].fixture else { unreachable!() };
    assert!(altamont.iter().all(|l| l.fixture == altamont[0].fixture));
    assert_eq!((farm.scattered, farm.dark, farm.together, farm.rest), (10., 3., 2., 3.));
    assert_eq!(farm.cycle(), 18.);
    assert_eq!((farm.period, farm.spread), (5., 1.));
    let cycle = farm.cycle();
    // A start of the cycle.
    let start = 1_800_000_000. - (1_800_000_000. + f64::from(farm.start)).rem_euclid(cycle);
    for n in [0., 1., 40.] {
        let at = |t: f64| start + n * cycle + t;
        let lit = |t: f64| altamont.iter().filter(|l| on(l, at(t))).count();
        // Scattered: a few at a time, about one in ten, each in its
        // turn once in 4 to 6 s.
        let counts: Vec<_> = (0..100).map(|k| lit(0.1 * k as f64)).collect();
        assert!(counts.iter().all(|&c| c > 0 && c < altamont.len() / 5), "{counts:?}");
        for light in &altamont {
            assert!((0..120).any(|k| on(light, at(2. + 0.05 * k as f64))));
            let rises = (1..1000).filter(|&k| on(light, at(0.01 * k as f64)) && !on(light, at(0.01 * (k - 1) as f64))).count();
            assert!((1..=3).contains(&rises), "{rises} flashes in 10 s");
        }
        assert!((0..300).all(|k| lit(10.001 + 0.01 * k as f64) == 0));
        assert!((0..200).all(|k| lit(13.001 + 0.01 * k as f64) == altamont.len()));
        assert!((0..300).all(|k| lit(15.001 + 0.01 * k as f64) == 0));
        assert!(lit(18.5) > 0);
    }
}

/// Every other farm's lights flash together, a project's on one
/// controller: FAA AC 70/7460-1L 13.5.3.
#[test]
fn other_projects_flash_together() {
    let set = set();
    let mut controllers = BTreeMap::new();
    for light in &set.lights {
        if let Fixture::TurbineL864 { farm } = light.fixture {
            if farm.cycle() == 0. {
                controllers.entry(light.phase.to_bits()).or_insert_with(Vec::new).push(light);
            }
        }
    }
    assert_eq!(controllers.values().map(Vec::len).sum::<usize>(), 227);
    for k in 0..600 {
        let utc = 1_800_000_000. + 0.1 * k as f64;
        for group in controllers.values() {
            let lit = group.iter().filter(|l| on(l, utc)).count();
            assert!(lit == 0 || lit == group.len(), "a project lost synchronism");
        }
    }
}

#[test]
fn delivered_meshes_put_each_hub_on_its_survey_and_disappear_at_the_bay() {
    use glam::{DVec3, Vec3};
    use landmark_format::{index::Entry, mesh::PlacedLevel};
    let entries: Vec<Entry> =
        serde_json::from_slice(&fs::read("assets/landmarks/wind_turbines.entries.json").unwrap())
            .unwrap();
    let survey: Vec<serde_json::Value> =
        serde_json::from_slice(&fs::read("assets/landmarks/wind_turbines.survey.json").unwrap())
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
            .filter(|s| s["group"].as_str() == Some(&entry.name))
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
    // USWTDB v9.1 in the box, less two it gives no size for.
    assert_eq!(count, 775);
}
