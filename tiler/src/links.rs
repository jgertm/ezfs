//! A copy of a block of tiles in which only some differ: links to the
//! block's files, and those that differ written in place of their links.

use std::fs;
use std::path::Path;

/// A block's files under `to`, each a hard link to the file in `from`:
/// no byte is copied, and a tile left as it is stays the same file. Across
/// mounts, where a link cannot go, each is a copy. A
/// file written anew is first unlinked (`replace`), so that the
/// block it came from is never written through its link.
pub fn link_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| format!("{}: {e}", from.display()))?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if source.is_dir() {
            link_dir(&source, &target)?;
        } else {
            // The file itself, not the link to it an action is given.
            let real = fs::canonicalize(&source).map_err(|e| format!("{}: {e}", source.display()))?;
            match fs::hard_link(&real, &target) {
                Ok(()) => {}
                // A sandbox can give the input on another mount, where
                // no link can reach: a copy has the same bytes.
                Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                    fs::copy(&real, &target).map_err(|e| format!("{}: {e}", real.display()))?;
                }
                Err(e) => return Err(format!("{}: {e}", real.display())),
            }
        }
    }
    Ok(())
}

/// Writes a file in place of the link `link_dir` made there.
pub fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{}: {e}", path.display())),
    }
    fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Every index page under `dir`, unlinked, for `pages::write` to write
/// anew.
pub fn unlink_pages(dir: &Path) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_dir() {
            unlink_pages(&path)?;
        } else if path.extension().is_some_and(|e| e == "page") {
            fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}
