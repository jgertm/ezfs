//! Draws one scene: run by the rules in `defs.bzl`, and by hand to look
//! at a view that is not in the gallery.

use std::path::PathBuf;
use std::time::Instant;
use std::{fs, io};

use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, ValueEnum)]
enum Graphics {
    Webgpu,
    Webgl2,
}

#[derive(Clone, Copy, ValueEnum)]
enum Renderer {
    Software,
    Gpu,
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

    /// What draws: SwiftShader on the CPU, here, or the GPU, which is
    /// only on the GPU worker. The build gives `--//gallery:renderer`.
    #[arg(long, value_enum, default_value = "software")]
    renderer: Renderer,

    /// The picture's width, pixels. The gallery's is in defs.bzl.
    #[arg(long, default_value_t = 1280)]
    width: u32,

    /// The picture's height, pixels.
    #[arg(long, default_value_t = 720)]
    height: u32,

    /// Where to write the PNG.
    #[arg(long)]
    out: PathBuf,

    /// Where to write what drawing took and what drew it: a
    /// `gallery::Drawn` as JSON.
    #[arg(long)]
    counts: Option<PathBuf>,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let graphics = match cli.graphics {
        Graphics::Webgpu => browser::Graphics::WebGpu,
        Graphics::Webgl2 => browser::Graphics::WebGl2,
    };
    let renderer = match cli.renderer {
        Renderer::Software => browser::Renderer::Software,
        Renderer::Gpu => browser::Renderer::Gpu,
    };
    let start = Instant::now();
    let server = gallery::serve(&cli.server, &[])?;
    let served = start.elapsed().as_secs_f64();
    let mut chrome = browser::Chrome::launch(cli.width, cli.height, graphics, renderer)?;
    let launched = start.elapsed().as_secs_f64() - served;
    let gpu = chrome.gpu()?;
    // Chrome falls back to a software Vulkan, quietly, when the GPU's
    // driver does not load: a picture from that is not a GPU's.
    let software = ["SwiftShader", "llvmpipe", "lavapipe"];
    if renderer == browser::Renderer::Gpu && software.iter().any(|name| gpu.device.contains(name)) {
        return Err(io::Error::other(format!(
            "asked for the GPU, Chrome drew on {} ({}): the worker's Vulkan driver did not load",
            gpu.device, gpu.driver
        )));
    }
    let picture = gallery::draw(&mut chrome, &server, &cli.query)?;
    let problems = gallery::problems(&chrome);
    if !problems.is_empty() {
        return Err(io::Error::other(format!("the page reported: {problems:#?}")));
    }
    fs::write(&cli.out, &picture.png)?;
    let counts = &picture.counts;
    let drawn_on = gallery::DrawnOn::new(renderer, &gpu);
    if let Some(file) = &cli.counts {
        // Nothing that varies from run to run goes in here: the file is
        // a build output.
        let drawn = gallery::Drawn { counts: counts.clone(), drawn_on: drawn_on.clone() };
        fs::write(file, format!("{}\n", serde_json::to_string_pretty(&drawn)?))?;
    }
    println!(
        "{:.1} s, {}k triangles, {} draws, {} MiB, {}, on {drawn_on}",
        picture.seconds,
        counts.triangles() / 1000,
        counts.draw_calls(),
        counts.memory_mib,
        counts.backend
    );
    let phases: Vec<String> = [("server", served), ("Chrome until DevTools answers", launched)]
        .into_iter()
        .chain(picture.phases.iter().copied())
        .map(|(name, seconds)| format!("{name} {seconds:.2} s"))
        .collect();
    println!("{}", phases.join(", "));
    Ok(())
}
