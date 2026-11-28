//! Films one scene in motion: run by the rules in `defs.bzl`, on the
//! renderer the stills are drawn with, for `//gallery:<scene>.clip`.
//!
//! The page does it all (`gallery::film`, `film.js`): it draws a frame
//! when asked, its browser's own encoder takes each from the canvas,
//! and the finished file is taken from the page in one piece. Nothing
//! waits for the clock: a clip takes as long as its frames take to draw
//! and encode.

use std::path::PathBuf;
use std::time::Instant;
use std::{fs, io};

use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, ValueEnum)]
enum Renderer {
    Software,
    Gpu,
}

#[derive(Clone, Copy, ValueEnum)]
enum Latency {
    Quality,
    Realtime,
}

/// Film one scene in headless Chrome, a step of the flight to a frame,
/// as fast as the frames can be drawn and encoded.
#[derive(Parser)]
struct Cli {
    /// The dev server's executable, with its runfiles beside it.
    #[arg(long)]
    server: PathBuf,

    /// The page's query string, from its `?` on, with `driven` and
    /// `stepped` in it, so that the page draws a frame when asked and
    /// the flight moves a step to a frame, and whatever moves it
    /// (`carried`): see app/src/start.rs.
    #[arg(long)]
    query: String,

    /// What draws: SwiftShader on the CPU, here, or the GPU, which is
    /// only on the GPU worker. The build gives `--//gallery:renderer`.
    #[arg(long, value_enum, default_value = "software")]
    renderer: Renderer,

    /// The frames' width, pixels.
    #[arg(long, default_value_t = 1280)]
    width: u32,

    /// The frames' height, pixels.
    #[arg(long, default_value_t = 720)]
    height: u32,

    /// How many frames: the first of the scene as it starts, each one
    /// after it a step on.
    #[arg(long)]
    frames: u32,

    /// Frames a second when the clip is played: the steps a second of
    /// `stepped` in the query.
    #[arg(long)]
    rate: u32,

    /// The codec, as WebCodecs names it with its profile.
    #[arg(long, default_value = "vp09.00.40.08")]
    codec: String,

    /// The same codec as Matroska names it.
    #[arg(long, default_value = "V_VP9")]
    container: String,

    /// The quantiser every frame is encoded at, in the codec's own
    /// scale: 0 is its finest.
    #[arg(long, default_value_t = 0)]
    quantizer: u32,

    /// Whether the encoder may take its time over a frame (quality) or
    /// is to keep up with a camera (realtime). Neither waits for a clock.
    #[arg(long, value_enum, default_value = "realtime")]
    latency: Latency,

    /// Where to write the clip: a WebM file.
    #[arg(long)]
    video: PathBuf,

    /// Where to write the clip's record: a `gallery::Filmed` as JSON.
    /// It holds how fast the GPU drew the frames, beside the clip: of
    /// this machine, never for `perf/`.
    #[arg(long)]
    record: PathBuf,

    /// A frame to write as a PNG file too, `<n>=<path>`, frame 0 being
    /// the first: the canvas as the encoder was given it. Any number.
    #[arg(long, value_parser = still)]
    still: Vec<(u32, PathBuf)>,
}

fn still(given: &str) -> Result<(u32, PathBuf), String> {
    let (n, path) = given.split_once('=').ok_or("a frame's number, =, and a path")?;
    Ok((n.parse().map_err(|e| format!("{n}: {e}"))?, PathBuf::from(path)))
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let renderer = match cli.renderer {
        Renderer::Software => browser::Renderer::Software,
        Renderer::Gpu => browser::Renderer::Gpu,
    };
    let encoding = gallery::Encoding {
        codec: cli.codec,
        container: cli.container,
        quantizer: cli.quantizer,
        latency: match cli.latency {
            Latency::Quality => "quality".into(),
            Latency::Realtime => "realtime".into(),
        },
    };
    let start = Instant::now();
    let server = gallery::serve(&cli.server, &[])?;
    let (mut chrome, gpu) = gallery::launch(cli.width, cli.height, renderer)?;
    let browser = chrome.version()?;
    let drawn_on = gallery::DrawnOn::new(renderer, &gpu);
    let started = start.elapsed().as_secs_f64();
    let mut stills = cli.still.clone();
    stills.sort();
    if let Some((n, _)) = stills.iter().find(|(n, _)| *n >= cli.frames) {
        return Err(io::Error::other(format!("frame {n} is not in a clip of {} frames", cli.frames)));
    }
    let numbers: Vec<u32> = stills.iter().map(|(n, _)| *n).collect();
    let clip = gallery::film(&mut chrome, &server, &cli.query, cli.frames, cli.rate, &encoding, &numbers)?;
    let problems = gallery::problems(&chrome);
    if !problems.is_empty() {
        return Err(io::Error::other(format!("the page reported: {problems:#?}")));
    }
    if clip.record.frames != cli.frames as usize {
        return Err(io::Error::other(format!("the clip decodes to {} frames, not {}", clip.record.frames, cli.frames)));
    }
    let speed = clip.gpu_ms.as_deref().and_then(|ms| gallery::speed(ms, cli.frames, clip.canvas, &drawn_on, &browser));
    let filmed = gallery::Filmed { temporal: clip.record, speed };
    let writing = Instant::now();
    fs::write(&cli.video, &clip.video)?;
    fs::write(&cli.record, format!("{}\n", serde_json::to_string_pretty(&filmed)?))?;
    for ((_, path), (_, png)) in stills.iter().zip(&clip.stills) {
        fs::write(path, png)?;
    }
    let written = writing.elapsed().as_secs_f64();

    // From the first frame drawn to the file put together.
    let filming: f64 = clip.phases.iter().skip(clip.loading).take(clip.filming).map(|(_, seconds)| seconds).sum();
    let loading: f64 = started + clip.phases.iter().take(clip.loading).map(|(_, seconds)| seconds).sum::<f64>();
    println!(
        "{} frames in {:.1} s: {loading:.1} s loading, then {filming:.1} s filming, {:.0} frames a second (played at {}); {:.1} MB, {} {} at quantiser {}, on {}",
        cli.frames,
        start.elapsed().as_secs_f64(),
        cli.frames as f64 / filming.max(1e-9),
        cli.rate,
        clip.video.len() as f64 / 1e6,
        encoding.codec,
        encoding.latency,
        encoding.quantizer,
        drawn_on,
    );
    match &filmed.speed {
        Some(speed) => println!("{speed}"),
        None => println!("the GPU's time is not measured: this browser's WebGPU has no timestamp-query"),
    }
    let phases = [("the server and Chrome started".to_string(), started)]
        .into_iter()
        .chain(clip.phases)
        .chain([("the clip and its record written".to_string(), written)]);
    for (name, seconds) in phases {
        println!("{seconds:>8.2} s  {name}");
    }
    println!("encoders offered: {}", clip.encoders);
    Ok(())
}
