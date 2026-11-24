//! Drawing and comparing the gallery's scenes.
//!
//! A scene is drawn by the real page in the pinned headless Chrome. Its
//! address (see `app/src/start.rs`) places the aircraft, pauses the
//! flight and hides the HUD, so the same scene gives the same picture
//! every time. `defs.bzl` turns each scene into a build action.

use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use std::{io, thread};

use browser::Chrome;

/// Picture size, pixels.
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;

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

/// Starts the dev server at `executable` on a free port and waits until
/// it answers. The server serves the directory it runs in, which is the
/// root of its runfiles: the site, laid out as the page asks for it.
pub fn serve(executable: &Path) -> io::Result<Server> {
    let executable = executable.canonicalize()?;
    let mut runfiles = executable.clone().into_os_string();
    runfiles.push(".runfiles/_main");
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let server = Server {
        child: Command::new(&executable)
            .arg(port.to_string())
            .current_dir(&runfiles)
            .spawn()?,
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

/// Loads the page with `query` and takes its picture once the terrain
/// is all there.
pub fn draw(chrome: &mut Chrome, server: &Server, query: &str) -> io::Result<Picture> {
    let start = Instant::now();
    chrome.open(&format!("http://localhost:{}/{query}", server.port))?;
    chrome.wait_for(
        "document.body?.dataset.settled === 'true'",
        Duration::from_secs(900),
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
