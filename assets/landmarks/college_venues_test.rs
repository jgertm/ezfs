//! Exercise the indexed files used by the page. Gazetteer records locate
//! venues (occasionally a gate or a sideline), rather than marking midfield.
use geodesy::{Geodetic, to_ecef};
use glam::{DVec2, DVec3};
use landmark::{
    index::Index,
    mesh::{Model, material},
    plan::Plan,
};
use serde_json::Value;
use std::fs;

#[test]
fn built_venues_agree_with_the_gazetteer_and_the_sporting_records() {
    let dir = "assets/landmarks";
    let index =
        Index::from_json(&fs::read_to_string(format!("{dir}/landmarks.json")).unwrap()).unwrap();
    for (id, location) in [
        // GeoNames US gazetteer, records 7132981, 5398589, 5332703,
        // 5398036, 5363100: https://www.geonames.org/
        ("sap_center", Some((37.33250, -121.90194))),
        ("stanford_stadium", Some((37.43438, -122.16135))),
        ("california_memorial_stadium", Some((37.87131, -122.25136))),
        ("cefcu_stadium", Some((37.31966, -121.86829))),
        ("kezar_stadium", Some((37.76602, -122.45595))),
        ("paypal_park", None),
    ] {
        let v: Value =
            serde_json::from_slice(&fs::read(format!("{dir}/{id}.survey.json")).unwrap()).unwrap();
        let plan: Plan = serde_json::from_value(v["plan"].clone()).unwrap();
        let entry = index
            .landmarks
            .iter()
            .find(|x| Some(x.name.as_str()) == v["name"].as_str())
            .unwrap();
        let level = &entry.levels[0];
        let mesh = Model::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .mesh();
        let points: Vec<_> = mesh
            .vertices
            .iter()
            .map(|p| (plan.of(mesh.origin + p.position.as_dvec3()), p.material))
            .collect();
        let at = if let Some((lat, lon)) = location {
            to_ecef(Geodetic::from_degrees(lat, lon, 0.))
        } else {
            let lights: Value =
                serde_json::from_slice(&fs::read(format!("{dir}/obstacles.lights.json")).unwrap())
                    .unwrap();
            let lamp = lights["lights"]
                .as_array()
                .unwrap()
                .iter()
                .find(|l| l["what"] == "obstruction, 06-036967 STADIUM")
                .unwrap();
            assert_eq!(lamp["fixture"]["kind"], "l810");
            let height = lamp["mount"].as_f64().unwrap(); // FAA 77 ft AGL.
            let peaks = points
                .iter()
                .filter(|(_, m)| *m == material::AVIATION_WHITE)
                .map(|(p, _)| p.z - v["floor"].as_f64().unwrap());
            let crown = peaks.fold(f64::NEG_INFINITY, f64::max);
            assert!((height - crown).abs() < 1.5, "FAA {height}, canopy {crown}");
            DVec3::from_array(serde_json::from_value(lamp["at"].clone()).unwrap())
        };
        let offset = plan.of(at).truncate().length();
        assert!(
            offset < entry.radius,
            "{id} gazetteer offset {offset} exceeds venue radius {}",
            entry.radius
        );
        if id == "sap_center" {
            // City arena authority, https://www.sjaa.com/sap-center-at-san-jose.html
            let top = points
                .iter()
                .map(|(p, _)| p.z)
                .fold(f64::NEG_INFINITY, f64::max);
            let grades: [f64; 2] = serde_json::from_value(v["street_grade"].clone()).unwrap();
            assert!((top - grades[1]..=top - grades[0]).contains(&(117. * 0.3048)));
        } else if id == "kezar_stadium" {
            let track: Vec<DVec2> =
                serde_json::from_value(v["terraces"]["track"][1].clone()).unwrap();
            let kerb = track
                .iter()
                .zip(track.iter().cycle().skip(1))
                .map(|(a, b)| a.distance(*b))
                .sum::<f64>();
            // World Athletics, Track and Field Facilities Manual, 2.2.1.
            // A standard lap measures 400 m at 0.30 m from the kerb.
            let lap = kerb + 0.30 * std::f64::consts::TAU;
            assert!((lap - 400.).abs() < 1., "mapped lap {lap}");
        } else if id != "paypal_park" {
            let field: Vec<DVec2> =
                serde_json::from_value(v.get("field").unwrap_or(&v["terraces"]["pitch"]).clone())
                    .unwrap();
            let along = field
                .iter()
                .zip(field.iter().cycle().skip(1))
                .map(|(a, b)| *b - *a)
                .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
                .unwrap()
                .normalize();
            if id == "california_memorial_stadium" {
                // Architect and Engineer, 1924, dimensions of the field opening.
                // https://usmodernist.org/AECA/AECA-1924-07-12.pdf
                let opening: Vec<DVec2> = serde_json::from_value(v["opening"].clone()).unwrap();
                for (axis, feet) in [(along, 459.5), (along.perp(), 267.5)] {
                    let projection = opening.iter().map(|p| p.dot(axis));
                    let width = projection.clone().fold(f64::NEG_INFINITY, f64::max)
                        - projection.fold(f64::INFINITY, f64::min);
                    assert!(
                        (width - feet * 0.3048).abs() < 1.,
                        "Berkeley opening {width} m"
                    );
                }
            }
            // The goal lines, 10 yards inside each end zone, and the full
            // transverse stripe width: NCAA Football Rules, Appendix D.
            let field_height = v
                .get("field_plane")
                .unwrap_or(&v["terraces"]["field_plane"])
                .as_f64()
                .unwrap();
            for (axis, span) in [(along, 100. * 0.9144), (along.perp(), 160. * 0.3048)] {
                let v = points
                    .iter()
                    .filter(|(p, m)| {
                        *m == material::AVIATION_WHITE && (p.z - field_height).abs() < 0.03
                    })
                    .map(|(p, _)| p.truncate().dot(axis));
                let width =
                    v.clone().fold(f64::NEG_INFINITY, f64::max) - v.fold(f64::INFINITY, f64::min);
                assert!(
                    (width - span).abs() < 0.5,
                    "{id} paint span {width}, expected {span}"
                );
            }
        }
    }
}
