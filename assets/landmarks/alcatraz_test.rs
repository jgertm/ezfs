//! The island as delivered to the page, against the Coast Guard and NPS.
use lights::Photometry as _;
use geodesy::Geodetic;
use glam::DVec3;
use landmark::{index::Index, mesh::Model, plan::Plan};
use lights::{Fixture, Set, Toward};
use std::fs;

#[test]
fn the_light_flashes_in_its_lantern_above_the_crest() {
    let set = Set::from_json(&fs::read_to_string("assets/landmarks/alcatraz.lights.json").unwrap())
        .unwrap();
    let [light] = &set.lights[..] else {
        panic!("expected one navigation aid")
    };
    // USCG Light List, vol. VI, 4315. Use the independently listed position,
    // separately from the surveyed octagonal tower at every mesh level.
    let chart = Plan::at(Geodetic::from_degrees(
        37. + 49. / 60. + 34.424 / 3600.,
        -(122. + 25. / 60. + 19.710 / 3600.),
        0.,
    ));
    let focus = chart.of(DVec3::from_array(light.at));
    assert!(focus.truncate().length() < 5., "lantern offset {focus:?}");
    let Fixture::Dcb24 { range_nm, flash } = light.fixture else {
        panic!("expected marine aid")
    };
    assert_eq!((range_nm, flash.period), (20., 5.));
    let horizontal = Toward::from_degrees(180., 0.);
    for t in [0., 0.25, 1., 4.75, 5., 10.] {
        let modes = light.fixture.intensity(horizontal, t, 0.);
        assert_eq!(
            modes.night.max_element() > 0.,
            t % 5. < flash.duration,
            "at {t} s"
        );
        assert_eq!(modes.day.max_element(), 0.);
    }
    // Allard's nominal 20 NM corresponds to 109,757 cd effective.
    // USCG M16500.3A, table 6-13: 50% at 2.3 degrees and 15% at 2.9.
    for (angle, fraction) in [(0., 1.), (2.3, 0.5), (2.9, 0.15)] {
        let lit = light.fixture.lit(Toward::from_degrees(0., angle));
        let cd = lit.night.dot(lights::colour::LUMINANCE) * light.fixture.glare()[2];
        assert!((cd / 109757. - fraction).abs() < 0.001);
    }
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let towers = index
        .landmarks
        .iter()
        .find(|e| e.name == "Alcatraz lighthouse and water tower")
        .unwrap();
    let cellhouse = index
        .landmarks
        .iter()
        .find(|e| e.name == "Main Prison")
        .unwrap();
    let crest = chart.of(DVec3::from_array(cellhouse.centre));
    assert!(crest.x < 0. && crest.y > 0. && crest.z < focus.z);
    for level in &towers.levels {
        let model = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
        // The shaft is one closed sweep round the eight faces in the Light List.
        assert_eq!(model.sweeps[0].rings.len(), 9);
        let shaft = &model.templates[model.sweeps[0].template as usize];
        assert_eq!(
            shaft.vertices[0].material,
            landmark::mesh::material::PALE_MASONRY
        );
        let mesh = model.mesh();
        let positions: Vec<_> = mesh
            .vertices
            .iter()
            .map(|v| chart.of(mesh.origin + v.position.as_dvec3()))
            .collect();
        for (near, feet) in [(true, 95.), (false, 94.)] {
            let mut ends = (f64::INFINITY, f64::NEG_INFINITY);
            for p in positions
                .iter()
                .filter(|p| (p.truncate().distance(focus.truncate()) < 10.) == near)
            {
                ends = (ends.0.min(p.z), ends.1.max(p.z));
            }
            // NPS place pages give 95 and 94 ft. Compare the skyline at
            // ten percent: the cloud samples the terrace outside the tower
            // foundations, and resolves neither the individual footings nor finials.
            let published = feet * 0.3048;
            assert!(
                (ends.1 - ends.0 - published).abs() < published * 0.1,
                "{feet} ft tower: {ends:?}"
            );
            if near {
                assert!((ends.0..ends.1).contains(&focus.z));
            }
        }
    }
}
