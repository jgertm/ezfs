//! What the page tells the tools that measure it.
//!
//! The gallery (`gallery/`) and the benchmark page (`web/bench.html`)
//! load this page and read attributes of its `<body>`:
//!
//! - `data-stats`, set once the picture is complete: what drawing it
//!   takes, a `perf::Counts` as JSON. With `?overdraw` it waits for the
//!   count of how much each draw shades, where that can be counted.
//! - `data-probe`, with `?probe=x,y;...`, set once the picture is settled
//!   and the pixels have been read: what `Probe` holds, as JSON.
//!
//! The benchmark page times the frames itself: it opens this page
//! `driven` and draws frame after frame (`web/bench.html`).

use perf::{Counts, Draw, Pass};
use render::{DrawStats, Stats};

/// A frame's counts, as the tools take them. `draws` are the frame's own
/// or, where the scene's shading has been counted, the ones that came
/// with the count.
pub fn counts(backend: &str, size: (u32, u32), stats: &Stats, draws: &[DrawStats], buildings: std::collections::BTreeMap<u8, u64>, terrain: std::collections::BTreeMap<String, u64>, pavement: std::collections::BTreeMap<String, u64>) -> Counts {
    Counts {
        backend: backend.into(),
        width: size.0,
        height: size.1,
        memory_mib: (stats.drawn_bytes() as f64 / (1 << 20) as f64).round() as u64,
        passes: stats
            .passes
            .iter()
            .map(|pass| Pass {
                name: pass.name.into(),
                draw_calls: pass.draw_calls,
                triangles: pass.triangles,
                pixels: pass.pixels,
                samples: pass.samples,
                bytes_written: pass.bytes_written,
            })
            .collect(),
        draws: draws
            .iter()
            .map(|draw| Draw {
                name: draw.name.into(),
                pass: draw.pass.into(),
                operations: draw.cost.operations,
                texture_reads: draw.cost.texture_reads,
                // To a thousandth: the last digits of a count depend on
                // how a GPU rounds the edges of triangles.
                coverage: draw.coverage.map(|coverage| (coverage * 1000.0).round() / 1000.0),
                march_steps: draw.march.map(|m| (m[0] * 100.0).round() / 100.0),
                light_steps: draw.march.map(|m| (m[1] * 100.0).round() / 100.0),
                // To an operation: the count is in half floats.
                work: draw.work.map(f64::round),
                triangles: draw.triangles,
            })
            .collect(),
        buildings,
        terrain,
        pavement,
        refused_tiles: u64::from(stats.tiles_refused),
    }
}

/// Pixels of the scene as drawn, before the tone curve, for tests that
/// check what is drawn against the real world. Directions are in the
/// camera's local axes: east, north, up.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Probe {
    /// The exposure the picture was settled at.
    pub ev100: f32,
    /// The camera: where it is, ECEF, m; its rotation from the camera's
    /// axes (x right, y up, looking down -z) to ECEF, as x, y, z, w; its
    /// vertical field of view, rad; and the picture's size, pixels. What
    /// a test needs to draw geometry where the page did.
    pub camera: [f64; 3],
    pub rotation: [f64; 4],
    pub fov_y: f64,
    pub size: (u32, u32),
    /// Towards the sun and the moon.
    pub sun: [f64; 3],
    pub moon: [f64; 3],
    pub points: Vec<Point>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Point {
    pub pixel: (u32, u32),
    /// The direction the pixel's centre looks in.
    pub direction: [f64; 3],
    /// Luminance, cd/m², as linear sRGB, and its Y.
    pub rgb: [f32; 3],
    pub luminance: f32,
}

/// What the probed pixels show, from the camera they were drawn with:
/// its position, rotation and vertical field of view, the sun's and the
/// moon's directions and the exposure.
pub fn probe(
    pixels: &[(u32, u32)],
    luminances: &[glam::Vec3],
    (camera, rotation, fov_y, sun, moon, ev100): (glam::DVec3, glam::Quat, f32, glam::Vec3, glam::Vec3, f32),
    width: u32,
    height: u32,
) -> Probe {
    let local = sim::geodesy::local(camera);
    let to_enu = |v: glam::DVec3| {
        let ned = local.frame.inverse() * v;
        [ned.y, ned.x, -ned.z]
    };
    let tan = (fov_y as f64 / 2.0).tan();
    let aspect = width as f64 / height as f64;
    let rotation = rotation.as_dquat();
    Probe {
        ev100,
        camera: camera.to_array(),
        rotation: rotation.to_array(),
        fov_y: fov_y as f64,
        size: (width, height),
        sun: to_enu(sun.as_dvec3()),
        moon: to_enu(moon.as_dvec3()),
        points: pixels
            .iter()
            .zip(luminances)
            .map(|(&(x, y), l)| {
                let ndc_x = (x as f64 + 0.5) / width as f64 * 2.0 - 1.0;
                let ndc_y = 1.0 - (y as f64 + 0.5) / height as f64 * 2.0;
                let ray = rotation * glam::DVec3::new(ndc_x * tan * aspect, ndc_y * tan, -1.0);
                Point {
                    pixel: (x, y),
                    direction: to_enu(ray.normalize()),
                    rgb: l.to_array(),
                    luminance: l.dot(glam::Vec3::new(0.2126, 0.7152, 0.0722)),
                }
            })
            .collect(),
    }
}
