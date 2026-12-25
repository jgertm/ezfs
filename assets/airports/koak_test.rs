//! Oakland's four runways, its aprons, terminals and hangars, in the built
//! airfield. FAA airport diagram 00294AD, 26 November 2026, gives the
//! runways' dimensions. https://aeronav.faa.gov/d-tpp/2612/00294AD.PDF
use glam::{DVec2, DVec3};
use landmark::{aerodrome::Plan, airport::Airport, mesh::{Model, material}, osm::Extract, pavement::Pavement};
use std::fs;
use std::sync::LazyLock;

const FOOT: f64 = 0.3048;

fn read(file: &str) -> String {
    fs::read_to_string(file).unwrap_or_else(|e| panic!("{file}: {e}"))
}

static AIRPORT: LazyLock<Airport> = LazyLock::new(|| Airport::from_json(&read("assets/airports/koak_airport.airport.json")).unwrap());
static PLAN: LazyLock<Plan> = LazyLock::new(|| Plan::from_json(&read("assets/airports/koak.plan.json")).unwrap());
static PAVEMENT: LazyLock<Pavement> = LazyLock::new(|| Pavement::from_json(&read("assets/airports/koak.pavement.json")).unwrap());

/// The plan coordinates of a WGS 84 position on the airport.
fn at(lat: f64, lon: f64) -> DVec2 {
    AIRPORT.plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, AIRPORT.elevation))).truncate()
}

#[test]
fn published_runways_are_paved_from_edge_to_edge() {
    assert_eq!(AIRPORT.runways.len(), 4);
    for (id, length, width) in [("10L/28R", 5457., 150.), ("10R/28L", 6213., 150.), ("12/30", 10520., 150.), ("15/33", 3376., 75.)] {
        let runway = AIRPORT.runways.iter().find(|r| r.id == id).unwrap();
        let line = runway.line();
        assert!((line.length - length * FOOT).abs() < 1., "{id}: {} m", line.length);
        assert!((PLAN.runways.iter().find(|r| r.id == id).unwrap().width.value - width * FOOT).abs() < 0.01);
        for station in (1..line.length as usize).step_by(50) {
            for offset in [-0.48, 0., 0.48] {
                assert!(PAVEMENT.paved(line.at(station as f64, offset * width * FOOT)).is_some(), "{id}, {station} m");
            }
        }
    }
}

/// The end of a terminal stand 1.3 m past the pavement's edge.
const OFF: [i64; 1] = [1086423588];

/// An airliner's stand has pavement under it.
#[test]
fn stands_and_taxiways_are_paved() {
    let map = Extract::from_json(&read("assets/landmarks/maps/koak_map.osm.json")).unwrap();
    let (mut stands, mut bare) = (0, Vec::new());
    for way in map.ways.iter().filter(|w| w.tags.get("aeroway").is_some_and(|a| a == "parking_position")) {
        let Some(line) = map.line(way) else { continue };
        stands += 1;
        bare.extend(line.iter().filter(|&&(lat, lon)| PAVEMENT.paved(at(lat, lon)).is_none()).map(|_| way.id));
    }
    assert!(stands >= 90, "{stands} stands");
    assert_eq!(bare, OFF, "the stands off the pavement");
    // Light aircraft and the small hangars the map lacks stand on it too.
    let bare = AIRPORT.parking_positions.iter().filter(|&&p| PAVEMENT.paved(DVec2::from_array(p)).is_none()).count();
    assert!(bare <= 1, "{bare} of {} stands off the pavement", AIRPORT.parking_positions.len());
    for taxiway in &AIRPORT.taxiways {
        for p in &taxiway.line {
            assert!(PAVEMENT.paved(DVec2::from_array(*p)).is_some(), "taxiway {:?}, way {}, at {p:?}", taxiway.name, taxiway.way);
        }
    }
}

/// The rock and the mud below the sea wall are the bay's; the car park beside
/// it is paved (USGS, National Map orthoimagery).
#[test]
fn the_pavement_ends_at_the_bay() {
    for (lat, lon) in [(37.70946, -122.21153), (37.70982, -122.21130)] {
        assert!(PAVEMENT.paved(at(lat, lon)).is_none(), "the bay is paved, {lat} {lon}");
    }
    let (lat, lon) = (37.71361, -122.21039);
    assert!(PAVEMENT.paved(at(lat, lon)).is_some(), "grass in the car park");
}

