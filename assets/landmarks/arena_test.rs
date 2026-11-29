//! Read the meshes the page streams. Venue positions come from the MLB
//! inventory, USGS GNIS and San Francisco's permit address point respectively.
use geodesy::{Geodetic, to_ecef};
use glam::{DVec2, DVec3};
use landmark::{
    index::Index,
    mesh::{Model, material},
    plan::Plan,
};
use serde_json::Value;
use std::fs;

fn venue(id: &str, name: &str, reference: [f64; 2]) -> (Value, Vec<(u8, DVec3)>) {
    let survey: Value =
        serde_json::from_slice(&fs::read(format!("assets/landmarks/{id}.survey.json")).unwrap())
            .unwrap();
    let plan: Plan = serde_json::from_value(survey["plan"].clone()).unwrap();
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index.landmarks.iter().find(|e| e.name == name).unwrap();
    let offset = plan
        .of(to_ecef(Geodetic::from_degrees(
            reference[0],
            reference[1],
            0.,
        )))
        .truncate()
        .length();
    // A venue/address point places the building, rather than its survey centre.
    assert!(
        offset < 30.,
        "{name}: catalogue position is {offset:.1} m from centre"
    );
    let mesh = Model::decode(&fs::read(&entry.levels[0].path).unwrap())
        .unwrap()
        .mesh();
    // A roof panel needs both a width and a longitudinal reach. The GPU
    // fades line-like parts by projected size. A zero-length roof sweep
    // made full-size pieces disappear when sighted across its long axis.
    if survey.get("shell").is_some() {
        let mut roof = mesh
            .vertices
            .iter()
            .filter(|v| v.material == material::LIGHT_MEMBRANE)
            .peekable();
        assert!(roof.peek().is_some() && roof.all(|v| v.reach > 0.));
    }
    let vertices = mesh
        .vertices
        .iter()
        .map(|v| (v.material, plan.of(mesh.origin + v.position.as_dvec3())))
        .collect();
    println!("{name}: centre offset {offset:.1} m");
    (survey, vertices)
}

#[test]
fn coliseum_has_the_roots_pitch_and_the_two_grandstands() {
    // https://statsapi.mlb.com/api/v1/venues/10?hydrate=location,fieldInfo
    // The Roots gave 74 by 114 yards at the December 2024 unveiling.
    // https://www.ktvu.com/news/oakland-roots-unveil-soccer-field-oakland-coliseum
    let (s, vertices) = venue(
        "oakland_coliseum",
        "Oakland Coliseum",
        [37.751511, -122.200698],
    );
    // The inner turf and outer track follow the lidar all the way around.
    // The OSM field alone used to draw grass up to the front rows.
    let edge: Vec<DVec2> = serde_json::from_value(s["soccer"]["turf_edge"].clone()).unwrap();
    let opening: Vec<DVec2> = serde_json::from_value(s["opening"].clone()).unwrap();
    assert_eq!(edge.len(), 128);
    assert_eq!(edge.len(), opening.len());
    for (grass, stands) in edge.iter().zip(opening) {
        assert!(grass.dot(stands) > 0. && grass.perp_dot(stands).abs() < 1e-8);
        assert!(grass.length() + 1. < stands.length());
    }
    let goals: [DVec2; 2] = serde_json::from_value(s["soccer"]["goals"].clone()).unwrap();
    let length = goals[0].distance(goals[1]);
    // The two movable goals in the August 2025 survey are 2.27 m closer
    // than in the December announcement. Check the independent orientation:
    // the club runs the pitch along the old third-base line, 45 degrees
    // left of MLB's 55-degree home-to-centre azimuth (reported to a degree).
    let along = (goals[1] - goals[0]).normalize();
    let heading = along.x.atan2(along.y).to_degrees().rem_euclid(180.);
    assert!((heading - 10.).abs() < 0.6, "goal-line axis {heading}");
    // Architecture/West, September 1966, p. 43: the original designers
    // recessed the playing field 28 ft below surrounding ground. The grade
    // varies around the perimeter; compare the reported whole-foot depth
    // with the middle half of the exterior ground returns.
    let grade: [f64; 3] = serde_json::from_value(s["exterior_grade_quartiles"].clone()).unwrap();
    let floor = s["floor"].as_f64().unwrap();
    let design = 28. * 0.3048;
    assert!((grade[0] - floor - 0.1524..=grade[2] - floor + 0.1524).contains(&design));
    println!(
        "field {:.2} m below median exterior grade",
        grade[1] - floor
    );
    let paint: Vec<_> = vertices
        .iter()
        .filter(|v| v.0 == material::AVIATION_WHITE)
        .collect();
    for (d, expected) in [(along, length), (along.perp(), 74. * 0.9144)] {
        let projection = |v: &(u8, DVec3)| v.1.truncate().dot(d);
        let width = paint
            .iter()
            .copied()
            .map(projection)
            .fold(f64::NEG_INFINITY, f64::max)
            - paint
                .iter()
                .copied()
                .map(projection)
                .fold(f64::INFINITY, f64::min);
        assert!(
            (width - expected).abs() < 0.03,
            "paint {width}, expected {expected}"
        );
    }
    assert_eq!(s["banks"].as_array().unwrap().len(), 6);
    let regional: Value =
        serde_json::from_slice(&fs::read("assets/landmarks/obstacles.lights.json").unwrap())
            .unwrap();
    for (id, feet) in [("06-026311", 167.), ("06-000371", 188.)] {
        let name = format!("obstruction, {id} POLE");
        let fixtures: Vec<_> = regional["lights"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["what"] == name)
            .collect();
        assert_eq!(fixtures.len(), 2);
        assert!(fixtures.iter().any(|f| f["fixture"]["kind"] == "l864"
            && (f["mount"].as_f64().unwrap() - feet * 0.3048).abs() < 0.01));
        assert!(
            fixtures
                .iter()
                .any(|f| f["fixture"]["kind"] == "l810_flashing")
        );
    }
    let stands = s["stands"].as_array().unwrap();
    let rim = |name: &str| {
        stands.iter().find(|a| a["name"] == name).unwrap()["bands"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|b| b["kind"] == "seats")
            .map(|b| b["back"][1].as_f64().unwrap())
            .fold(f64::NEG_INFINITY, f64::max)
    };
    assert!(rim("mount-davis") > rim("west"));
    println!("goal separation {length:.2} m");
}

