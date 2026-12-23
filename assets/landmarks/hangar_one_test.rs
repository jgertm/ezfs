//! Hold Hangar One to the engineering record and to the lidar survey.
//! Historic American Engineering Record CA-335:
//! https://historicproperties.arc.nasa.gov/downloads/hangar1_haer_ca335.pdf
mod returns;

use glam::DVec3;
use landmark::mesh::material;

#[test]
fn airship_hangar_matches_the_engineering_record_and_the_survey() {
    let site = returns::read("hangar_one");
    // The catalogue point for HAER CA-335-A is inside the shell.
    // https://www.loc.gov/pictures/item/ca3437/
    let reference = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.412941, -122.054093, 0.));
    assert!(site.plan.of(reference).truncate().length() < 15.);
    for (n, mesh) in site.levels.iter().enumerate() {
        let points: Vec<_> = mesh.vertices.iter().map(|v| site.plan.of(mesh.origin + v.position.as_dvec3()) - site.ground).collect();
        // The runway side faces 67 degrees from north.
        let long = DVec3::new(-0.3775, 0.926, 0.);
        let span = |axis: DVec3| {
            let along = points.iter().map(|p| p.dot(axis));
            along.clone().fold(f64::NEG_INFINITY, f64::max) - along.fold(f64::INFINITY, f64::min)
        };
        let top = points.iter().map(|p| p.z).fold(0., f64::max);
        eprintln!("level {n}: {:.1} m long, {top:.1} m high", span(long));
        // HAER: 1,133 ft long. NASA: 211 ft high.
        // https://www.nasa.gov/wp-content/uploads/2024/04/environmental-resources-document.pdf
        assert!((span(long) - 1133. * 0.3048).abs() < 6.);
        assert!((top - 211. * 0.3048).abs() < 1.);
        let [middle, most] = site.misses(n, 9, 3., [0.5, 0.95]);
        eprintln!("level {n}: half of the returns within {middle:.2} m, 95% within {most:.2} m");
        assert!(middle < 0.4 + 0.1 * f64::from(mesh.tolerance));
        assert!(most < 1.0 + 0.3 * f64::from(mesh.tolerance));
    }
    // HAER: eleven bays with four windows on each side, and sixteen panels
    // with two windows on each pair of doors. Each window has four corners.
    let mesh = &site.levels[0];
    let glass: Vec<_> = mesh.vertices.iter().filter(|v| v.material == material::CURTAIN_WALL).collect();
    let feet = glass.iter().filter(|v| v.texture == [0., 0.]).count();
    assert_eq!(feet, 2 * (11 * 4 + 16 * 2));
}
