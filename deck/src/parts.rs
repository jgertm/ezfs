//! Packs the Steam Deck download (README, "The Deck download"): the
//! native program's archive, as `native_layout` lays it out, in parts
//! a Deck fetches what it lacks of, by digest.
//!
//! A part is a tar of some of the files, gzipped where that saves, its
//! bytes cut into chunks of at most `--chunk-bytes`. Each chunk is an
//! object of the data bucket named by its digest, as the site's data is
//! (deploy/src/release.rs, `object_key`): `<label>/deck/<part>.<n>`, and
//! never changes; a build that changes one file changes the parts that
//! hold it and no others. The files are grouped by directory: a file of
//! `--big-bytes` or more is a part alone, and the others are a part a
//! directory, a directory with more than `--group-bytes` split by the
//! directories in it. Larger than `--chunk-bytes`, a part is not
//! compressed (the terrain's and the land's tars, compressed inside).
//!
//! Writes `<out>/site/manifest.json`, what the installer reads (format
//! below), the site's other files of the download beside it, and the
//! chunks in `<out>/objects/`, named `deck/<part>.<n>` without their
//! label: the release (deploy/src/release.rs, `deck`) names them.
//!
//! ```json
//! {"format": 1, "version": "<16 hex>", "program": "ezfs-native", "data": "https://data.ezfs.fly",
//!  "installer": {"path": "ezfs-deck.py", "sha256": "…", "size": 41000},
//!  "unpacked": 2537000000, "download": 2390000000,
//!  "parts": [{"name": "site-_main-assets-roads", "sha256": "…", "size": 1234,
//!             "unpacked": 1200, "gzip": false, "files": ["site/_main/assets/roads/roads.json", …],
//!             "chunks": [{"key": "0123456789abcdef/deck/site-_main-assets-roads.0", "sha256": "…", "size": 1234}]}]}
//! ```
//!
//! `version` is the start of the SHA-256 of the parts' digests and the
//! installer's: the same files make the same version.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use clap::Parser;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Parser)]
#[command(about = "Packs the Steam Deck download: parts by digest, and the manifest that names them")]
struct Cli {
    /// The archive's layout, as native_layout writes it (native/defs.bzl)
    #[arg(long)]
    layout: PathBuf,
    /// More files for the archive, as `<path>=<file>`: the path under
    /// the archive's top
    #[arg(long)]
    add: Vec<String>,
    /// The site's files of the download, as `<name>=<file>`: the page,
    /// the installer
    #[arg(long)]
    site: Vec<String>,
    /// The installer, which the manifest names by its digest: one of
    /// `--site`'s names
    #[arg(long)]
    installer: String,
    /// Where the chunks are fetched from: the data origin
    #[arg(long)]
    data_origin: String,
    /// The program, under the top
    #[arg(long, default_value = "ezfs-native")]
    program: String,
    #[arg(long, default_value_t = 64 << 20)]
    chunk_bytes: u64,
    #[arg(long, default_value_t = 16 << 20)]
    big_bytes: u64,
    #[arg(long, default_value_t = 64 << 20)]
    group_bytes: u64,
    /// Paths under the top left out: what the archive has and the
    /// program never reads (the page's own code)
    #[arg(long)]
    exclude: Vec<String>,
    /// The directory to write
    #[arg(long)]
    out: PathBuf,
}

/// The objects' prefix under their label: what the bucket holds the
/// download's chunks under.
const PREFIX: &str = "deck/";

/// 2026-01-01T00:00:00Z: every entry's date, so that the same files
/// make the same part.
const MTIME: u64 = 1_767_225_600;

/// A file of the archive: its path under the top, where it is here, its
/// size and whether it is executable.
#[derive(Clone, Debug)]
struct File {
    path: String,
    src: PathBuf,
    size: u64,
    executable: bool,
}

fn io_error(what: impl std::fmt::Display, e: impl std::fmt::Display) -> io::Error {
    io::Error::other(format!("{what}: {e}"))
}

