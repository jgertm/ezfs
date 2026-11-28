//! Draws one scene: run by the rules in `defs.bzl`, and by hand to look
//! at a view that is not in the gallery.

use std::path::PathBuf;
use std::time::Instant;
use std::{fs, io};

use clap::{Parser, ValueEnum};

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

    /// Load the scene a second time under Chrome's sampling profiler and
    /// print the functions the page's CPU time went to: for finding
    /// what makes a scene slow to load.
    #[arg(long)]
    profile: bool,
}

/// Whether every pixel of a PNG is the same colour.
fn flat(png: &[u8]) -> bool {
    gallery::pixels(png).is_ok_and(|(_, pixels)| pixels.windows(2).all(|pair| pair[0] == pair[1]))
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let renderer = match cli.renderer {
        Renderer::Software => browser::Renderer::Software,
        Renderer::Gpu => browser::Renderer::Gpu,
    };
    let start = Instant::now();
    let server = gallery::serve(&cli.server, &[])?;
    let served = start.elapsed().as_secs_f64();
    let (mut chrome, gpu) = gallery::launch(cli.width, cli.height, renderer)?;
    let launched = start.elapsed().as_secs_f64() - served;
    // Under the sampling profiler if asked: where a load's CPU time
    // goes, in a Chrome that has loaded nothing yet, as every scene's
    // and every test's is.
    if cli.profile {
        chrome.devtools("Profiler.enable", serde_json::json!({}))?;
        chrome.devtools("Profiler.setSamplingInterval", serde_json::json!({"interval": 1000}))?;
        chrome.devtools("Profiler.start", serde_json::json!({}))?;
    }
    let picture = gallery::draw(&mut chrome, &server, &cli.query)?;
    let profile = if cli.profile { Some(chrome.devtools("Profiler.stop", serde_json::json!({}))?) } else { None };
    // A picture of one colour is no picture, and must not become an
    // output: it fails here, with what Chrome and the page said.
    if flat(&picture.png) {
        let said: Vec<&String> = gallery::problems(&chrome);
        return Err(io::Error::other(format!(
            "the picture is all of one colour. The page reported: {said:#?}\nphases: {:?}\ncounts: {:?}",
            picture.phases, picture.counts
        )));
    }
    if let Some(profile) = profile {
        eprintln!("the load: {:?}", picture.phases);
        let mut by_name: std::collections::BTreeMap<String, u64> = Default::default();
        let mut total = 0;
        for node in profile["profile"]["nodes"].as_array().into_iter().flatten() {
            let frame = &node["callFrame"];
            let url = frame["url"].as_str().unwrap_or("");
            let name = format!("{} [{}]", frame["functionName"].as_str().unwrap_or(""), url.rsplit('/').next().unwrap_or(""));
            let hits = node["hitCount"].as_u64().unwrap_or(0);
            *by_name.entry(name).or_default() += hits;
            total += hits;
        }
        let mut top: Vec<_> = by_name.into_iter().collect();
        top.sort_by_key(|(_, hits)| std::cmp::Reverse(*hits));
        eprintln!("{total} ms sampled");
        for (name, hits) in top.iter().take(45) {
            eprintln!("  {hits:>6} ms {}", name.chars().take(110).collect::<String>());
        }
    }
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
