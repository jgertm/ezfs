//! The site's files, as the server serves them (server/) and the native
//! program reads them from disk (native/): a path as the page asks for
//! it is a file under the site's root, or a file in one of the tars the
//! site was built with (`//web:terrain_tars`, the buildings' blocks),
//! read from its place in the tar.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// The page, served at `/`.
pub const INDEX: &str = "web/index.html";
/// The scene page, which a site without the shipped page serves at `/`
/// (`//web:stage_site`).
pub const STAGE: &str = "web/stage.html";
/// The benchmark page, served at `/bench`.
pub const BENCH: &str = "web/bench.html";

/// The commit the site is built of (`//web:commit`), which only the
/// sites that people run have.
pub const COMMIT: &str = "web/commit.txt";

/// The page with the commit filled in, where the page has a place for it.
pub fn with_commit(page: &str, commit: &str) -> Option<String> {
    const EMPTY: &str = r#"<meta name="ezfs-commit" content="">"#;
    page.contains(EMPTY).then(|| page.replace(EMPTY, &format!(r#"<meta name="ezfs-commit" content="{}">"#, commit.trim())))
}

/// The page of a server that fetches recorded flights (`//adsb`), where
/// the page has a place to say so.
pub fn with_recordings(page: &str) -> Option<String> {
    const OFF: &str = r#"<meta name="ezfs-recordings" content="">"#;
    page.contains(OFF).then(|| page.replace(OFF, r#"<meta name="ezfs-recordings" content="fetched">"#))
}

/// The type of a file that is not text: compressed already, or data
/// that does not compress. The server leaves it uncompressed.
pub const BINARY: &str = "application/octet-stream";

/// The type a file of the site is served as, by its name's extension:
/// by the server, and by the public site (deploy/).
pub fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("woff") => "font/woff",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("glb") => "model/gltf-binary",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        // Terrain data, landmarks' meshes, airports' pavements and far
        // fields, buildings, the land's colour and the packed texel
        // files (`packed`), all compressed inside, and pages of the
        // indexes, which are digests and do not compress: as text,
        // Cloudflare compressed them again for 0 to 6 % (deploy/README.md,
        // "Compression and caching").
        Some("ter" | "geoid" | "page" | "lmk" | "road" | "brg" | "pav" | "far" | "bld" | "land" | "bin" | "fspk") => BINARY,
        _ => "text/plain; charset=utf-8",
    }
}

/// Files served from tars: each path as the page asks for it, with the
/// tar, the offset and the length of its content.
pub type Tarred = BTreeMap<String, (Arc<PathBuf>, u64, usize)>;

/// Where each regular file of the tars is, each tar a path relative to
/// `root`, the tars separated by white space. Reads only the headers.
pub fn tarred(root: &Path, tars: &str) -> io::Result<Tarred> {
    let mut files = Tarred::new();
    for tar in tars.split_whitespace() {
        let path = Arc::new(root.join(tar));
        let mut archive = tar::Archive::new(fs::File::open(path.as_ref()).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?);
        for entry in archive.entries_with_seek()? {
            let entry = entry?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let name = entry.path()?.to_string_lossy().trim_start_matches("./").to_string();
            files.insert(name, (path.clone(), entry.raw_file_position(), entry.size() as usize));
        }
    }
    Ok(files)
}

/// The index of tars as text, made once by the build (`//site:index`):
/// a line `tar <path>` for each tar, then a line `<offset> <size>
/// <name>` for each of its regular files. Each tar is given as the file
/// to read and the path it has from the site's root.
pub fn index(tars: &[(PathBuf, String)]) -> io::Result<String> {
    let mut text = String::new();
    for (file, path) in tars {
        text.push_str(&format!("tar {path}\n"));
        let here = file.to_str().ok_or_else(|| io::Error::other(format!("{}: not UTF-8", file.display())))?;
        let mut files: Vec<_> = tarred(Path::new(""), here)?.into_iter().map(|(name, (_, offset, size))| (offset, size, name)).collect();
        files.sort_unstable();
        for (offset, size, name) in files {
            text.push_str(&format!("{offset} {size} {name}\n"));
        }
    }
    Ok(text)
}

/// `tarred` from the text of `index`, without a look at the tars.
pub fn indexed(root: &Path, index: &str) -> io::Result<Tarred> {
    let bad = |line: &str| io::Error::new(io::ErrorKind::InvalidData, format!("the tars' index: {line:?}"));
    let mut files = Tarred::new();
    let mut tar: Option<Arc<PathBuf>> = None;
    for line in index.lines() {
        if let Some(path) = line.strip_prefix("tar ") {
            tar = Some(Arc::new(root.join(path)));
            continue;
        }
        let mut parts = line.splitn(3, ' ');
        let (Some(offset), Some(size), Some(name), Some(tar)) = (parts.next(), parts.next(), parts.next(), &tar) else { return Err(bad(line)) };
        files.insert(name.to_string(), (tar.clone(), offset.parse().map_err(|_| bad(line))?, size.parse().map_err(|_| bad(line))?));
    }
    Ok(files)
}

/// The content of a file served from a tar, where `tarred` has it.
pub fn untar(files: &Tarred, path: &str) -> Option<io::Result<Vec<u8>>> {
    files.get(path).map(read_at)
}

/// The content of a file of a tar: the tar, the offset and the length.
pub fn read_at((tar, offset, length): &(Arc<PathBuf>, u64, usize)) -> io::Result<Vec<u8>> {
    use std::os::unix::fs::FileExt;
    let mut content = vec![0; *length];
    fs::File::open(tar.as_ref())?.read_exact_at(&mut content, *offset)?;
    Ok(content)
}

/// The pages at a directory of their own: the About page (//about), and
/// the Deck's download's page, which only the public site has.
pub const PAGES: [&str; 2] = ["about", "deck"];

/// Maps a request path to a file under `root`, refusing anything that
/// would escape it.
pub fn resolve(root: &Path, url_path: &str) -> Option<PathBuf> {
    // A directory's page at the directory, with or without its slash,
    // as the public site's static assets serve it (`html_handling`,
    // deploy/src/publish.rs): `about/` is `about/index.html`.
    let relative = url_path.trim_start_matches('/');
    let page;
    let path = Path::new(match relative {
        "" if root.join(INDEX).exists() => INDEX,
        "" => STAGE,
        "bench" => BENCH,
        relative if relative.ends_with('/') || PAGES.contains(&relative) => {
            page = format!("{}/index.html", relative.trim_end_matches('/'));
            &page
        }
        relative => relative,
    });
    path.components().all(|c| matches!(c, Component::Normal(_))).then(|| root.join(path))
}

/// A site on disk: its root and its tars.
pub struct Site {
    pub root: PathBuf,
    pub tarred: Tarred,
    /// A directory whose files take the place of the site's.
    pub over: Option<PathBuf>,
}

impl Site {
    pub fn open(root: &Path, tars: &str) -> io::Result<Site> {
        Ok(Site { root: root.to_path_buf(), tarred: tarred(root, tars)?, over: None })
    }

    /// As `open`, the tars by their index (`index`).
    pub fn open_indexed(root: &Path, index: &str) -> io::Result<Site> {
        Ok(Site { root: root.to_path_buf(), tarred: indexed(root, index)?, over: None })
    }

    /// The file at `path` as the page asks for it, its query (`?v=`)
    /// left out: from the root, or from a tar.
    pub fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        let path = path.split_once('?').map_or(path, |(path, _)| path);
        let missing = || io::Error::new(io::ErrorKind::NotFound, format!("{path}: not in the site"));
        if let Some(bytes) = self.over.as_deref().and_then(|over| fs::read(resolve(over, path)?).ok()) {
            return Ok(bytes);
        }
        let file = resolve(&self.root, path).ok_or_else(missing)?;
        match fs::read(&file) {
            Ok(bytes) => Ok(bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => untar(&self.tarred, path.trim_start_matches('/')).unwrap_or_else(|| Err(missing())),
            Err(e) => Err(io::Error::new(e.kind(), format!("{}: {e}", file.display()))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_have_their_addresses_and_nothing_escapes_the_site() {
        // A site without the shipped page serves the scene page at `/`.
        let root = Path::new("/site");
        assert_eq!(resolve(root, "/"), Some(root.join(STAGE)));
        let shipped = std::env::temp_dir().join(format!("ezfs-site-test-{}", std::process::id()));
        fs::create_dir_all(shipped.join("web")).unwrap();
        fs::write(shipped.join(INDEX), "").unwrap();
        assert_eq!(resolve(&shipped, "/"), Some(shipped.join(INDEX)));
        fs::remove_dir_all(&shipped).unwrap();
        assert_eq!(resolve(root, "/bench"), Some(root.join(BENCH)));
        assert_eq!(resolve(root, "/app/app/app.js"), Some(root.join("app/app/app.js")));
        assert_eq!(resolve(root, "/about"), Some(root.join("about/index.html")));
        assert_eq!(resolve(root, "/about/"), Some(root.join("about/index.html")));
        assert_eq!(resolve(root, "/../"), None);
        assert_eq!(resolve(root, "/../etc/passwd"), None);
        assert_eq!(resolve(root, "//etc/passwd"), Some(root.join("etc/passwd")));
    }

    /// A file is read from the directory, or from a tar beside it, its
    /// query left out; nothing outside the site is.
    #[test]
    fn files_come_from_the_directory_or_a_tar() {
        let root = std::env::temp_dir().join(format!("site-test-{}", std::process::id()));
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(root.join("a/plain.txt"), b"plain").unwrap();
        let mut builder = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(6);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, "./b/tile.bin", &b"tarred"[..]).unwrap();
        fs::write(root.join("tiles.tar"), builder.into_inner().unwrap()).unwrap();
        let site = Site::open(&root, "tiles.tar").unwrap();
        assert_eq!(site.read("a/plain.txt").unwrap(), b"plain");
        assert_eq!(site.read("/b/tile.bin?v=0123").unwrap(), b"tarred");
        assert_eq!(site.read("b/missing.bin").unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(site.read("../etc/passwd").is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
