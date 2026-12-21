//! `--panel-sweep`: the cockpit panel alone, drawn by the overlay's own
//! pipeline on this machine's GPU, at each bank. It counts the pixels of
//! the attitude face that its sky and ground leave uncovered: gaps,
//! where what is behind the face shows.

use std::path::Path;

use app::instruments::FACES;

/// The pitches of the sweep, degrees: level, a little up, well down,
/// and near the zenith.
const PITCHES: [f64; 4] = [0., 7.3, -45., 89.];

/// Sweeps bank from -180 to 180 degrees each `step` degrees at each of
/// `PITCHES` for `aircraft` in a picture of `size`. It prints a line
/// per pitch and a JSON summary. With `out`, it writes the panel at the
/// bank with the most gaps, the face cut out and its gaps magenta, as
/// <aircraft>-<width>x<height>.png.
pub fn sweep(aircraft: &str, size: (u32, u32), step: f64, out: Option<&Path>) -> Result<(), String> {
    let face = FACES.iter().find(|f| f.aircraft == aircraft).ok_or_else(|| format!("--panel-sweep {aircraft}: pc21, f4u or c172sp"))?;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::PRIMARY, ..wgpu::InstanceDescriptor::new_without_display_handle_from_env() });
    let adapter = app::native::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() }))
        .map_err(|e| e.to_string())?;
    let info = adapter.get_info();
    let (device, queue) = app::native::block_on(adapter.request_device(&wgpu::DeviceDescriptor { memory_hints: render::memory_hints(), ..Default::default() })).map_err(|e| e.to_string())?;
    let mut pictures = render::ui::Pictures::new(&device, size);
    let pixels = face.pixels(size, 0.05);
    let region = bounds(&pixels);
    let steps = (180. / step).round() as i32;
    let (mut total, mut worst) = (0, (0, 0., 0.));
    let mut lines = Vec::new();
    for pitch in PITCHES {
        let (mut sum, mut banks) = (0, 0);
        for n in -steps..=steps {
            let roll = n as f64 * step;
            let mut fills = face.panel(size, pitch, roll);
            fills.retain(|color| face.colors.contains(&color));
            let read = pictures.read(&device, &queue, fills, region);
            let gaps = uncovered(&read, region, &pixels).len();
            sum += gaps;
            banks += usize::from(gaps > 0);
            if gaps > worst.0 {
                worst = (gaps, pitch, roll);
            }
        }
        lines.push(serde_json::json!({"pitch": pitch, "gaps": sum, "banks_with_gaps": banks}));
        eprintln!("{aircraft} {}x{} pitch {pitch}: {sum} gap pixels at {banks} of {} banks", size.0, size.1, 2 * steps + 1);
        total += sum;
    }
    if let Some(dir) = out {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let (_, pitch, roll) = worst;
        let mut fills = face.panel(size, pitch, roll);
        fills.retain(|color| face.colors.contains(&color));
        let gaps = uncovered(&pictures.read(&device, &queue, fills, region), region, &pixels);
        let mut whole = pictures.read(&device, &queue, face.panel(size, pitch, roll), region);
        for [x, y] in gaps {
            let at = (((y - region[1]) * region[2] + x - region[0]) * 4) as usize;
            whole[at..at + 4].copy_from_slice(&[255, 0, 255, 255]);
        }
        write_png(&dir.join(format!("{aircraft}-{}x{}.png", size.0, size.1)), region[2], region[3], &whole)?;
    }
    println!(
        "{}",
        serde_json::json!({
            "aircraft": aircraft, "size": [size.0, size.1], "step": step,
            "adapter": format!("{} ({:?}, {})", info.name, info.backend, info.driver_info),
            "gaps": total, "worst": {"gaps": worst.0, "pitch": worst.1, "bank": worst.2}, "pitches": lines,
        })
    );
    Ok(())
}

/// The smallest region, x, y, width and height, that holds `pixels`.
fn bounds(pixels: &[[u32; 2]]) -> [u32; 4] {
    let [x0, y0] = pixels.iter().fold([u32::MAX; 2], |m, p| [m[0].min(p[0]), m[1].min(p[1])]);
    let [x1, y1] = pixels.iter().fold([0; 2], |m, p| [m[0].max(p[0]), m[1].max(p[1])]);
    [x0, y0, x1 - x0 + 1, y1 - y0 + 1]
}

/// The `pixels` that are black in `read`, the region's RGBA rows: where
/// nothing was drawn.
fn uncovered(read: &[u8], region: [u32; 4], pixels: &[[u32; 2]]) -> Vec<[u32; 2]> {
    pixels
        .iter()
        .filter(|[x, y]| {
            let at = (((y - region[1]) * region[2] + x - region[0]) * 4) as usize;
            read[at..at + 3] == [0, 0, 0]
        })
        .copied()
        .collect()
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().and_then(|mut w| w.write_image_data(rgba)).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_holds_its_pixels() {
        assert_eq!(bounds(&[[3, 4], [5, 9], [4, 4]]), [3, 4, 3, 6]);
        let read = [0, 0, 0, 255, 9, 0, 0, 255];
        assert_eq!(uncovered(&read, [3, 4, 2, 1], &[[3, 4], [4, 4]]), [[3, 4]]);
    }
}
