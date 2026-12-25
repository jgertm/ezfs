use super::*;

const KPAO: [f64; 2] = [37.461111, -122.115];

fn view(lat: f64, lon: f64, heading_deg: f64) -> View {
    View { lat, lon, heading: heading_deg.to_radians(), at: None, width_nm: 20.0, size: [600.0, 500.0], text: 11.0, placing: Style::MENU.placing }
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
            runways: vec![Runway { ends: [[37.458, -122.1123], [37.4645, -122.1178]], width: 21.0, names: ["31".into(), "13".into()] }],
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
        let d = draw(&v, &some_data(), &|_, _| Some(Ground { height: 10.0, water: 0.0, built: 0.0 }), &Style::MENU);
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
    let (a, b) = (draw(&v, &some_data(), &ground, &Style::MENU), draw(&v, &some_data(), &ground, &Style::MENU));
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
        let runway = Runway { ends: [wrapped(end(0.0)), wrapped(end(900.0 / NM))], width: 30.0, ..Runway::default() };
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

const ANYWHERE: [[f64; 2]; 7] = [KPAO, [0.0, 180.0], [-16.5, -179.95], [89.99, 40.0], [-89.95, 123.0], [64.0, -21.9], [-33.9, 151.2]];

/// How far apart two places are, m.
fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    Plane::new(a[0], a[1]).project(b[0], b[1]).length()
}

/// A click is a place, and the place is under the click, at every zoom,
/// wherever the map has been dragged to.
#[test]
fn a_click_is_a_place_at_every_zoom() {
    for [lat, lon] in ANYWHERE {
        for width_nm in [1.0, 5.0, 20.0, 80.0] {
            let home = View { width_nm, ..view(lat, lon, 123.0) };
            let moved = home.dragged([300.0, 300.0], [90.0, 420.0]).dragged([10.0, 20.0], [500.0, 400.0]);
            for v in [home, moved] {
                let t = Transform::new(&v);
                for at in [[0.0, 0.0], [600.0, 500.0], [17.0, 400.0]] {
                    let [plat, plon] = t.place(at);
                    assert!(plat.abs() <= 90.0 && plon.abs() <= 180.0);
                    assert!(close(t.pixel(plat, plon), at, 0.02), "{at:?} at {lat},{lon}, {width_nm} NM, came back {:?}", t.pixel(plat, plon));
                }
            }
        }
    }
}

/// The place under the pointer stays there as the map is zoomed and
/// dragged, and the map does not turn: the aircraft's nose stays up.
#[test]
fn the_place_under_the_pointer_stays() {
    for [lat, lon] in ANYWHERE {
        let v = view(lat, lon, 123.0);
        let at = [450.0, 80.0];
        let place = Transform::new(&v).place(at);
        for factor in [0.25, 0.8, 1.3, 6.0] {
            let near = v.zoomed(at, factor);
            assert!((near.width_nm - 20.0 / factor).abs() < 1e-9);
            let is = Transform::new(&near).pixel(place[0], place[1]);
            assert!(close(is, at, 0.05), "{lat},{lon} times {factor}: {is:?}");
            // Back again: where it was, to a metre.
            let back = near.zoomed(at, 1.0 / factor);
            assert!(apart(back.middle(), v.middle()) < 1.0, "{} m off", apart(back.middle(), v.middle()));
        }
        let to = [100.0, 480.0];
        let dragged = v.dragged(at, to);
        let t = Transform::new(&dragged);
        assert!(close(t.pixel(place[0], place[1]), to, 0.05));
        let nose = ahead(lat, lon, 123.0, 2.0);
        let (tail, nose) = (t.pixel(lat, lon), t.pixel(nose[0], nose[1]));
        assert!((nose[0] - tail[0]).abs() < 0.5 && nose[1] < tail[1], "at {lat},{lon} the nose is at {nose:?} from {tail:?}");
    }
}

#[test]
fn the_zoom_has_ends() {
    let v = view(KPAO[0], KPAO[1], 0.0);
    assert_eq!(v.zoomed([10.0, 10.0], 1e6).width_nm, moved::LEAST_NM);
    assert_eq!(v.zoomed([10.0, 10.0], 1e-6).width_nm, moved::MOST_NM);
    let near = v.zoomed([10.0, 10.0], 1e6);
    assert_eq!(near.zoomed([400.0, 10.0], 2.0), near, "at its end it does not move");
}

/// Close to it, an airport's runway is drawn to scale, with its numbers
/// at its own ends.
#[test]
fn close_to_an_airport_its_runways_have_numbers() {
    let ground = |_: f64, _: f64| Some(Ground { height: 0.0, water: 0.0, built: 0.0 });
    let far = draw(&view(KPAO[0] - 0.01, KPAO[1], 0.0), &some_data(), &ground, &Style::MENU);
    assert!(!far.labels.iter().any(|l| l.text == "31"));
    let v = View { width_nm: 2.0, ..view(KPAO[0] - 0.004, KPAO[1], 0.0) };
    let near = draw(&v, &some_data(), &ground, &Style::MENU);
    let t = Transform::new(&v);
    for (name, [lat, lon]) in [("31", [37.458, -122.1123]), ("13", [37.4645, -122.1178])] {
        let label = near.labels.iter().find(|l| l.text == name).unwrap_or_else(|| panic!("no {name}: {:?}", near.labels));
        let end = t.pixel(lat, lon);
        assert!(close([label.at[0] + 9.6, label.at[1] + 5.5], end, 25.0), "{name} at {:?}, its end at {end:?}", label.at);
    }
}

