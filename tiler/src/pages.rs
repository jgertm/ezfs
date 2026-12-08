//! Writes the index pages of a directory of tiles.
//!
//! `terrain::Page` describes a page and `terrain::Index` how pages make
//! up a set's index. A page lies in the directory of its root tile and
//! lists only tiles of that directory, so the action that fills a
//! directory with tiles writes its pages too, from the files it has just
//! written: a tile exists if its file does, and its digest is that of
//! the file. Pages are written from the bottom up, because a page holds
//! the digests of the pages below it. Those below the directory's last
//! level are in other directories, built before this one.

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use terrain::{Digest, Page, TileId};

/// How a set's index is cut into pages.
pub struct Paging<'a> {
    /// The levels pages are rooted at, as in the root of the index.
    pub page_levels: &'a [u8],
    /// The finest level of the set.
    pub leaf_level: u8,
    /// The extension of the set's files: "ter" for terrain tiles.
    pub extension: &'a str,
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(path, bytes))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The digest of a file, or `None` if there is no such file.
fn digest(path: &Path) -> Result<Option<Digest>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(Digest::of(&bytes))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// The tile a directory of tiles is named for: `<set>_<level>_<x>_<y>`,
/// which holds that tile and those below it.
pub fn block_of(dir: &Path) -> Option<TileId> {
    let name = dir.file_name()?.to_str()?;
    let mut numbers = name.rsplitn(4, '_');
    let (y, x, level) = (numbers.next()?, numbers.next()?, numbers.next()?);
    numbers.next()?;
    Some(TileId {
        level: level.parse().ok()?,
        x: x.parse().ok()?,
        y: y.parse().ok()?,
    })
}

/// Directories of tiles by the tile each is named for.
pub fn blocks(dirs: &[PathBuf]) -> Result<HashMap<TileId, &Path>, String> {
    dirs.iter()
        .map(|dir| {
            let block = block_of(dir).ok_or(format!("{}: not named for a tile", dir.display()))?;
            Ok((block, dir.as_path()))
        })
        .collect()
}

/// Writes the pages rooted in `dir`, which holds the tiles under `top`
/// down to level `bottom`. `below` are the directories holding what is
/// under those, if the set goes further down.
pub fn write(
    dir: &Path,
    top: TileId,
    bottom: u8,
    paging: &Paging,
    below: &HashMap<TileId, &Path>,
) -> Result<(), String> {
    let here = |level: u8| top.level <= level && level <= bottom;
    for &level in paging.page_levels.iter().rev().filter(|&&level| here(level)) {
        let (levels, children) = terrain::page_extent(paging.page_levels, paging.leaf_level, level)
            .ok_or(format!("no pages are rooted at level {level}"))?;
        if !here(level + levels - 1) {
            return Err(format!("a page at level {level} would list tiles of other directories"));
        }
        for root in top.descendants(level) {
            // A page is there for its root tile; without one, nothing
            // is below.
            if digest(&dir.join(root.file(paging.extension)))?.is_none() {
                continue;
            }
            let tiles = Page::tile_ids(root, levels)
                .map(|id| digest(&dir.join(id.file(paging.extension))))
                .collect::<Result<Vec<_>, _>>()?;
            let pages = Page::child_ids(root, levels)
                .filter(|_| children)
                .map(|id| {
                    let holder = if here(id.level) { Some(dir) } else { below.get(&id).copied() };
                    holder.map_or(Ok(None), |holder| digest(&holder.join(id.page_path())))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let page = Page::new(root, levels, tiles, pages)
                .map_err(|e| format!("page {}/{}/{}: {e}", root.level, root.x, root.y))?;
            write_file(&dir.join(root.page_path()), &page.encode())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directories_are_named_for_a_tile() {
        let block = |name: &str| block_of(Path::new("bazel-out/bin/assets/terrain").join(name).as_path());
        assert_eq!(block("bay_area_8_81_180"), Some(TileId { level: 8, x: 81, y: 180 }));
        assert_eq!(block("world_top_0_1_0"), Some(TileId { level: 0, x: 1, y: 0 }));
        assert_eq!(block("world_3_0_x"), None);
        assert_eq!(block("8_81_180"), None);
    }
}

/// Every tile at `level` under the given directories. Index pages lie
/// beside the tiles and are passed over.
pub fn tiles_at(dirs: &[PathBuf], level: u8) -> Result<HashMap<TileId, std::rc::Rc<terrain::Tile>>, String> {
    let entries = |dir: &Path| {
        fs::read_dir(dir)
            .and_then(|entries| entries.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>, _>>())
            .map_err(|e| format!("{}: {e}", dir.display()))
    };
    let mut tiles = HashMap::new();
    for dir in dirs {
        for column in entries(&dir.join(level.to_string()))? {
            for file in entries(&column)? {
                if file.extension().is_none_or(|extension| extension != "ter") {
                    continue;
                }
                let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
                let tile = terrain::decode(&bytes).map_err(|e| format!("{}: {e}", file.display()))?;
                tiles.insert(tile.id, std::rc::Rc::new(tile));
            }
        }
    }
    Ok(tiles)
}
