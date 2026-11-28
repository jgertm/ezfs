//! The files the page fetches, checked against HAER, the FAA obstacle
//! file and Caltrans' as-built elevation and plan of the eastern span.
use geodesy::Geodetic;
use glam::DVec3;
use landmark::{index::Index, mesh::Model, plan::Plan};
use std::fs;
use terrain::Geoid;

fn earth(lat: f64, lon: f64) -> DVec3 {
    geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.))
}
fn altitude(p: DVec3, sea: &Geoid) -> f64 {
    let g = geodesy::from_ecef(p);
    g.height - sea.height(g.lat.to_degrees(), g.lon.to_degrees())
}
fn scene() -> (Index, Geoid, Vec<lights::Light>) {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let sea = Geoid::decode(&fs::read("assets/geoid/egm2008.geoid").unwrap()).unwrap();
    let lights = index
        .lights
        .iter()
        .flat_map(|file| {
            lights::Set::from_json(&fs::read_to_string(&file.path).unwrap())
                .unwrap()
                .lights
        })
        .collect();
    (index, sea, lights)
}
fn highest_beacon(lights: &[lights::Light], id: &str) -> DVec3 {
    lights
        .iter()
        .filter(|l| l.what.contains(id))
        .map(|l| {
            assert!(!l.ground && l.mount == 0.);
            DVec3::from_array(l.at)
        })
        .max_by(|a, b| {
            geodesy::from_ecef(*a)
                .height
                .total_cmp(&geodesy::from_ecef(*b).height)
        })
        .unwrap()
}

