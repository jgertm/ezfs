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

    /// Where to write the PNG.
    #[arg(long)]
    out: PathBuf,

    /// Where to write what drawing took, as JSON.
    #[arg(long)]
    stats: Option<PathBuf>,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let graphics = match cli.graphics {
        Graphics::Webgpu => browser::Graphics::WebGpu,
        Graphics::Webgl2 => browser::Graphics::WebGl2,
    };
    let server = gallery::serve(&cli.server)?;
    let mut chrome = browser::Chrome::launch(gallery::WIDTH, gallery::HEIGHT, graphics)?;
    let picture = gallery::draw(&mut chrome, &server, &cli.query)?;
    let problems = gallery::problems(&chrome);
    if !problems.is_empty() {
        return Err(io::Error::other(format!("the page reported: {problems:#?}")));
    }
    fs::write(&cli.out, &picture.png)?;
    if let Some(stats) = &cli.stats {
        // Nothing that varies from run to run goes in here: the file is
        // a build output.
        let record = serde_json::json!({
            "backend": picture.backend,
            "triangles": picture.triangles,
            "draw_calls": picture.draw_calls,
            "memory_mib": picture.memory_mib,
        });
        fs::write(stats, format!("{record:#}\n"))?;
    }
    println!(
        "{:.1} s, {}k triangles, {} draws, {} MiB, {}",
        picture.seconds,
        picture.triangles / 1000,
        picture.draw_calls,
        picture.memory_mib,
        picture.backend
    );
    Ok(())
}
