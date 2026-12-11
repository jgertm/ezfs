//! The light of a hospital's lit windows against the regional buildings'
//! about it, read from one picture before the tone curve: the scene
//! `ucsf-helipad-night`, its pixels probed (`?probe`, app/src/measure.rs)
//! in a box on the hospital's west wing and one on the regional
//! buildings north of it. Each box's lit panes are its brightest pixels.
//! A browser test: the luminance is what the GPU draws.
use serde_json::Value;
use std::{env, fs, path::Path};

/// Boxes of the 1280 by 720 picture, pixels: x, y, width, height.
const HOSPITAL: [u32; 4] = [100, 450, 360, 160];
const NEIGHBOURS: [u32; 4] = [830, 300, 230, 100];
const STEP: u32 = 4;

struct Lit {
    luminance: f64,
    rgb: [f64; 3],
}

fn points(area: [u32; 4]) -> Vec<(u32, u32)> {
    let [x, y, w, h] = area;
    (y..y + h).step_by(STEP as usize).flat_map(|j| (x..x + w).step_by(STEP as usize).map(move |i| (i, j))).collect()
}

/// The mean of the brightest twentieth of the box's pixels: its lit panes.
fn lit(reading: &[Value]) -> Lit {
    let mut points: Vec<(f64, [f64; 3])> = reading
        .iter()
        .map(|p| {
            let rgb = p["rgb"].as_array().expect("rgb");
            (p["luminance"].as_f64().expect("luminance"), [0, 1, 2].map(|k| rgb[k].as_f64().expect("a channel")))
        })
        .collect();
    points.sort_by(|a, b| b.0.total_cmp(&a.0));
    let top = &points[..(points.len() / 20).max(1)];
    let n = top.len() as f64;
    Lit {
        luminance: top.iter().map(|p| p.0).sum::<f64>() / n,
        rgb: [0, 1, 2].map(|k| top.iter().map(|p| p.1[k]).sum::<f64>() / n),
    }
}

#[test]
fn hospital_windows_against_the_city() {
    let server = gallery::serve(Path::new(&env::var("SERVER").unwrap()), &[]).unwrap();
    let mut chrome = browser::Chrome::launch(1280, 720, browser::Renderer::of_test().unwrap()).unwrap();
    let hospital = points(HOSPITAL);
    let neighbours = points(NEIGHBOURS);
    let probe = hospital.iter().chain(&neighbours).map(|(x, y)| format!("{x},{y}")).collect::<Vec<_>>().join(";");
    // The scene `ucsf-helipad-night` (gallery/BUILD.bazel).
    let query = format!(
        "?paused&bare&hide-aircraft&still&pixels=1280x720&date=2026-06-15&time=07:00&camera=cockpit&lat=37.766700&lon=-122.389226&agl=76&heading=265&pitch=-18&probe={probe}"
    );
    let picture = gallery::draw(&mut chrome, &server, &query).unwrap();
    let reading = chrome.wait_for("document.body?.dataset.probe ?? false", chrome.patience()).unwrap();
    let reading: Value = serde_json::from_str(reading.as_str().expect("JSON")).expect("the probe's JSON");
    let all = reading["points"].as_array().expect("points");
    let (ward, city) = (lit(&all[..hospital.len()]), lit(&all[hospital.len()..]));
    let out = env::var("TEST_UNDECLARED_OUTPUTS_DIR").unwrap();
    fs::write(Path::new(&out).join("ucsf-helipad-night.png"), &picture.png).unwrap();
    let chroma = |l: &Lit| l.rgb.map(|c| c / l.luminance);
    println!(
        "EV100 {}; hospital panes {:.2} cd/m², rgb/Y {:.2?}; regional panes {:.2} cd/m², rgb/Y {:.2?}; ratio {:.2}",
        reading["ev100"],
        ward.luminance,
        chroma(&ward),
        city.luminance,
        chroma(&city),
        ward.luminance / city.luminance
    );
    // A hospital's lit window shows a ward at 100 lx (landmark.wgsl,
    // `HOSPITAL_LIT`): as bright as the lit homes about it, a fifth of an
    // office, in the same white.
    let ratio = ward.luminance / city.luminance;
    assert!(ratio <= 1.25, "the hospital's panes outshine the city's");
    assert!(ratio >= 0.8, "the hospital's panes are dimmer than the city's homes");
    for k in 0..3 {
        assert!((chroma(&ward)[k] - chroma(&city)[k]).abs() < 0.15, "the hospital's panes are not the city's white");
    }
}
