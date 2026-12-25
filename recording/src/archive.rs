//! Finds one aircraft's trace file in a day's archive without the rest of
//! it: a tar of several gigabytes that can be read in parts.
//!
//! The archive has no index. Its trace files are in 256 folders,
//! `traces/<last two digits of the address>/trace_full_<address>.json`,
//! and the files of a folder are together, but neither the folders nor
//! the files in one are in an order. A tar has a header before each file
//! with its name and its length (POSIX.1-1988, "ustar"), so each part
//! read says which folder is there. `next` says which parts to read, and
//! `Map::learn` takes what they say, until the file is found. The map
//! stays true for the day: the next search in it reads less.
//!
//! Nothing here asks a server for anything.

use std::collections::BTreeMap;
use std::ops::Range;

/// The unit of a tar, bytes.
const BLOCK: u64 = 512;
/// What a look at a place reads, bytes: more than most files, so that it
/// meets a header.
const LOOK: u64 = 64 << 10;
/// What is read at once of a folder that is found, bytes, in parts.
const PART: u64 = 1 << 20;
const PARTS: u64 = 4;
/// How many places are looked at at once.
const LOOKS: usize = 16;

/// What a header says is in the archive at a place.
#[derive(Clone, Debug, PartialEq)]
enum Of {
    /// A folder of traces, by the last two digits of its addresses.
    Traces(u8),
    /// Another folder at the top.
    Other(String),
    /// A folder's own entry at the top, or an end of the archive.
    Bare,
}

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    of: Of,
    /// The address, for a trace.
    icao: Option<String>,
    length: u64,
}

/// What is known of a day's archive.
#[derive(Clone, Debug, PartialEq)]
pub struct Map {
    size: u64,
    /// The files known, by where their headers are.
    entries: BTreeMap<u64, Entry>,
    /// The parts read that have no header, from and to.
    blank: BTreeMap<u64, u64>,
}

/// What to do next to find a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// Read these parts, in any order, and `learn` them.
    Read(Vec<Range<u64>>),
    /// The file is these bytes.
    Found(Range<u64>),
    /// The archive has none.
    Absent,
}

fn octal(field: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(field).ok()?.trim_matches(['\0', ' ']);
    u64::from_str_radix(text, 8).ok()
}

/// The entry whose header `block` is, if it is one: its checksum is right.
fn entry(block: &[u8]) -> Option<Entry> {
    if block.get(257..262)? != b"ustar" {
        return None;
    }
    let sum: u64 = block.iter().enumerate().map(|(i, &b)| if (148..156).contains(&i) { 32 } else { u64::from(b) }).sum();
    if octal(&block[148..156])? != sum {
        return None;
    }
    let name = std::str::from_utf8(&block[..100]).ok()?.trim_end_matches('\0');
    let parts: Vec<&str> = name.trim_start_matches("./").split('/').filter(|p| !p.is_empty()).collect();
    let of = match parts.as_slice() {
        ["traces", folder, ..] => u8::from_str_radix(folder, 16).map_or(Of::Bare, Of::Traces),
        [top, _, ..] => Of::Other(top.to_string()),
        _ => Of::Bare,
    };
    let icao = parts.last().and_then(|p| p.strip_prefix("trace_full_")?.strip_suffix(".json")).map(String::from);
    Some(Entry { of, icao, length: octal(&block[124..136])? })
}

/// Where the header after a file's is.
fn after(at: u64, length: u64) -> u64 {
    at + BLOCK + length.div_ceil(BLOCK) * BLOCK
}

/// A part of the archive that is not known, with what is before and after.
struct Gap {
    at: Range<u64>,
    before: Of,
    behind: Of,
}

impl Map {
    /// Of an archive of `size` bytes, nothing known.
    pub fn new(size: u64) -> Map {
        Map { size, entries: BTreeMap::new(), blank: BTreeMap::new() }
    }