/// The file at `src`, or a directory's files under `path`.
fn expand(path: &str, src: &Path, into: &mut Vec<File>) -> io::Result<()> {
    let metadata = fs::metadata(src).map_err(|e| io_error(src.display(), e))?;
    if metadata.is_dir() {
        let mut names: Vec<_> = fs::read_dir(src)?.map(|e| Ok(e?.file_name())).collect::<io::Result<_>>()?;
        names.sort();
        for name in names {
            expand(&format!("{path}/{}", name.to_string_lossy()), &src.join(&name), into)?;
        }
        return Ok(());
    }
    into.push(File { path: path.into(), src: src.into(), size: metadata.len(), executable: metadata.permissions().mode() & 0o111 != 0 });
    Ok(())
}

/// Groups the files into parts, each named by what it holds: a big file
/// alone, the rest by directory (module comment).
fn group(files: &[File], big: u64, limit: u64) -> Vec<(String, Vec<File>)> {
    let mut parts = vec![];
    let (alone, rest): (Vec<&File>, Vec<&File>) = files.iter().partition(|f| f.size >= big);
    for file in alone {
        parts.push((file.path.clone(), vec![file.clone()]));
    }
    split("", &rest, limit, &mut parts);
    parts.sort_by(|a, b| a.0.cmp(&b.0));
    parts
}

/// The files under `prefix`, one part if they fit `limit`, else the
/// files directly in it and a part or more for each directory.
fn split(prefix: &str, files: &[&File], limit: u64, parts: &mut Vec<(String, Vec<File>)>) {
    if files.is_empty() {
        return;
    }
    let total: u64 = files.iter().map(|f| f.size).sum();
    let name = if prefix.is_empty() { "top".to_string() } else { prefix.trim_end_matches('/').to_string() };
    if total <= limit {
        parts.push((name, files.iter().map(|&f| f.clone()).collect()));
        return;
    }
    let mut here = vec![];
    let mut below: BTreeMap<&str, Vec<&File>> = BTreeMap::new();
    for &file in files {
        let rest = &file.path[prefix.len()..];
        match rest.split_once('/') {
            Some((dir, _)) => below.entry(dir).or_default().push(file),
            None => here.push(file),
        }
    }
    // Files of one directory too many for a part: runs of them, in the
    // order of their names.
    let mut run = vec![];
    let mut run_bytes = 0;
    let mut n = 0;
    for file in here {
        if run_bytes + file.size > limit && !run.is_empty() {
            parts.push((format!("{name}/{n}"), std::mem::take(&mut run)));
            run_bytes = 0;
            n += 1;
        }
        run_bytes += file.size;
        run.push(file.clone());
    }
    if !run.is_empty() {
        parts.push((if n == 0 { format!("{name}/") } else { format!("{name}/{n}") }, run));
    }
    for (dir, files) in below {
        split(&format!("{prefix}{dir}/"), &files, limit, parts);
    }
}