/// The PC-21's display at a range, over Palo Alto.
fn cockpit(heading: f64, range: f64) -> View {
    View { width_nm: Style::PC21.width_nm(range), size: [206.0, 275.0], text: 9.0, placing: Style::PC21.placing, ..view(KPAO[0], KPAO[1], heading) }
}

/// The aircraft is in the middle, the rose's radius is the range and the
/// ring's is half of it, and north turns against the heading.
#[test]
fn the_rose_is_about_the_aircraft_and_of_the_range() {
    for range in [5.0, 20.0, 80.0] {
        for heading in [0.0, 90.0, 215.0] {
            let v = cockpit(heading, range);
            let t = Transform::new(&v);
            let d = draw(&v, &Data::default(), &|_, _| None, &Style::PC21.over(false));
            assert_eq!(t.centre, [103.0, 137.5]);
            let [lat, lon] = ahead(KPAO[0], KPAO[1], heading, range);
            assert!(close(t.pixel(lat, lon), [103.0, 137.5 - 82.4], 0.3), "{range} at {heading}");
            let (_, figure, at) = d.marks.iter().find(|m| m.0 == "ring").unwrap();
            assert!(figure.parse::<f64>().unwrap() == range / 2.0 && close(*at, [103.0 + 41.2, 137.5], 0.1), "{figure} {at:?}");
            let n = d.labels.iter().find(|l| l.text == "N").unwrap();
            let a = -heading.to_radians() as f32;
            let r = 82.4 - 10.0 * 9.0 / 8.0;
            assert!(close([n.at[0] + 0.34 * 9.0, n.at[1] + 4.5], [103.0 + r * a.sin(), 137.5 - r * a.cos()], 0.5), "{n:?} at {heading}");
        }
    }
}

/// As the map turns, the same airports and towns are on it; and a name
/// comes and goes little by little.
#[test]
fn names_are_steady_in_a_turn() {
    let data = some_data();
    let style = Style::PC21.over(false);
    let mut last: Option<std::collections::BTreeMap<String, f32>> = None;
    let mut kinds = std::collections::BTreeSet::new();
    for step in 0..=1440 {
        let v = cockpit(step as f64 * 0.25, 10.0);
        let d = draw(&v, &data, &|_, _| None, &style);
        let middle = |at: [f32; 2]| (at[0] - 103.0).hypot(at[1] - 137.5) < 70.0;
        kinds.insert(d.marks.iter().filter(|m| m.0 != "ring" && middle(m.2)).map(|m| m.1.clone()).collect::<Vec<_>>());
        let seen: std::collections::BTreeMap<String, f32> = d.labels.iter().filter(|l| l.text.len() > 3).map(|l| (l.text.clone(), l.color[3])).collect();
        if let Some(last) = &last {
            for name in seen.keys().chain(last.keys()) {
                let (a, b) = (last.get(name).unwrap_or(&0.0), seen.get(name).unwrap_or(&0.0));
                assert!((a - b).abs() < 0.15, "{name} from {a} to {b} at step {step}");
            }
        }
        last = Some(seen);
    }
    assert_eq!(kinds.len(), 1, "{kinds:?}");
    // The same map from what `named` keeps.
    let v = cockpit(77.0, 10.0);
    let kept = draw(&v, &named(&v, &data, &style, 100_000.0), &|_, _| None, &style);
    assert_eq!((kept.marks, kept.labels), { let d = draw(&v, &data, &|_, _| None, &style); (d.marks, d.labels) });
}

/// A leg across an ocean follows the great circle, over the date line; the
/// active one ends at its point.
#[test]
fn a_route_is_on_its_great_circles() {
    // From 60 N 160 E to 60 N 160 W, the great circle's middle is at the date
    // line, at the latitude atan(tan 60 / cos 20) on a sphere: 61.52.
    let v = View { lat: 61.52, lon: 180.0, ..cockpit(0.0, 20.0) };
    let route = Route { points: vec![[60.0, 160.0], [60.0, -160.0], [50.0, -150.0]], active: Some(1) };
    let d = draw(&v, &Data { route: Some(route), ..Data::default() }, &|_, _| None, &Style::PC21.over(false));
    let active: Vec<&Line> = d.lines.iter().filter(|l| l.color == Style::PC21.palette.active).collect();
    let height = active.iter().flat_map(|l| [l.a, l.b]).filter(|p| (p[0] - 103.0).abs() < 60.0).map(|p| (p[1] - 137.5).abs()).fold(0.0, f32::max);
    // The ellipsoid's is within 0.2 degrees: 12 NM, 50 pixels.
    assert!(!active.is_empty() && height < 50.0, "{height} {active:?}");
}
