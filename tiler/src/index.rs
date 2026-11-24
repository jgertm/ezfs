//! Completes a terrain index with a digest of each directory of tiles.
//!
//! The build writes the index's layout: which sets there are and which
//! tiles they hold. This adds, for every directory of a set, a digest of
//! the files in it. The app asks for a tile under its directory's digest,
//! so the server can tell browsers to keep the file for good: a rebuild
//! that changes tiles changes the digest, and with it the address.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// Hex digits of the SHA-256 kept as a directory's digest: 64 bits,
/// plenty to tell versions of one directory apart.
const DIGITS: usize = 16;

/// Every file under `dir`, as (path relative to `dir`, full path).
fn files(dir: &Path, under: &Path, found: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    for entry in fs::read_dir(under).map_err(|e| format!("{}: {e}", under.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            files(dir, &path, found)?;
        } else {
            let relative = path.strip_prefix(dir).map_err(|e| e.to_string())?;
            found.push((relative.to_string_lossy().replace('\\', "/"), path));
        }
    }
    Ok(())
}

/// A digest of a directory's files: of each file's path, length and
/// bytes, in order of path.
fn digest(dir: &Path) -> Result<String, String> {
    let mut found = Vec::new();
    files(dir, dir, &mut found)?;
    found.sort();
    let mut hash = Sha256::new();
    for (name, path) in found {
        let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(&bytes);
    }
    let hex: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(hex[..DIGITS].to_string())
}

/// Whether a directory called `directory` belongs to the set `name`:
/// `<name>_<level>_<x>_<y>` or `<name>_top_<level>_<x>_<y>`. Checked in
/// full, because one set's name can begin another's.
fn belongs(directory: &str, name: &str) -> bool {
    let Some(rest) = directory.strip_prefix(name).and_then(|rest| rest.strip_prefix('_')) else {
        return false;
    };
    let numbers: Vec<&str> = rest.strip_prefix("top_").unwrap_or(rest).split('_').collect();
    numbers.len() == 3 && numbers.iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The index for `layout` with the digests of `dirs` added to the sets
/// they belong to. Every directory must belong to exactly one set.
pub fn build(layout: &str, dirs: &[PathBuf]) -> Result<String, String> {
    let mut index: Value = serde_json::from_str(layout).map_err(|e| format!("layout: {e}"))?;
    let sets = index["sets"].as_array_mut().ok_or("layout: no sets")?;
    let mut digests: Vec<Map<String, Value>> = vec![Map::new(); sets.len()];
    for dir in dirs {
        let directory = dir
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("{}: no name", dir.display()))?;
        let owners: Vec<usize> = sets
            .iter()
            .enumerate()
            .filter(|(_, set)| set["name"].as_str().is_some_and(|name| belongs(directory, name)))
            .map(|(n, _)| n)
            .collect();
        let [owner] = owners[..] else {
            return Err(format!("{directory}: belongs to {} sets", owners.len()));
        };
        digests[owner].insert(directory.to_string(), json!(digest(dir)?));
    }
    for (set, digests) in sets.iter_mut().zip(digests) {
        set["digests"] = Value::Object(digests);
    }
    serde_json::to_string_pretty(&index)
        .map(|text| text + "\n")
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directories_belong_to_the_set_named_in_full() {
        assert!(belongs("bay_area_8_81_180", "bay_area"));
        assert!(belongs("bay_area_top_8_81_180", "bay_area"));
        assert!(!belongs("bay_area_8_81_180", "bay"));
        assert!(!belongs("bay_area_8_81", "bay_area"));
        assert!(!belongs("world_3_0_x", "world"));
    }
}
