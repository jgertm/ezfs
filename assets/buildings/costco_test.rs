//! Verify that the final generic-building database does not double a warehouse.
use building::{
    Source,
    record::decode_buildings,
    shape::{self, Plane},
};
use serde_json::Value;
use std::{collections::BTreeMap, fs};
use terrain::TileId;
fn inside(ring: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut result = false;
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            result = !result;
        }
    }
    result
}
#[test]
fn generic_buildings_leave_all_warehouse_footprints_to_the_landmarks() {
    let inventory: Value =
        serde_json::from_slice(&fs::read("assets/landmarks/costco/inventory.json").unwrap())
            .unwrap();
    let mut blocks: BTreeMap<String, Vec<(Source, [f64; 2])>> = BTreeMap::new();
    for w in inventory["warehouses"].as_array().unwrap() {
        let t = TileId::containing(
            10,
            w["latitude"].as_f64().unwrap(),
            w["longitude"].as_f64().unwrap(),
        );
        let key = format!("10_{}_{}", t.x, t.y);
        let buildings = blocks.entry(key.clone()).or_insert_with(|| {
            let buildings = decode_buildings(
                &fs::read(format!("assets/buildings/bay_area_work/{key}.buildings")).unwrap(),
            )
            .unwrap();
            laps::parallel::map(&buildings, |_, b| {
                let plane = Plane::new(b.rings[0][0]);
                let rings = b
                    .rings
                    .iter()
                    .map(|ring| ring.iter().map(|&p| plane.to_plane(p)).collect())
                    .collect::<Vec<_>>();
                let [lat, lon] = plane.from_plane(shape::centroid(&rings));
                (b.source, [lon, lat])
            })
        });
        let outline: Vec<[f64; 2]> =
            serde_json::from_value(w["footprint"]["outline"].clone()).unwrap();
        for &(source, centre) in buildings.iter() {
            if let Some(id) = w["footprint"]["osm_way"].as_i64() {
                assert_ne!(
                    source,
                    Source::Way(id),
                    "{}: owned OSM footprint survived",
                    w["id"]
                );
            }
            assert!(
                !inside(&outline, centre),
                "{}: generic {:?} remains under warehouse",
                w["id"],
                source
            );
        }
    }
}
