//! Chunk files and the sessions they make: README.md, "Files".

use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::ZlibEncoder;

use crate::{Header, Item, MAGIC};

/// The ending of a chunk file that is complete, and of one still
/// written; and of the mark that a chunk was sent to the server.
pub const DONE: &str = "rec";
pub const OPEN: &str = "part";
pub const SENT: &str = "sent";

/// The file name of a chunk: its number, five digits.
pub fn chunk_name(chunk: u32, ending: &str) -> String {
    format!("{chunk:05}.{ending}")
}

/// Whether a session's name is one the program makes
/// (`20261213T101500Z-1a2b`): the server takes no other.
pub fn session_name_ok(name: &str) -> bool {
    let Some((stamp, process)) = name.split_once('-') else { return false };
    stamp.len() == 16 && stamp.as_bytes()[8] == b'T' && stamp.ends_with('Z') && stamp[..8].bytes().chain(stamp[9..15].bytes()).all(|b| b.is_ascii_digit()) && !process.is_empty() && process.len() <= 16 && process.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether a chunk's file name is one the program makes (`00003.rec`).
pub fn chunk_name_ok(name: &str) -> Option<u32> {
    let number = name.strip_suffix(".rec")?;
    (number.len() == 5 && number.bytes().all(|b| b.is_ascii_digit())).then(|| number.parse().ok())?
}

/// Writes one chunk: `MAGIC`, the header, and the items, compressed.
/// Each `write` ends with a flush of the compressed stream: a program
/// that stops loses only what it had not yet given.
pub struct ChunkWriter {
    encoder: ZlibEncoder<BufWriter<File>>,
    open: PathBuf,
    done: PathBuf,
    /// The bytes given, before compression.
    pub given: u64,
}

impl ChunkWriter {
    pub fn create(dir: &Path, header: &Header) -> std::io::Result<ChunkWriter> {
        fs::create_dir_all(dir)?;
        let open = dir.join(chunk_name(header.chunk, OPEN));
        let done = dir.join(chunk_name(header.chunk, DONE));
        let mut file = BufWriter::with_capacity(64 * 1024, File::create(&open)?);
        file.write_all(MAGIC)?;
        serde_json::to_writer(&mut file, header)?;
        file.write_all(b"\n")?;
        Ok(ChunkWriter { encoder: ZlibEncoder::new(file, Compression::new(6)), open, done, given: 0 })
    }

    pub fn write(&mut self, items: &[u8]) -> std::io::Result<()> {
        self.encoder.write_all(items)?;
        self.encoder.flush()?;
        self.given += items.len() as u64;
        Ok(())
    }

    /// Ends the chunk: the file is then complete, and may be sent.
    pub fn finish(self) -> std::io::Result<PathBuf> {
        let mut file = self.encoder.finish()?;
        file.flush()?;
        drop(file);
        fs::rename(&self.open, &self.done)?;
        Ok(self.done)
    }
}

/// A chunk read: its header, its items, and whether its items ended
/// cleanly (a chunk still written, or cut short, may not).
pub struct Chunk {
    pub header: Header,
    pub items: Vec<Item>,
    pub clean: bool,
}

/// The header of a chunk file's bytes, and where its items start.
pub fn header(bytes: &[u8]) -> Result<(Header, usize), String> {
    let rest = bytes.strip_prefix(MAGIC).ok_or("not a session record")?;
    let end = rest.iter().position(|&b| b == b'\n').ok_or("no header")?;
    let header: Header = serde_json::from_slice(&rest[..end]).map_err(|e| format!("the header: {e}"))?;
    if header.format != crate::FORMAT {
        return Err(format!("format {}, not {}", header.format, crate::FORMAT));
    }
    Ok((header, MAGIC.len() + end + 1))
}

/// Reads a chunk file's bytes.
pub fn read_chunk(bytes: &[u8]) -> Result<Chunk, String> {
    let (header, at) = header(bytes)?;
    let mut decoder = flate2::read::ZlibDecoder::new(&bytes[at..]);
    let mut items = Vec::new();
    // What a stream cut short gives is kept: read until it fails.
    let mut buffer = [0u8; 64 * 1024];
    let mut ended = false;
    loop {
        match decoder.read(&mut buffer) {
            Ok(0) => {
                ended = true;
                break;
            }
            Ok(n) => items.extend_from_slice(&buffer[..n]),
            Err(_) => break,
        }
    }
    let (items, clean) = crate::decode(&items);
    Ok(Chunk { header, items, clean: clean && ended })
}

/// Reads a chunk file.
pub fn read_chunk_file(path: &Path) -> Result<Chunk, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    read_chunk(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// A chunk on disk.
#[derive(Clone, Debug)]
pub struct ChunkFile {
    pub path: PathBuf,
    pub header: Header,
    /// Complete, and not still written.
    pub done: bool,
    /// Sent to the server.
    pub sent: bool,
    pub bytes: u64,
}

/// A session on disk: its chunks in order.
#[derive(Clone, Debug)]
pub struct Session {
    pub dir: PathBuf,
    pub name: String,
    pub chunks: Vec<ChunkFile>,
}

impl Session {
    /// When the session started, POSIX ms.
    pub fn started(&self) -> f64 {
        self.chunks.first().map_or(f64::NAN, |c| c.header.started)
    }
}

fn read_header_file(path: &Path) -> Option<Header> {
    let mut file = File::open(path).ok()?;
    let mut start = vec![0u8; 16 * 1024];
    let n = file.read(&mut start).ok()?;
    header(&start[..n]).ok().map(|(h, _)| h)
}

/// The sessions under `root`: each directory with chunk files, at any
/// depth up to two (`<root>/<session>/` on the Deck,
/// `<root>/<device>/<session>/` on the server). Oldest first.
pub fn sessions(root: &Path) -> Vec<Session> {
    let mut found = Vec::new();
    let mut dirs = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = dirs.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        let mut chunks = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if depth < 2 {
                    dirs.push((path, depth + 1));
                }
                continue;
            }
            let done = name.ends_with(&format!(".{DONE}"));
            if !(done || name.ends_with(&format!(".{OPEN}"))) {
                continue;
            }
            let Some(header) = read_header_file(&path) else { continue };
            let sent = path.with_extension(SENT).exists();
            let bytes = entry.metadata().map_or(0, |m| m.len());
            chunks.push(ChunkFile { path, header, done, sent, bytes });
        }
        if !chunks.is_empty() {
            chunks.sort_by_key(|c| c.header.chunk);
            let name = dir.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            found.push(Session { dir, name, chunks });
        }
    }
    found.sort_by(|a, b| a.started().total_cmp(&b.started()).then(a.name.cmp(&b.name)));
    found
}