/// A part's name as an object's: its path, `/` as `-`, and what a URL
/// would have to escape as `_`.
fn object_name(name: &str) -> String {
    name.trim_end_matches('/')
        .chars()
        .map(|c| match c {
            '/' => '-',
            c if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' => c,
            _ => '_',
        })
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes a part's bytes as chunks of at most `limit`, hashing each and
/// the whole.
struct Chunks {
    dir: PathBuf,
    name: String,
    limit: u64,
    whole: Sha256,
    size: u64,
    current: Option<(fs::File, Sha256, u64)>,
    done: Vec<(String, String, u64)>,
}

impl Chunks {
    fn new(dir: &Path, name: &str, limit: u64) -> Chunks {
        Chunks { dir: dir.into(), name: name.into(), limit, whole: Sha256::new(), size: 0, current: None, done: vec![] }
    }

    fn close(&mut self) -> io::Result<()> {
        if let Some((file, hash, size)) = self.current.take() {
            file.sync_all()?;
            let file_name = format!("{}.{}", self.name, self.done.len());
            self.done.push((file_name, hex(&hash.finalize()), size));
        }
        Ok(())
    }

    /// The part's SHA-256 and size, and each chunk's file name, SHA-256
    /// and size.
    fn finish(mut self) -> io::Result<(String, u64, Vec<(String, String, u64)>)> {
        self.close()?;
        Ok((hex(&self.whole.finalize()), self.size, self.done))
    }
}

impl Write for Chunks {
    fn write(&mut self, mut bytes: &[u8]) -> io::Result<usize> {
        let written = bytes.len();
        self.whole.update(bytes);
        self.size += bytes.len() as u64;
        while !bytes.is_empty() {
            if self.current.as_ref().is_some_and(|(_, _, size)| *size == self.limit) {
                self.close()?;
            }
            if self.current.is_none() {
                let path = self.dir.join(format!("{}.{}", self.name, self.done.len()));
                self.current = Some((fs::File::create(&path).map_err(|e| io_error(path.display(), e))?, Sha256::new(), 0));
            }
            let (file, hash, size) = self.current.as_mut().expect("opened");
            let take = (self.limit - *size).min(bytes.len() as u64) as usize;
            file.write_all(&bytes[..take])?;
            hash.update(&bytes[..take]);
            *size += take as u64;
            bytes = &bytes[take..];
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A tar of `files` written to `to`, their paths under the top, owned by
/// root, dated `MTIME`.
fn tar(files: &[File], to: impl Write) -> io::Result<()> {
    let mut tar = tar::Builder::new(to);
    for file in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(file.size);
        header.set_mode(if file.executable { 0o755 } else { 0o644 });
        header.set_mtime(MTIME);
        header.set_uid(0);
        header.set_gid(0);
        header.set_entry_type(tar::EntryType::Regular);
        let content = fs::File::open(&file.src).map_err(|e| io_error(file.src.display(), e))?;
        tar.append_data(&mut header, &file.path, io::BufReader::with_capacity(1 << 20, content.take(file.size)))?;
    }
    tar.into_inner()?.flush()
}

/// The CRC-32 gzip's trailer has (ISO 3309, as zlib's `crc32`).
fn crc32(bytes: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        std::array::from_fn(|n| {
            let mut c = n as u32;
            for _ in 0..8 {
                c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            c
        })
    });
    !bytes.iter().fold(!0u32, |c, &b| table[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8))
}

/// `bytes` as a gzip member (RFC 1952), deflated at miniz's best: what
/// Python's `tarfile` opens as `r:gz` on the Deck.
fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 2, 3];
    out.extend(miniz_oxide::deflate::compress_to_vec(bytes, 9));
    out.extend(crc32(bytes).to_le_bytes());
    out.extend((bytes.len() as u32).to_le_bytes());
    out
}

/// A part packed into chunks: its manifest's entry.
fn pack(name: &str, files: &[File], objects: &Path, chunk: u64) -> io::Result<Value> {
    let object = object_name(name);
    let total: u64 = files.iter().map(|f| f.size).sum();
    let mut chunks = Chunks::new(objects, &object, chunk);
    // Gzipped where it fits a chunk and saves a tenth: not the tars of
    // tiles compressed already.
    let gzipped = if total <= chunk {
        let mut plain = vec![];
        tar(files, &mut plain)?;
        let packed = gzip(&plain);
        if (packed.len() as f64) < plain.len() as f64 * 0.9 {
            chunks.write_all(&packed)?;
            true
        } else {
            chunks.write_all(&plain)?;
            false
        }
    } else {
        tar(files, io::BufWriter::with_capacity(1 << 20, &mut chunks))?;
        false
    };
    let (sha256, size, done) = chunks.finish()?;
    let chunks: Vec<Value> = done
        .into_iter()
        .map(|(file, sha, size)| json!({"key": format!("{}/{PREFIX}{file}", &sha[..16]), "sha256": sha, "size": size}))
        .collect();
    Ok(json!({
        "name": object,
        "sha256": sha256,
        "size": size,
        "unpacked": total,
        "gzip": gzipped,
        "files": files.iter().map(|f| f.path.clone()).collect::<Vec<_>>(),
        "chunks": chunks,
    }))
}

