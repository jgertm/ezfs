//! What `listen` and `compare` share: where the listeners are, and samples
//! as a WAV file.

use glam::{DQuat, DVec3};
use sim::{Aircraft, State};

pub const RATE: f64 = 48_000.0;
/// The page sends the synthesiser the state once a frame.
pub const FRAME: f64 = 1.0 / 60.0;

/// The chase camera's place in reaches of the aircraft: app/src/scene.rs.
const CHASE_BEHIND: f64 = 11.0 / 5.957;
const CHASE_ABOVE: f64 = 3.5 / 5.957;

pub struct Listeners {
    /// The pilot's eye from the centre of gravity, body axes.
    eye: DVec3,
    /// The model's reach, m.
    reach: f64,
}

impl Listeners {
    pub fn new(ac: &Aircraft, glb: &[u8]) -> Listeners {
        let model = model::load(glb).expect("the aircraft's model");
        let a = &model.aircraft;
        // body_to_model and model_to_body of app/src/scene.rs.
        let cg = a.reference_cg + glam::Vec3::new(ac.cg.y as f32, -ac.cg.z as f32, -ac.cg.x as f32);
        let d = (a.pilot_eye - cg).as_dvec3();
        let model_to_body = DQuat::from_mat3(&glam::DMat3::from_cols(DVec3::Y, DVec3::NEG_Z, DVec3::NEG_X));
        Listeners { eye: model_to_body * d, reach: model::reach(&model, a.reference_cg) as f64 }
    }

    pub fn cockpit(&self, s: &State) -> DVec3 {
        s.pos + s.att * self.eye
    }

    /// Behind along the heading and above, as the page's chase camera
    /// settles (it lags the heading in a turn; these flights are straight).
    pub fn chase(&self, s: &State, heading: f64) -> DVec3 {
        let local = sim::geodesy::local(s.pos);
        let (sin, cos) = heading.sin_cos();
        let r = self.reach;
        sim::geodesy::to_ecef(local.offset(DVec3::new(-CHASE_BEHIND * r * cos, -CHASE_BEHIND * r * sin, -CHASE_ABOVE * r)))
    }
}

pub fn wav(path: &std::path::Path, samples: &[f32]) -> std::io::Result<()> {
    let data: Vec<u8> = samples.iter().flat_map(|x| ((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()).collect();
    let mut f = Vec::with_capacity(44 + data.len());
    f.extend_from_slice(b"RIFF");
    f.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    f.extend_from_slice(b"WAVEfmt ");
    f.extend_from_slice(&16u32.to_le_bytes());
    f.extend_from_slice(&1u16.to_le_bytes()); // PCM
    f.extend_from_slice(&1u16.to_le_bytes()); // mono
    f.extend_from_slice(&(RATE as u32).to_le_bytes());
    f.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    f.extend_from_slice(&2u16.to_le_bytes());
    f.extend_from_slice(&16u16.to_le_bytes());
    f.extend_from_slice(b"data");
    f.extend_from_slice(&(data.len() as u32).to_le_bytes());
    f.extend_from_slice(&data);
    std::fs::write(path, f)
}

/// The spectrogram of sound pressure in Pa (before the output's scaling), `window` samples
/// (a power of two) to a column.
pub fn spectrogram(path: &std::path::Path, pa: &[f32], window: usize) -> std::io::Result<()> {
    const HOP: usize = 512;
    const HEIGHT: usize = 600;
    let columns = (pa.len().saturating_sub(window)) / HOP;
    let (low, high) = (20f64.ln(), 20_000f64.ln());
    let mut image = vec![0u8; columns * HEIGHT * 3];
    for c in 0..columns {
        let p = sound::spectrum::power(&pa[c * HOP..c * HOP + window]);
        for row in 0..HEIGHT {
            let f = (low + (high - low) * (HEIGHT - 1 - row) as f64 / (HEIGHT - 1) as f64).exp();
            let k = ((f * window as f64 / RATE).round() as usize).min(p.len() - 1);
            let level = 10.0 * (p[k] / 4e-10).max(1e-30).log10();
            let v = (level / 110.0).clamp(0.0, 1.0);
            // Dark blue through red to yellow-white.
            let rgb = [(255.0 * (1.5 * v).min(1.0)) as u8, (255.0 * (2.0 * v - 0.8).clamp(0.0, 1.0)) as u8, (255.0 * (0.4 * (1.0 - v) + (3.0 * v - 2.0).clamp(0.0, 1.0))) as u8];
            let i = (row * columns + c) * 3;
            image[i..i + 3].copy_from_slice(&rgb);
        }
    }
    for f in [100.0f64, 1000.0, 10_000.0] {
        let row = HEIGHT - 1 - ((f.ln() - low) / (high - low) * (HEIGHT - 1) as f64).round() as usize;
        for c in (0..columns).step_by(4) {
            let i = (row * columns + c) * 3;
            image[i..i + 3].copy_from_slice(&[200, 200, 200]);
        }
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, columns as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&image)?;
    Ok(())
}