#[test]
fn buildings_have_their_published_shapes() {
    // Terminal 1, Terminal 2 and the maintenance hangar have several roofs.
    for (way, kind, least) in [(23476550, "terminal", 4), (23476593, "terminal", 6), (23631695, "hangar", 3)] {
        let building = AIRPORT.buildings.iter().find(|b| b.way == way).unwrap();
        assert_eq!(building.kind, kind);
        assert!(building.terraces.len() >= least, "{way}: {} roofs", building.terraces.len());
        assert!(PLAN.buildings.iter().any(|b| b.way == way), "{way} is not drawn");
    }
    assert!(PLAN.buildings.iter().filter(|b| b.kind == "hangar").count() >= 18);
    // The control tower is 236 ft high (FAA, "FAA Administrator Randy Babbitt
    // Breaks Ground on Recovery Act Funded Oakland Control Tower", 2010).
    let tower = PLAN.buildings.iter().find(|b| b.way == 614131973).unwrap();
    assert!((tower.top.value - tower.ground.value - 236. * FOOT).abs() < 1., "{} m", tower.top.value - tower.ground.value);
    // The lidar has its cab, wider than the shaft and as high.
    let cab = tower.cab.as_ref().unwrap();
    assert!((cab.top.value - tower.ground.value - 236. * FOOT).abs() < 1., "{} m", cab.top.value - tower.ground.value);
    assert!((7. ..10.).contains(&cab.radius.value), "{} m", cab.radius.value);
}

/// The walls of the terminals that stand above the ramp's storey have glass,
/// at each height that the survey cuts them.
#[test]
fn terminals_have_glass() {
    let mesh = Model::decode(&fs::read("assets/airports/koak.0.lmk").unwrap()).unwrap().mesh();
    for (way, least) in [(23476550, 0.5), (23476593, 0.5)] {
        let outline = &AIRPORT.buildings.iter().find(|b| b.way == way).unwrap().outline;
        let (mut glazed, mut walls) = (0.0, 0.0);
        for t in mesh.indices.chunks_exact(3) {
            let at = [0, 1, 2].map(|k| AIRPORT.plan.of(mesh.origin + mesh.vertices[t[k] as usize].position.as_dvec3()));
            let area = (at[1] - at[0]).cross(at[2] - at[0]);
            let middle = (at[0] + at[1] + at[2]).truncate() / 3.0;
            // A wall, a hand inside its line.
            let inward = area.truncate().normalize_or_zero() * 0.3;
            if area.z.abs() > 0.1 * area.length() || ![inward, -inward].iter().any(|&by| landmark::airport::inside(outline, middle + by)) {
                continue;
            }
            walls += area.length() / 2.0;
            if mesh.vertices[t[0] as usize].material == material::TERMINAL_WALL {
                glazed += area.length() / 2.0;
            }
        }
        println!("{way}: {glazed:.0} of {walls:.0} m² of wall in the finish with glass");
        assert!(glazed > least * walls, "{way}: {glazed:.0} of {walls:.0} m²");
    }
}

/// The North Field has rows of T-hangars for one light aircraft each. The map
/// lacks them. The lidar has 28 of one model, 3.1 m high.
#[test]
fn hangars_that_the_map_lacks_are_drawn() {
    let found: Vec<_> = PLAN.buildings.iter().filter(|b| b.way < 0).collect();
    assert_eq!(found.len(), 28);
    for hangar in found {
        let survey = AIRPORT.buildings.iter().find(|b| b.way == hangar.way).unwrap();
        let place = geodesy::from_ecef(DVec3::from_array(AIRPORT.position(survey.centre, AIRPORT.elevation).to_array()));
        assert!((37.72..37.75).contains(&place.lat.to_degrees()), "{:?}", survey.centre);
        assert!((2.5..4.).contains(&(hangar.top.value - hangar.ground.value)), "{} m", hangar.top.value - hangar.ground.value);
        assert!((60. ..100.).contains(&landmark::airport::area(&survey.outline).abs()), "{:?}", survey.outline);
        assert!(PAVEMENT.paved(DVec2::from_array(survey.centre)).is_some(), "{:?}", survey.centre);
    }
}

/// The approach lights and the beacon of the airport diagram.
#[test]
fn published_lights_are_lit() {
    for (end, system) in [("30", "ALSF2"), ("28R", "MALSR"), ("12", "MALSR")] {
        assert!(AIRPORT.runways.iter().flat_map(|r| &r.ends).any(|e| e.id == end && e.approach_lights.as_deref() == Some(system)), "{end}");
        assert!(PLAN.lights.iter().any(|l| l.kind == "approach" && l.runway.as_deref() == Some(end)), "{end}");
    }
    let beacon = PLAN.lights.iter().find(|l| l.kind == "beacon").expect("a beacon");
    let up = beacon.height.unwrap() - AIRPORT.elevation;
    assert!((10. ..40.).contains(&up), "the beacon is {up} m up");
    let place = geodesy::from_ecef(DVec3::from_array(AIRPORT.position(beacon.xy, AIRPORT.elevation).to_array()));
    assert!((37.728..37.734).contains(&place.lat.to_degrees()), "the North Field has the beacon");
}
