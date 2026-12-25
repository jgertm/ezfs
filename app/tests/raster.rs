//! A menu's frame as a picture, for the headless tests: no GPU draws it.

use headless::Sim;

/// The picture of the menu and the map, as the frame has them, written
/// to the outputs: its width and its pixels.
pub fn picture(sim: &Sim, name: &str) -> (usize, Vec<u8>) {
    let frame = sim.menu_frame();
    let (w, h) = frame.size;
    let pixels = raster(&frame.corners(), w as usize, h as usize);
    write(name, w, h, &pixels);
    (w as usize, pixels)
}

pub fn write(name: &str, w: u32, h: u32, pixels: &[u8]) {
    let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") else { return };
    let file = std::fs::File::create(format!("{dir}/{name}.png")).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(pixels).unwrap();
}

/// The triangles over black, in their order, at four samples a pixel,
/// blended as the canvas does, in its sRGB values:
/// a corner's colour blended across its triangle, a stroke's coverage
/// as the overlay's shader takes it (`Frame::smooth_line`).
pub fn raster(corners: &[([f32; 3], [f32; 4], [f32; 4])], w: usize, h: usize) -> Vec<u8> {
    raster_over(corners, w, h, |_, _| [0.0; 3])
}

/// `raster` over a picture behind: `behind(x, y)` gives its colour.
pub fn raster_over(corners: &[([f32; 3], [f32; 4], [f32; 4])], w: usize, h: usize, behind: impl Fn(usize, usize) -> [f32; 3]) -> Vec<u8> {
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
