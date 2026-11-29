//! Independently reported station positions and platform counts up to Gilroy.
//! The CSV records Caltrain's GTFS parent station and its two directional stops:
//! https://data.trilliumtransit.com/gtfs/caltrain-ca-us/caltrain-ca-us.zip
//! Physical platform inventory (a pair of directions can share one island):
//! https://www.spur.org/sites/default/files/2017-02/Appendix_A_Existing_Conditions_and_Methodology.pdf
//! Updated South SF and Hillsdale centre islands and the Gilroy extension:
//! https://www.caltrain.com/stations-zones
use glam::{DVec2, DVec3};
use landmark::{
    index::Index,
    mesh::PlacedLevel,
    plan::{Plan, inside},
};
use serde_json::Value;
use std::{collections::BTreeSet, fs};

fn distance(p: DVec2, shell: &Value) -> f64 {
    let ring: Vec<[f64; 3]> = serde_json::from_value(shell["upper"][0].clone()).unwrap();
    let ring: Vec<_> = ring.iter().map(|&[x, y, _]| [x, y]).collect();
    if inside(&ring, p) {
        return 0.;
    }
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| {
            let a = DVec2::from_array(*a);
            let d = DVec2::from_array(*b) - a;
            p.distance(a + d * ((p - a).dot(d) / d.length_squared()).clamp(0., 1.))
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn all_stations_reach_the_page_with_their_inventory() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let table = include_str!("caltrain_inventory.csv");
    let mut origins = BTreeSet::new();
    for row in table.lines().skip(1) {
        let fields: Vec<_> = row.split(',').collect();
        let slug = fields[0];
        let prefix = format!("assets/landmarks/ct_{slug}");
        let read = |suffix: &str| -> Value {
            serde_json::from_slice(&fs::read(format!("{prefix}.{suffix}.json")).unwrap()).unwrap()
        };
        let count = fields[1].parse::<usize>().unwrap();
        let s = read("survey");
        let m = &s["measurements"];
        let platforms = m["platforms"].as_array().unwrap();
        assert_eq!(platforms.len(), count, "{slug}");
        assert_eq!(
            s["roofs"].as_array().unwrap().len(),
            fields[2].parse::<usize>().unwrap(),
            "{slug} depot"
        );
        let own = read("ownership");
        assert_eq!(own["osm_ways"], s["osm_ways"]);
        assert!(origins.insert(m["stop_area"].as_i64().unwrap()));
        for id in platforms
            .iter()
            .flat_map(|p| p["osm_ways"].as_array().unwrap())
            .chain(m["canopy_ways"].as_array().unwrap())
        {
            assert!(
                own["osm_ways"].as_array().unwrap().contains(id),
                "{slug}: {id}"
            );
        }
        if !m["depot_way"].is_null() {
            assert!(
                own["osm_ways"]
                    .as_array()
                    .unwrap()
                    .contains(&m["depot_way"])
            );
        }
        let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
        let gap = fields[3..]
            .chunks_exact(2)
            .map(|v| {
                let p = plan
                    .of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
                        v[0].parse().unwrap(),
                        v[1].parse().unwrap(),
                        0.,
                    )))
                    .truncate();
                s["shells"].as_array().unwrap()[..count]
                    .iter()
                    .map(|r| distance(p, r))
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(f64::INFINITY, f64::min);
        // GTFS identifies stops at entrances as well as on platforms. The north
        // entrance at South SF is separated from the island by the approach.
        let reach = if slug == "south_sf" {
            20.
        } else {
            platforms
                .iter()
                .map(|p| p["width_m"].as_f64().unwrap())
                .fold(0., f64::max)
        };
        assert!(
            gap <= reach,
            "{slug} nearest published stop is {gap:.1} m from platform (width/entrance {reach:.1})"
        );
        let e = index
            .landmarks
            .iter()
            .find(|e| e.levels[0].path == format!("{prefix}.0.lmk"))
            .unwrap();
        assert_eq!(e.name, s["name"]);
        assert_eq!(e.levels.len(), 4);
        for (i, level) in e.levels.iter().enumerate() {
            let bytes = fs::read(&level.path).unwrap();
            assert_eq!(bytes.len() as u64, level.bytes, "{slug}");
            let mesh = PlacedLevel::decode(&bytes).unwrap().model.mesh();
            assert!(!mesh.indices.is_empty(), "{slug}");
            assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
            if i == 0 {
                // The encoded mesh must place each platform in its surveyed
                // horizontal and vertical frame. The first contour vertex is
                // retained by the simplifier. Allow the codec its centimetres.
                for shell in &s["shells"].as_array().unwrap()[..count] {
                    let corner: DVec3 =
                        serde_json::from_value(shell["upper"][0][0].clone()).unwrap();
                    let expected = plan.position(corner) - mesh.origin;
                    let gap = mesh
                        .vertices
                        .iter()
                        .filter(|v| v.material == landmark::mesh::material::FORMED_CONCRETE)
                        .map(|v| expected.distance(v.position.as_dvec3()))
                        .fold(f64::INFINITY, f64::min);
                    assert!(
                        gap < 0.1,
                        "{slug} platform mesh misses surveyed corner by {gap} m"
                    );
                }
            }
        }
        if slug == "sj_diridon" {
            let mesh = PlacedLevel::decode(&fs::read(&e.levels[0].path).unwrap())
                .unwrap()
                .model
                .mesh();
            for finish in [landmark::mesh::material::CLAY_TILE, landmark::mesh::material::HALL_WINDOWS,
                landmark::mesh::material::WING_WINDOWS, landmark::mesh::material::TAPESTRY_BRICK] {
                assert!(mesh.vertices.iter().any(|v| v.material == finish), "missing Diridon finish {finish}");
            }
            let sheet = &s["roofs"][0];
            let cell = sheet["cell"].as_f64().unwrap();
            let outline: Vec<[f64; 2]> = serde_json::from_value(sheet["outline"].clone()).unwrap();
            let mut verified = 0;
            let mut interior = 0;
            for sample in sheet["surface"].as_array().unwrap() {
                let p = DVec2::new(
                    sample[0].as_f64().unwrap() + 0.5,
                    sample[1].as_f64().unwrap() + 0.5,
                ) * cell;
                if !inside(&outline, p) {
                    continue;
                }
                interior += 1;
                let mut error = f64::INFINITY;
                for t in mesh.indices.chunks_exact(3) {
                    if mesh.vertices[t[0] as usize].material != landmark::mesh::material::CLAY_TILE
                    {
                        continue;
                    }
                    let [a, b, c] = [t[0], t[1], t[2]].map(|i| {
                        plan.of(mesh.origin + mesh.vertices[i as usize].position.as_dvec3())
                    });
                    let u = b - a;
                    let v = c - a;
                    let d = p - a.truncate();
                    let det = u.truncate().perp_dot(v.truncate());
                    if det.abs() < 1e-8 {
                        continue;
                    }
                    let s = d.perp_dot(v.truncate()) / det;
                    let t = u.truncate().perp_dot(d) / det;
                    if s.min(t).min(1. - s - t) < -0.00001 {
                        continue;
                    }
                    error = error
                        .min((a.z + s * u.z + t * v.z - sample[2].as_f64().unwrap() * 0.01).abs());
                }
                // A cell near a simplified eave may lie outside the mesh.
                if error.is_finite() {
                    assert!(
                        error <= e.levels[0].tolerance + 0.01,
                        "Diridon roof cell {p}: {error} m"
                    );
                    verified += 1;
                }
            }
            assert!(
                verified * 100 > interior * 95,
                "{verified} roof cells covered of {interior}"
            );
        }
        if matches!(slug, "sj_diridon" | "millbrae") {
            let tracks: BTreeSet<u32> = platforms
                .iter()
                .flat_map(|p| p["tracks"].as_str().unwrap().split(';'))
                .map(|v| v.parse().unwrap())
                .collect();
            assert_eq!(
                tracks,
                if slug == "millbrae" {
                    (4..=5).collect()
                } else {
                    (1..=9).collect()
                }
            );
        }
    }
    assert_eq!(origins.len(), 30);
}
