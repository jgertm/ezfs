//! The delivered cape keeps the mapped channel and its existing terrain relief.
use landmark_format::{index::Index, mesh::Model};
use std::fs;
use terrain::{Surface, TileId};

#[test]
fn exposed_granite_follows_the_delivered_terrain_and_keeps_bird_rock_offshore() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "Tomales Point and Bird Rock")
        .unwrap();
    let level = &entry.levels[0];
    let bytes = fs::read(&level.path).unwrap();
    assert_eq!(landmark_format::index::digest(&bytes), level.digest);
    let model = Model::decode(&bytes).unwrap();
    let mesh = model.mesh();
    assert!(
        mesh.indices.len() > 300,
        "the headland must have visible cliff faces"
    );
    let mut bird_vertices = 0;
    let mut cape_vertices = 0;
    let mut tiles = std::collections::HashMap::new();
    for v in &mesh.vertices {
        let ecef = mesh.origin + v.position.as_dvec3();
        assert!((ecef - glam::DVec3::from(entry.centre)).length() <= entry.radius + 0.01);
        let at = geodesy::from_ecef(ecef);
        let (lat, lon) = (at.lat.to_degrees(), at.lon.to_degrees());
        assert!((38.2248..38.2422).contains(&lat));
        assert!((-122.9982..-122.9798).contains(&lon));
        let id = TileId::containing(13, lat, lon);
        let tile = tiles.entry(id).or_insert_with(|| {
            terrain::decode(&fs::read(built::index().locate(id).unwrap()).unwrap()).unwrap()
        });
        assert!(
            tile.water(lat, lon) < 0.12,
            "granite must stay on dry terrain: {lat},{lon}"
        );
        assert!(
            (at.height - tile.height(lat, lon) - 0.25).abs() < 0.08,
            "surface must follow 3DEP: {lat},{lon}"
        );
        if lon < -122.993 {
            bird_vertices += 1;
        }
        if lon > -122.991 {
            cape_vertices += 1;
        }
    }
    assert!(
        bird_vertices > 20,
        "Bird Rock needs its own offshore silhouette"
    );
    assert!(
        cape_vertices > 100,
        "the headland needs its exposed coastal cliffs"
    );
    // The water gap is geographically meaningful; never connect the island to land.
    let id = TileId::containing(13, 38.2301, -122.9917);
    let tile = terrain::decode(&fs::read(built::index().locate(id).unwrap()).unwrap()).unwrap();
    assert!(tile.water(38.2301, -122.9917) > 0.95);
    assert!(entry.attribution.iter().any(|s| s.contains("usgs.gov")));
    assert!(
        entry
            .attribution
            .iter()
            .any(|s| s.contains("nrm.dfg.ca.gov"))
    );
}
