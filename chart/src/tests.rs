use super::*;

const KPAO: [f64; 2] = [37.461111, -122.115];

fn view(lat: f64, lon: f64, heading_deg: f64) -> View {
    View { lat, lon, heading: heading_deg.to_radians(), width_nm: 20.0, size: [600.0, 500.0], text: 11.0 }
}

/// The place `nm` along a true bearing from a place, on the plane.
fn ahead(lat: f64, lon: f64, bearing_deg: f64, nm: f64) -> [f64; 2] {
    let b = bearing_deg.to_radians();
    Plane::new(lat, lon).unproject(nm * NM * b.sin(), nm * NM * b.cos())
}

fn close(a: [f32; 2], b: [f32; 2], within: f32) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= within
}

#[test]
fn the_heading_is_up_at_each_cardinal_heading() {
    for (heading, [lat, lon]) in [(0.0, KPAO), (90.0, KPAO), (180.0, KPAO), (270.0, KPAO), (45.0, [0.0, 179.99]), (300.0, [89.95, 10.0]), (10.0, [-89.95, -170.0])] {
        let t = Transform::new(&view(lat, lon, heading));
        let c = [t.centre[0] as f32, t.centre[1] as f32];
        // 5 NM ahead is straight up; 5 NM to the right is right.
        let [alat, alon] = ahead(lat, lon, heading, 5.0);
        let px = (5.0 * NM * t.scale) as f32;
        assert!(close(t.pixel(alat, alon), [c[0], c[1] - px], 0.5), "ahead at {heading} from {lat},{lon}: {:?}", t.pixel(alat, alon));
        let [rlat, rlon] = ahead(lat, lon, heading + 90.0, 5.0);
        assert!(close(t.pixel(rlat, rlon), [c[0] + px, c[1]], 0.5), "right at {heading} from {lat},{lon}");
    }
}

#[test]
fn a_place_goes_to_its_pixel_and_back_anywhere() {
    for [lat, lon] in [KPAO, [0.0, 180.0], [0.0, -179.9], [89.99, 0.0], [-89.99, 123.0], [64.0, -21.9], [-33.9, 151.2]] {
        let t = Transform::new(&view(lat, lon, 123.0));
        for at in [[0.0, 0.0], [600.0, 500.0], [17.0, 400.0]] {
            let [plat, plon] = t.place(at);
            let back = t.pixel(plat, plon);
            assert!(close(back, at, 0.01), "{at:?} at {lat},{lon} came back {back:?}");
        }
    }
}

#[test]
fn the_plane_keeps_distances_across_the_antimeridian() {
    // 0.1 degree of longitude either side of 180 at the equator: 22.26 km apart.
    let p = Plane::new(0.0, 179.95);
    let (a, b) = (p.project(0.0, 179.9), p.project(0.0, -179.9));
    assert!(((b - a).length() - 22_263.9).abs() < 5.0, "{}", (b - a).length());
}

#[test]
fn an_airport_at_a_known_bearing_and_distance_lands_on_its_pixel() {
    // San Carlos (KSQL) from Palo Alto: its runway's centre, as the
    // airports' index gives its ends.
    let sql = [(37.5134617 + 37.5084867) / 2.0, (-122.2546061 + -122.2443547) / 2.0];
    // Inverse geodesic by Vincenty's formulae (geographiclib.sourceforge.io,
    // GeodSolve -i 37.461111 -122.115 37.5109742 -122.2494804):
    // azimuth 294.5 degrees, 13.06 km.
    let (bearing, metres) = (294.5f64.to_radians(), 13_060.0);
    for heading in [0.0, 294.5, 90.0] {
        let t = Transform::new(&view(KPAO[0], KPAO[1], heading));
        let want = t.of_metres(metres * bearing.sin(), metres * bearing.cos());
        assert!(close(t.pixel(sql[0], sql[1]), want, 0.02 * (metres * t.scale) as f32), "heading {heading}");
    }
}

fn some_data() -> Data {
    let town = |name: &str, lat, lon, population| Town { name: name.into(), lat, lon, population };
    let mut towns = vec![town("Palo Alto", 37.4419, -122.1430, 68_572), town("Mountain View", 37.3861, -122.0839, 82_376), town("Menlo Park", 37.4530, -122.1817, 33_780)];
    // Many towns in a heap: their labels must not overlap.
    for i in 0..40 {
        towns.push(town(&format!("Town {i}"), 37.40 + 0.003 * i as f64, -122.10 + 0.002 * (i % 7) as f64, 20_000 + i));
    }
    Data {
        airports: vec![Airport {
            ident: "KPAO".into(),
            name: "Palo Alto".into(),
            lat: KPAO[0],
            lon: KPAO[1],
            towered: Some(true),
            hard: Some(true),
            runways: vec![Runway { ends: [[37.458, -122.1123], [37.4645, -122.1178]], width: 21.0 }],
            site: Site::Land,
            private: false,
            fuel: true,
            beacon: true,
        }],
        towns,
        ..Data::default()
    }
}

