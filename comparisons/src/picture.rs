//! A picture of the simulator as a PNG file.

use std::path::Path;

use app::native::Sim;

/// The last frame drawn: its size and pixels, RGBA.
pub fn last(sim: &Sim) -> Result<(u32, u32, Vec<u8>), String> {
    let (width, height, bgra) = sim.renderer().read_picture().ok_or("no picture to read")?;
    Ok((width, height, bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect()))
}

pub fn write(out: &Path, (width, height, rgba): (u32, u32, Vec<u8>)) -> Result<(), String> {
    let file = std::fs::File::create(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    // The default makes the files a sixth smaller and takes a tenth of the
    // whole time of a picture.
    encoder.set_compression(png::Compression::Fast);
    encoder
        .write_header()
        .and_then(|mut writer| {
            writer.write_image_data(&rgba)?;
            writer.finish()
        })
        .map_err(|e| format!("{}: {e}", out.display()))
}
