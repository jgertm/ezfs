//! The gallery: fixed scenes, drawn by the real page in the pinned
//! headless Chrome, on WebGPU or on WebGL2.
//!
//! `scenes.toml` lists the scenes. A scene becomes a query string for the
//! page (see `app/src/start.rs`), always paused and without the HUD, so
//! the same scene gives the same picture every time.

use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use std::{io, thread};

use browser::Chrome;
use serde::Deserialize;

/// Picture size, pixels.
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// File name of the picture, without `.png`.
    pub name: String,
    pub title: String,
    /// What the scene is there to show.
    pub about: String,
    /// Degrees. Without them the scene is the default start.
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    /// Height above the ground, m.
    pub agl: Option<f64>,
    /// True heading, degrees.
    pub heading: Option<f64>,
    pub camera: String,
}

#[derive(Deserialize)]
struct File {
    scene: Vec<Scene>,
}

pub fn scenes(text: &str) -> Result<Vec<Scene>, toml::de::Error> {
    toml::from_str::<File>(text).map(|file| file.scene)
}

/// The page's query string for a scene.
pub fn query(scene: &Scene) -> String {
    let number = |key: &str, value: Option<f64>| value.map(|v| format!("&{key}={v}"));
    [
        Some(format!("?paused&bare&still&camera={}", scene.camera)),
        number("lat", scene.lat),
        number("lon", scene.lon),
        number("agl", scene.agl),
        number("heading", scene.heading),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The dev server, stopped when dropped.
pub struct Server {
    child: Child,
    pub port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts the dev server on a free port and waits until it answers. The
/// server is among this program's runfiles, as is the site it serves.
pub fn serve() -> io::Result<Server> {
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let server = Server {
        child: Command::new("server/server").arg(port.to_string()).spawn()?,
        port,
    };
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        if start.elapsed() > Duration::from_secs(30) {
            return Err(io::Error::other("the server did not start"));
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(server)
}

/// A scene as the page drew it.
pub struct Picture {
    pub png: Vec<u8>,
    /// The graphics API the page used.
    pub backend: String,
    /// Work the frame asked of the GPU: the same on every machine.
    pub triangles: u64,
    pub draw_calls: u64,
    /// Render targets and meshes held on the GPU, MiB.
    pub memory_mib: u64,
    /// How long the scene took to load and draw here.
    pub seconds: f64,
}

/// Loads a scene and takes its picture once the terrain is all there.
pub fn draw(chrome: &mut Chrome, server: &Server, scene: &Scene) -> io::Result<Picture> {
    let start = Instant::now();
    chrome.open(&format!("http://localhost:{}/{}", server.port, query(scene)))?;
    chrome.wait_for(
        "document.body?.dataset.settled === 'true'",
        Duration::from_secs(600),
    )?;
    // Two more frames: the one that reported being settled is on screen.
    chrome.evaluate(
        "new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))",
    )?;
    let text = |chrome: &mut Chrome, id: &str| {
        chrome
            .evaluate(&format!("document.getElementById('{id}').textContent"))
            .map(|value| value.as_str().unwrap_or("").to_string())
    };
    let count = |text: String| text.parse::<u64>().map_err(io::Error::other);
    Ok(Picture {
        png: chrome.screenshot()?,
        backend: text(chrome, "backend")?,
        triangles: count(text(chrome, "triangles")?)? * 1000,
        draw_calls: count(text(chrome, "draws")?)?,
        memory_mib: count(text(chrome, "memory")?)?,
        seconds: start.elapsed().as_secs_f64(),
    })
}

/// What the page logged that should never be logged.
pub fn problems(chrome: &Chrome) -> Vec<&String> {
    chrome
        .console
        .iter()
        .filter(|line| line.contains("panicked") || line.starts_with("uncaught"))
        .collect()
}

/// Decodes a PNG to its width and its pixels as RGB, row by row.
pub fn pixels(file: &[u8]) -> Result<(usize, Vec<[u8; 3]>), String> {
    let mut reader = png::Decoder::new(io::Cursor::new(file))
        .read_info()
        .map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("too large")?;
    let mut buffer = vec![0; size];
    let info = reader.next_frame(&mut buffer).map_err(|e| e.to_string())?;
    if info.bit_depth != png::BitDepth::Eight || info.color_type.samples() < 3 {
        return Err("not an 8-bit colour picture".into());
    }
    let rgb = buffer[..info.buffer_size()]
        .chunks_exact(info.color_type.samples())
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    Ok((info.width as usize, rgb))
}

/// A channel differing by more than this, of 255, makes a pixel different.
pub const CHANNEL_TOLERANCE: u8 = 12;

/// The fraction of pixels that differ between two pictures, or an error
/// if they cannot be compared.
pub fn difference(a: &[u8], b: &[u8]) -> Result<f64, String> {
    let (width_a, a) = pixels(a)?;
    let (width_b, b) = pixels(b)?;
    if width_a != width_b || a.len() != b.len() {
        return Err("the pictures differ in size".into());
    }
    let differing = a
        .iter()
        .zip(&b)
        .filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > CHANNEL_TOLERANCE))
        .count();
    Ok(differing as f64 / a.len() as f64)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// A page showing every scene's picture, to be saved beside them.
pub fn index_html(scenes: &[Scene]) -> String {
    let figures: String = scenes
        .iter()
        .map(|scene| {
            format!(
                "<figure id=\"{name}\">\n  <a href=\"{name}.png\"><img src=\"{name}.png\" width=\"{WIDTH}\" height=\"{HEIGHT}\" alt=\"{title}\" loading=\"lazy\"></a>\n  <figcaption><b>{title}</b> <code>{name}</code><br>{about}</figcaption>\n</figure>\n",
                name = escape(&scene.name),
                title = escape(&scene.title),
                about = escape(&scene.about),
            )
        })
        .collect();
    format!(
        "<!doctype html>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>flightsim gallery</title>\n<style>\n  body {{ margin: 0 auto; padding: 24px 16px; max-width: 1280px; background: #14181d; color: #dfe5ea; font: 15px/1.5 system-ui, sans-serif; }}\n  figure {{ margin: 0 0 40px; }}\n  img {{ display: block; width: 100%; height: auto; border-radius: 4px; }}\n  figcaption {{ margin-top: 8px; color: #aab4be; }}\n  figcaption b {{ color: #fff; }}\n  code {{ margin-left: 8px; color: #7d8a96; }}\n</style>\n<h1>flightsim gallery</h1>\n<p>Drawn by <code style=\"margin:0\">bazelisk run //gallery:render</code> from <code style=\"margin:0\">gallery/scenes.toml</code>.</p>\n{figures}"
    )
}