/// Deletes the oldest chunks under `root` until all take at most `cap`
/// bytes; never a chunk still written. Returns the bytes deleted.
pub fn prune(root: &Path, cap: u64) -> u64 {
    let sessions = sessions(root);
    let mut total: u64 = sessions.iter().flat_map(|s| &s.chunks).map(|c| c.bytes).sum();
    let mut deleted = 0;
    for session in &sessions {
        for chunk in session.chunks.iter().filter(|c| c.done) {
            if total <= cap {
                return deleted;
            }
            if fs::remove_file(&chunk.path).is_ok() {
                let _ = fs::remove_file(chunk.path.with_extension(SENT));
                total -= chunk.bytes;
                deleted += chunk.bytes;
            }
        }
        // A session with no chunk left goes too.
        if fs::read_dir(&session.dir).is_ok_and(|mut d| d.next().is_none()) {
            let _ = fs::remove_dir(&session.dir);
        }
    }
    deleted
}

/// The items of the chunks of `session` that cover `from..=to`, POSIX
/// ms, with the chunk before the first that does (a replay starts from
/// a key item before `from`): in order, each chunk's header first.
pub fn covering(session: &Session, from: f64, to: f64) -> Vec<&ChunkFile> {
    let n = session.chunks.len();
    let starts: Vec<f64> = session.chunks.iter().map(|c| c.header.from).collect();
    (0..n)
        .filter(|&i| {
            let begins = starts[i];
            let ends = starts.get(i + 1).copied().unwrap_or(f64::INFINITY);
            begins <= to && ends >= from
        })
        .map(|i| &session.chunks[i])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Encoder, Frame};

    fn header(chunk: u32, from: f64) -> Header {
        Header { format: crate::FORMAT, session: "20261213T101500Z-1a2b".into(), chunk, started: 1000.0, from, build: "{}".into(), release: String::new(), seed: 1, query: "?".into(), size: [1280, 800], present: "fifo".into(), gpu: "test".into(), follows: String::new() }
    }

    fn frame(now: f64) -> Frame {
        Frame { now, utc: 1000.0 + now, flags: 0, cpu_ms: 1.0, gpu_ms: 2.0, pos: [1.0, 2.0, 3.0], att: [0.0, 0.0, 0.0, 1.0], ev100: 12.0 }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from).join(format!("record-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    /// A chunk written reads back; one cut short gives what it had
    /// flushed.
    #[test]
    fn chunks_read_back_whole_or_cut() {
        let root = scratch("chunks");
        let dir = root.join("20261213T101500Z-1a2b");
        let mut writer = ChunkWriter::create(&dir, &header(0, 1000.0)).unwrap();
        for second in 0..3 {
            let mut bytes = Vec::new();
            for n in 0..60 {
                Encoder(&mut bytes).frame(&frame(second as f64 * 1000.0 + n as f64 * 16.0));
            }
            writer.write(&bytes).unwrap();
        }
        // While it is written, it reads up to the last flush.
        let open = dir.join(chunk_name(0, OPEN));
        let read = read_chunk_file(&open).unwrap();
        assert_eq!(read.items.len(), 180);
        assert!(!read.clean);
        let done = writer.finish().unwrap();
        let read = read_chunk_file(&done).unwrap();
        assert_eq!((read.items.len(), read.clean), (180, true));
        assert_eq!(read.header, header(0, 1000.0));
        // Cut anywhere past the header, it gives a whole number of items.
        let bytes = fs::read(&done).unwrap();
        let cut = read_chunk(&bytes[..bytes.len() * 2 / 3]).unwrap();
        assert!(cut.items.len() <= 180 && !cut.clean);
        let _ = fs::remove_dir_all(&root);
    }

    /// The oldest complete chunks go first, never one still written.
    #[test]
    fn pruning_keeps_the_newest() {
        let root = scratch("prune");
        let dir = root.join("20261213T101500Z-1a2b");
        let mut sizes = Vec::new();
        for chunk in 0..4 {
            let mut writer = ChunkWriter::create(&dir, &header(chunk, 1000.0 + chunk as f64 * 300_000.0)).unwrap();
            let mut bytes = Vec::new();
            for n in 0..100 {
                Encoder(&mut bytes).frame(&frame(n as f64 * 7.3));
            }
            writer.write(&bytes).unwrap();
            if chunk < 3 {
                writer.finish().unwrap();
            } else {
                // Still written: kept open past the sizes' reading.
                std::mem::forget(writer);
            }
        }
        for chunk in 0..4 {
            sizes.push(fs::metadata(dir.join(chunk_name(chunk, if chunk < 3 { DONE } else { OPEN }))).unwrap().len());
        }
        let all: u64 = sizes.iter().sum();
        let found = sessions(&root);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].chunks.len(), 4);
        prune(&root, all - sizes[0]);
        let left = sessions(&root);
        assert_eq!(left[0].chunks.iter().map(|c| c.header.chunk).collect::<Vec<_>>(), [1, 2, 3]);
        prune(&root, 0);
        assert_eq!(sessions(&root)[0].chunks.iter().map(|c| c.header.chunk).collect::<Vec<_>>(), [3]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn names_are_checked() {
        assert!(session_name_ok("20261213T101500Z-1a2b"));
        assert!(!session_name_ok("../etc"));
        assert!(!session_name_ok("20261213T101500Z-"));
        assert!(!session_name_ok("2026121XT101500Z-1"));
        assert_eq!(chunk_name_ok("00003.rec"), Some(3));
        assert_eq!(chunk_name_ok("3.rec"), None);
        assert_eq!(chunk_name_ok("00003.part"), None);
    }
}
