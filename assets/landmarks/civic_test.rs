//! Independent architectural dimensions and the meshes actually shipped to the page.
use glam::DVec2;
use landmark::{
    index::Index,
    mesh::{PlacedLevel, material},
    plan::Plan,
};
use serde_json::Value;
use std::fs;
fn data(name: &str) -> Value {
    serde_json::from_slice(&fs::read(format!("assets/landmarks/{name}")).unwrap()).unwrap()
}
fn delivered(id: &str, level_finishes: &[&[u8]]) -> Value {
    let s = data(&format!("{id}.survey.json"));
    let owned = data(&format!("{id}.ownership.json"));
    for way in s["osm_ways"].as_array().unwrap() {
        assert!(owned["osm_ways"].as_array().unwrap().contains(way));
    }
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| s["name"] == e.name)
        .unwrap();
    assert!(entry.thickness > 0.);
    assert!(entry.levels.len() >= level_finishes.len());
    for (i, level) in entry.levels.iter().enumerate() {
        let mesh = PlacedLevel::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .model
            .mesh();
        assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
        if let Some(finishes) = level_finishes.get(i) {
            for &finish in *finishes {
                assert!(
                    mesh.vertices.iter().any(|v| v.material == finish),
                    "{id} level {i} lacks material {finish}"
                );
            }
        }
    }
    s
}
#[test]
fn reflector() {
    // Close up the open wire grid resolves. Both coarser levels replace it
    // with the reflector skin, whose face and back are different finishes.
    let skin: &[u8] = &[material::CANOPY_METAL, material::GALVANIZED_STEEL];
    let s = delivered("dish", &[&[material::PAINTED_METAL], skin, skin]);
    // SRI, “The Dish and its long history”, describes the 150-foot reflector.
    // The envelope of 48 rim sectors is sampled at 0.45 m on each side.
    let d = s["measurements"][0]["diameter"].as_f64().unwrap();
    assert!((d - 150. * 0.3048).abs() < 0.9, "diameter {d}");
    // The lidar rim is centred over the independently mapped mount.
    assert!(s["measurements"][0]["rim_offset"].as_f64().unwrap() < d / 4.);
    assert!(s["measurements"][0]["sag"].as_f64().unwrap() > 0.);
}
#[test]
fn downtown_towers() {
    let s = delivered("pa_towers", &[&[material::OFFICE_STRIP]]);
    let m = &s["measurements"];
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    // FAA DOF 06-002202, verified, 241 ft AGL; horizontal code 1 (20 ft)
    // and vertical A (3 ft). The return quantile includes roof equipment.
    let p = plan
        .of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
            37. + 26. / 60. + 55.69 / 3600.,
            -(122. + 9. / 60. + 32.5 / 3600.),
            0.,
        )))
        .truncate();
    let r: Vec<[f64; 2]> = serde_json::from_value(m[0]["outline"].clone()).unwrap();
    let distance = r
        .iter()
        .zip(r.iter().cycle().skip(1))
        .map(|(a, b)| {
            let a = DVec2::from_array(*a);
            let d = DVec2::from_array(*b) - a;
            p.distance(a + d * ((p - a).dot(d) / d.length_squared()).clamp(0., 1.))
        })
        .fold(f64::INFINITY, f64::min);
    assert!(landmark::plan::inside(&r, p) || distance <= 20. * 0.3048);
    assert!((m[0]["height"].as_f64().unwrap() - 241. * 0.3048).abs() < 3. * 0.3048);
    // City historic resource evaluation: square 100 ft plan and 15 floors.
    let area = 0.5
        * r.iter()
            .zip(r.iter().cycle().skip(1))
            .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
            .sum::<f64>()
            .abs();
    assert!((area.sqrt() - 100. * 0.3048).abs() < 2.);
    assert_eq!(m[0]["levels"], 15);
    // Planning and Transportation Commission minutes, 24 October 2012:
    // 101 Alma, fourteen storeys and over 140 ft.
    assert_eq!(m[1]["levels"], 14);
    assert!(m[1]["height"].as_f64().unwrap() > 140. * 0.3048);
}
#[test]
fn waterfront_hall() {
    let s = delivered("ferry", &[&[material::FLOODLIT_CONCRETE]]);
    let m = &s["measurements"][0];
    // HABS CAL-1910, p. 6. https://tile.loc.gov/storage-services/master/pnp/habshaer/ca/ca0600/ca0641/data/ca0641data.pdf
    assert!((m["hall_length"].as_f64().unwrap() - 660. * 0.3048).abs() < 1.);
    assert_eq!(s["towers"].as_array().unwrap().len(), 4);
    // FAA 06-001115 (horizontal code 3, 100 ft) lies within the mapped
    // main hall, whose measured long axis also agrees with the HABS plan.
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let xy = plan
        .of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
            37. + 47. / 60. + 45. / 3600.,
            -(122. + 23. / 60. + 36. / 3600.),
            0.,
        )))
        .truncate();
    let hall: Vec<[f64; 2]> = serde_json::from_value(s["courses"][1]["outline"].clone()).unwrap();
    let dist = hall
        .iter()
        .zip(hall.iter().cycle().skip(1))
        .map(|(a, b)| {
            let a = DVec2::from_array(*a);
            let d = DVec2::from_array(*b) - a;
            xy.distance(a + d * ((xy - a).dot(d) / d.length_squared()).clamp(0., 1.))
        })
        .fold(f64::INFINITY, f64::min);
    assert!(landmark::plan::inside(&hall, xy) || dist < 100. * 0.3048);
    let crown = m["tiers_above_grade"][6].as_f64().unwrap();
    // Port Commission, https://www.sfport.com/media/9505/download, 235 ft.
    // The architectural crown excludes the taller flagstaff.
    assert!((crown - 235. * 0.3048).abs() < 2.);
    assert!(m["tiers_above_grade"][7].as_f64().unwrap() > crown);
}
#[test]
fn county_wings() {
    let s = delivered("marin_civic", &[&[material::SKY_BLUE_ROOF]]);
    let m = &s["measurements"][0];
    // County architectural history: 80-foot dome, 172-foot spire.
    // Compare the mapped tip to the county dimension independently. The
    // uppermost laser echo on the slender finial is a lower bound.
    let h = m["spire_height"].as_f64().unwrap();
    assert!((h - 172. * 0.3048).abs() < 0.5, "mapped spire {h} m");
    assert!(m["spire_offset"].as_f64().unwrap() < 3.);
    assert!(m["spire_lidar_height"].as_f64().unwrap() <= h);
    assert_eq!(s["vaults"].as_array().unwrap().len(), 2);
    assert!(s["arches"].as_array().unwrap().len() > 100);
}

