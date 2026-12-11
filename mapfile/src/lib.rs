//! Passes over an OpenStreetMap file (`.osm.pbf`).
//!
//! The file is blocks of some thousands of elements, each compressed by
//! itself. A pass decodes the blocks that hold the kinds of element it
//! asks for (`Map`), on every core, gives each block's
//! elements to a function with something to gather them in, and puts
//! what the blocks gathered together in the order the blocks are in the
//! file: the same result on every run, whatever the threads did. (The
//! `osmpbf` crate's own parallel pass hands blocks to threads as they
//! come and combines what each element gave in whatever order that
//! was, element by element.)

use std::path::{Path, PathBuf};

use osmpbf::{Blob, BlobDecode, BlobReader, Element};

/// The kinds of element a pass asks for: the sum of those it reads.
pub const NODES: u8 = 1;
pub const WAYS: u8 = 2;
pub const RELATIONS: u8 = 4;
pub const ALL: u8 = NODES | WAYS | RELATIONS;

/// What a file's header says of one whose elements are all its nodes,
/// then all its ways, then all its relations, each kind by number
/// (<https://wiki.openstreetmap.org/wiki/PBF_Format>, "Definition of
/// the OSMHeader fileblock").
const SORTED: &str = "Sort.Type_then_ID";

/// A file's blocks as they are in the file, still compressed, and the
/// kinds of element each holds. A pass decodes only the blocks that
/// hold a kind it asks for: a file is mostly nodes, and its ways and
/// relations are in few blocks.
pub struct Map {
    path: PathBuf,
    blobs: Vec<Blob>,
    holds: Vec<u8>,
}

/// The kinds of element in a block.
fn kinds(blob: &Blob) -> Result<u8, osmpbf::Error> {
    let mut holds = 0;
    if let BlobDecode::OsmData(block) = blob.decode()? {
        for group in block.groups() {
            if group.nodes().next().is_some() || group.dense_nodes().next().is_some() {
                holds |= NODES;
            }
            if group.ways().next().is_some() {
                holds |= WAYS;
            }
            if group.relations().next().is_some() {
                holds |= RELATIONS;
            }
        }
    }
    Ok(holds)
}

