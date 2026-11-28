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
