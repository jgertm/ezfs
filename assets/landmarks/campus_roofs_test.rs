//! Check the measurements against independent descriptions, and the
//! triangulated surfaces and ownership that the two streaming pipelines use.
use glam::{DVec2, DVec3};
use landmark::{
    index::Index,
    mesh::{Model, material},
    plan::{Plan, inside},
};
use serde_json::Value;
use std::fs;
fn data(path: &str) -> Value {
    serde_json::from_slice(&fs::read(format!("assets/landmarks/{path}")).unwrap()).unwrap()
}
fn survey(id: &str) -> Value {
    data(&format!("{id}.survey.json"))
}
fn outline(roof: &Value) -> Vec<[f64; 2]> {
    serde_json::from_value(roof["outline"].clone()).unwrap()
}
fn distance_to_outline(s: &Value, roof: &Value, lat: f64, lon: f64) -> f64 {
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let p = plan
        .of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
            lat, lon, 0.,
        )))
        .truncate();
    let ring = outline(roof);
    if inside(&ring, p) {
        0.
    } else {
        ring.iter()
            .zip(ring.iter().cycle().skip(1))
            .map(|(a, b)| {
                let a = DVec2::from_array(*a);
                let d = DVec2::from_array(*b) - a;
                p.distance(a + d * ((p - a).dot(d) / d.length_squared()).clamp(0., 1.))
            })
            .fold(f64::INFINITY, f64::min)
    }
}
fn faa_position(s: &Value, roof: &Value, lat: f64, lon: f64, agl_ft: f64, horizontal_ft: f64) {
    // DOF horizontal accuracy codes 2 and 4 give 50 and 250 ft.
    let distance = distance_to_outline(s, roof, lat, lon);
    assert!(
        distance <= horizontal_ft * 0.3048,
        "FAA point is {distance} m from building"
    );
    let maximum = roof["surface"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c[2].as_f64().unwrap() * 0.01)
        .fold(f64::NEG_INFINITY, f64::max);
    let measured = maximum - roof["base"].as_f64().unwrap();
    assert!(
        (measured - agl_ft * 0.3048).abs() < 2.,
        "FAA height {agl_ft} ft, measured {measured:.2} m"
    );
}
fn area(v: &Value) -> f64 {
    let ring: Vec<[f64; 2]> = serde_json::from_value(v.clone()).unwrap();
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum::<f64>()
        .abs()
        * 0.5
}
#[test]
fn nvidia_roof_glazing_and_voyager_height() {
    let s = survey("nvidia");
    let roofs = s["roofs"].as_array().unwrap();
    assert_eq!(roofs.len(), 2);
    // FAA DOF 06-230263, unlit building, WGS84, 108 ft AGL.
    faa_position(
        &s,
        &roofs[1],
        37. + 22. / 60. + 21.78 / 3600.,
        -(121. + 58. / 60. + 0.03 / 3600.),
        108.,
        250.,
    );
    // NVIDIA's Endeavor fact sheet specifies 245 nine-foot triangular
    // skylights plus the central atrium. IMEG counted 260 on Voyager.
    // https://imegcorp.com/project/new-corporate-office-building/
    for (roof, published) in roofs.iter().zip([246usize, 260]) {
        let count = roof["windows"].as_array().unwrap().len();
        assert!(
            count.abs_diff(published) * 20 < published,
            "{count} resolved glazing patches vs {published} windows"
        );
    }
    let mut areas: Vec<_> = roofs[0]["windows"]
        .as_array()
        .unwrap()
        .iter()
        .map(area)
        .collect();
    areas.sort_by(f64::total_cmp);
    let equivalent = (4. * areas[areas.len() / 2] / 3f64.sqrt()).sqrt();
    // Edge recovery is limited by the 0.6 m reflectance pixel.
    assert!((equivalent - 9. * 0.3048).abs() < 0.6);
    // Skylights, pale faceted sheets, and both states of the facade.
    delivered("nvidia", &[material::GLAZING, 58, 61, 62]);
}
#[test]
fn meta_planted_roofs() {
    let s = survey("meta");
    let r = &s["roofs"];
    // CMG Landscape Architecture's nine-acre roof for MPK 20, and Meta's
    // 3.6 planted acres for MPK 21. The latter's mapped park perimeter
    // includes paths, structures and hardscape.
    // https://asla-ncc.org/portfolio-items/facebook-mpk20/
    // https://about.fb.com/news/2018/09/expanding-our-home-in-menlo-park/
    // California DTSC's published point for the west campus lies on MPK 20.
    // https://ceqanet.lci.ca.gov/2012082027
    assert_eq!(distance_to_outline(&s, &r[0], 37.481056, -122.153732), 0.);
    let acre = 4046.8564224;
    assert!((area(&r[0]["garden"]) / acre - 9.).abs() < 0.5);
    let covers = r[1]["canopy"].as_array().unwrap().len() as f64 * 4.;
    assert!(covers < 3.6 * acre && 3.6 * acre < area(&r[1]["garden"]));
    // MPK 21 is the westward extension on the owner's campus plan.
    let west = |v: &Value| {
        outline(v)
            .iter()
            .map(|p| p[0])
            .fold(f64::INFINITY, f64::min)
    };
    assert!(west(&r[1]) < west(&r[0]));
    delivered(
        "meta",
        &[material::FOLIAGE, 57, material::PHOTOVOLTAIC],
    );
}
#[test]
fn shoreline_twin_peaks_and_span() {
    let s = survey("shoreline");
    let r = &s["roofs"][0];
    let ring = outline(r);
    let span = ring
        .iter()
        .flat_map(|&a| {
            ring.iter()
                .map(move |&b| DVec2::from_array(a).distance(DVec2::from_array(b)))
        })
        .fold(0., f64::max);
    // The renovation architect describes a 460 ft span. OSM traces the
    // fabric's projecting tips at the corners of the four-sided canopy.
    // https://www.hellermanus.com/shoreline-amphitheatre
    assert!((span - 460. * 0.3048).abs() < 7.);
    // USGS GNIS 1828478 locates the outdoor venue on the audience lawn.
    // The canopy stands within one roof span of the listed site position.
    // https://edits.nationalmap.gov/apps/gaz-domestic/public/summary/1828478
    assert!(distance_to_outline(&s, r, 37.427717, -122.081629) < span);
    let collars = r["collars"].as_array().unwrap();
    assert_eq!(collars.len(), 2);
    let peak = |c: &Value| {
        c[1].as_array().unwrap().last().unwrap()[0]
            .as_f64()
            .unwrap()
    };
    assert!((peak(&collars[0]) - peak(&collars[1])).abs() < 2.);
    assert_eq!(r["seating"].as_array().unwrap().len(), 5);
    delivered(
        "shoreline",
        &[
            material::AVIATION_WHITE,
            material::AVIATION_ORANGE,
            material::LIGHT_MEMBRANE,
            material::RED_SEATING,
        ],
    );
}
#[test]
fn ames_inlet_and_obstacle() {
    let s = survey("ames");
    let r = &s["roofs"][0];
    assert_eq!(s["roofs"][1]["way"], 41841254);
    assert_eq!(s["roofs"][1]["kind"], "metal_shell");
    // DOF 06-025926, verified building, 167 ft above ground. NASA Ames
    // gives the exterior aperture as 360 x 130 ft. The test-section sizes
    // in the name would produce an opening less than a quarter its area.
    // https://ntrs.nasa.gov/citations/20190000815
    faa_position(
        &s,
        r,
        37. + 25. / 60. + 2.90 / 3600.,
        -(122. + 3. / 60. + 51. / 3600.),
        167.,
        50.,
    );
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let mesh = Model::decode(&fs::read("assets/landmarks/ames.0.lmk").unwrap())
        .unwrap()
        .mesh();
    let points: Vec<_> = mesh
        .vertices
        .iter()
        .filter(|v| v.material == material::ROOFING)
        .map(|v| plan.of(mesh.origin + v.position.as_dvec3()))
        .collect();
    let dir = (DVec3::X + DVec3::Y).normalize();
    let span = |axis: DVec3| {
        let a = points.iter().map(|p| p.dot(axis));
        a.clone().fold(f64::NEG_INFINITY, f64::max) - a.fold(f64::INFINITY, f64::min)
    };
    // First half of each grille pitch is metal; only the dark half is
    // counted here. Allow one pitch at the edge of the material.
    assert!(
        (span(dir) - 360. * 0.3048).abs() < 1.2,
        "opening width {}",
        span(dir)
    );
    assert!((span(DVec3::Z) - 130. * 0.3048).abs() < 0.02);
    delivered(
        "ames",
        &[
            material::ARENA_CLADDING,
            material::GALVANIZED_STEEL,
            material::PALE_MASONRY,
            material::ROOFING,
        ],
    );
}
fn delivered(id: &str, materials: &[u8]) {
    let s = survey(id);
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == s["name"].as_str().unwrap())
        .unwrap();
    let owned = data(&format!("{id}.ownership.json"));
    for way in s["osm_ways"].as_array().unwrap() {
        assert!(owned["osm_ways"].as_array().unwrap().contains(way));
    }
    for (i, level) in entry.levels.iter().enumerate() {
        let mesh = Model::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .mesh();
        assert!(!mesh.indices.is_empty());
        assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
        if i == 0 {
            for &m in materials {
                assert!(
                    mesh.vertices.iter().any(|v| v.material == m),
                    "{id} missing finish {m}"
                );
            }
        }
    }
    assert!(entry.levels.last().unwrap().triangles * 5 < entry.levels[0].triangles);
}
