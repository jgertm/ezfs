//! San José's two runways, its ramps and what stands on them, as built.
//! The Airport Layout Plan of June 2020 gives the runways and taxiways:
//! https://www.flysanjose.com/sites/default/files/jwilson/ALP_FINAL_2020.pdf
use geodesy::{Geodetic, to_ecef};
use glam::DVec2;
use landmark::{aerodrome::Plan, airport::Airport, pavement::Pavement};
use serde_json::Value;
use std::fs;

const FOOT: f64 = 0.3048;

fn read(file: &str) -> String {
    fs::read_to_string(file).unwrap_or_else(|e| panic!("{file}: {e}"))
}

fn built() -> (Airport, Plan, Pavement) {
    (
        Airport::from_json(&read("assets/airports/ksjc_airport.airport.json")).unwrap(),
        Plan::from_json(&read("assets/airports/ksjc.plan.json")).unwrap(),
        Pavement::from_json(&read("assets/airports/ksjc.pavement.json")).unwrap(),
    )
}

#[test]
fn published_runways_are_paved_and_lit() {
    let (airport, plan, pavement) = built();
    assert_eq!(airport.runways.len(), 2);
    for (id, displaced) in [("12L/30R", [1307., 2537.]), ("12R/30L", [1297., 2537.])] {
        let runway = airport.runways.iter().find(|r| r.id == id).unwrap();
        let line = runway.line();
        assert!((line.length - 11000. * FOOT).abs() < 1., "{id}: {} metres", line.length);
        assert!((runway.width - 150. * FOOT).abs() < 0.01);
        for (end, feet) in runway.ends.iter().zip(displaced) {
            assert!((end.displaced - feet * FOOT).abs() < 1., "{}: displaced {} m", end.id, end.displaced);
        }
        for station in (1..line.length as usize).step_by(50) {
            for offset in [-22., 0., 22.] {
                assert!(pavement.paved(line.at(station as f64, offset)).is_some(), "{id}, {station} m, offset {offset}");
            }
        }
    }
    for end in ["12R", "30L"] {
        assert!(plan.lights.iter().any(|l| l.kind == "approach" && l.runway.as_deref() == Some(end)), "{end}: no approach lights");
    }
}

/// The parallel taxiways are 75 ft wide at the least.
#[test]
fn the_parallel_taxiways_are_paved() {
    let (airport, _, pavement) = built();
    for name in ["Y", "Z"] {
        let mut length = 0.;
        for taxiway in airport.taxiways.iter().filter(|t| t.name.as_deref() == Some(name)) {
            for side in taxiway.line.windows(2).map(|s| [s[0], s[1]].map(DVec2::from_array)) {
                let [a, b] = side;
                let across = (b - a).normalize().perp() * (75. * FOOT / 2. - 1.);
                length += a.distance(b);
                for n in 1..(a.distance(b) / 20.) as usize {
                    let p = a.lerp(b, n as f64 * 20. / a.distance(b));
                    for q in [p - across, p, p + across] {
                        assert!(pavement.paved(q).is_some(), "taxiway {name} at {q}");
                    }
                }
            }
        }
        assert!(length > 2500., "taxiway {name}: {length} m");
    }
}

/// No airliner is parked in the grass.
#[test]
fn airliners_stand_on_pavement() {
    let (airport, _, pavement) = built();
    let parked: Vec<Value> = serde_json::from_str(&read("assets/landmarks/ksjc_airliners.survey.json")).unwrap();
    assert!(parked.len() >= 30);
    for a in &parked {
        let [lat, lon, ground] = ["lat", "lon", "ground"].map(|k| a[k].as_f64().unwrap());
        let p = airport.plan.of(to_ecef(Geodetic::from_degrees(lat, lon, ground))).truncate();
        assert!(pavement.paved(p).is_some(), "the airliner of way {} stands beside the pavement", a["way"]);
    }
}

/// Each stand has its line to the stop, and its name beside it.
#[test]
fn stands_have_their_marks() {
    use landmark::pavement::kind::{BLACK, YELLOW};
    let (airport, plan, pavement) = built();
    assert!(airport.stands.len() >= 55, "{} stands", airport.stands.len());
    assert!(plan.not_made.iter().all(|n| !n.contains("the name of stand")), "{:?}", plan.not_made);
    for stand in &airport.stands {
        let line: Vec<DVec2> = stand.line.iter().map(|&p| DVec2::from_array(p)).collect();
        for s in line.windows(2) {
            for n in 0..10 {
                let p = s[0].lerp(s[1], (f64::from(n) + 0.5) / 10.);
                assert_eq!(pavement.marks.iter().find(|m| m.contains(p)).map(|m| m.kind), Some(YELLOW), "stand {:?}, way {}", stand.name, stand.way);
            }
        }
        let end = line[line.len() - 1];
        let left = (end - line[line.len() - 2]).normalize().perp();
        assert_eq!(pavement.at(end + left * 0.9), Some(YELLOW), "the stop line of way {}", stand.way);
    }
    let plates: Vec<DVec2> = pavement.marks.iter().filter(|m| m.kind == BLACK).map(|m| m.corners.iter().map(|&c| DVec2::from_array(c)).sum::<DVec2>() / 4.).collect();
    assert_eq!(plates.len(), airport.stands.iter().filter(|s| s.name.is_some()).count());
    for (n, a) in plates.iter().enumerate() {
        assert!(plates[n + 1..].iter().all(|b| a.distance(*b) > 1.5), "two names on one place, {a}");
    }
}

/// OpenStreetMap draws the airport's outline through the terminals and
/// leaves out the west ramp: all of it is the airport's.
#[test]
fn the_airport_has_its_terminals_and_its_west_side() {
    let (airport, plan, _) = built();
    let ownership: Value = serde_json::from_str(&read("assets/airports/ksjc.ownership.json")).unwrap();
    let owned = |id: i64| ownership["osm_ways"].as_array().unwrap().iter().any(|o| o.as_i64() == Some(id));
    // Terminal B, the international arrivals and Terminal A; the hangars
    // of the west ramp and those beside the tower.
    for (ways, kind) in [
        (&[95002414, 95002423, 157607670][..], "terminal"),
        (&[564793910, 564793911, 564793912, 564793913, 953636595, 37908131, 37908140, 163917090], "hangar"),
    ] {
        for &way in ways {
            let building = plan.buildings.iter().find(|b| b.way == way).unwrap_or_else(|| panic!("{way} is not drawn"));
            assert_eq!(building.kind, kind, "{way}");
            assert!(owned(way), "the city layer also draws {way}");
        }
    }
    for terminal in airport.buildings.iter().filter(|b| b.kind == "terminal") {
        assert!(terminal.terraces.len() >= 3, "{}: {} roofs", terminal.way, terminal.terraces.len());
    }
    // An eye in the control tower's cab is 78 ft 4 in above the ground
    // (FAA, draft environmental assessment of its replacement, June 2025,
    // https://www.faa.gov/media/96241): the roof and its aerials are above.
    let tower = plan.buildings.iter().find(|b| b.kind == "tower").unwrap();
    let above = tower.top.value - tower.ground.value - (78. + 4. / 12.) * FOOT;
    assert!((1.5..7.).contains(&above), "the tower's top is {above:.1} m over the eye");
}