#[test]
fn oracle_redwood_shores() {
    let finishes: &[u8] = &[68, material::CANOPY_METAL];
    let s = delivered("oracle_campus", &[finishes; 4]);
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();

    // Bounding-box centres of the six principal buildings in San Mateo
    // County GIS Enterprise Data, BUILDING_FOOTPRINTS, read 2026-12-01.
    // The original outlines are NAD83 / California III (US survey feet).
    // The county and OSM have different delineations at the round ends.
    // Check membership of the independent centre rather than exact corners.
    // https://www.smcgov.org/tsd/gis-data-download
    // East-west and north-south bounding dimensions in metres from the
    // same county polygons, which delineate the roofs more coarsely.
    let county = [
        (37.5295700, -122.2658303, [32.7, 67.6]),
        (37.5300650, -122.2651781, [39.5, 69.4]),
        (37.5306145, -122.2643290, [53.0, 72.5]),
        (37.5309362, -122.2633826, [63.3, 67.9]),
        (37.5306912, -122.2624007, [59.8, 65.9]),
        (37.5298433, -122.2619001, [62.1, 96.8]),
    ];
    let buildings = s["measurements"].as_array().unwrap();
    assert_eq!(buildings.len(), 8);
    for (i, (lat, lon, size)) in county.into_iter().enumerate() {
        let footprint: Vec<[f64; 2]> =
            serde_json::from_value(s["courses"][i]["outline"].clone()).unwrap();
        let centre = plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
            lat, lon, 0.,
        )));
        assert!(
            landmark::plan::inside(&footprint, centre.truncate()),
            "tower {}",
            i + 1
        );
        for (axis, span) in size.into_iter().enumerate() {
            let (low, high) = footprint.iter().map(|p| p[axis]).fold(
                (f64::INFINITY, f64::NEG_INFINITY),
                |(low, high), x| (low.min(x), high.max(x)),
            );
            assert!((high - low - span).abs() < 3., "tower {} extent", i + 1);
        }
        let roof = buildings[i]["roof_above_grade"].as_f64().unwrap();
        let crown = buildings[i]["top_above_grade"].as_f64().unwrap();
        assert!(roof < crown && buildings[i]["roof_returns"].as_u64().unwrap() > 100);
    }
    // At 300 the published 222 ft includes the circular crown. Test the
    // shipped surface against that figure, including its height datum.
    let level = PlacedLevel::decode(&fs::read("assets/landmarks/oracle_campus.0.lmk").unwrap())
        .unwrap();
    for face in &level.model.sweeps {
        let template = &level.model.templates[face.template as usize];
        if template.vertices[0].material == 68 {
            let full_height = face.rings[0].anchor.distance(face.rings[1].anchor);
            assert!((2. * face.reach - full_height).abs() < 0.02, "facade extent");
        }
    }
    let fine = level.model.mesh();
    let foot: Vec<[f64; 2]> = serde_json::from_value(s["courses"][2]["outline"].clone()).unwrap();
    let base = s["courses"][2]["bottom"].as_f64().unwrap();
    let high = fine
        .vertices
        .iter()
        .map(|v| plan.of(fine.origin + v.position.as_dvec3()))
        .filter(|p| landmark::plan::inside(&foot, p.truncate()))
        .map(|p| p.z - base)
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        (high - 222. * 0.3048).abs() < 0.5,
        "300 Oracle crown {high} m"
    );
    // Leasing floor plans of buildings 100–300, and IMEG's published
    // range of eight to sixteen storeys for the six-tower complex.
    assert_eq!(
        buildings[..3]
            .iter()
            .map(|m| m["floors"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [8, 12, 16]
    );
    // Burlingame council staff report, 18 June 2012, p.11: two storeys
    // each at the conference centre and fitness club.
    for hall in &buildings[6..] {
        assert_eq!(hall["floors"], 2);
    }
}
