//! San Francisco's four intersecting runways, in the built airfield.
//! FAA airport diagram 00375AD, 26 November 2026, gives dimensions.
//! https://aeronav.faa.gov/d-tpp/2612/00375AD.PDF
use glam::DVec3;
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
    assert_eq!(airport.aprons.len(), 18);
    assert!(airport.taxiways.len() >= 249);
    assert!(plan.buildings.iter().any(|b| b.kind == "terminal"));
    assert!(plan.buildings.iter().any(|b| b.kind == "hangar"));
    assert!(plan.buildings.iter().any(|b| b.kind == "tower"));
    for (end, system) in [("28R","ALSF2"),("28L","MALSR"),("19L","MALSF")] {
        assert!(airport.runways.iter().flat_map(|r| &r.ends).any(|e| e.id == end && e.approach_lights.as_deref() == Some(system)));
        assert!(plan.lights.iter().any(|l| l.kind == "approach" && l.runway.as_deref() == Some(end)));
    }
}
