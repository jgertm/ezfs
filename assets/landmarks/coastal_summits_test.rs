//! Independent features of the delivered piers and summit buildings.
use glam::{DVec2, DVec3};
use landmark::{index::Index, mesh::PlacedLevel, plan::Plan};
use serde_json::Value;
use std::fs;
fn read(path: &str) -> Value {
    serde_json::from_slice(&fs::read(format!("assets/landmarks/{path}")).unwrap()).unwrap()
}
fn survey(id: &str) -> Value {
    read(&format!("{id}.survey.json"))
}
fn point(v: &Value) -> DVec2 {
    serde_json::from_value(v.clone()).unwrap()
}
fn number(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap()
}
#[test]
fn fishing_platform_at_sunrise_point() {
    // California State Parks' General Plan, p. 2-47: 12-foot walkway,
    // 28 by 20-foot terminal platform; approximately 300 feet from shore.
    // https://scc.ca.gov/webmaster/ftp/pdf/sccbb/2016/1612/exhibits/20161201Board03H_Candlestick_Point_Rainwater_Harvesting_Ex4.pdf
    let s = survey("candlestick");
    let p = &s["piers"][0];
    assert_eq!(s["piers"].as_array().unwrap().len(), 2);
    for (key, feet) in [
        ("walkway_width", 12.),
        ("head_width", 28.),
        ("head_length", 20.),
    ] {
        assert!(
            (number(p, key) - feet * 0.3048).abs() < 0.5,
            "{key}: {}",
            p[key]
        );
    }
    assert!(p["piles"].as_u64().unwrap() > 10);
    assert!(number(p, "rail") > number(p, "deck") && number(p, "deck") > number(p, "soffit"));
}
#[test]
fn summit_beacon_above_its_observation_tower() {
    let s = survey("diablo");
    let set = read("diablo.lights.json");
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let lamp = &set["lights"][0];
    assert_eq!(lamp["fixture"]["kind"], "memorial_airway");
    let p = plan.of(serde_json::from_value::<DVec3>(lamp["at"].clone()).unwrap());
    // In 1946 the Coast and Geodetic Survey described the apex as directly
    // above the station bolt HS5120 in the basement. NOAA NCAT/NADCON5
    // transforms the adjusted HARN position to NAD83(2011) at epoch 2010.
    // https://geodesy.noaa.gov/cgi-bin/ds_mark.prl?PidBox=HS5120
    let mark = geodesy::nad83_to_wgs84(geodesy::Geodetic::from_degrees(
        37.8816999808, -121.9141575512, 0.,
    ));
    assert!(p.truncate().distance(plan.of(geodesy::to_ecef(mark)).truncate()) < 2.);
    let tower = &s["towers"][0];
    let base = serde_json::from_value::<DVec3>(tower["base"].clone()).unwrap();
    assert!(
        p.truncate().distance(base.truncate()) < 0.01
            && p.z > base.z
            && p.z < base.z + number(tower, "height")
    );
}
#[test]
fn delivered_landmarks_have_drawable_levels() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    for id in ["candlestick", "diablo"] {
        let s = survey(id);
        let e = index
            .landmarks
            .iter()
            .find(|e| e.name == s["name"].as_str().unwrap())
            .unwrap();
        assert!(e.thickness > 0. && e.levels.len() >= 2);
        for level in &e.levels {
            let mesh = PlacedLevel::decode(&fs::read(&level.path).unwrap())
                .unwrap()
                .model
                .mesh();
            assert!(!mesh.indices.is_empty());
            assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
        }
    }
}
