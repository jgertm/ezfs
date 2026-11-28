//! Passes over an OpenStreetMap file (`.osm.pbf`).
//!
//! The file is blocks of some thousands of elements, each compressed by
//! itself. A pass decodes the blocks on every core, gives each block's
//! elements to a function with something to gather them in, and puts
//! what the blocks gathered together in the order the blocks are in the
//! file: the same result on every run, whatever the threads did. (The
//! `osmpbf` crate's own parallel pass hands blocks to threads as they
//! come and combines what each element gave in whatever order that
//! was, element by element.)

use std::path::Path;

use osmpbf::{Blob, BlobDecode, BlobReader, Element};

/// What `take` gathered from each block of the file, a `start()` for
/// each, joined in the file's order by `join`.
pub fn fold<A: Send>(
    path: &Path,
    start: impl Fn() -> A + Sync,
    take: impl Fn(Element, &mut A) + Sync,
    join: impl Fn(A, A) -> A,
) -> Result<A, String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    // The blocks as they are in the file, still compressed: reading
    // them is the disk's work, decoding them the cores'.
    let blobs: Vec<Blob> = BlobReader::from_path(path).map_err(|e| describe(&e))?.collect::<Result<_, _>>().map_err(|e| describe(&e))?;
    let gathered: Vec<Result<A, String>> = laps::parallel::map(&blobs, |_, blob| {
        let mut held = start();
        if let BlobDecode::OsmData(block) = blob.decode().map_err(|e| describe(&e))? {
            block.for_each_element(|element| take(element, &mut held));
        }
        Ok(held)
    });
    let mut all = start();
    for block in gathered {
        all = join(all, block?);
    }
    Ok(all)
}

/// What `take` pushed for the file's elements, in the file's order.
pub fn gather<T: Send>(path: &Path, take: impl Fn(Element, &mut Vec<T>) + Sync) -> Result<Vec<T>, String> {
    fold(path, Vec::new, take, |mut all, mut block| {
        all.append(&mut block);
        all
    })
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
    fn seconds_become_dates() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso8601(1_767_302_473), "2026-01-01T21:21:13Z");
        assert_eq!(iso8601(-1), "1969-12-31T23:59:59Z");
    }
}
