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
use std::fs;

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
    // Check the pavement the page draws all along the strip: its finest
    // level's triangles of asphalt, in the plan, hold each point. Stay
    // one metre inside the declared edge to allow for the trace.
    let paving = landmark_paving::Paving::decode(&fs::read(&entry.levels[0].pavement.as_ref().expect("paved as a mesh").path).unwrap()).unwrap();
    let triangles: Vec<[DVec2; 3]> = paving
        .chunks
        .iter()
        .flat_map(|c| {
            let corner = |i: u32| {
                let v = &c.vertices[i as usize];
                (v, pavement.plan_of(c.origin + glam::Vec3::from_array(v.position).as_dvec3()))
            };
            c.indices[..c.paint as usize].chunks_exact(3).filter_map(move |t| {
                let k = [t[0], t[1], t[2]].map(corner);
                (k.iter().all(|(v, _)| v.push == [0.0; 3] && v.kind == kind::ASPHALT)).then(|| k.map(|(_, p)| p))
            })
        })
        .collect();
    let paved_at = |p: DVec2| {
        triangles.iter().any(|t| (0..3).all(|k| (t[(k + 1) % 3] - t[k]).perp_dot(p - t[k]) >= -1e-9))
    };
    for station in (1..line.length as usize).step_by(9) {
        for off in [-10.4, 0., 10.4] {
            assert!(paved_at(line.at(station as f64, off)), "runway station {station} offset {off}");
        }
    }
    for paint in [kind::WHITE, kind::YELLOW] {
        assert!(pavement.marks.iter().any(|m| m.kind == paint));
    }
    // Paint is drawn on pavement only: the middle of every triangle of
    // paint the page draws at the finest level is paved, but for a
    // fringe's, which has no area until it is pushed out. The map's
    // taxiway lines run onto grass the lidar has here and there.
    // The finest level's outline: the trace fitted within what the
    // survey knows of it (`landmark_paving::fitted`).
    let finest = landmark_paving::drawn(&pavement, paving.tolerance, true);
    let mut painted = 0;
    for c in &paving.chunks {
        for t in c.indices[c.paint as usize..].chunks_exact(3) {
            let k = [t[0], t[1], t[2]].map(|i| pavement.plan_of(c.origin + glam::Vec3::from_array(c.vertices[i as usize].position).as_dvec3()));
            if (k[1] - k[0]).perp_dot(k[2] - k[0]).abs() / 2.0 > 1e-4 {
                let middle = (k[0] + k[1] + k[2]) / 3.0;
                assert!(finest.paved(middle), "paint drawn off the pavement at {middle}");
                painted += 1;
            }
        }
    }
    assert!(painted > 1000, "{painted} triangles of paint");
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
