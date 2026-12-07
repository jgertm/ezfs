//! Manual diagnostic: the PC-21's attitude display as Chrome's WebGPU
//! draws it on the GPU worker, at a dozen banks, at the Deck's screen
//! size and at 1080p and 4K. It counts the pixels inside the display's
//! round face that show the dark screen behind it: gaps.
//!
//! Why a browser test: `//native:panel_test` holds the faces on the
//! worker's own Vulkan driver, and `//app:instruments_unit_test` in
//! software. Only this one shows Chrome's path (Dawn) to the same GPU.
//! The face of each size, at its bank with the most gaps, is kept with
//! the test's outputs, its gaps magenta.

mod page;

use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;

const SIZES: [(u32, u32); 3] = [(1280, 800), (1920, 1080), (3840, 2160)];
const BANKS: [f64; 12] = [0., 7.5, 15., 30., 45., 60., 90., 120., 150., 180., -37.5, -135.];

/// The face's centre and radius in a picture of `size`, device pixels:
/// `instruments::FACES`' PC-21 face, centre (113, 80) and radius 52
/// panel pixels, 0.00102 m each, the panel's centre 0.245 m below the
/// eye and 0.63 m ahead, and the cockpit's 70 degree view.
fn face(size: (u32, u32)) -> ([f64; 2], f64) {
    let focal = 1. / 35f64.to_radians().tan();
    let ndc = |metres: f64| metres * focal / 0.63;
    let half = size.1 as f64 / 2.;
    let centre = [size.0 as f64 / 2., half * (1. - ndc(-0.245 + 70. * 0.00102))];
    (centre, half * ndc(52. * 0.00102))
}

/// The face's pixels in `png` that are dark: the screen behind it.
fn gaps(png: &[u8], size: (u32, u32)) -> Vec<usize> {
    let (width, pixels) = gallery::pixels(png).expect("a PNG");
    assert_eq!((width, pixels.len() / width), (size.0 as usize, size.1 as usize), "the picture is not the page's size");
    let (centre, radius) = face(size);
    (0..pixels.len())
        .filter(|&i| {
            let (x, y) = ((i % width) as f64 + 0.5, (i / width) as f64 + 0.5);
            (x - centre[0]).hypot(y - centre[1]) < radius - 0.1 && pixels[i].iter().all(|&c| c < 40)
        })
        .collect()
}

#[test]
fn the_pfd_face_has_no_gap_in_chrome() -> io::Result<()> {
    let server = gallery::serve(Path::new(&std::env::var("SERVER").unwrap()), &[])?;
    let (mut chrome, gpu) = gallery::launch(SIZES[0].0, SIZES[0].1, browser::Renderer::of_test()?)?;
    eprintln!("{} ({})", gpu.device, gpu.driver);
    let out = std::env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let mut found = Vec::new();
    let mut loaded = false;
    for size in SIZES {
        chrome.devtools(
            "Emulation.setDeviceMetricsOverride",
            json!({"width": size.0, "height": size.1, "deviceScaleFactor": 1, "mobile": false, "screenWidth": size.0, "screenHeight": size.1}),
        )?;
        let mut worst: (usize, f64, Vec<u8>, Vec<usize>) = (0, 0., Vec::new(), Vec::new());
        let mut total = 0;
        for bank in BANKS {
            let query = format!("?paused&still&bare&camera=cockpit&aircraft=pc21&agl=900&bank={bank}&{}", page::DAY);
            page::fixed(&query);
            let picture = if loaded { gallery::draw_next(&mut chrome, &server, &query)? } else { gallery::draw(&mut chrome, &server, &query)? };
            loaded = true;
            let gaps = gaps(&picture.png, size);
            eprintln!("{}x{} bank {bank}: {} gap pixels", size.0, size.1, gaps.len());
            total += gaps.len();
            if gaps.len() >= worst.0 {
                worst = (gaps.len(), bank, picture.png, gaps);
            }
        }
        // The face, its gaps magenta.
        let (width, mut pixels) = gallery::pixels(&worst.2).expect("a PNG");
        for &i in &worst.3 {
            pixels[i] = [255, 0, 255];
        }
        let (centre, radius) = face(size);
        let (x0, y0, side) = ((centre[0] - radius - 4.) as usize, (centre[1] - radius - 4.) as usize, (2. * radius + 8.) as usize);
        let crop: Vec<u8> = (y0..y0 + side).flat_map(|y| (x0..x0 + side).map(move |x| y * width + x)).flat_map(|i| pixels[i]).collect();
        let file = std::fs::File::create(out.join(format!("chrome-pc21-{}x{}.png", size.0, size.1)))?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), side as u32, side as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().and_then(|mut w| w.write_image_data(&crop)).map_err(io::Error::other)?;
        println!("{}x{}: {total} gap pixels over {} banks, most {} at bank {}", size.0, size.1, BANKS.len(), worst.0, worst.1);
        if total > 0 {
            found.push(format!("{}x{}: {total} gap pixels, most {} at bank {}", size.0, size.1, worst.0, worst.1));
        }
    }
    let problems = gallery::problems(&chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    assert!(found.is_empty(), "the PC-21's attitude face has gaps in Chrome:\n{}", found.join("\n"));
    Ok(())
}