/// The first of `from..to` that `is` holds for, where it holds for none
/// before that one and all from it on; `to` if for none.
fn first<E>(from: usize, to: usize, mut is: impl FnMut(usize) -> Result<bool, E>) -> Result<usize, E> {
    let (mut low, mut high) = (from, to);
    while low < high {
        let middle = low + (high - low) / 2;
        if is(middle)? {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    Ok(low)
}

impl Map {
    /// Reads the file, the disk's work, and finds what each block holds.
    /// In a sorted file that is a search for the first block with ways
    /// and the first with relations, some tens of blocks decoded;
    /// otherwise every block is decoded once, on every core.
    pub fn open(path: &Path) -> Result<Self, String> {
        let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        laps::lap("before the map");
        let blobs: Vec<Blob> = BlobReader::from_path(path).map_err(|e| describe(&e))?.collect::<Result<_, _>>().map_err(|e| describe(&e))?;
        let mut sorted = false;
        for blob in blobs.iter().take(1) {
            if let BlobDecode::OsmHeader(header) = blob.decode().map_err(|e| describe(&e))? {
                sorted = header.optional_features().iter().any(|feature| feature == SORTED);
            }
        }
        let holds: Vec<u8> = if sorted {
            let mut seen: Vec<Option<u8>> = vec![None; blobs.len()];
            let mut look = |n: usize, kind: u8| -> Result<bool, osmpbf::Error> {
                if seen[n].is_none() {
                    seen[n] = Some(kinds(&blobs[n])?);
                }
                Ok(seen[n].is_some_and(|holds| holds & kind != 0))
            };
            let ways = first(1.min(blobs.len()), blobs.len(), |n| look(n, WAYS | RELATIONS)).map_err(|e| describe(&e))?;
            let relations = first(ways, blobs.len(), |n| look(n, RELATIONS)).map_err(|e| describe(&e))?;
            seen.iter()
                .enumerate()
                .map(|(n, seen)| seen.unwrap_or(if n == 0 { 0 } else if n < ways { NODES } else if n < relations { WAYS } else { RELATIONS }))
                .collect()
        } else {
            laps::parallel::map(&blobs, |_, blob| kinds(blob)).into_iter().collect::<Result<_, _>>().map_err(|e| describe(&e))?
        };
        let with = |kind: u8| holds.iter().filter(|&&holds| holds & kind != 0).count();
        laps::lap(&format!(
            "the map's {} blocks{}: {} with nodes, {} with ways, {} with relations",
            blobs.len(),
            if sorted { ", sorted" } else { "" },
            with(NODES),
            with(WAYS),
            with(RELATIONS),
        ));
        Ok(Self { path: path.into(), blobs, holds })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What `take` gathered from each block of the file, a `start()` for
    /// each, joined in the file's order by `join`. `take` gets only the
    /// elements of `kinds`.
    pub fn fold<A: Send>(
        &self,
        kinds: u8,
        start: impl Fn() -> A + Sync,
        take: impl Fn(Element, &mut A) + Sync,
        join: impl Fn(A, A) -> A,
    ) -> Result<A, String> {
        let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", self.path.display());
        let gathered: Vec<Result<A, String>> = laps::parallel::map(&self.blobs, |n, blob| {
            let mut held = start();
            if self.holds[n] & kinds == 0 {
                return Ok(held);
            }
            if let BlobDecode::OsmData(block) = blob.decode().map_err(|e| describe(&e))? {
                // The order of `PrimitiveBlock::for_each_element`.
                for group in block.groups() {
                    if kinds & NODES != 0 {
                        for node in group.nodes() {
                            take(Element::Node(node), &mut held);
                        }
                        for node in group.dense_nodes() {
                            take(Element::DenseNode(node), &mut held);
                        }
                    }
                    if kinds & WAYS != 0 {
                        for way in group.ways() {
                            take(Element::Way(way), &mut held);
                        }
                    }
                    if kinds & RELATIONS != 0 {
                        for relation in group.relations() {
                            take(Element::Relation(relation), &mut held);
                        }
                    }
                }
            }
            Ok(held)
        });
        let mut all = start();
        for block in gathered {
            all = join(all, block?);
        }
        Ok(all)
    }

    /// What `take` pushed for the file's elements of `kinds`, in the
    /// file's order.
    pub fn gather<T: Send>(&self, kinds: u8, take: impl Fn(Element, &mut Vec<T>) + Sync) -> Result<Vec<T>, String> {
        self.fold(kinds, Vec::new, take, |mut all, mut block| {
            all.append(&mut block);
            all
        })
    }
}

/// One pass over every element of a file: `Map::fold` for a tool that
/// makes no second pass.
pub fn fold<A: Send>(
    path: &Path,
    start: impl Fn() -> A + Sync,
    take: impl Fn(Element, &mut A) + Sync,
    join: impl Fn(A, A) -> A,
) -> Result<A, String> {
    Map::open(path)?.fold(ALL, start, take, join)
}

/// One pass over every element of a file: `Map::gather` for a tool that
/// makes no second pass.
pub fn gather<T: Send>(path: &Path, take: impl Fn(Element, &mut Vec<T>) + Sync) -> Result<Vec<T>, String> {
    Map::open(path)?.gather(ALL, take)
}

/// When the file was cut, as its header says: seconds since 1970.
pub fn snapshot(path: &Path) -> Result<i64, String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    for blob in BlobReader::from_path(path).map_err(|e| describe(&e))? {
        if let BlobDecode::OsmHeader(header) = blob.map_err(|e| describe(&e))?.decode().map_err(|e| describe(&e))? {
            return header.osmosis_replication_timestamp().ok_or_else(|| describe(&"its header has no timestamp"));
        }
    }
    Err(describe(&"no header"))
}

/// `snapshot` as a date and time, UTC: `2026-01-01T21:21:13Z`.
pub fn snapshot_date(path: &Path) -> Result<String, String> {
    snapshot(path).map(iso8601)
}

/// Seconds since 1970 as a date and time, UTC. The civil-from-days
/// algorithm of Howard Hinnant, "chrono-Compatible Low-Level Date
/// Algorithms", <https://howardhinnant.github.io/date_algorithms.html>.
pub fn iso8601(seconds: i64) -> String {
    let (days, second) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        second / 3600,
        second / 60 % 60,
        second % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_of_a_run_is_found() {
        let never = |_: usize| Ok::<_, ()>(false);
        assert_eq!(first(1, 9, never), Ok(9));
        for from in 0..9 {
            assert_eq!(first(0, 9, |n| Ok::<_, ()>(n >= from)), Ok(from));
        }
        assert_eq!(first(4, 4, never), Ok(4));
    }

    #[test]
    fn seconds_become_dates() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso8601(1_767_302_473), "2026-01-01T21:21:13Z");
        assert_eq!(iso8601(-1), "1969-12-31T23:59:59Z");
    }
}
