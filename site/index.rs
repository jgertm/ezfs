//! Writes the index of a site's tars (`site::index`): where each file
//! is in which tar. A program that serves the site reads the index and
//! does not read 900 tars' headers each time it starts.

use std::path::PathBuf;

use clap::Parser;

#[derive(Parser)]
struct Cli {
    /// The index to write.
    #[arg(long)]
    out: PathBuf,
    /// The tars to read.
    #[arg(long, num_args = 1..)]
    read: Vec<PathBuf>,
    /// The path of each tar from the site's root, in the same order.
    #[arg(long = "as", num_args = 1..)]
    paths: Vec<String>,
}

fn main() -> std::io::Result<()> {
    let cli = Cli::parse();
    if cli.read.len() != cli.paths.len() {
        return Err(std::io::Error::other(format!("{} tars to read, {} paths", cli.read.len(), cli.paths.len())));
    }
    let tars: Vec<_> = cli.read.into_iter().zip(cli.paths).collect();
    std::fs::write(&cli.out, site::index(&tars)?)
}
