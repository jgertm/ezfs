//! Compare the delivered models with the regional source map in the same tangent plane.
use geodesy::{Geodetic, to_ecef};
use glam::DVec2;
use landmark::{
    index::Index,
    mesh::{PlacedLevel, material},
    plan::Plan,
};
use serde_json::Value;
use std::{collections::BTreeMap, fs};

fn data(path: &str) -> Value {
    serde_json::from_slice(&fs::read(format!("assets/landmarks/{path}")).unwrap()).unwrap()
}

#[test]
fn delivered_civic_center() {
    let map = data("sf_civic_map.osm.json");
    let nodes: BTreeMap<_, _> = map["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            (
                n["id"].as_i64().unwrap(),
                to_ecef(Geodetic::from_degrees(
                    n["lat"].as_f64().unwrap(),
                    n["lon"].as_f64().unwrap(),
                    0.,
                )),
            )
        })
        .collect();
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    for (id, way) in [
        ("sf_city_hall", 494810795),
        ("sf_opera", 32865161),
        ("sf_veterans", 32865757),
        ("sf_davies", 32865746),
        ("sf_asian_art", 24588037),
        ("sf_main_library", 24446086),
        ("sf_civic_auditorium", 25759141),
        ("sf_earl_warren", 260137839),
    ] {
        let survey = data(&format!("{id}.survey.json"));
        let plan: Plan = serde_json::from_value(survey["plan"].clone()).unwrap();
        let ownership = data(&format!("{id}.ownership.json"));
        assert_eq!(ownership["osm_ways"], survey["osm_ways"]);
        assert_eq!(ownership["osm_relations"], survey["osm_relations"]);
        let outline = map["ways"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["id"] == way)
            .unwrap();
        let footprint: Vec<_> = outline["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| plan.of(nodes[&n.as_i64().unwrap()]).truncate())
            .collect();
        let entry = index
            .landmarks
            .iter()
            .find(|e| survey["name"] == e.name)
            .unwrap();
        assert_eq!(entry.levels.len(), 4);
        for (i, level) in entry.levels.iter().enumerate() {
            let bytes = fs::read(&level.path).unwrap();
            assert_eq!(bytes.len() as u64, level.bytes);
            let mesh = PlacedLevel::decode(&bytes).unwrap().model.mesh();
            assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
            assert!(
                level.triangles > 0 && level.triangles <= if i == 3 { 256 } else { 4096 },
                "{id} {i}: {} triangles",
                level.triangles
            );
            assert!(
                level.bytes < if i == 3 { 6 * 1024 } else { 96 * 1024 },
                "{id} {i}: {} bytes",
                level.bytes
            );
            if i == 0 {
                let expected: &[u8] = match id {
                    "sf_city_hall" => &[
                        material::GOLD_FINISH,
                        material::CIVIC_COPPER,
                        material::CIVIC_ARCH,
                    ],
                    "sf_davies" => &[material::CURTAIN_WALL, material::CIVIC_CASEMENT],
                    "sf_main_library" => &[material::CIVIC_CASEMENT],
                    _ => &[material::CIVIC_ARCH],
                };
                for finish in expected {
                    assert!(
                        mesh.vertices.iter().any(|v| v.material == *finish),
                        "{id} lacks finish {finish}"
                    );
                }
            }
            let points: Vec<_> = mesh
                .vertices
                .iter()
                .map(|v| plan.of(mesh.origin + v.position.as_dvec3()))
                .collect();
            if matches!(id, "sf_main_library" | "sf_asian_art" | "sf_earl_warren") {
                let mut area = 0.;
                let mut steep = 0.;
                for t in mesh.indices.chunks_exact(3) {
                    if mesh.vertices[t[0] as usize].material != material::METAL_ROOF {
                        continue;
                    }
                    let [a, b, c] = [t[0], t[1], t[2]].map(|i| points[i as usize]);
                    let n = (b - a).cross(c - a);
                    area += n.z.abs();
                    if n.truncate().length() > n.z.abs() * 5_f64.to_radians().tan() {
                        steep += n.z.abs();
                    }
                }
                assert!(
                    area > 0. && steep < 0.01 * area,
                    "{id} level {i} steep area {steep}/{area}"
                );
            }
            for j in 0..16 {
                let axis = DVec2::from_angle(std::f64::consts::TAU * j as f64 / 16.);
                let source = footprint
                    .iter()
                    .map(|p| axis.dot(*p))
                    .fold(f64::NEG_INFINITY, f64::max);
                let built = points
                    .iter()
                    .map(|p| axis.dot(p.truncate()))
                    .fold(f64::NEG_INFINITY, f64::max);
                assert!(
                    (source - built).abs() <= level.tolerance + 2.,
                    "{id} {i}: source {source} mesh {built}"
                );
            }
            if id == "sf_city_hall" {
                let base = survey["measurements"]["grade"].as_f64().unwrap();
                let highest = points.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
                // San Francisco City Hall docent presentation, p. 6, gives 307 ft 6 in.
                // https://www.sf.gov/sites/default/files/2021-12/12746-DocentPresentation.pdf
                assert!(
                    (highest - base - 307.5 * 0.3048).abs() < 1.,
                    "dome at level {i}: {} m",
                    highest - base
                );
                // The office wing is about 80 ft above grade (SF Planning Civic Center Study, p. 23).
                // HABS CAL-1881 gives an 86 ft springing diameter at 191 ft. SEAONC gives 112 ft overall.
                // https://tile.loc.gov/storage-services/master/pnp/habshaer/ca/ca0600/ca0633/data/ca0633data.pdf
                // https://legacy.seaonc.org/structure/sf-city-hall/
                let section = |h: f64, finish: u8| -> Vec<_> {
                    points
                        .iter()
                        .zip(&mesh.vertices)
                        .filter(|(p, v)| (p.z - base - h).abs() < 0.45 && v.material == finish)
                        .map(|(p, _)| *p)
                        .collect()
                };
                let width = |v: &[glam::DVec3]| {
                    v.iter()
                        .flat_map(|a| v.iter().map(move |b| a.truncate().distance(b.truncate())))
                        .fold(0., f64::max)
                };
                let roof = section(80. * 0.3048, material::METAL_ROOF);
                assert!(
                    width(&roof) > 70. && (highest - roof[0].z - (307.5 - 80.) * 0.3048).abs() < 1.,
                    "{id} wing and lantern level {i}"
                );
                assert!(
                    (width(&section(191. * 0.3048, material::CIVIC_COPPER)) - 86. * 0.3048).abs()
                        < 2.,
                    "{id} springing diameter level {i}"
                );
                let drum = section(if i < 2 { 40. } else { 35. }, material::CIVIC_GRANITE);
                let center = points
                    .iter()
                    .max_by(|a, b| a.z.total_cmp(&b.z))
                    .unwrap()
                    .truncate();
                let drum: Vec<_> = drum
                    .into_iter()
                    .filter(|p| p.truncate().distance(center) < 20.)
                    .collect();
                assert!(
                    (width(&drum) - 112. * 0.3048).abs() < 2.,
                    "{id} drum diameter level {i}"
                );
                assert_eq!(survey["measurements"]["courts"], 2);
            }
        }
    }
}

#[test]
fn paving_and_lamps() {
    let pavement = data("sf_city_hall.pavement.json");
    let areas = pavement["areas"].as_array().unwrap();
    assert_eq!(areas.len(), 2);
    // Count the inner rings in the two pedestrian areas in the pinned map.
    assert_eq!(areas[0]["holes"].as_array().unwrap().len(), 11);
    assert_eq!(areas[1]["holes"].as_array().unwrap().len(), 5);
    let lights = data("sf_city_hall.lights.json");
    let fixtures = lights["lights"].as_array().unwrap();
    assert_eq!(
        fixtures
            .iter()
            .filter(|l| l["what"] == "architectural downlight")
            .count(),
        12
    );
    assert!(
        fixtures
            .iter()
            .filter(|l| l["what"] == "facade wash")
            .count()
            >= 8
    );
    assert!(fixtures.iter().any(|l| l["what"] == "plaza lamp"));
    assert!(fixtures.iter().all(|l| l["fixture"]["kind"] == "roadway"));
}