fn pair(arg: &str) -> io::Result<(&str, &Path)> {
    arg.split_once('=').map(|(a, b)| (a, Path::new(b))).ok_or_else(|| io::Error::other(format!("{arg}: not <name>=<file>")))
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let layout: Value = serde_json::from_slice(&fs::read(&cli.layout)?).map_err(io::Error::other)?;
    let mut files = vec![];
    for entry in layout["files"].as_array().into_iter().flatten() {
        let (Some(path), Some(src)) = (entry["path"].as_str(), entry["src"].as_str()) else {
            return Err(io::Error::other(format!("a file without its path or src: {entry}")));
        };
        // Under the top, which the install's own directory replaces.
        let path = path.split_once('/').map_or(path, |(_, rest)| rest);
        expand(path, Path::new(src), &mut files)?;
    }
    for add in &cli.add {
        let (path, src) = pair(add)?;
        expand(path, src, &mut files)?;
    }
    let before = files.len();
    files.retain(|f| !cli.exclude.iter().any(|e| f.path.starts_with(e.as_str())));
    if !cli.exclude.is_empty() && files.len() == before {
        return Err(io::Error::other("--exclude left nothing out: are its paths the archive's?"));
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    if let Some(twice) = files.windows(2).find(|w| w[0].path == w[1].path) {
        return Err(io::Error::other(format!("{}: twice in the archive", twice[0].path)));
    }
    if !files.iter().any(|f| f.path == cli.program && f.executable) {
        return Err(io::Error::other(format!("no program {} in the archive", cli.program)));
    }
    laps::lap("listed");

    let objects = cli.out.join("objects").join(PREFIX.trim_end_matches('/'));
    let site = cli.out.join("site");
    fs::create_dir_all(&objects)?;
    fs::create_dir_all(&site)?;
    let parts = group(&files, cli.big_bytes, cli.group_bytes);
    let mut names: Vec<String> = parts.iter().map(|(n, _)| object_name(n)).collect();
    names.sort();
    if let Some(twice) = names.windows(2).find(|w| w[0] == w[1]) {
        return Err(io::Error::other(format!("two parts named {}", twice[0])));
    }
    // The largest first, so that the cores finish together.
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(parts[i].1.iter().map(|f| f.size).sum::<u64>()));
    let packed = laps::parallel::map_singly(&order, |_, &i| pack(&parts[i].0, &parts[i].1, &objects, cli.chunk_bytes));
    let mut entries: Vec<(usize, Value)> = order.iter().copied().zip(packed).map(|(i, p)| p.map(|p| (i, p))).collect::<io::Result<_>>()?;
    entries.sort_by_key(|(i, _)| *i);
    let entries: Vec<Value> = entries.into_iter().map(|(_, p)| p).collect();
    laps::lap("packed");

    let mut installer = None;
    let mut site_files = vec![];
    for arg in &cli.site {
        let (name, src) = pair(arg)?;
        let bytes = fs::read(src).map_err(|e| io_error(src.display(), e))?;
        if name == cli.installer {
            installer = Some(json!({"path": name, "sha256": hex(&Sha256::digest(&bytes)), "size": bytes.len()}));
        }
        site_files.push((name.to_string(), bytes));
    }
    let installer = installer.ok_or_else(|| io::Error::other(format!("the installer {} is not among --site", cli.installer)))?;
    let mut version = Sha256::new();
    for part in &entries {
        version.update(part["sha256"].as_str().expect("a digest").as_bytes());
    }
    version.update(installer["sha256"].as_str().expect("a digest").as_bytes());
    let version = hex(&version.finalize())[..16].to_string();
    let manifest = json!({
        "format": 1,
        "version": version,
        "program": cli.program,
        "data": cli.data_origin,
        "installer": installer,
        "unpacked": files.iter().map(|f| f.size).sum::<u64>(),
        "download": entries.iter().map(|p| p["size"].as_u64().expect("a size")).sum::<u64>(),
        "parts": entries,
    });
    // The page says how large the download is.
    let size = format!("{:.1}", manifest["download"].as_u64().unwrap_or(0) as f64 / 1e9);
    for (name, bytes) in site_files {
        let bytes = if name.ends_with(".html") { String::from_utf8_lossy(&bytes).replace("{{SIZE}}", &size).into_bytes() } else { bytes };
        fs::write(site.join(&name), bytes)?;
    }
    fs::write(site.join("manifest.json"), serde_json::to_vec_pretty(&manifest).map_err(io::Error::other)?)?;
    laps::lap("written");
    eprintln!(
        "{}: version {version}, {} files in {} parts, {} MB unpacked, {} MB to download",
        cli.out.display(),
        files.len(),
        manifest["parts"].as_array().map_or(0, Vec::len),
        manifest["unpacked"].as_u64().unwrap_or(0) / 1_000_000,
        manifest["download"].as_u64().unwrap_or(0) / 1_000_000,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, size: u64) -> File {
        File { path: path.into(), src: PathBuf::new(), size, executable: false }
    }

    /// A big file is a part alone; a directory that fits is one part;
    /// one that does not is split by its directories, its own files in
    /// runs.
    #[test]
    fn grouped_by_directory() {
        let files = [
            file("ezfs-native", 20),
            file("README.txt", 1),
            file("site/a/1", 3),
            file("site/a/2", 3),
            file("site/b/x/1", 4),
            file("site/b/y/1", 4),
            file("site/b/1", 2),
            file("site/b/2", 2),
            file("site/b/3", 2),
        ];
        let parts: Vec<(String, Vec<String>)> = group(&files, 16, 5).into_iter().map(|(n, f)| (n, f.into_iter().map(|f| f.path).collect())).collect();
        let names: Vec<&str> = parts.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["ezfs-native", "site/a/0", "site/a/1", "site/b/0", "site/b/1", "site/b/x", "site/b/y", "top/"]);
        assert_eq!(parts[3].1, ["site/b/1", "site/b/2"]);
        assert_eq!(object_name("site/_main/assets/a b"), "site-_main-assets-a_b");
    }

    /// Python's zlib.crc32(b"123456789") and gzip's framing.
    #[test]
    fn gzip_member() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        let gz = gzip(b"hello hello hello");
        assert_eq!(&gz[..3], &[0x1f, 0x8b, 8]);
        assert_eq!(&gz[gz.len() - 4..], &17u32.to_le_bytes());
        assert_eq!(miniz_oxide::inflate::decompress_to_vec(&gz[10..gz.len() - 8]).unwrap(), b"hello hello hello");
    }

    /// Chunks of at most the limit, each hashed, and the whole.
    #[test]
    fn chunked() {
        let dir = std::env::temp_dir().join(format!("parts-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut chunks = Chunks::new(&dir, "p", 4);
        chunks.write_all(b"abcdefghij").unwrap();
        let (sha, size, done) = chunks.finish().unwrap();
        assert_eq!(size, 10);
        assert_eq!(sha, hex(&Sha256::digest(b"abcdefghij")));
        assert_eq!(done.iter().map(|(n, _, s)| (n.as_str(), *s)).collect::<Vec<_>>(), [("p.0", 4), ("p.1", 4), ("p.2", 2)]);
        assert_eq!(fs::read(dir.join("p.2")).unwrap(), b"ij");
        assert_eq!(done[1].1, hex(&Sha256::digest(b"efgh")));
        fs::remove_dir_all(dir).unwrap();
    }
}
