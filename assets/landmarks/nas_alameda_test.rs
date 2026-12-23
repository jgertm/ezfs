//! The former Naval Air Station Alameda and USS Hornet as built, held to
//! their published dimensions.
use glam::DVec3;
use landmark::{index::Index, mesh::Model, pavement::{Pavement, kind}};
use serde_json::Value;
use std::fs;

const FOOT: f64 = 0.3048;

fn read(name: &str) -> Value {
    serde_json::from_slice(&fs::read(format!("assets/landmarks/{name}")).unwrap()).unwrap()
}
fn number(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// National Register nomination of the NAS Alameda Historic District,
/// https://npgallery.nps.gov/GetAsset/686693c1-b856-4b8f-a9bf-2d17a3164724
#[test]
fn the_hangars_have_their_published_size() {
    let survey = read("nas_alameda.survey.json");
    let buildings = survey["buildings"].as_array().unwrap();
    let of = |way: i64| buildings.iter().find(|b| b["way"] == way).unwrap();
    // The four landplane hangars: 254 ft by 213 ft.
    for way in [237053503, 237053508, 237053504, 237053506] {
        let mut size = [0, 1].map(|n| number(&of(way)["size_m"][n]));
        size.sort_by(f64::total_cmp);
        for (built, published) in size.into_iter().zip([213. * FOOT, 254. * FOOT]) {
            assert!((built / published - 1.).abs() < 0.06, "hangar {way}: {built:.1} m, published {published:.1} m");
        }
    }
    for building in buildings.iter().filter(|b| b["shed"] == false) {
        let doors = building["doors"].as_u64().unwrap();
        let tops: Vec<f64> = building["roofs"].as_array().unwrap().iter().map(|r| number(&r["top_m"])).collect();
        assert!(tops.iter().all(|z| (3.0..30.).contains(z)), "{}: roofs at {tops:?} m", building["way"]);
        assert!(doors >= 2 || [233032684, 202009369].contains(&building["way"].as_i64().unwrap()), "{} has aircraft doors on fewer than two sides", building["way"]);
        assert!(building["windows"].as_u64().unwrap() > 0, "{} has no windows", building["way"]);
    }
}

/// https://ibiblio.org/hyperwar/OnlineLibrary/photos/usnshtp/cv/scb125cl.htm
#[test]
fn uss_hornet_has_her_published_size() {
    let survey = read("uss_hornet.survey.json");
    let ship = &survey["ship"];
    let length = number(&ship["length_m"]);
    assert!((length / (894.5 * FOOT) - 1.).abs() < 0.015, "{length:.1} m long");
    let (low, high) = ship["outline"].as_array().unwrap().iter().map(|p| number(&p[1])).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), t| (a.min(t), b.max(t)));
    assert!(((high - low) / (166.8 * FOOT) - 1.).abs() < 0.10, "{:.1} m across the flight deck", high - low);
    let deck = ship["deck_above_water_m"].as_array().unwrap();
    assert!(deck.iter().all(|d| (15.0..19.).contains(&number(&d[1]))), "the deck above the water: {deck:?}");
    assert!((50.0..65.).contains(&number(&ship["mast_top_m"])));
    assert!(ship["aircraft"].as_array().unwrap().len() >= 4);
}

#[test]
fn both_are_in_the_index_and_stand_where_they_are_charted() {
    let index = Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    for (name, survey, lat, lon) in [
        ("Naval Air Station Alameda", "nas_alameda.survey.json", 37.783, -122.308),
        // The National Register's place for the ship, by the City of
        // Alameda's Pier 3.
        ("USS Hornet", "uss_hornet.survey.json", 37.7727, -122.3028),
    ] {
        let entry = index.landmarks.iter().find(|v| v.name == name).unwrap();
        let place = geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, 0.));
        let away = place.distance(DVec3::from_array(entry.centre));
        assert!(away < if name == "USS Hornet" { 60. } else { 1200. }, "{name} is {away:.0} m away");
        assert!(!read(survey)["osm_ways"].as_array().unwrap().is_empty());
        for level in &entry.levels {
            let model = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
            assert!(!model.sweeps.is_empty());
        }
    }
}

#[test]
fn the_closed_runways_are_paved_and_painted() {
    let pavement = Pavement::from_json(&fs::read_to_string("assets/landmarks/nas_alameda.pavement.json").unwrap()).unwrap();
    let at = |lat: f64, lon: f64| pavement.plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, 0.))).truncate();
    let paved = |p| pavement.areas.iter().any(|a| a.contains(p));
    // OpenStreetMap ways 742280167 (13/31) and 488956336 (07/25), a third
    // and two thirds of the way along each.
    for (a, b) in [((37.77678, -122.31454), (37.78918, -122.32439)), ((37.79086, -122.30598), (37.79058, -122.32304))] {
        for share in [0.33, 0.67] {
            let p = at(a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share);
            assert!(paved(p), "no pavement at {p}");
        }
    }
    // The grass between them, and the Seaplane Lagoon.
    assert!(!paved(at(37.78735, -122.32095)));
    assert!(!paved(at(37.7765, -122.3010)));
    assert!(pavement.marks.iter().filter(|m| m.kind == kind::WHITE && m.longer() > 20.).count() > 20);
}