#[test]
fn west_towers_anchor_and_cables_match_haer_and_faa() {
    let (index, sea, faa) = scene();
    let bridge = index
        .landmarks
        .iter()
        .find(|e| e.name.contains("western crossing"))
        .unwrap();
    let lamps =
        lights::Set::from_json(&fs::read_to_string(&bridge.lights.as_ref().unwrap().path).unwrap())
            .unwrap();
    assert!(
        lamps.lights.len() > 100
            && lamps
                .lights
                .iter()
                .all(|l| !l.ground && l.what == "roadway")
    );
    assert!(!faa.iter().any(|l| l.what.contains("06-001194")));
    let axis = Plan::at(Geodetic::from_degrees(37.790753, -122.385823, 0.));
    let along = axis
        .of(earth(37.805622, -122.369900))
        .truncate()
        .normalize();
    let station = |p| axis.of(p).truncate().dot(along);
    for level in &bridge.levels {
        let model = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
        let mesh = model.mesh();
        for (id, lat, lon, feet, lit) in [
            ("06-000110", 37.790833, -122.385556, 458., true),
            ("06-001197", 37.795556, -122.380278, 502., true),
            ("06-001196", 37.800833, -122.375000, 502., true),
            ("06-001194", 37.805556, -122.369722, 458., false),
        ] {
            let frame = Plan::at(Geodetic::from_degrees(lat, lon, 0.));
            // 3/C gives 100 ft horizontally and 20 ft vertically. Test
            // against the actual steel, including W3's nearer leg.
            let top = mesh
                .vertices
                .iter()
                .map(|v| mesh.origin + v.position.as_dvec3())
                .filter(|&p| frame.of(p).truncate().length() <= 30.48)
                .max_by(|a, b| frame.of(*a).z.total_cmp(&frame.of(*b).z))
                .unwrap();
            let msl = altitude(top, &sea);
            assert!((msl - feet * 0.3048).abs() < 6.096, "{id} HAER {msl}");
            if id != "06-000110" {
                let expected = if lit { 520. } else { 463. };
                assert!((msl - expected * 0.3048).abs() < 6.096, "{id} FAA {msl}");
            }
            if lit {
                assert!(
                    (altitude(highest_beacon(&faa, id), &sea) - msl).abs() < 0.25,
                    "{id}"
                );
            }
        }
        let mut intervals = Vec::new();
        for sweep in &model.sweeps {
            if (f64::from(sweep.rings[0].half[0]) - 28.75 * 0.0254 / 2.).abs() > 0.0001 {
                continue;
            }
            let s = |i: usize| station(model.origin + sweep.rings[i].anchor.as_dvec3());
            let (a, b) = (s(0), s(sweep.rings.len() - 1));
            intervals.push([a.min(b), a.max(b)]);
        }
        intervals.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut runs: Vec<[f64; 2]> = vec![];
        for range in intervals {
            if let Some(tail) = runs.last_mut().filter(|tail| range[0] < tail[1] + 0.1) {
                tail[1] = tail[1].max(range[1]);
            } else {
                runs.push(range);
            }
        }
        // Two independent continuous suspensions, divided only by the
        // 170 ft steel cable housing on the concrete island. OPAC Fig. 1.
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert!((runs[0][0] + 1160. * 0.3048).abs() < 0.5);
        assert!((runs[1][0] - runs[0][1] - 170. * 0.3048).abs() < 0.5);
        for [lo, hi] in runs {
            assert!((hi - lo - (2310. + 2. * 1160.) * 0.3048).abs() < 2.);
        }
        let anchor = Plan::at(Geodetic::from_degrees(37.79819, -122.37786, 0.));
        assert!(mesh.vertices.iter().any(|v| {
            let p = mesh.origin + v.position.as_dvec3();
            anchor.of(p).truncate().length() < 40. && altitude(p, &sea) > 60.
        }));
    }
}
#[test]
fn east_has_one_returning_cable_and_lights_on_the_new_alignment() {
    let (index, sea, faa) = scene();
    let bridge = index
        .landmarks
        .iter()
        .find(|e| e.name.contains("eastern suspension"))
        .unwrap();
    let lights =
        lights::Set::from_json(&fs::read_to_string(&bridge.lights.as_ref().unwrap().path).unwrap())
            .unwrap();
    assert_eq!(lights.lights.len(), 400);
    let top = highest_beacon(&faa, "06-030864");
    let cable_beacon = highest_beacon(&faa, "06-030865");
    let frame = Plan::at(geodesy::from_ecef(top));
    assert!(frame.of(earth(37.815267, -122.358517)).truncate().length() < 2.);
    assert!((altitude(top, &sea) - 160.).abs() < 0.1);
    assert!((altitude(cable_beacon, &sea) - 317. * 0.3048).abs() < 125. * 0.3048);
    assert_eq!(
        faa.iter().filter(|l| l.what.contains("06-030865")).count(),
        1
    );
    for old in ["06-000109", "06-001195", "06-001198"] {
        assert!(!faa.iter().any(|l| l.what.contains(old)));
    }
    for level in &bridge.levels {
        let m = Model::decode(&fs::read(&level.path).unwrap()).unwrap();
        let cable: Vec<_> = m
            .sweeps
            .iter()
            .filter(|s| (f64::from(s.rings[0].half[0]) - 0.39).abs() < 0.0001)
            .collect();
        assert_eq!(cable.len(), 1);
        let points: Vec<_> = cable[0]
            .rings
            .iter()
            .map(|r| m.origin + r.anchor.as_dvec3())
            .collect();
        let a = points[0];
        let b = *points.last().unwrap();
        let mid = frame.of((a + b) / 2.).truncate();
        assert!((a.distance(b) - 72.).abs() < 0.2);
        assert!((mid.length() - 385.).abs() < 0.2);
        let s = |p| frame.of(p).truncate().dot(mid.normalize());
        let west = points.iter().map(|&p| s(p)).fold(f64::INFINITY, f64::min);
        assert!((west + 190.).abs() < 0.2);
        assert_eq!(
            points
                .iter()
                .filter(|&&p| s(p).abs() < 0.1 && altitude(p, &sea) > 150.)
                .count(),
            2
        );
        let error = points
            .windows(2)
            .map(|w| {
                let v = w[1] - w[0];
                let t = ((cable_beacon - w[0]).dot(v) / v.length_squared()).clamp(0., 1.);
                (w[0] + t * v).distance(cable_beacon)
            })
            .fold(f64::INFINITY, f64::min);
        assert!(
            error < level.tolerance + 0.1,
            "beacon {error} m off cable at tolerance {}",
            level.tolerance
        );
    }
}
