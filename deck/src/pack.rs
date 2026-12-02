//! Packs the Steam Deck bundle (README, "Steam Deck") into one tar, from
//! the manifest `deck_layout` writes (deck/bundle.bzl):
//!
//! ```json
//! {
//!   "files": [{"path": "flightsim-deck/flightsim", "src": "bazel-out/…/launcher", "short": "deck/launcher"}, …],
//!   "libs": ["external/…/usr/lib/x86_64-linux-gnu/libnss3.so", …]
//! }
//! ```
//!
//! Each of `files` goes to its `path`, a directory's files under it.
//! Each of `libs` that is a shared
//! object goes to `flightsim-deck/lib/<its soname>`, once: Debian's
//! packages hold a library under its full version and a link to it by
//! its soname, which Bazel gives as two files. A file is executable in
//! the tar if it is executable here.
//!
//! The tar is plain, uncompressed: the site's data, nearly all of it, is
//! compressed already. Every entry is owned by root, dated
//! `MTIME`, in the manifest's order, so the same inputs make the same
//! tar.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufWriter};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use clap::Parser;
use serde_json::Value;

#[derive(Parser)]
#[command(about = "Packs the Steam Deck bundle into a tar")]
struct Cli {
    /// The manifest, as deck/bundle.bzl writes it
    #[arg(long)]
    manifest: PathBuf,
    /// The tar to write
    #[arg(long)]
    out: PathBuf,
}

/// 2026-01-01T00:00:00Z: the date of every entry.
const MTIME: u64 = 1_767_225_600;

/// The directory every entry is in.
const TOP: &str = "flightsim-deck";

/// A shared object's soname: none for a file that is not one.
fn soname(bytes: &[u8]) -> Option<String> {
    match goblin::elf::Elf::parse(bytes) {
        Ok(elf) => elf.soname.map(str::to_string),
        Err(_) => None,
    }
}

fn add(tar: &mut tar::Builder<impl io::Write>, path: &str, size: u64, content: impl io::Read, executable: bool) -> io::Result<()> {
    let mut header = tar::Header::new_gnu();
    header.set_size(size);
    header.set_mode(if executable { 0o755 } else { 0o644 });
    header.set_mtime(MTIME);
    header.set_uid(0);
    header.set_gid(0);
    header.set_entry_type(tar::EntryType::Regular);
    tar.append_data(&mut header, path, content)
}

/// Adds the file `src` at `path`, or a directory's files under it (a
/// Bazel tree artifact) in the order of their names; returns the bytes
/// added.
fn add_tree(tar: &mut tar::Builder<impl io::Write>, path: &str, src: &Path) -> io::Result<u64> {
    let metadata = fs::metadata(src).map_err(|e| io::Error::other(format!("{}: {e}", src.display())))?;
    if metadata.is_dir() {
        let mut names: Vec<_> = fs::read_dir(src)?.map(|entry| Ok(entry?.file_name())).collect::<io::Result<_>>()?;
        names.sort();
        let mut written = 0;
        for name in names {
            written += add_tree(tar, &format!("{path}/{}", name.to_string_lossy()), &src.join(&name))?;
        }
        return Ok(written);
    }
    add(tar, path, metadata.len(), fs::File::open(src)?, metadata.permissions().mode() & 0o111 != 0)?;
    Ok(metadata.len())
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let manifest: Value = serde_json::from_slice(&fs::read(&cli.manifest)?).map_err(io::Error::other)?;
    let mut tar = tar::Builder::new(BufWriter::with_capacity(1 << 20, fs::File::create(&cli.out)?));
    laps::lap("start");

    let mut written = 0u64;
    for file in manifest["files"].as_array().into_iter().flatten() {
        let (Some(path), Some(src)) = (file["path"].as_str(), file["src"].as_str()) else {
            return Err(io::Error::other(format!("a file without its path or src: {file}")));
        };
        written += add_tree(&mut tar, path, Path::new(src))?;
    }
    laps::lap("files");

    // By soname, the first of each: the full version and its link are
    // the same bytes.
    let mut libs = BTreeMap::new();
    for src in manifest["libs"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let bytes = fs::read(src).map_err(|e| io::Error::other(format!("{src}: {e}")))?;
        if let Some(name) = soname(&bytes) {
            libs.entry(name).or_insert(bytes);
        }
    }
    for (name, bytes) in &libs {
        add(&mut tar, &format!("{TOP}/lib/{name}"), bytes.len() as u64, bytes.as_slice(), false)?;
        written += bytes.len() as u64;
    }
    laps::lap("libraries");

    tar.into_inner()?.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    laps::lap("written");
    eprintln!("{}: {} MB, {} libraries", cli.out.display(), written >> 20, libs.len());
    Ok(())
}