#[test]
fn labels_do_not_overlap_each_other_or_the_aircraft() {
    for heading in [0.0, 37.0, 180.0, 271.0] {
        let v = view(KPAO[0], KPAO[1], heading);
        let d = draw(&v, &some_data(), &|_, _| Some(Ground { height: 10.0, water: 0.0, built: 0.0 }), &Palette::CHART);
        let t = Transform::new(&v);
        let u = v.text / 8.0;
        let plane = Rect { x: t.centre[0] as f32 - 8.0 * u, y: t.centre[1] as f32 - 8.0 * u, w: 16.0 * u, h: 16.0 * u };
        for (i, a) in d.rects.iter().enumerate() {
            assert!(a.x >= 0.0 && a.y >= 0.0 && a.x + a.w <= v.size[0] && a.y + a.h <= v.size[1], "label {i} off the map");
            for b in &d.rects[i + 1..] {
                assert!(!a.overlaps(b), "{a:?} and {b:?} at heading {heading}");
            }
        }
        for (label, r) in d.labels.iter().zip(&d.rects) {
            if label.text != "N" && !label.text.ends_with("NM") {
                assert!(!r.overlaps(&plane), "{} over the aircraft", label.text);
            }
        }
        assert!(d.labels.iter().any(|l| l.text == "KPAO"), "the airport is labelled");
    }
}

#[test]
fn the_same_view_gives_the_same_map() {
    let v = view(KPAO[0], KPAO[1], 123.0);
    let ground = |lat: f64, lon: f64| Some(Ground { height: ((lat * 977.0).sin() * (lon * 911.0).cos() * 300.0) as f32, water: 0.0, built: 0.0 });
    let (a, b) = (draw(&v, &some_data(), &ground, &Palette::CHART), draw(&v, &some_data(), &ground, &Palette::CHART));
    assert_eq!(a.labels, b.labels);
    assert_eq!(a.lines, b.lines);
}

#[test]
fn lines_are_clipped_to_the_map() {
    let r = Rect { x: 0.0, y: 0.0, w: 100.0, h: 50.0 };
    let mut out = Vec::new();
    polyline(&mut out, &[[-50.0, 25.0], [150.0, 25.0], [150.0, 200.0]], 1.0, [1.0; 4], Some([4.0, 4.0]), &r);
    assert!(!out.is_empty());
    for l in out {
        for p in [l.a, l.b] {
            assert!(p[0] >= -1e-3 && p[0] <= 100.001 && p[1] >= -1e-3 && p[1] <= 50.001, "{p:?}");
        }
    }
}

#[test]
fn the_ring_is_a_round_number_near_a_quarter_of_the_width() {
    assert_eq!(ring_nm(20.0), 5.0);
    assert_eq!(ring_nm(40.0), 10.0);
    assert_eq!(ring_nm(8.0), 2.0);
}

/// A runway of 900 m by 30 m to the north-east, and across the date line.
#[test]
fn a_runway_holds_what_is_on_it() {
    for (lat, lon) in [(37.46, -122.115), (-17.0, 179.999), (71.0, 25.0)] {
        let end = |nm: f64| ahead(lat, lon, 45.0, nm);
        let wrapped = |[y, x]: [f64; 2]| [y, if x > 180.0 { x - 360.0 } else { x }];
        let runway = Runway { ends: [wrapped(end(0.0)), wrapped(end(900.0 / NM))], width: 30.0 };
        let beside = |along: f64, off: f64| {
            let [y, x] = end(along / NM);
            wrapped(ahead(y, x, 135.0, off / NM))
        };
        for (along, off, on) in [(450.0, 0.0, true), (100.0, 14.0, true), (800.0, -14.0, true), (450.0, 17.0, false), (-10.0, 0.0, false), (910.0, 0.0, false)] {
            let [y, x] = beside(along, off);
            assert_eq!(runway.holds(y, x), on, "{along} m along, {off} m beside, at {lat}, {lon}");
        }
    }
}
