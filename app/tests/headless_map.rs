//! The pause menu's map: what it shows at Palo Alto and where the
//! build has no map data, and that it fits beside the menu. Each case
//! writes a picture of the menu and the map to the test's outputs,
//! made by `raster` from the frame's triangles: no GPU draws it, so the
//! picture behind the menu is black.

use headless::{Sim, frames, menu, until};
use serde_json::Value;

/// The Steam Deck's screen.
const DECK: (u32, u32) = (1280, 800);

fn paused(query: &str, size: (u32, u32)) -> Sim {
    let mut sim = headless::loaded(query, size);
    if menu(&sim) != "Paused" {
        headless::key(&mut sim, "Escape");
    }
    until(&mut sim, 300, "the pause menu", |sim| menu(sim) == "Paused");
    sim
}

/// The map once its tiles have come, if the place has any.
fn map(sim: &mut Sim, tiles: bool) -> Value {
    if tiles {
        // Every tile asked for, not the first: a map with some of its
        // tiles is a different picture.
        until(sim, 600, "the map's tiles", |sim| {
            let map = sim.map();
            let count = |key: &str| map[key].as_u64().unwrap_or(0);
            count("tiles") > 0 && count("tiles") + map["failed"].as_array().map_or(0, |f| f.len() as u64) >= count("asked")
        });
    }
    frames(sim, 2);
    sim.map()
}

fn names(map: &Value, kind: &str) -> Vec<String> {
    map["marks"].as_array().unwrap().iter().filter(|m| m["kind"] == kind).map(|m| m["name"].as_str().unwrap().to_string()).collect()
}

