//! Survey, ownership and every landmark level as delivered to the page.
use glam::DVec2;
use landmark::{
    index::Index,
    mesh::{PlacedLevel, material},
    plan::{Plan, inside},
};
use serde_json::Value;
use std::fs;
fn json(path: &str) -> Value {
    serde_json::from_slice(&fs::read(format!("assets/landmarks/{path}")).unwrap()).unwrap()
}
fn survey(id: &str, materials: &[u8]) -> Value {
    let s = json(&format!("{id}.survey.json"));
    let own = json(&format!("{id}.ownership.json"));
    for field in ["osm_ways", "osm_relations"] {
        assert_eq!(own[field], s[field]);
    }
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let e = index
        .landmarks
        .iter()
        .find(|e| s["name"] == e.name)
        .unwrap();
    assert!(e.levels.len() > 1 && e.levels.last().unwrap().bytes < e.levels[0].bytes);
    for (i, l) in e.levels.iter().enumerate() {
        let mesh = PlacedLevel::decode(&fs::read(&l.path).unwrap())
            .unwrap()
            .model
            .mesh();
        assert_eq!(mesh.indices.len() as u64 / 3, l.triangles);
        if i == 0 {
            for &m in materials {
                assert!(mesh.vertices.iter().any(|v| v.material == m));
            }
        }
    }
    s
}
fn position(s: &Value, lat: f64, lon: f64) -> DVec2 {
    let p: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    p.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
        lat, lon, 0.,
    )))
    .truncate()
}
#[test]
fn de_young() {
    let s = survey(
        "de_young",
        &[material::WEATHERED_COPPER, material::UNLIT_GLAZING],
    );
    assert!(
        s["osm_relations"]
            .as_array()
            .unwrap()
            .contains(&1652482.into())
    );
    let m = &s["measurements"];
    // SF Recreation and Park gives 144 ft. The mapped site slopes: the
    // surrounding grade sample spans both the concourse and sculpture garden.
    // https://sfrecpark.org/Facilities/Facility/Details/de-Young-Museum-37
    assert!((m["height_m"].as_f64().unwrap() - 144. * 0.3048).abs() < 2.);
    // Check the independent lidar position against the footprint at the crown.
    let echo: DVec2 = serde_json::from_value(m["crown_echo_xy"].clone()).unwrap();
    let ring: Vec<[f64; 2]> = serde_json::from_value(m["mapped_top"].clone()).unwrap();
    assert!(inside(&ring, echo));
    assert_eq!(m["courtyards"], 4);
}
#[test]
fn academy() {
    let s = survey(
        "cal_academy",
        &[
            material::FILL,
            material::PHOTOVOLTAIC,
            material::UNLIT_GLAZING,
        ],
    );
    // Published planted area is rounded to the nearest tenth of an acre.
    // https://www.calacademy.org/press/releases/new-california-academy-of-sciences-receives-highest-possible-rating-from-us-green
    let acres = s["measurements"]["planted_plan_m2"].as_f64().unwrap() / 4046.8564224;
    assert!((acres - 2.5).abs() < 0.05);
    // The Academy's own "Getting Here" destination falls under the roof.
    let ring: Vec<[f64; 2]> = serde_json::from_value(s["roofs"][0]["outline"].clone()).unwrap();
    assert!(inside(&ring, position(&s, 37.7698646, -122.4660947)));
    assert!(
        s["osm_relations"]
            .as_array()
            .unwrap()
            .contains(&7533494.into())
    );
}
