//! Hold the wind tunnel complex to NASA's inlet dimensions, to the FAA
//! obstacle file and to the lidar survey.
mod returns;

use glam::DVec3;
use landmark::mesh::material;

#[test]
fn wind_tunnel_matches_the_published_inlet_and_the_survey() {
    let site = returns::read("ames");
    let mesh = &site.levels[0];
    let points = |finish: Option<u8>| -> Vec<DVec3> {
        let wanted = mesh.vertices.iter().filter(|v| finish.is_none_or(|m| v.material == m));
        wanted.map(|v| site.plan.of(mesh.origin + v.position.as_dvec3()) - site.ground).collect()
    };
    // NASA gives a clear opening of 360 by 130 ft with 102 vanes.
    // https://ntrs.nasa.gov/citations/20190000815
    // https://ntrs.nasa.gov/citations/20210000290
    // The inlet faces northwest. Only its vanes are galvanized there.
    let across = DVec3::new(1., 1., 0.).normalize();
    let toward = DVec3::new(-1., 1., 0.).normalize();
    let front = points(None).iter().map(|p| p.dot(toward)).fold(f64::NEG_INFINITY, f64::max);
    let vanes: Vec<_> = points(Some(material::GALVANIZED_STEEL)).into_iter().filter(|p| p.dot(toward) > front - 6.).collect();
    // A clear gap of more than half a metre stands between two vanes.
    let mut edges: Vec<_> = vanes.iter().map(|p| p.dot(across)).collect();
    edges.sort_by(f64::total_cmp);
    assert_eq!(1 + edges.windows(2).filter(|w| w[1] - w[0] > 0.5).count(), 102);
    let span = |axis: DVec3| {
        let along = vanes.iter().map(|p| p.dot(axis));
        along.clone().fold(f64::NEG_INFINITY, f64::max) - along.fold(f64::INFINITY, f64::min)
    };
    let pitch = 360. * 0.3048 / 102.;
    assert!((span(across) - 360. * 0.3048).abs() < pitch, "opening width {}", span(across));
    assert!((span(DVec3::Z) - 130. * 0.3048).abs() < 0.02);
    // DOF 06-025926: a verified building, 167 ft above ground, within 50 ft.
    let (lat, lon) = (37. + 25. / 60. + 2.90 / 3600., -(122. + 3. / 60. + 51. / 3600.));
    let obstacle = site.plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, 0.))).truncate();
    let near: Vec<_> = points(None).into_iter().filter(|p| p.dot(toward) > front - 80.).collect();
    let top = near.iter().map(|p| p.z).fold(0., f64::max);
    assert!((top - 167. * 0.3048).abs() < 2., "inlet {top} m high");
    let (low, high) = near.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
    let clear = (low.truncate() - obstacle).max(obstacle - high.truncate()).max(glam::DVec2::ZERO);
    assert!(clear.length() < 50. * 0.3048, "FAA point is {clear} from the inlet");
    for (n, mesh) in site.levels.iter().enumerate() {
        let [middle, most] = site.misses(n, 25, 5., [0.5, 0.9]);
        eprintln!("level {n}: half of the returns within {middle:.2} m, 90% within {most:.2} m");
        assert!(middle < 0.4 + 0.1 * f64::from(mesh.tolerance));
        assert!(most < 1.2 + 0.6 * f64::from(mesh.tolerance));
    }
}
