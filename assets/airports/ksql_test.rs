//! The public FAA diagram 09219AD (26 Nov 2026) gives 2,621 by 75 ft,
//! elevation 5 ft at both ends. The NASR survey gives their NAD83
//! coordinates. Compare those independent figures with the terrain
//! pavement and the two approach lighting systems the page receives.
use glam::{DVec2, DVec3};
use landmark::{
    aerodrome::Plan,
    airport::Airport,
    index::Index,
    mesh::Model,
    pavement::{Pavement, kind},
};
use road::{Surface, grid, tile::UNITS};
use std::{collections::BTreeMap, fs};
use terrain::TileId;

#[test]
fn san_carlos_runway_and_lights_reach_the_page() {
    let read = |p: &str| fs::read_to_string(p).unwrap();
    let airport = Airport::from_json(&read("assets/airports/ksql_airport.airport.json")).unwrap();
    let plan = Plan::from_json(&read("assets/airports/ksql.plan.json")).unwrap();
    let pavement = Pavement::from_json(&read("assets/airports/ksql.pavement.json")).unwrap();
    let index = Index::from_json(&read("assets/landmarks/landmarks.json")).unwrap();
    let entry = index.landmarks.iter().find(|e| e.name == "SAN CARLOS airport").unwrap();
    assert!(entry.levels.first().unwrap().triangles > entry.levels.last().unwrap().triangles);
    for l in &entry.levels {
        let bytes = fs::read(&l.path).unwrap();
        assert_eq!(bytes.len() as u64, l.bytes);
        assert_eq!(Model::decode(&bytes).unwrap().mesh().indices.len() as u64 / 3, l.triangles);
    }
    let runway = &airport.runways[0];
    let line = runway.line();
    assert!((line.length - 2621. * 0.3048).abs() < 1.);
    assert!((plan.runways[0].width.value - 75. * 0.3048).abs() < 0.01);
    for (end, (lat, lon)) in runway.ends.iter().zip([(37.51453516, -122.25255625), (37.50918713, -122.24650625)]) {
        let wgs = geodesy::from_ecef(DVec3::from_array(end.position));
        // NAD83 and WGS84 differ by under 2 m here.
        assert!((wgs.lat.to_degrees() - lat).abs() * 111000. < 2.);
        assert!((wgs.lon.to_degrees() - lon).abs() * 88500. < 2.);
    }
    // Check the delivered road tiles all along the strip. Stay one metre
    // inside the declared edge to allow the grid and tile quantization.
    let mut tables = BTreeMap::new();
    for station in (1..line.length as usize).step_by(9) {
        for off in [-10.4, 0., 10.4] {
            let p = line.at(station as f64, off);
            let (lat, lon) = pavement.geodetic(p);
            let id = TileId::containing(13, lat, lon);
            let (tile, table) = tables.entry(id).or_insert_with(|| {
                let tile = built::tile(id).unwrap();
                let table = grid::build(&tile);
                (tile, table)
            });
            let at = tile.place(lat, lon).map(|u| (u * grid::SIDE as f64 / UNITS as f64) as f32);
            assert_eq!(
                grid::surface_of(&table.words, grid::area_at(&table.words, at, 0.001)),
                Some(Surface::Asphalt),
                "runway station {station} offset {off}"
            );
        }
    }
    for paint in [kind::WHITE, kind::YELLOW] {
        assert!(pavement.marks.iter().any(|m| m.kind == paint));
    }
    assert_eq!(airport.aprons.len(), 8);
    for (n, apron) in airport.aprons.iter().enumerate() {
        // Sample the interior. A traced boundary can pass on either side
        // of a source vertex after rasterization and simplification.
        let bounds = apron.iter().map(|p| DVec2::from_array(*p)).fold(
            (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
            |(lo, hi), p| (lo.min(p), hi.max(p)),
        );
        let mut inside = 0;
        let mut paved = 0;
        for i in 0..20 {
            for j in 0..20 {
                let fraction = (DVec2::new(i as f64, j as f64) + DVec2::splat(0.5)) / 20.;
                let p = bounds.0 + fraction * (bounds.1 - bounds.0);
                if landmark::airport::inside(apron, p) {
                    inside += 1;
                    paved += usize::from(pavement.paved(p).is_some());
                }
            }
        }
        assert!(inside > 0 && paved * 2 > inside, "apron {n}: {paved} of {inside} interior samples paved");
    }
    assert!(
        plan.buildings
            .iter()
            .any(|b| b.way == 1072910401 && b.kind == "tower" && b.top.value - b.ground.value > 10.)
    );
    assert!(plan.buildings.iter().filter(|b| b.kind == "hangar").count() >= 20);
    let lights = lights::Set::from_json(&read("assets/airports/ksql.lights.json")).unwrap();
    assert_eq!(lights.lights.len(), plan.lights.len());
    assert!(lights.lights.iter().any(|l| l.fixture == lights::Fixture::Beacon));
    assert!(plan.lights.iter().filter(|l| l.kind == "taxiway_edge").count() > 50);
    for (n, end) in runway.ends.iter().enumerate() {
        let along = if n == 0 { line } else { line.reversed() };
        let lamps: Vec<_> = plan
            .lights
            .iter()
            .filter(|l| l.runway.as_deref() == Some(&end.id) && l.kind == "glide_slope_indicator")
            .collect();
        assert_eq!(lamps.len(), 2);
        let a = along.of(DVec2::from_array(lamps[0].xy));
        let b = along.of(DVec2::from_array(lamps[1].xy));
        assert!((b.0 - a.0 - 700. * 0.3048).abs() < 0.01 && a.1 < 0. && (a.1 - b.1).abs() < 0.01);
        assert_eq!(
            plan.lights
                .iter()
                .filter(|l| l.kind == "runway_end_identifier" && l.runway.as_deref() == Some(&end.id))
                .count(),
            2
        );
    }
}
