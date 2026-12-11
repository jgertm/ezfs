//! Writes the device classes of `render::memory::TARGETS` as JSON, for
//! the gallery's scene tests (gallery/README.md, "Costs").

use std::path::PathBuf;

use clap::Parser;

/// Write each device class's name, GPU memory and benchmark names.
#[derive(Parser)]
struct Cli {
    /// Where to write the JSON.
    #[arg(long)]
    out: PathBuf,
}

fn main() -> std::io::Result<()> {
    let cli = Cli::parse();
    let targets: Vec<serde_json::Value> = render::memory::TARGETS
        .iter()
        .map(|target| serde_json::json!({ "name": target.name, "memory_mib": target.memory >> 20, "adapters": target.adapters }))
        .collect();
    std::fs::write(&cli.out, format!("{}\n", serde_json::to_string_pretty(&targets)?))
}
