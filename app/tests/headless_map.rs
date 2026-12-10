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
        until(sim, 600, "the map's tiles", |sim| sim.map()["tiles"].as_u64().unwrap_or(0) > 0);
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
    picture(&sim, "kpao-deck");
    assert_eq!(map["failed"], serde_json::json!([]), "{map}");
    let airports = names(&map, "airport");
    assert!(airports.contains(&"PAO".to_string()), "{airports:?}");
    let labels: Vec<&str> = map["labels"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
    assert!(labels.contains(&"PAO"), "{labels:?}");
    // The map is right of the menu's panel, and on the screen.
    let [x, y, w, h] = rect(&map);
    assert!(x > 0.0 && y >= 0.0 && x + w <= DECK.0 as f32 && y + h <= DECK.1 as f32, "{map}");
}

#[test]
fn golden_gate() {
    let place = "?paused&lat=37.8199&lon=-122.4783&agl=600&heading=80&date=2026-04-20&time=19:00";
    let mut sim = paused(place, DECK);
    map(&mut sim, true);
    picture(&sim, "golden-gate-deck");
    // The other colours, while one is chosen.
    for palette in ["chart", "night"] {
        for (name, query) in [("golden-gate", place), ("kpao", "?paused&date=2026-04-20&time=19:00")] {
            let mut sim = paused(&format!("{query}&map={palette}"), DECK);
            map(&mut sim, true);
            picture(&sim, &format!("{name}-deck-{palette}"));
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

fn rect(map: &Value) -> [f32; 4] {
    let r = map["rect"].as_array().expect("a map is drawn");
    std::array::from_fn(|i| r[i].as_f64().unwrap() as f32)
}

/// Writes the menu and the map, as the frame has them, to the outputs.
fn picture(sim: &Sim, name: &str) {
    let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") else { return };
    let frame = sim.menu_frame();
    let (w, h) = frame.size;
    let pixels = raster(&frame.corners(), w as usize, h as usize);
    let file = std::fs::File::create(format!("{dir}/{name}.png")).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
}

/// The triangles over black, in their order, at four samples a pixel,
/// blended as the canvas does, in its sRGB values:
/// a corner's colour blended across its triangle, a stroke's coverage
/// as the overlay's shader takes it (`Frame::smooth_line`).
fn raster(corners: &[([f32; 3], [f32; 4], [f32; 4])], w: usize, h: usize) -> Vec<u8> {
    const SUB: [(f32, f32); 4] = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
    let mut image = vec![[0.0f32; 3]; w * h * 4];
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
