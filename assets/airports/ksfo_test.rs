//! San Francisco's four intersecting runways, in the built airfield.
//! FAA airport diagram 00375AD, 26 November 2026, gives dimensions.
//! https://aeronav.faa.gov/d-tpp/2612/00375AD.PDF
use glam::{DVec2, DVec3};
use landmark::{aerodrome::Plan, airport::Airport, index::Entry, pavement::Pavement};
use std::fs;

#[test]
fn published_runways_on_the_bay() {
    let read = |file| fs::read_to_string(file).unwrap();
    let airport = Airport::from_json(&read("assets/airports/ksfo_airport.airport.json")).unwrap();
    let plan = Plan::from_json(&read("assets/airports/ksfo.plan.json")).unwrap();
    let pavement = Pavement::from_json(&read("assets/airports/ksfo.pavement.json")).unwrap();
    let entry: Entry = serde_json::from_str(&read("assets/airports/ksfo.landmark.json")).unwrap();
    assert_eq!(entry.name, format!("{} airport", airport.name));
    assert!(entry.levels.first().unwrap().triangles > entry.levels.last().unwrap().triangles);
    assert_eq!(airport.runways.len(), 4);
    for (id, feet, lat, lon) in [
        ("01L/19R", 7650., 37.60789786, -122.38292850),
        ("01R/19L", 8650., 37.60632988, -122.38104075),
        ("10L/28R", 11870., 37.62873872, -122.39339186),
        ("10R/28L", 11381., 37.62629111, -122.39310544),
    ] {
        let runway = airport.runways.iter().find(|r| r.id == id).unwrap();
        let line = runway.line();
        assert!((line.length - feet * 0.3048).abs() < 1., "{id}: {} metres", line.length);
        let planned = plan.runways.iter().find(|r| r.id == id).unwrap();
        assert!((planned.width.value - 200. * 0.3048).abs() < 0.01);
        let at = geodesy::from_ecef(DVec3::from_array(runway.ends[0].position));
        // The FAA's published NAD83 coordinates and WGS84 differ locally by under two metres.
        assert!((at.lat.to_degrees()-lat).abs()*111000. < 2.);
        assert!((at.lon.to_degrees()-lon).abs()*88500. < 2.);
        for station in (1..line.length as usize).step_by(50) {
            for offset in [-29., 0., 29.] {
                assert!(pavement.paved(line.at(station as f64, offset)).is_some(), "{id}, {station} m, offset {offset}");
            }
        }
    }
    // Concrete at the gates, lighter than the asphalt beside it.
    for (lat, lon) in [(37.6196, -122.3908), (37.6195, -122.3909), (37.62225, -122.3915)] {
        let at = airport.plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, airport.elevation)));
        assert!(pavement.paved(at.truncate()).is_some(), "grass at the gates, {lat} {lon}");
    }
    // The flats and the rock below the sea wall are the bay's.
    for (lat, lon) in [(37.61233, -122.37339), (37.61153, -122.36447)] {
        let at = airport.plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, airport.elevation)));
        assert!(pavement.paved(at.truncate()).is_none(), "the bay is paved, {lat} {lon}");
    }
    assert_eq!(airport.aprons.len(), 18);
    assert!(airport.taxiways.len() >= 249);
    assert!(plan.buildings.iter().any(|b| b.kind == "terminal"));
    assert!(plan.buildings.iter().any(|b| b.kind == "hangar"));
    // The control tower is 221 ft high (HNTB, its designer), on a shaft
    // that stands on the ground.
    let cab = plan.buildings.iter().find(|b| b.kind == "tower").unwrap();
    let shaft = plan.buildings.iter().find(|b| b.way == 462265110).unwrap();
    assert!((cab.top.value - shaft.ground.value - 221. * 0.3048).abs() < 1.);
    assert!((cab.ground.value - shaft.top.value).abs() < 0.1);
    for (end, system) in [("28R","ALSF2"),("28L","MALSR"),("19L","MALSF")] {
        assert!(airport.runways.iter().flat_map(|r| &r.ends).any(|e| e.id == end && e.approach_lights.as_deref() == Some(system)));
        assert!(plan.lights.iter().any(|l| l.kind == "approach" && l.runway.as_deref() == Some(end)));
    }
}

/// Each terminal stands as its own stepped roofs, with glass, whether
/// OpenStreetMap maps it as a way or as a relation.
#[test]
fn terminals_have_their_own_roofs_and_glass() {
    let read = |file| fs::read_to_string(file).unwrap();
    let airport = Airport::from_json(&read("assets/airports/ksfo_airport.airport.json")).unwrap();
    let plan = Plan::from_json(&read("assets/airports/ksfo.plan.json")).unwrap();
    let ownership: serde_json::Value = serde_json::from_str(&read("assets/airports/ksfo.ownership.json")).unwrap();
    let owned = |list: &str, id: i64| ownership[list].as_array().unwrap().iter().any(|o| o.as_i64() == Some(id));
    let area = |rings: &[Vec<[f64; 2]>]| {
        let twice = |ring: &Vec<[f64; 2]>| {
            (0..ring.len())
                .map(|n| DVec2::from_array(ring[n]).perp_dot(DVec2::from_array(ring[(n + 1) % ring.len()])))
                .sum::<f64>()
        };
        rings.iter().map(|ring| twice(ring)).sum::<f64>().abs() / 2.
    };
    // The International Terminal, Terminals 1, 2 and 3, and the domestic garage.
    for (id, relation, least) in
        [(14273628, true, 8), (17538425, true, 5), (60500080, false, 8), (23654700, false, 8), (2920181, true, 8)]
    {
        let building = airport.buildings.iter().find(|b| b.way == id && b.relation == relation).unwrap();
        assert!(plan.buildings.iter().any(|b| b.way == id && b.relation == relation), "{id} is not drawn");
        assert!(owned(if relation { "osm_relations" } else { "osm_ways" }, id), "the city layer also draws {id}");
        assert!(building.terraces.len() >= least, "{id}: {} roofs", building.terraces.len());
        let ground: f64 = building.terraces.iter().map(|t| t.bottom).fold(f64::MAX, f64::min);
        for t in &building.terraces {
            // A roof's foot is on the ground or in a lower roof: no slit.
            assert!(t.bottom <= ground || building.terraces.iter().any(|u| u.bottom < t.bottom && (0.0..1.0).contains(&(u.top - t.bottom))), "{id}: a roof at {} m floats", t.bottom);
            assert!(t.top > t.bottom && t.top - ground < 45., "{id}: a roof {} m up", t.top - ground);
        }
        let mapped = area(&[&[building.outline.clone()][..], &building.holes].concat());
        // A terrace on a terrace counts once: at its foot.
        let roofs: f64 = building.terraces.iter().filter(|t| t.bottom - ground < 1.).map(|t| area(&t.rings)).sum();
        assert!((roofs / mapped - 1.).abs() < 0.15, "{id}: {roofs} m² of roof on {mapped} m²");
    }
}
