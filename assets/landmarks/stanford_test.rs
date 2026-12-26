//! Delivered landmark levels against the university, the FAA, the lidar
//! survey and SLAC Metrology.
mod returns;

use glam::DVec3;
use landmark::mesh::material;

/// Compare each level with the survey: half and 80 percent of the returns.
/// The rest are trees that stand over the roofs and the courts.
fn close_to_survey(site: &returns::Site, every: usize) {
    for (n, mesh) in site.levels.iter().enumerate() {
        let [middle, most] = site.misses(n, every, 4., [0.5, 0.8]);
        eprintln!("level {n}: half of the returns within {middle:.2} m, 80% within {most:.2} m");
        assert!(middle < 0.3 + 0.1 * f64::from(mesh.tolerance));
        assert!(most < 0.7 + 0.3 * f64::from(mesh.tolerance));
    }
}

#[test]
fn hoover_tower_height_and_beacon() {
    // Stanford's University Architect, "Hoover Tower", gives 285 feet.
    // FAA DOF 06-000412 places the monument at 37 25 39.41N, 122 10 01.06W.
    let site = returns::read("hoover_tower");
    let fixes: serde_json::Value = delivered::json("hoover_tower.positions.json");
    let position: [f64; 3] = serde_json::from_value(fixes["06-000412"].clone()).unwrap();
    let beacon = site.plan.of(position.into());
    let reference = geodesy::Geodetic::from_degrees(37. + 25. / 60. + 39.41 / 3600., -122. - 10. / 60. - 1.06 / 3600., 0.);
    let offset = site.plan.of(geodesy::to_ecef(reference)).truncate().distance(beacon.truncate());
    eprintln!("FAA horizontal offset {offset:.2} m");
    assert!(offset < 100. * 0.3048); // FAA horizontal code 3 (100 ft).
    for mesh in &site.levels {
        let top = mesh.vertices.iter().map(|v| site.plan.of(mesh.origin + v.position.as_dvec3()).z).fold(f64::NEG_INFINITY, f64::max);
        assert!((top - site.ground.z - 285. * 0.3048).abs() < 2.2, "{top} above local base {}", site.ground.z);
        assert!((top - beacon.z).abs() < 0.05, "beacon {} m, top {top} m", beacon.z);
    }
    close_to_survey(&site, 1);
}

#[test]
fn memorial_church_and_the_main_quad_match_the_survey() {
    let church = returns::read("memorial_church");
    // The university gives 190 ft by 150 ft, "Memorial Church Self-Guided Tour":
    // https://orsl.stanford.edu/sites/g/files/sbiybj15891/files/media/file/memchuself-guidedtourfy23.docx.pdf
    let mesh = &church.levels[0];
    let points: Vec<_> = mesh.vertices.iter().map(|v| church.plan.of(mesh.origin + v.position.as_dvec3())).collect();
    // The axis of the church is 14.94 degrees east of true north.
    let axis = DVec3::new(0.2579, 0.9662, 0.);
    let span = points.iter().map(|p| p.dot(axis)).fold(f64::NEG_INFINITY, f64::max) - points.iter().map(|p| p.dot(axis)).fold(f64::INFINITY, f64::min);
    eprintln!("church {span:.1} m long");
    assert!((span - 190. * 0.3048).abs() < 2.5);
    close_to_survey(&church, 1);
    let quad = returns::read("main_quad");
    close_to_survey(&quad, 7);
    // The arcades have their own openings at the finest level, and the far
    // level paints them.
    let painted = |n: usize| quad.levels[n].vertices.iter().filter(|v| v.material == material::QUAD_ARCADE).count();
    assert_eq!(painted(0), 0);
    assert!(painted(2) > 50);
}

#[test]
fn the_buildings_around_the_quad_match_the_survey() {
    for name in ["green_library", "memorial_auditorium", "encina_hall", "old_union", "cantor_arts_center", "bing_concert_hall", "huang_center"] {
        eprintln!("{name}");
        close_to_survey(&returns::read(name), 1);
    }
}

/// A tall tree stands over the northwest corner of the roof, and its returns
/// are in the survey. The other returns are the roof, the podium and the
/// sphinxes.
#[test]
fn mausoleum_matches_the_survey() {
    let site = returns::read("stanford_mausoleum");
    for (n, limit) in [0.2, 0.2, 0.35].into_iter().enumerate() {
        let [middle, most] = site.misses(n, 1, 1., [0.5, 0.65]);
        eprintln!("level {n}: half of the returns within {middle:.2} m, 65% within {most:.2} m");
        assert!(middle < limit && most < 2. * limit);
    }
}

#[test]
fn slac_gallery_length_line_and_width() {
    // The SLAC tunnel (landmark/tunnel/README.md) follows this survey of
    // the Klystron Gallery. SLAC metrologist Catherine Le Cocq's
    // 3073.72 m, "History Bits"; The Stanford Two-Mile Accelerator,
    // ch. 27, gives the 30 ft width.
    let survey: serde_json::Value =
        delivered::json("klystron_gallery.survey.json");
    let vector = |v: &serde_json::Value| -> [f64; 3] { [0, 1, 2].map(|i| v[i].as_f64().unwrap()) };
    let plan = &survey["plan"];
    let (origin, east, north) = (vector(&plan["origin"]), vector(&plan["east"]), vector(&plan["north"]));
    let part = &survey["parts"][0];
    let ends: Vec<[f64; 2]> = (0..2).map(|i| [0, 1].map(|j| part["ends"][i][j].as_f64().unwrap())).collect();
    // Independent class-six returns in a one-metre UTM slice at
    // 568850 E range from 4141125.398 to 4141135.458 N (NAD83(2011)).
    // The mapped centreline should run through the measured roof.
    let check = geodesy::to_ecef(geodesy::nad83_to_wgs84(geodesy::Geodetic::from_degrees(37.414415093, -122.221959852, 0.)));
    let local = [check.x - origin[0], check.y - origin[1], check.z - origin[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let roof = [dot(local, east), dot(local, north)];
    let d = [ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]];
    let length = d[0].hypot(d[1]);
    let cross_track = (((roof[0] - ends[0][0]) * d[1] - (roof[1] - ends[0][1]) * d[0]) / length).abs();
    eprintln!("gallery {length:.2} m, mapped line {cross_track:.2} m from the lidar roof centre");
    assert!(cross_track < 5.03, "mapped line {cross_track} m from lidar roof centre");
    assert!((length - 3073.72).abs() < 1.);
    let across: Vec<f64> = part["section"].as_array().unwrap().iter().map(|p| p[0].as_f64().unwrap()).collect();
    let width = across.iter().copied().fold(f64::NEG_INFINITY, f64::max) - across.iter().copied().fold(f64::INFINITY, f64::min);
    // Includes sheet cladding around the 30-foot design width.
    assert!((width - 30. * 0.3048).abs() < 1., "section {width} m wide");
}