    /// Takes in what the archive has at `from`, a multiple of 512.
    pub fn learn(&mut self, from: u64, bytes: &[u8]) {
        let block = |at: u64| bytes.get((at - from) as usize..)?.get(..BLOCK as usize);
        let to = from + bytes.len() as u64;
        let first = (from..to).step_by(BLOCK as usize).find(|&at| block(at).and_then(entry).is_some());
        let Some(mut at) = first else {
            self.blank.insert(from, to);
            return;
        };
        // From one header to the next, to the end of what was read.
        while let Some(read) = block(at) {
            let found = match entry(read) {
                Some(entry) => entry,
                // Blocks of zeros end the archive.
                None => Entry { of: Of::Bare, icao: None, length: self.size.saturating_sub(at + BLOCK) },
            };
            let next = after(at, found.length);
            self.entries.insert(at, found);
            at = next;
        }
    }

    /// The gaps, in order.
    fn gaps(&self) -> Vec<Gap> {
        let mut gaps = Vec::new();
        let (mut known, mut before) = (0, Of::Bare);
        for (&at, entry) in &self.entries {
            if at > known {
                gaps.push(Gap { at: known..at, before, behind: entry.of.clone() });
            }
            (known, before) = (after(at, entry.length), entry.of.clone());
        }
        if known < self.size {
            gaps.push(Gap { at: known..self.size, before, behind: Of::Bare });
        }
        gaps
    }

    /// Parts to look at in the gaps: each halves the longest piece left.
    fn looks(&self, gaps: &[Gap]) -> Vec<Range<u64>> {
        let mut pieces: Vec<Range<u64>> = gaps.iter().map(|g| g.at.clone()).collect();
        // A part without a header parts its gap: what is after it goes on
        // the file that is in it.
        for (&from, &to) in &self.blank {
            pieces = pieces.into_iter().flat_map(|p| if p.contains(&from) { vec![p.start..from, to.min(p.end)..p.end] } else { vec![p] }).filter(|p| !p.is_empty()).collect();
        }
        let mut looks = Vec::new();
        while looks.len() < LOOKS {
            let Some(longest) = (0..pieces.len()).max_by_key(|&i| pieces[i].end - pieces[i].start) else { break };
            let piece = pieces.swap_remove(longest);
            // What is left of a gap is read from its start.
            let middle = if piece.end - piece.start <= 2 * LOOK { piece.start } else { (piece.start + piece.end) / 2 / BLOCK * BLOCK };
            let to = (middle + LOOK).min(piece.end);
            looks.push(middle..to);
            pieces.extend([piece.start..middle, to..piece.end].into_iter().filter(|p| !p.is_empty()));
        }
        looks
    }
}

/// What to read next for the file of an address, small letters.
pub fn next(map: &Map, icao: &str) -> Next {
    if let Some((&at, entry)) = map.entries.iter().find(|(_, e)| e.icao.as_deref() == Some(icao)) {
        return Next::Found(at + BLOCK..at + BLOCK + entry.length);
    }
    let folder = icao.get(icao.len().saturating_sub(2)..).and_then(|digits| u8::from_str_radix(digits, 16).ok());
    let Some(folder) = folder.map(Of::Traces) else { return Next::Absent };
    let gaps = map.gaps();
    let parts = |from: u64, to: u64| (from..to).step_by(PART as usize).map(move |at| at..(at + PART).min(to));
    let reads: Vec<Range<u64>> = if map.entries.values().any(|e| e.of == folder) {
        // The folder is found: the rest of it is next to what is known.
        gaps.iter()
            .flat_map(|g| {
                let Range { start, end } = g.at;
                let ahead = if g.before == folder { (start + PART * PARTS).min(end) } else { start };
                let back = if g.behind == folder { end.saturating_sub(PART * PARTS).max(ahead) } else { end };
                parts(start, ahead).chain(parts(back, end))
            })
            .collect()
    } else {
        // Between two files of one folder there is no other.
        let may: Vec<Gap> = gaps.into_iter().filter(|g| g.before != g.behind || g.before == Of::Bare).collect();
        map.looks(&may)
    };
    if reads.is_empty() { Next::Absent } else { Next::Read(reads) }
}