#[test]
fn palo_alto() {
    let mut sim = paused("?paused&date=2026-04-20&time=19:00", DECK);
    let map = map(&mut sim, true);
    let pixels = picture(&sim, "kpao-deck");
    assert_eq!(map["failed"], serde_json::json!([]), "{map}");
    let airports = names(&map, "airport");
    // ICAO location indicators, as the rest of the game has them.
    for want in ["KPAO", "KSQL"] {
        assert!(airports.contains(&want.to_string()), "{airports:?}");
    }
    let labels: Vec<&str> = map["labels"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
    assert!(labels.contains(&"KPAO"), "{labels:?}");
    // Only named checkpoints: no waypoint's ident.
    assert!(!labels.iter().any(|l| l.starts_with("VP")), "{labels:?}");
    apart(&map, "kpao");
    conformal(&map, "kpao");
    // The map is right of the menu's panel, and on the screen.
    let [x, y, w, h] = rect(&map);
    assert!(x > 0.0 && y >= 0.0 && x + w <= DECK.0 as f32 && y + h <= DECK.1 as f32, "{map}");
    close_ups(&map, &pixels, &["KPAO", "KSQL"]);
}

#[test]
fn golden_gate() {
    let mut sim = paused("?paused&lat=37.8199&lon=-122.4783&agl=600&heading=80&date=2026-04-20&time=19:00", DECK);
    let map = map(&mut sim, true);
    picture(&sim, "golden-gate-deck");
    apart(&map, "golden gate");
    inside(&sim, "golden gate");
    // The road crosses the bridge: the road tiles leave a bridge's ways
    // to its model, and the chart tiles carry them.
    assert!(map["road"].as_f64().unwrap() < 100.0, "no road on the Golden Gate Bridge: {}", map["road"]);
    // The strait under the bridge is water.
    let water = map["water"][0].as_f64().unwrap_or(0.0);
    assert!(water > 0.5, "the Golden Gate is not water: {}", map["water"]);
    assert_eq!(map["resistivity"], sound::ground::WATER);
}

/// What the ground returns an aircraft's sound from: the runway in use and
/// another airport's are hard, and so are a city's streets; a meadow is not.
/// Water: `golden_gate`.
#[test]
fn the_ground_under_a_sound() {
    use sound::ground::{GRASS, PAVED};
    for (name, lat, lon, want) in [
        ("Palo Alto's runway", 37.461111, -122.115, PAVED),
        // The middle of San Carlos's 12-30.
        ("San Carlos's runway", 37.51186, -122.24952, PAVED),
        ("downtown San Francisco", 37.7897, -122.4000, PAVED),
        ("the hills over Portola Valley", 37.3560, -122.2190, GRASS),
    ] {
        let mut sim = paused(&format!("?paused&lat={lat}&lon={lon}&agl=600&heading=0&date=2026-04-20&time=19:00"), DECK);
        let map = map(&mut sim, true);
        assert_eq!(map["resistivity"], want, "{name}");
    }
}

/// A narrow water: the Carquinez Strait is water under the aircraft.
#[test]
fn narrow_waters_are_water() {
    for (name, lat, lon) in [("carquinez", 38.0636, -122.2236)] {
        let mut sim = paused(&format!("?paused&lat={lat}&lon={lon}&agl=600&heading=0&date=2026-04-20&time=19:00"), DECK);
        let map = map(&mut sim, true);
        picture(&sim, &format!("{name}-deck"));
        let water = map["water"][0].as_f64().unwrap_or(0.0);
        assert!(water > 0.5, "{name} is not water: {}", map["water"]);
    }
}

/// The middle of the San Mateo Bridge, where the FAA puts its
/// checkpoint MID-SPAN SAN MATEO BRIDGE (VPMID, NASR): a road there.
#[test]
fn a_bridge_is_drawn_across_the_water() {
    let mut sim = paused("?paused&lat=37.60471111&lon=-122.19679722&agl=600&heading=270&date=2026-04-20&time=19:00", DECK);
    let map = map(&mut sim, true);
    picture(&sim, "san-mateo-bridge-deck");
    assert!(map["road"].as_f64().unwrap() < 100.0, "no road on the San Mateo Bridge: {}", map["road"]);
}

/// Over San Jose, heading south east.
#[test]
fn san_jose() {
    let mut sim = paused("?paused&lat=37.3626&lon=-121.9290&agl=600&heading=135&date=2026-04-20&time=19:00", DECK);
    let map = map(&mut sim, true);
    picture(&sim, "ksjc-deck");
    assert!(names(&map, "airport").contains(&"KSJC".to_string()), "{map}");
    apart(&map, "san jose");
    inside(&sim, "san jose");
    conformal(&map, "san jose");
}

/// Over the bay between KSFO, KOAK and KHWD: their symbols close up.
#[test]
fn the_bay() {
    let mut sim = paused("?paused&lat=37.66&lon=-122.25&agl=600&heading=0&date=2026-04-20&time=19:00", DECK);
    let map = map(&mut sim, true);
    let pixels = picture(&sim, "bay-deck");
    let airports = names(&map, "airport");
    for want in ["KSFO", "KOAK", "KHWD"] {
        assert!(airports.contains(&want.to_string()), "{airports:?}");
    }
    apart(&map, "the bay");
    conformal(&map, "the bay");
    close_ups(&map, &pixels, &["KSFO", "KOAK", "KHWD"]);
}

/// The screens of `headless_menu_fit`, CSS pixels: with the touch
/// controls shown, at two device pixels to one; then with a pad, which
/// hides them.
const TOUCH: [(&str, u32, u32); 5] = [
    ("iphone-upright", 390, 844),
    ("iphone-se-upright", 375, 667),
    ("iphone-side", 844, 390),
    ("iphone-se-side", 667, 375),
    ("tablet", 1210, 834),
];
const PADDED: [(&str, u32, u32); 2] = [("deck", 1280, 800), ("iphone-upright-pad", 390, 844)];

/// At each screen the map is on the screen and clear of the menu's
/// rows, or is not drawn; never on a phone upright. A table of what
/// each size gets is in the test's log.
#[test]
fn fits_beside_the_menu_at_every_size() {
    let mut sim = paused("?paused&date=2026-04-20&time=19:00", DECK);
    map(&mut sim, true);
    let mut table = Vec::new();
    let mut check = |sim: &mut Sim, name: &str, touch: bool, upright: bool| {
        frames(sim, 2);
        let map = sim.map();
        let pause = headless::pause(sim);
        let panel: Vec<f32> = pause["drawn"]["panel"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
        let (w, h) = (pause["drawn"]["width"].as_f64().unwrap() as f32, sim.menu_frame().size.1 as f32);
        let row = format!("{name}: {}", map["rect"].as_array().map_or("no map".to_string(), |r| format!("{:.0} by {:.0} px", r[2].as_f64().unwrap(), r[3].as_f64().unwrap())));
        if map["rect"].is_array() {
            let [x, y, mw, mh] = rect(&map);
            assert!(x >= 0.0 && y >= 0.0 && x + mw <= w && y + mh <= h, "{name}: off the screen, {map}");
            // Clear of the rows: beside the panel, or in its right part with touch.
            let rows_end = if touch { panel[0] + 0.52 * (panel[1] - panel[0]) } else { panel[1] };
            assert!(x >= rows_end, "{name}: over the rows, {x} before {rows_end}");
            // Beside the panel with touch: the panel and the map as one
            // group in the middle of the screen.
            if touch && x > panel[1] {
                let (left, right) = (panel[0], w - x - mw);
                assert!((left - right).abs() < 0.02 * w, "{name}: the menu and the map off the middle, {left} and {right} px clear");
            }
            apart(&map, name);
            conformal(&map, name);
            inside(sim, name);
            picture(sim, &format!("size-{name}"));
        }
        assert!(!(touch && upright && map["rect"].is_array()), "{name}: a map on a phone upright");
        table.push(row);
    };
    for (name, width, height) in TOUCH {
        sim.resize(2 * width, 2 * height);
        sim.show_touch(Some((width as f64, height as f64)));
        check(&mut sim, name, true, height > width);
    }
    sim.show_touch(None);
    for (name, width, height) in PADDED {
        sim.resize(width, height);
        check(&mut sim, name, false, height > width);
    }
    println!("{}", table.join("\n"));
}

/// A bright sky behind the menu, at day, sunrise and night: the map
/// covers its rectangle, so it is the same over any picture, and it is
/// the same at any time of day. Pictures of each over the sky.
#[test]
fn reads_over_a_bright_scene_at_any_time() {
    // `page::DAY`, `page::SUNRISE` and `page::NIGHT`.
    let times = [("day", "date=2026-04-20&time=17:30"), ("sunrise", "date=2026-06-21&time=13:50"), ("night", "date=2026-06-15&time=07:00")];
    // A bright sky from the horizon's haze to blue, as a day picture.
    let sky = |_: usize, y: usize| {
        let f = y as f32 / DECK.1 as f32;
        [0.55 + 0.35 * f, 0.7 + 0.22 * f, 0.92 + 0.05 * f]
    };
    let mut first: Option<Vec<u8>> = None;
    for (name, when) in times {
        // A start each: the map's tiles come with a start.
        let mut sim = paused(&format!("?paused&{when}"), DECK);
        let map = map(&mut sim, true);
        let [x, y, mw, mh] = rect(&map);
        let frame = sim.menu_frame();
        let (w, h) = (frame.size.0 as usize, frame.size.1 as usize);
        let dark = raster(&frame.corners(), w, h);
        let bright = raster_over(&frame.corners(), w, h, sky);
        write(&format!("sky-{name}-deck"), w as u32, h as u32, &bright);
        // The map's rectangle: the same pixels over black and over the sky.
        let crop = |pixels: &[u8]| -> Vec<u8> {
            (y.ceil() as usize..(y + mh).floor() as usize).flat_map(|r| pixels[(r * w + x.ceil() as usize) * 3..(r * w + (x + mw).floor() as usize) * 3].to_vec()).collect()
        };
        // Within 8 of 255: this test's rasteriser can let one sample
        // of four through at a seam of two triangles, the GPU none.
        let (a, b) = (crop(&dark), crop(&bright));
        let differ: Vec<usize> = (0..a.len() / 3).filter(|&i| (0..3).any(|c| a[3 * i + c].abs_diff(b[3 * i + c]) > 8)).collect();
        let cw = (x + mw).floor() as usize - x.ceil() as usize;
        assert!(differ.is_empty(), "{name}: the picture behind shows through the map at {} pixels, first {:?}", differ.len(), differ.iter().take(8).map(|i| (i % cw, i / cw, &a[3 * i..3 * i + 3], &b[3 * i..3 * i + 3])).collect::<Vec<_>>());
        // The same map at every time of day.
        let here = crop(&dark);
        match &first {
            None => first = Some(here),
            // The same palette: the ground's detail can differ a little
            // with the terrain tiles that have come.
            Some(day) => {
                let changed = (0..here.len() / 3).filter(|&i| (0..3).any(|c| here[3 * i + c].abs_diff(day[3 * i + c]) > 24)).count();
                println!("{name}: {changed} of {} map pixels unlike the day's", here.len() / 3);
                assert!(changed * 100 < here.len() / 3, "{name}: the map is unlike the day's at {changed} pixels");
            }
        }
    }
}

/// Far from the map's tiles: the ground alone, and no file failed.
#[test]
fn no_map_data() {
    let mut sim = paused("?paused&lat=47.45&lon=8.56&agl=600&heading=140&date=2026-04-20&time=11:00", DECK);
    let map = map(&mut sim, false);
    picture(&sim, "zurich-deck");
    assert_eq!(map["tiles"], 0);
    assert_eq!(map["failed"], serde_json::json!([]), "{map}");
}

/// No corner of the map's triangles is outside its rectangle: a
/// symbol, a line or a label at the edge is cut there.
fn inside(sim: &Sim, name: &str) {
    let (rect, frame) = sim.map_frame().unwrap_or_else(|| panic!("{name}: no map"));
    let (w, h) = (frame.size.0 as f32, frame.size.1 as f32);
    let [x, y, mw, mh] = rect;
    let corners = frame.corners();
    assert!(!corners.is_empty(), "{name}: an empty map");
    for (p, _, _) in corners {
        let (px, py) = ((p[0] + 1.0) / 2.0 * w, (1.0 - p[1]) / 2.0 * h);
        let e = 0.01;
        assert!(px >= x - e && px <= x + mw + e && py >= y - e && py <= y + mh + e, "{name}: a corner at {px}, {py} outside {rect:?}");
    }
}

/// No two labels overlap.
fn apart(map: &Value, name: &str) {
    let rects: Vec<[f32; 4]> = map["rects"].as_array().unwrap().iter().map(|r| std::array::from_fn(|i| r[i].as_f64().unwrap() as f32)).collect();
    for (i, a) in rects.iter().enumerate() {
        for b in &rects[i + 1..] {
            let apart = a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1];
            assert!(apart, "{name}: labels at {a:?} and {b:?} overlap");
        }
    }
}

/// One scale both ways: each pair of airports is as far apart on the
/// map, at its width's 20 NM, as on the ground, within 2 %.
fn conformal(map: &Value, name: &str) {
    let scale = rect(map)[2] as f64 / (20.0 * 1852.0);
    let ecef = |lat: f64, lon: f64| {
        // WGS 84 (NIMA TR8350.2), on the ellipsoid.
        let (a, e2) = (6_378_137.0, 6.694_379_990_14e-3);
        let (lat, lon) = (lat.to_radians(), lon.to_radians());
        let n = a / (1.0 - e2 * lat.sin().powi(2)).sqrt();
        [n * lat.cos() * lon.cos(), n * lat.cos() * lon.sin(), n * (1.0 - e2) * lat.sin()]
    };
    let airports: Vec<([f64; 2], [f64; 3])> = map["marks"].as_array().unwrap().iter().filter(|m| m["place"].is_array()).map(|m| {
        let at = [m["at"][0].as_f64().unwrap(), m["at"][1].as_f64().unwrap()];
        (at, ecef(m["place"][0].as_f64().unwrap(), m["place"][1].as_f64().unwrap()))
    }).collect();
    assert!(airports.len() >= 2, "{name}: two airports to measure by");
    for (i, a) in airports.iter().enumerate() {
        for b in &airports[i + 1..] {
            let ground = (0..3).map(|k| (a.1[k] - b.1[k]).powi(2)).sum::<f64>().sqrt();
            let pixels = (a.0[0] - b.0[0]).hypot(a.0[1] - b.0[1]);
            if ground > 3000.0 {
                let ratio = pixels / (ground * scale);
                assert!((ratio - 1.0).abs() < 0.02, "{name}: {ratio} of the scale between two airports {ground:.0} m apart");
            }
        }
    }
}

fn rect(map: &Value) -> [f32; 4] {
    let r = map["rect"].as_array().expect("a map is drawn");
    std::array::from_fn(|i| r[i].as_f64().unwrap() as f32)
}

/// The picture of the menu and the map, as the frame has them, written
/// to the outputs: its width and its pixels.
fn picture(sim: &Sim, name: &str) -> (usize, Vec<u8>) {
    let frame = sim.menu_frame();
    let (w, h) = frame.size;
    let pixels = raster(&frame.corners(), w as usize, h as usize);
    write(name, w, h, &pixels);
    (w as usize, pixels)
}

fn write(name: &str, w: u32, h: u32, pixels: &[u8]) {
    let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") else { return };
    let file = std::fs::File::create(format!("{dir}/{name}.png")).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(pixels).unwrap();
}

/// Each airport's symbol three times as large, 160 pixels about it.
fn close_ups(map: &Value, (w, pixels): &(usize, Vec<u8>), idents: &[&str]) {
    const HALF: usize = 80;
    const ZOOM: usize = 3;
    let [x0, y0, _, _] = rect(map);
    let h = pixels.len() / 3 / w;
    for ident in idents {
        let mark = map["marks"].as_array().unwrap().iter().find(|m| m["kind"] == "airport" && m["name"] == *ident).unwrap_or_else(|| panic!("no {ident}"));
        let at = |i: usize| mark["at"][i].as_f64().unwrap() as f32;
        let (cx, cy) = ((x0 + at(0)) as usize, (y0 + at(1)) as usize);
        let side = 2 * HALF * ZOOM;
        let mut out = Vec::with_capacity(side * side * 3);
        for y in 0..side {
            for x in 0..side {
                let (sx, sy) = ((cx + x / ZOOM).saturating_sub(HALF).min(w - 1), (cy + y / ZOOM).saturating_sub(HALF).min(h - 1));
                out.extend_from_slice(&pixels[(sy * w + sx) * 3..][..3]);
            }
        }
        write(&format!("close-{}", ident.to_lowercase()), side as u32, side as u32, &out);
    }
}

/// The triangles over black, in their order, at four samples a pixel,
/// blended as the canvas does, in its sRGB values:
/// a corner's colour blended across its triangle, a stroke's coverage
/// as the overlay's shader takes it (`Frame::smooth_line`).
fn raster(corners: &[([f32; 3], [f32; 4], [f32; 4])], w: usize, h: usize) -> Vec<u8> {
    raster_over(corners, w, h, |_, _| [0.0; 3])
}

/// `raster` over a picture behind: `behind(x, y)` gives its colour.
fn raster_over(corners: &[([f32; 3], [f32; 4], [f32; 4])], w: usize, h: usize, behind: impl Fn(usize, usize) -> [f32; 3]) -> Vec<u8> {
    const SUB: [(f32, f32); 4] = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
    let mut image: Vec<[f32; 3]> = (0..w * h * 4).map(|i| behind((i / 4) % w, (i / 4) / w)).collect();
    for t in corners.chunks_exact(3) {
        let p: Vec<[f32; 2]> = t.iter().map(|c| [(c.0[0] + 1.0) * 0.5 * w as f32, (1.0 - c.0[1]) * 0.5 * h as f32]).collect();
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if area.abs() < 1e-9 {
            continue;
        }
        let x0 = p.iter().map(|q| q[0]).fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
        let x1 = (p.iter().map(|q| q[0]).fold(f32::NEG_INFINITY, f32::max).ceil() as usize).min(w);
        let y0 = p.iter().map(|q| q[1]).fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
        let y1 = (p.iter().map(|q| q[1]).fold(f32::NEG_INFINITY, f32::max).ceil() as usize).min(h);
        for y in y0..y1 {
            for x in x0..x1 {
                for (k, (sx, sy)) in SUB.iter().enumerate() {
                    let q = [x as f32 + sx, y as f32 + sy];
                    let b1 = ((q[0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (q[1] - p[0][1])) / area;
                    let b2 = ((p[1][0] - p[0][0]) * (q[1] - p[0][1]) - (q[0] - p[0][0]) * (p[1][1] - p[0][1])) / area;
                    let b0 = 1.0 - b1 - b2;
                    if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                        continue;
                    }
                    let mix = |f: &dyn Fn(usize) -> f32| b0 * f(0) + b1 * f(1) + b2 * f(2);
                    let color: [f32; 4] = std::array::from_fn(|i| mix(&|c| t[c].1[i]));
                    let stroke: [f32; 4] = std::array::from_fn(|i| mix(&|c| t[c].2[i]));
                    let coverage = if t[0].2[3] < 0.0 {
                        1.0
                    } else {
                        let along = (stroke[0].abs() - stroke[2]).max(0.0);
                        (stroke[3] + 0.5 - along.hypot(stroke[1])).clamp(0.0, 1.0)
                    };
                    let a = color[3] * coverage;
                    let px = &mut image[(y * w + x) * 4 + k];
                    for i in 0..3 {
                        px[i] = px[i] * (1.0 - a) + color[i] * a;
                    }
                }
            }
        }
    }
    image
        .chunks_exact(4)
        .flat_map(|s| (0..3).map(move |i| ((s.iter().map(|c| c[i]).sum::<f32>() / 4.0).clamp(0.0, 1.0) * 255.0).round() as u8))
        .collect()
}
