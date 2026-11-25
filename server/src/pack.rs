//! Packs many files into a few: run by `site_pack` in `server/defs.bzl`.
//!
//! A pack is two files. `<name>.<n>.pack` is the files' contents one after
//! another, nothing between them. `<name>.<n>.pack.json` says where each is:
//!
//!     {"pack": "terrain.0.pack",                       the pack, beside this
//!      "files": {"assets/terrain/world/3/0/0.ter":     a path as the page asks for it
//!                [0, 51234], ...}}                     its offset and length, bytes
//!
//! The server serves the files at their paths from the pack
//! (`server/src/main.rs`, `Packs`). The point is the number of files: a
//! build action that has the terrain as input has 56,000 files of it,
//! and every one of them is a request when the action runs remotely.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;

use clap::Parser;

/// Pack the files listed in a file into a given number of packs of about
/// equal size, in the order of their paths.
#[derive(Parser)]
struct Cli {
    /// A file of lines `<path as served>\t<path to read>`.
    #[arg(long)]
    files: PathBuf,

    /// The packs to write, `<n>` in each replaced by its number.
    #[arg(long)]
    pack: Vec<PathBuf>,

    /// Their indexes, in the same order.
    #[arg(long)]
    index: Vec<PathBuf>,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    if cli.pack.len() != cli.index.len() || cli.pack.is_empty() {
        return Err(io::Error::other("as many --index as --pack, and at least one"));
    }
    let list = fs::read_to_string(&cli.files)?;
    let mut files: Vec<(&str, &str, u64)> = Vec::new();
    for line in list.lines().filter(|line| !line.is_empty()) {
        let (served, read) = line.split_once('\t').ok_or_else(|| io::Error::other(format!("not a pair: {line}")))?;
        files.push((served, read, fs::metadata(read)?.len()));
    }
    files.sort();
    files.dedup_by(|a, b| a.0 == b.0);
    let total: u64 = files.iter().map(|file| file.2).sum();
    let share = total.div_ceil(cli.pack.len() as u64).max(1);

    let mut files = files.into_iter().peekable();
    for (n, (pack, index)) in cli.pack.iter().zip(&cli.index).enumerate() {
        let mut out = BufWriter::new(File::create(pack)?);
        let mut entries = BTreeMap::new();
        let mut offset = 0u64;
        let last = n + 1 == cli.pack.len();
        while let Some(&(served, read, length)) = files.peek() {
            if !last && offset > 0 && offset + length > share {
                break;
            }
            io::copy(&mut File::open(read)?, &mut out)?;
            entries.insert(served.to_string(), (offset, length));
            offset += length;
            files.next();
        }
        out.flush()?;
        let name = pack.file_name().and_then(|name| name.to_str()).unwrap_or("").to_string();
        let json = serde_json::json!({"pack": name, "files": entries});
        fs::write(index, format!("{json}\n"))?;
    }
    Ok(())
}
