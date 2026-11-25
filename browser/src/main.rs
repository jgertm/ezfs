//! Loads a page in the pinned headless Chrome and saves a picture of it.

use std::path::PathBuf;
use std::time::Duration;
use std::{fs, io};

use clap::Parser;

/// Load a page in headless Chrome and save a screenshot.
#[derive(Parser)]
struct Cli {
    /// The page to load.
    url: String,

    /// Where to write the PNG.
    out: PathBuf,

    /// A JavaScript expression; the picture is taken once it is truthy.
    #[arg(long, default_value = "document.readyState === 'complete'")]
    until: String,

    /// Seconds to wait for `--until`.
    #[arg(long, default_value_t = 300)]
    limit: u64,

    /// Window width in pixels.
    #[arg(long, default_value_t = 1280)]
    width: u32,

    /// Window height in pixels.
    #[arg(long, default_value_t = 720)]
    height: u32,

    /// A JavaScript expression to print the value of, after `--until`.
    #[arg(long)]
    print: Option<String>,

    /// Start Chrome without WebGPU, so that the page has only WebGL2.
    #[arg(long)]
    webgl2: bool,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let graphics = if cli.webgl2 {
        browser::Graphics::WebGl2
    } else {
        browser::Graphics::WebGpu
    };
    // By hand, on this machine: the GPU renderer is only for the GPU worker.
    let mut chrome = browser::Chrome::launch(cli.width, cli.height, graphics, browser::Renderer::Software)?;
    chrome.open(&cli.url)?;
    let waited = chrome.wait_for(&cli.until, Duration::from_secs(cli.limit));
    for line in &chrome.console {
        eprintln!("console: {line}");
    }
    waited?;
    if let Some(expression) = &cli.print {
        println!("{}", chrome.evaluate(expression)?);
    }
    fs::write(&cli.out, chrome.screenshot()?)
}
