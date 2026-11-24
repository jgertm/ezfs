//! Draws the gallery's scenes and saves the pictures.

use std::path::PathBuf;
use std::{env, fs, io};

use clap::Parser;

/// Draw the gallery's scenes in headless Chrome and save them as PNG
/// files, with an index.html to look at them.
#[derive(Parser)]
struct Cli {
    /// Directory to write to. Defaults to gallery/reference in the
    /// workspace, which holds the pictures the reference test compares
    /// against.
    #[arg(long)]
    out: Option<PathBuf>,

    /// Draw only the scenes with these names.
    #[arg(long)]
    only: Vec<String>,

    /// Print everything the page wrote to its console.
    #[arg(long)]
    console: bool,

    /// Draw in a Chrome without WebGPU, where the page falls back to
    /// WebGL2. Needs --out: the reference pictures are WebGPU's.
    #[arg(long, requires = "out")]
    webgl2: bool,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let out = match cli.out {
        Some(out) => out,
        None => PathBuf::from(
            env::var_os("BUILD_WORKSPACE_DIRECTORY")
                .ok_or_else(|| io::Error::other("not under `bazel run`: give --out"))?,
        )
        .join("gallery/reference"),
    };
    fs::create_dir_all(&out)?;

    let scenes = gallery::scenes(&fs::read_to_string("gallery/scenes.toml")?)
        .map_err(io::Error::other)?;
    let server = gallery::serve()?;
    let graphics = if cli.webgl2 {
        browser::Graphics::WebGl2
    } else {
        browser::Graphics::WebGpu
    };
    let mut chrome = browser::Chrome::launch(gallery::WIDTH, gallery::HEIGHT, graphics)?;
    for scene in scenes
        .iter()
        .filter(|scene| cli.only.is_empty() || cli.only.contains(&scene.name))
    {
        let picture = gallery::draw(&mut chrome, &server, scene)?;
        fs::write(out.join(format!("{}.png", scene.name)), &picture.png)?;
        println!(
            "{:<24} {:>6.1} s  {:>5}k triangles  {:>4} draws  {:>4} MiB  {}",
            scene.name,
            picture.seconds,
            picture.triangles / 1000,
            picture.draw_calls,
            picture.memory_mib,
            picture.backend
        );
    }
    if cli.console {
        for line in &chrome.console {
            println!("console: {line}");
        }
    }
    for problem in gallery::problems(&chrome) {
        eprintln!("console: {problem}");
    }
    fs::write(out.join("index.html"), gallery::index_html(&scenes))?;
    println!("{}", out.join("index.html").display());
    Ok(())
}
