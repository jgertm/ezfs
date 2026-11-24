//! Draws one scene: run by the rules in `defs.bzl`, and by hand to look
//! at a view that is not in the gallery.

use std::path::PathBuf;
use std::{fs, io};

use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, ValueEnum)]
enum Graphics {
    Webgpu,
    Webgl2,
}

/// Draw one scene in headless Chrome and save its picture.
#[derive(Parser)]
struct Cli {
    /// The dev server's executable, with its runfiles beside it.
    #[arg(long)]
    server: PathBuf,

    /// The page's query string, from its `?` on: see app/src/start.rs.
    #[arg(long)]
    query: String,

    /// What the browser offers the page: WebGPU, or WebGL2 alone.
    #[arg(long, value_enum, default_value = "webgpu")]
    graphics: Graphics,

    /// The picture's width, pixels. The gallery's is in defs.bzl.
    #[arg(long, default_value_t = 1280)]
    width: u32,

    /// The picture's height, pixels.
    #[arg(long, default_value_t = 720)]
    height: u32,

    /// Where to write the PNG.
    #[arg(long)]
    out: PathBuf,

    /// Where to write what drawing took: a `perf::Counts` as JSON.
    #[arg(long)]
    counts: Option<PathBuf>,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let graphics = match cli.graphics {
        Graphics::Webgpu => browser::Graphics::WebGpu,
        Graphics::Webgl2 => browser::Graphics::WebGl2,
    };
    let server = gallery::serve(&cli.server, &[])?;
    let mut chrome = browser::Chrome::launch(cli.width, cli.height, graphics)?;
    let picture = gallery::draw(&mut chrome, &server, &cli.query)?;
    let problems = gallery::problems(&chrome);
    if !problems.is_empty() {
        return Err(io::Error::other(format!("the page reported: {problems:#?}")));
    }
    fs::write(&cli.out, &picture.png)?;
    let counts = &picture.counts;
    if let Some(file) = &cli.counts {
        // Nothing that varies from run to run goes in here: the file is
        // a build output.
        fs::write(file, format!("{}\n", serde_json::to_string_pretty(counts)?))?;
    }
    println!(
        "{:.1} s, {}k triangles, {} draws, {} MiB, {}",
        picture.seconds,
        counts.triangles() / 1000,
        counts.draw_calls(),
        counts.memory_mib,
        counts.backend
    );
    Ok(())
}
