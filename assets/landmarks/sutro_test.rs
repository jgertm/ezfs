//! Independent exterior dimensions from the owner, and the installed lights
//! from the operator's Winter 2021 report of FAA approval.
//! https://www.sutrotower.com/about
//! https://www.sutrotower.com/s/Winter-2021-Sutro-Tower-newsletter.pdf
use geodesy::Geodetic;
use glam::DVec3;
use landmark::{index::Index, mesh::Model, plan::Plan};
use lights::{Fixture, Set};
use std::fs;
use terrain::Geoid;

#[test]
fn the_three_antenna_tips_and_their_day_and_night_lights() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "Sutro Tower")
        .unwrap();
    let set =
        Set::from_json(&fs::read_to_string("assets/landmarks/obstacles.lights.json").unwrap())
            .unwrap();
    let lamps: Vec<_> = set
        .lights
        .iter()
        .filter(|l| l.what.contains("06-000120"))
        .collect();
    assert_eq!(lamps.len(), 18);
    assert!(lamps.iter().all(|l| !l.ground && l.phase == lamps[0].phase));
    let top: Vec<_> = lamps
        .iter()
        .filter(|l| l.fixture == Fixture::L864L865)
        .collect();
    assert_eq!(top.len(), 3);
    assert_eq!(
        lamps
            .iter()
            .filter(|l| l.fixture == Fixture::L856L864)
            .count(),
        9
    );
    assert_eq!(
        lamps.iter().filter(|l| l.fixture == Fixture::L810).count(),
        6
    );
    let geoid = Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap();
    let faa = Plan::at(Geodetic::from_degrees(
        37. + 45. / 60. + 19.32 / 3600.,
        -(122. + 27. / 60. + 9.83 / 3600.),
        0.,
    ));
    let tips: Vec<_> = top
        .iter()
        .map(|l| faa.of(DVec3::from_array(l.at)))
        .collect();
    let highest = tips.iter().map(|t| t.z).fold(f64::NEG_INFINITY, f64::max);
    // FAA DOF horizontal accuracy 1 (20 ft). The FAA coordinate falls
    // on one antenna, whereas the three stacks are separated in plan.
    let offset = tips
        .iter()
        .map(|p| p.truncate().length())
        .fold(f64::INFINITY, f64::min);
    assert!(
        offset < 20. * 0.3048,
        "FAA record to nearest crown {offset} m"
    );
    for l in &entry.levels {
        let bytes = fs::read(&l.path).unwrap();
        let mesh = Model::decode(&bytes).unwrap().mesh();
        assert_eq!(mesh.indices.len() as u64 / 3, l.triangles);
        let points: Vec<_> = mesh
            .vertices
            .iter()
            .map(|v| faa.of(mesh.origin + v.position.as_dvec3()))
            .collect();
        let base = points.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        assert!(
            (highest - base - 977. * 0.3048).abs() < 2.,
            "977 ft against delivered height {:.3} m",
            highest - base
        );
        // The three shafts converge up to their waist, then spread again.
        // Check this on every mesh as it is delivered to the renderer.
        let centre = tips.iter().map(|p| p.truncate()).sum::<glam::DVec2>() / 3.;
        let radius = |lo, hi| {
            points
                .iter()
                .filter(|p| (lo..hi).contains(&(p.z - base)))
                .map(|p| p.truncate().distance(centre))
                .max_by(f64::total_cmp)
                .unwrap()
        };
        let feet = radius(-0.1, 1.5);
        let waist = radius(150., 164.);
        let tips_radius = radius(294., 300.);
        assert!(
            feet > tips_radius && tips_radius > waist,
            "outer radii at feet {feet}, waist {waist}, antenna tips {tips_radius}"
        );
        for tip in &tips {
            let z = points
                .iter()
                .filter(|p| p.truncate().distance(tip.truncate()) < 3.)
                .map(|p| p.z)
                .fold(f64::NEG_INFINITY, f64::max);
            assert!(
                (z - tip.z).abs() < 0.1,
                "tip beacon misplaced by {:.2} m",
                z - tip.z
            );
        }
    }
    let msl = |at| {
        let g = geodesy::from_ecef(at);
        g.height - geoid.height(g.lat.to_degrees(), g.lon.to_degrees())
    };
    let amsl = top
        .iter()
        .map(|l| msl(l.at.into()))
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        (amsl - 1811. * 0.3048).abs() < 2.,
        "published antenna altitude vs {amsl:.2} m EGM2008"
    );
    let reference_ground = highest - 977. * 0.3048;
    for (height, fixture, count) in [
        (262., Fixture::L856L864, 3),
        (569., Fixture::L856L864, 3),
        (769., Fixture::L856L864, 3),
        (750., Fixture::L810, 6),
    ] {
        assert_eq!(
            lamps
                .iter()
                .filter(|l| l.fixture == fixture
                    && (faa.of(l.at.into()).z - reference_ground - height * 0.3048).abs() < 2.)
                .count(),
            count,
            "lights at {height} ft"
        );
    }
    println!("FAA point to nearest antenna {offset:.2} m; highest {amsl:.2} m EGM2008");
}