#[test]
fn oakland_arena_keeps_the_compression_ring_and_central_cap() {
    // USGS GNIS feature 2351043. Architecture/West, September 1966, pp. 42–43:
    // https://www.usmodernist.org/AW/AW-1966-09.pdf
    let (s, vertices) = venue("oakland_arena", "Oakland Arena", [37.75028, -122.20278]);
    let z = |range: std::ops::Range<f64>| {
        vertices
            .iter()
            .filter(|(_, p)| range.contains(&p.truncate().length()))
            .map(|v| v.1.z)
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let rim_z = z(60.0..67.0);
    let radius = s["roof_edge_radius_median"].as_f64().unwrap();
    let diam = 2. * radius;
    // Measure the roof edge, inside the concrete frame faces. A two-metre
    // strip samples the outer ring in each of the 96 survey sectors.
    assert!((diam - 420. * 0.3048).abs() < 2.0, "roof diameter {diam}");
    assert!(
        vertices.iter().any(
            |v| (v.1.truncate().length() - radius).abs() < 0.03 && (v.1.z - rim_z).abs() < 0.03
        )
    );
    assert!(rim_z > z(0.0..3.0) && z(0.0..3.0) > z(39.0..46.0));
    assert_eq!(s["shell"]["braces"]["count"], 32);
    assert_eq!(s["osm_ways"], serde_json::json!([23426633]));
    println!("compression ring {diam:.2} m");
}

#[test]
fn chase_center_matches_the_facade_contractors_height() {
    // DataSF building permit 202202168133, 1 Warriors Way, block 8722/021.
    // https://data.sfgov.org/resource/i98e-djp9.json?permit_number=202202168133
    // https://enclos.com/project/chase-center-arena/ gives 134 feet and 14 drums.
    let (s, v) = venue(
        "chase_center",
        "Chase Center",
        [37.768002609, -122.387563629],
    );
    let top = v.iter().map(|v| v.1.z).fold(f64::NEG_INFINITY, f64::max);
    let agl = top - s["ground"].as_f64().unwrap();
    // Exterior grade changes around the block. The survey uses the median
    // of the entire outside strip; the contractor reports a rounded foot.
    assert!(
        (agl - 134. * 0.3048).abs() < 1.0,
        "roof {agl:.2} m above local grade"
    );
    assert_eq!(s["osm_ways"], serde_json::json!([579646390]));
    assert!(v.iter().any(|v| v.0 == material::ARENA_GLASS));
    println!("roof {agl:.2} m AGL");
}
