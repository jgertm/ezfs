//! Draws pictures of the simulator with no window, menus or sound: the
//! pictures of the comparisons (README.md).
//!
//! A server for `when_idle.py` (//deck/worker): each line of stdin is an
//! action's arguments, a JSON list. The answer is a line on stdout, the
//! exit status, and what went wrong is on stderr. One simulator draws
//! picture after picture: the renderer, its pipelines and the tiles stay
//! from one to the next.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use app::native::{Options, Sim};
use clap::Parser;

/// Between looks at whether the GPU is done.
const LOOK: Duration = Duration::from_micros(200);

#[derive(Parser, Debug)]
#[command(about = "Draws pictures of the simulator, an action to each line of stdin")]
struct Cli {
    /// The directory with the site's data
    #[arg(long)]
    site: PathBuf,

    /// The index of the site's tars, relative to the site
    #[arg(long)]
    tars: PathBuf,
}

/// An action's arguments.
#[derive(Parser, Debug, PartialEq)]
#[command(no_binary_name = true)]
struct Picture {
    /// The scene as a page's address has it, as `?paused&lat=...`
    #[arg(long)]
    query: String,

    /// The size, pixels
    #[arg(long)]
    width: u32,
    #[arg(long)]
    height: u32,

    /// The PNG to write
    #[arg(long)]
    out: PathBuf,

    /// How long the picture may take to be complete and settled, s
    #[arg(long, default_value_t = 60)]
    timeout: u64,
}

impl Picture {
    /// Frames are drawn only when asked for, at the picture's size.
    fn address(&self) -> String {
        format!("{}&driven&pixels={}x{}", self.query, self.width, self.height)
    }
}

fn start(cli: &Cli, picture: &Picture) -> Result<Sim, String> {
    let index = std::fs::read_to_string(cli.site.join(&cli.tars)).map_err(|e| format!("{}: {e}", cli.tars.display()))?;
    let site = site::Site::open_indexed(&cli.site, &index).map_err(|e| format!("the site at {}: {e}", cli.site.display()))?;
    let options = Options { target: render::NativeTarget::Offscreen, present: wgpu::PresentMode::Fifo, size: (picture.width, picture.height), site };
    Sim::start(options, &picture.address())
}

/// What could not be read: a picture without it is not the scene's.
fn unread() -> Result<(), String> {
    match app::native::failures() {
        failures if failures.is_empty() => Ok(()),
        failures => Err(format!("could not read {} files: {}", failures.len(), failures.join("; "))),
    }
}

/// Draws until the picture is complete and settled: its size and pixels, RGBA.
fn settle(sim: &mut Sim, timeout: Duration) -> Result<(u32, u32, Vec<u8>), String> {
    let began = Instant::now();
    let mut drawn = sim.renderer().frame();
    while !sim.frame() {
        unread()?;
        if began.elapsed() > timeout {
            return Err(format!("not complete and settled after {} s: waits for {:?}", timeout.as_secs(), sim.unfinished()));
        }
        std::thread::sleep(LOOK);
        // A frame that only loaded gave the GPU no picture to wait for.
        let now = sim.renderer().frame();
        while now != drawn && sim.busy() {
            std::thread::sleep(LOOK);
        }
        drawn = now;
    }
    unread()?;
    sim.renderer().poll(true);
    let (width, height, bgra) = sim.renderer().read_picture().ok_or("no picture to read")?;
    Ok((width, height, bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect()))
}

fn write(out: &Path, (width, height, rgba): (u32, u32, Vec<u8>)) -> Result<(), String> {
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

/// Draws a picture in the simulator there is, or in a new one.
fn draw(cli: &Cli, sim: Option<Sim>, picture: &Picture) -> Result<Sim, String> {
    let mut sim = match sim {
        Some(mut sim) => {
            sim.set_scene(&picture.address())?;
            sim
        }
        None => start(cli, picture)?,
    };
    write(&picture.out, settle(&mut sim, Duration::from_secs(picture.timeout))?)?;
    Ok(sim)
}

fn arguments(line: &str) -> Result<Picture, String> {
    let words: Vec<String> = serde_json::from_str(line).map_err(|e| format!("an action's arguments: {e}: {line}"))?;
    Picture::try_parse_from(words).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    app::native::load_wide();
    let mut sim = None;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return ExitCode::FAILURE };
        let began = Instant::now();
        let fresh = sim.is_none();
        // A simulator that failed is dropped: the next picture starts another.
        let status = match arguments(&line).and_then(|picture| draw(&cli, sim.take(), &picture)) {
            Ok(drawn) => {
                sim = Some(drawn);
                0
            }
            Err(e) => {
                eprintln!("draw: {e}");
                1
            }
        };
        eprintln!("draw: {} in {:.2} s", if fresh { "started and drew" } else { "drew" }, began.elapsed().as_secs_f64());
        if writeln!(std::io::stdout(), "{status}").is_err() {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_action_is_a_line_of_arguments() {
        let picture = arguments(r#"["--query", "?paused&still", "--width", "1280", "--height=720", "--out", "a/b.png"]"#).unwrap();
        assert_eq!(picture.address(), "?paused&still&driven&pixels=1280x720");
        assert_eq!((picture.out.as_path(), picture.timeout), (Path::new("a/b.png"), 60));
        assert!(arguments("not JSON").is_err());
        assert!(arguments(r#"["--query", "?"]"#).unwrap_err().contains("--out"));
    }
}
