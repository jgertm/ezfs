//! The built terminal against the Port's published covered-storage areas.
use landmark::{index::Index, mesh::Model, pavement::Pavement};
use std::fs;

#[test]
fn both_sheds_four_cranes_and_the_marshalling_apron_are_built() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|v| v.name == "Pier 80")
        .unwrap();
    // Port of San Francisco, Cargo & Shipping, Pier 80 Break-Bulk Terminal.
    // Shed A is 224,000 square feet and shed D is 170,000 square feet.
    // https://www.sfport.com/maritime/cargo-shipping
    for level in &entry.levels {
        let m = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
        for (i, sq_ft) in [224000., 170000.].into_iter().enumerate() {
            let s = &m.sweeps[3 * i];
            let width = s.rings[0].half[0] as f64 * 2.;
            let length = s.rings[0].anchor.distance(s.rings[1].anchor) as f64;
            let expected = sq_ft * 0.3048 * 0.3048;
            // Gross roof footprint includes overhangs on both sides.
            assert!(
                (width * length / expected - 1.).abs() < 0.03,
                "shed {i}: {}",
                width * length
            );
        }
    }
    let survey: serde_json::Value =
        serde_json::from_slice(&fs::read("assets/landmarks/pier80.survey.json").unwrap()).unwrap();
    let cranes = survey["cranes"].as_array().unwrap();
    assert_eq!(cranes.len(), 4);
    assert!(
        cranes
            .iter()
            .all(|c| c["boom_tip"][2].as_f64().unwrap() > c["deck_z"].as_f64().unwrap())
    );
    let pavement =
        Pavement::from_json(&fs::read_to_string("assets/landmarks/pier80.pavement.json").unwrap())
            .unwrap();
    // NOAA U.S. Coast Pilot 7, Chapter 7, North Container Terminal.
    // Its charted berth is seaward of the paved vehicle apron. Check
    // distance to its boundary, not the centre of the terminal.
    // https://nauticalcharts.noaa.gov/publications/coast-pilot/files/cp7/CPB7_C07_WEB.pdf
    let berth = geodesy::Geodetic::from_degrees(
        37. + 45. / 60. + 2. / 3600.,
        -(122. + 22. / 60. + 33. / 3600.),
        0.,
    );
    let p = pavement.plan.of(geodesy::to_ecef(berth)).truncate();
    let outline = &pavement.areas[0].outline;
    let nearest = (0..outline.len())
        .map(|i| {
            let a = glam::DVec2::from_array(outline[i]);
            let b = glam::DVec2::from_array(outline[(i + 1) % outline.len()]);
            let d = b - a;
            p.distance(a + d * ((p - a).dot(d) / d.length_squared()).clamp(0., 1.))
        })
        .fold(f64::INFINITY, f64::min);
    assert!(
        nearest < 50.,
        "charted berth is {nearest} m from vehicle apron"
    );
    assert_eq!(pavement.areas.len(), 1);
    assert!(landmark::pavement::twice_area(&pavement.areas[0].outline) / 2. > 130_000.);
}
