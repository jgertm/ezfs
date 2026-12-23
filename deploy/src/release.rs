//! The release: the site as the public sees it, laid out for Cloudflare
//! (deploy/README.md, "What goes where").
//!
//! - **The page's files** (everything in the site's directory: the page,
//!   its code built with -c opt, the shaders, the indexes, the aircraft,
//!   the small data) are the Worker's static assets, at the paths the
//!   page asks for them by name. Written to the release's `apex/`, with
//!   the headers every one is served with (`_headers`).
//! - **Every file**, those and every file of the tars, is an object of
//!   the data bucket at `<digest>/<path>`, `digest` the start of its
//!   SHA-256 as the indexes name it (`?v=`): what the page fetches by
//!   digest it fetches there (`app/src/assets.rs`, `address`).
//!
//! `release.json` lists both, with each file's SHA-256, size, type and
//! where its bytes are in the site, for `publish` to upload what the
//! bucket and the Worker lack and to check what they serve.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The largest file Workers' static assets take, bytes: 25 MiB
/// (https://developers.cloudflare.com/workers/platform/limits/, 2026-12-05).
pub const MAX_ASSET_BYTES: u64 = 25 << 20;
/// The most files a Worker version may have on the Free plan; 100,000 on
/// the Paid (same page).
pub const FREE_ASSET_FILES: usize = 20_000;

/// The page's code, built with -c opt, where the site has it (//app:opt_page),
/// and where the page loads its code from without `?opt`.
const OPT_CODE: &str = "app/opt/";
const CODE: &str = "app/app/";
/// What the public site leaves out: the development build's code (the
/// -c opt build is served in its place), and the benchmark's page and
/// its scenes.
const LEFT_OUT: [&str; 3] = [CODE, "web/bench.html", "gallery/"];
/// Files the page asks for only by their digest, which are objects of
/// the data bucket and not static assets: the landmarks' meshes, the
/// airports' pavement and far fields (`app/src/landmarks.rs`), 19,000
/// files, which as assets would pass the Free plan's 20,000.
const BY_DIGEST_ONLY: [&str; 3] = ["lmk", "pav", "far"];
/// And the pages of the list of landmarks (landmark/src/index.rs, "The
/// pages"), which its root names by digest.
const PAGES_BY_DIGEST: &str = "assets/landmarks/landmarks_pages/";

fn by_digest_only(path: &str) -> bool {
    path.starts_with(PAGES_BY_DIGEST) || Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| BY_DIGEST_ONLY.contains(&e))
}

/// The indexes of tiles in the terrain's format (`terrain::Index`):
/// the terrain's, the land's colour's and the roads'. Without the
/// roads', their pages answered 404 under the labels the page asks by,
/// and the public site drew no road.
pub const TILE_INDEXES: [&str; 3] = terrain_format::INDEXES;
const ROADS_INDEX: &str = TILE_INDEXES[2];

/// The labels the page asks for an index's pages under, where they are
/// not the page's own digest: every page under a root is asked for under
/// the root page's digest, before the pages above it have come and said
/// its own (`terrain::Index`'s fetches, terrain/src/index.rs). Each such
/// page is an object under that label too: `(path, label)`.
pub fn page_labels(index: &str, paths: &[&str]) -> Result<Vec<(String, String)>, String> {
    let index = terrain_format::Index::from_json(index).map_err(|e| e.to_string())?;
    Ok(paths.iter().filter_map(|path| index.page_label(path).map(|label| (path.to_string(), label))).collect())
}

/// The stamped page and the build's id, replaced by the release's own.
pub const INDEX: &str = "web/index.html";
const BUILD: &str = "web/build.txt";

/// What the rule gives the tool: each file of the site's directory and
/// each tar, by the path it is served at (or, for a tar, its runfiles
/// path) and where it is in this action.
#[derive(Deserialize)]
pub struct Inputs {
    pub files: Vec<Input>,
    pub tars: Vec<Input>,
}

#[derive(Deserialize, Clone)]
pub struct Input {
    /// The path in the runfiles: what the site is served from.
    pub short: String,
    /// The path in this action.
    pub src: String,
}

/// Where a file's bytes are, in the runfiles of `//deploy`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A file of the release's `apex/`.
    Apex(String),
    /// A file of the site.
    File(String),
    /// Part of a tar of the site: the tar, the offset and the length.
    Tar(String, u64, u64),
}

/// A file of the release.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    /// For an asset its path, for an object its key.
    pub path: String,
    /// The SHA-256 of its bytes, hex.
    pub sha256: String,
    pub size: u64,
    pub content_type: String,
    pub source: Source,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Release {
    /// The build's id (web/stamp.py), of the code as shipped.
    pub build: String,
    /// The origin the page fetches by digest from.
    pub data_origin: String,
    /// The Worker's static assets, by path, without the leading slash.
    pub assets: Vec<Entry>,
    /// The data bucket's objects, by key.
    pub objects: Vec<Entry>,
    /// The headers every static asset is served with, as Cloudflare's
    /// `_headers` file: also written to `apex/_headers`.
    pub headers_file: String,
    /// The same headers as name and value, for what the Worker answers
    /// itself (a `_headers` rule does not reach those).
    pub headers: Vec<(String, String)>,
}

/// A file's version label as the indexes write it (`?v=`): the first 8
/// bytes of its SHA-256, hex (`terrain::Digest`, `landmark::index::digest`).
pub fn label(sha256_hex: &str) -> &str {
    &sha256_hex[..16]
}

/// The key of a file's object in the data bucket: what the page asks the
/// data origin for (`app/src/assets.rs`, `address`).
pub fn object_key(path: &str, sha256_hex: &str) -> String {
    format!("{}/{path}", label(sha256_hex))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Those of `asked` the public site does not serve, `asked` the
/// addresses the simulator asks its site for (app/headless/asked.rs): a
/// file by its name is a static asset; a file by its label (`path?v=<label>`) is the object
/// `<label>/<path>`, as the page asks the data origin for it
/// (`app/src/assets.rs`, `address`).
pub fn unserved<'a>(release: &Release, asked: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let assets: std::collections::BTreeSet<&str> = release.assets.iter().map(|e| e.path.as_str()).collect();
    let objects: std::collections::BTreeSet<&str> = release.objects.iter().map(|e| e.path.as_str()).collect();
    asked
        .into_iter()
        .filter(|address| {
            let label = address.split_once('?').and_then(|(path, query)| query.split('&').find_map(|pair| pair.strip_prefix("v=")).map(|label| (path, label)));
            match label {
                Some((path, label)) => !objects.contains(format!("{label}/{path}").as_str()),
                None => !assets.contains(address),
            }
        })
        .map(String::from)
        .collect()
}

/// The path a file of the site's directory is served at in the release,
/// or none for what it leaves out: the -c opt code in the place of the
/// development build's.
fn served(short: &str) -> Option<String> {
    if let Some(rest) = short.strip_prefix(OPT_CODE) {
        return Some(format!("{CODE}{rest}"));
    }
    if LEFT_OUT.iter().any(|out| short.starts_with(out)) {
        return None;
    }
    Some(short.to_string())
}

/// The page as the public gets it: the data origin and the commit
/// filled in.
pub fn public_page(page: &str, data_origin: &str, commit: &str) -> Result<String, String> {
    const EMPTY: &str = r#"<meta name="ezfs-data" content="">"#;
    if !page.contains(EMPTY) {
        return Err(format!("the page has no {EMPTY} to fill"));
    }
    if commit.trim().is_empty() {
        return Err("the site has no commit: is this a Git checkout?".into());
    }
    let page = site::with_commit(page, commit).ok_or("the page has no place for the commit")?;
    Ok(page.replace(EMPTY, &format!(r#"<meta name="ezfs-data" content="{data_origin}">"#)))
}

/// The page's inline scripts' hashes, as a Content-Security-Policy names
/// them: `'sha256-<base64>'` of each `<script>` without a `src`.
pub fn inline_script_hashes(page: &str) -> Vec<String> {
    let mut hashes = vec![];
    let mut rest = page;
    while let Some(open) = rest.find("<script") {
        let after = &rest[open..];
        let Some(tag_end) = after.find('>') else { break };
        let tag = &after[..tag_end];
        let body = &after[tag_end + 1..];
        let Some(close) = body.find("</script>") else { break };
        if !tag.contains("src=") {
            let digest = Sha256::digest(body[..close].as_bytes());
            hashes.push(format!("'sha256-{}'", base64::engine::general_purpose::STANDARD.encode(digest)));
        }
        rest = &body[close..];
    }
    hashes
}

/// The Content-Security-Policy the page is served with: only what the
/// page does. Its code and the sound's worklet from its own origin, the
/// wasm compiled (`'wasm-unsafe-eval'`, which allows WebAssembly and not
/// `eval`), its one inline script by its hash; styles inline (the touch
/// controls are placed with `style` attributes, app/src/touch.rs); data
/// fetched from its own origin and the data origin; nothing framed, no
/// plugins, no forms.
pub fn content_security_policy(page: &str, data_origin: &str) -> String {
    let scripts = inline_script_hashes(page).join(" ");
    [
        "default-src 'none'".to_string(),
        format!("script-src 'self' 'wasm-unsafe-eval' {scripts}"),
        "style-src 'self' 'unsafe-inline'".into(),
        "font-src 'self'".into(),
        "img-src 'self' data:".into(),
        format!("connect-src 'self' {data_origin}"),
        "manifest-src 'self'".into(),
        "worker-src 'self'".into(),
        "base-uri 'none'".into(),
        "form-action 'none'".into(),
        "frame-ancestors 'none'".into(),
        "object-src 'none'".into(),
    ]
    .join("; ")
}

/// The headers every file of the page is served with, and those of
/// single files.
///
/// - `Cache-Control: no-cache`: everything asked for by name is checked
///   with the origin each time, and comes again only if it changed (an
///   ETag), as `//server` serves it. What is asked for by digest comes
///   from the data origin, immutable.
/// - `X-Ezfs-Build`: the build, which the page compares with its
///   own on every file it asks for by name (README, "One build at a
///   time"). A deployment replaces all the assets at once, so every
///   file of it is of the same build.
/// - `X-Content-Type-Options`, `Referrer-Policy`: nothing sniffed, no
///   address sent on.
/// - `Cross-Origin-Opener-Policy: same-origin`: no other page keeps a
///   handle on this one's window. Not `Cross-Origin-Embedder-Policy`:
///   the page needs no cross-origin isolation (it shares no memory
///   between threads), and with it every object of the data origin
///   would have to say it may be embedded.
/// - `Permissions-Policy`: what the page never asks for, refused.
///   Gamepads, full screen and the screen's orientation stay allowed.
/// - Strict-Transport-Security is Cloudflare's, for the zone.
pub fn headers(page: &str, build: &str, data_origin: &str, wasm_size: Option<u64>) -> (String, Vec<(String, String)>) {
    let every: Vec<(String, String)> = vec![
        ("Cache-Control".into(), "no-cache".into()),
        ("X-Ezfs-Build".into(), build.into()),
        ("X-Content-Type-Options".into(), "nosniff".into()),
        ("Referrer-Policy".into(), "no-referrer".into()),
        ("Cross-Origin-Opener-Policy".into(), "same-origin".into()),
        ("Permissions-Policy".into(), "camera=(), microphone=(), geolocation=(), payment=(), usb=(), serial=(), bluetooth=(), hid=()".into()),
        ("Content-Security-Policy".into(), content_security_policy(page, data_origin)),
    ];
    let mut file = String::from("/*\n");
    for (name, value) in &every {
        file += &format!("  {name}: {value}\n");
    }
    // The page's loading bar reads the wasm's size, which compression
    // hides (web/page.html, `download`).
    if let Some(size) = wasm_size {
        file += &format!("/{CODE}app_bg.wasm\n  X-Uncompressed-Length: {size}\n");
    }
    (file, every)
}

pub const ROBOTS: &str = "robots.txt";

/// The files of an input: itself, or what a directory holds.
fn expand(input: &Input, into: &mut Vec<Input>) -> io::Result<()> {
    let path = Path::new(&input.src);
    if !path.is_dir() {
        into.push(input.clone());
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(path)?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        expand(&Input { short: format!("{}/{name}", input.short), src: format!("{}/{name}", input.src) }, into)?;
    }
    Ok(())
}

fn read(path: &str) -> io::Result<Vec<u8>> {
    fs::read(path).map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))
}

/// Makes the release: writes `apex/` and returns what `release.json`
/// holds.
#[allow(clippy::too_many_arguments)]
pub fn make(inputs: &Inputs, index: &Path, build: &Path, robots: &Path, data_origin: &str, apex: &Path, max_assets: usize, deck: Option<(&Path, &str)>) -> Result<Release, String> {
    let io = |e: io::Error| e.to_string();
    let build = fs::read_to_string(build).map_err(|e| format!("{}: {e}", build.display()))?.trim().to_string();
    let commit = inputs.files.iter().find(|f| f.short == site::COMMIT).ok_or_else(|| format!("no {} in the site", site::COMMIT))?;
    let commit = String::from_utf8(read(&commit.src).map_err(io)?).map_err(|e| e.to_string())?;
    let page = public_page(&fs::read_to_string(index).map_err(|e| format!("{}: {e}", index.display()))?, data_origin, &commit)?;
    laps::lap("read the page");

    // The site's directory, as served: a directory among the inputs (a
    // tree the build made) is its files.
    let mut expanded = vec![];
    for input in &inputs.files {
        expand(input, &mut expanded).map_err(io)?;
    }
    let mut files: BTreeMap<String, Input> = BTreeMap::new();
    for input in &expanded {
        if let Some(path) = served(&input.short) {
            if path != INDEX && path != BUILD && path != site::COMMIT {
                files.insert(path, input.clone());
            }
        }
    }
    if !files.contains_key(&format!("{CODE}app_bg.wasm")) {
        return Err(format!("no {OPT_CODE}app_bg.wasm in the site: is //app:opt_page among its files?"));
    }
    // The tars' files.
    let tars: Vec<String> = inputs.tars.iter().map(|t| t.src.clone()).collect();
    let tarred = site::tarred(Path::new(""), &tars.join(" ")).map_err(io)?;
    let short_of: BTreeMap<String, String> = inputs.tars.iter().map(|t| (t.src.clone(), t.short.clone())).collect();
    laps::lap("listed the tars");

    // Every file's bytes are hashed, on every core.
    enum Bytes {
        File(Input),
        Tar((std::sync::Arc<PathBuf>, u64, usize)),
    }
    let mut every: Vec<(String, Bytes)> = files.iter().map(|(path, input)| (path.clone(), Bytes::File(input.clone()))).collect();
    for (path, place) in &tarred {
        if files.contains_key(path) {
            return Err(format!("{path}: in the site's directory and in a tar"));
        }
        every.push((path.clone(), Bytes::Tar(place.clone())));
    }
    let hashed = laps::parallel::map(&every, |_, (path, bytes)| -> Result<(String, u64), String> {
        let content = match bytes {
            Bytes::File(input) => read(&input.src).map_err(io)?,
            Bytes::Tar(place) => site::read_at(place).map_err(|e| format!("{path}: {e}"))?,
        };
        Ok((sha256_hex(&content), content.len() as u64))
    });
    laps::lap("hashed every file");

    let mut assets = vec![];
    let mut objects = vec![];
    let mut too_large = vec![];
    for ((path, bytes), hashed) in every.iter().zip(hashed) {
        let (sha256, size) = hashed?;
        let content_type = site::content_type(Path::new(path)).to_string();
        let source = match bytes {
            Bytes::File(input) => Source::File(input.short.clone()),
            Bytes::Tar((tar, offset, length)) => {
                let tar = tar.to_str().ok_or("a tar's path is not UTF-8")?;
                Source::Tar(short_of[tar].clone(), *offset, *length as u64)
            }
        };
        objects.push(Entry { path: object_key(path, &sha256), sha256: sha256.clone(), size, content_type: content_type.clone(), source });
        if let (Bytes::File(input), false) = (bytes, by_digest_only(path)) {
            if size > MAX_ASSET_BYTES {
                too_large.push(format!("{path} ({size} bytes)"));
            }
            assets.push(Entry { path: path.clone(), sha256, size, content_type, source: Source::Apex(path.clone()) });
            let to = apex.join(path);
            fs::create_dir_all(to.parent().expect("a file's directory")).map_err(io)?;
            fs::copy(&input.src, &to).map_err(|e| format!("{} to {}: {e}", input.src, to.display()))?;
        }
    }
    // The index pages again, under the labels the page asks for them by.
    let paths: Vec<&str> = every.iter().map(|(path, _)| path.as_str()).collect();
    let by_path: BTreeMap<String, Entry> = objects.iter().map(|o| (o.path.split_once('/').expect("a key").1.to_string(), o.clone())).collect();
    for index in TILE_INDEXES {
        // A site without roads (a test's) has no index of them.
        if index == ROADS_INDEX && !files.contains_key(index) {
            continue;
        }
        let input = files.get(index).ok_or_else(|| format!("{index}: not in the site"))?;
        let json = fs::read_to_string(&input.src).map_err(|e| format!("{}: {e}", input.src))?;
        for (path, label) in page_labels(&json, &paths).map_err(|e| format!("{index}: {e}"))? {
            let entry = &by_path[&path];
            let key = format!("{label}/{path}");
            if key != entry.path {
                objects.push(Entry { path: key, ..entry.clone() });
            }
        }
    }
    laps::lap("labelled the index pages");
    if !too_large.is_empty() {
        return Err(format!("larger than a static asset may be ({MAX_ASSET_BYTES} bytes): {}", too_large.join(", ")));
    }
    laps::lap("copied the page's files");

    // The page, the build's id and robots.txt, written here.
    let wasm_size = assets.iter().find(|a| a.path == format!("{CODE}app_bg.wasm")).map(|a| a.size);
    let robots = read(robots.to_str().ok_or("robots.txt's path is not UTF-8")?).map_err(io)?;
    // The page at `/` too: the static assets serve `/index.html` there.
    for (path, content) in [
        (INDEX.to_string(), page.clone().into_bytes()),
        ("index.html".to_string(), page.clone().into_bytes()),
        (BUILD.to_string(), format!("{build}\n").into_bytes()),
        (ROBOTS.to_string(), robots),
    ] {
        let to = apex.join(&path);
        fs::create_dir_all(to.parent().expect("a file's directory")).map_err(io)?;
        fs::write(&to, &content).map_err(io)?;
        assets.push(Entry {
            sha256: sha256_hex(&content),
            size: content.len() as u64,
            content_type: site::content_type(Path::new(&path)).to_string(),
            source: Source::Apex(path.clone()),
            path,
        });
    }
    if let Some((dir, short)) = deck {
        let (deck_assets, deck_objects) = deck_download(dir, short, apex)?;
        assets.extend(deck_assets);
        objects.extend(deck_objects);
        laps::lap("the Deck's download");
    }
    assets.sort_by(|a, b| a.path.cmp(&b.path));
    objects.sort_by(|a, b| a.path.cmp(&b.path));
    let broken = broken_links(&assets, apex, deck.is_some())?;
    if !broken.is_empty() {
        return Err(format!("links to what the release does not serve: {}", broken.join(", ")));
    }
    if assets.len() > max_assets {
        return Err(format!("{} files for the Worker's static assets; at most {max_assets}", assets.len()));
    }
    let (headers_file, headers) = headers(&page, &build, data_origin, wasm_size);
    fs::write(apex.join("_headers"), &headers_file).map_err(io)?;
    laps::lap("wrote the release");
    Ok(Release { build, data_origin: data_origin.to_string(), assets, objects, headers_file, headers })
}

/// The links and sources of a page, as written in its `href="…"` and
/// `src="…"`, and what its script fetches (`fetch("…")`).
pub fn links(page: &str) -> Vec<String> {
    let mut found = vec![];
    for attribute in ["href=\"", "src=\"", "fetch(\""] {
        let mut rest = page;
        while let Some(at) = rest.find(attribute) {
            rest = &rest[at + attribute.len()..];
            if let Some(end) = rest.find('"') {
                found.push(rest[..end].to_string());
            }
        }
    }
    found
}

/// The pages at a directory of their own (`site::PAGES`) whose links
/// within the site name no asset: the About page's to the Deck's page,
/// the Credits, the logo. The Deck's page is there only with the Deck's
/// download.
fn broken_links(assets: &[Entry], apex: &Path, with_deck: bool) -> Result<Vec<String>, String> {
    let served: std::collections::BTreeSet<&str> = assets.iter().map(|a| a.path.as_str()).collect();
    let mut broken = vec![];
    let pages = served.iter().filter(|path| site::PAGES.iter().any(|p| path.starts_with(&format!("{p}/")) && (path.ends_with(".html") || path.ends_with(".js"))));
    for &page in pages {
        let text = fs::read_to_string(apex.join(page)).map_err(|e| format!("{page}: {e}"))?;
        for link in links(&text) {
            let Some(path) = link.strip_prefix('/') else { continue };
            let path = path.split(['?', '#']).next().unwrap_or("");
            let path = if path.is_empty() || path.ends_with('/') { format!("{path}index.html") } else { path.to_string() };
            if !served.contains(path.as_str()) && !(path == "deck/index.html" && !with_deck) {
                broken.push(format!("{page}: {link}"));
            }
        }
    }
    Ok(broken)
}

/// Where the Deck's download is served: its page, installer and
/// manifest under the site's `deck/`, its chunks in the bucket under
/// their digests (deck/src/parts.rs).
pub const DECK: &str = "deck/";

/// The Deck's download (//deck:download) as assets and objects: each
/// file of its `site/` an asset at `deck/`, copied into `apex`; each
/// chunk of its `objects/` an object by its digest, its bytes read from
/// the runfiles at `short`. The manifest must name every chunk by the
/// key it gets here.
pub fn deck_download(dir: &Path, short: &str, apex: &Path) -> Result<(Vec<Entry>, Vec<Entry>), String> {
    let io = |e: io::Error| e.to_string();
    let mut site = vec![];
    expand(&Input { short: String::new(), src: dir.join("site").to_string_lossy().into_owned() }, &mut site).map_err(io)?;
    let mut assets = vec![];
    for file in &site {
        let name = file.short.trim_start_matches('/');
        let path = format!("{DECK}{name}");
        let bytes = read(&file.src).map_err(io)?;
        let to = apex.join(&path);
        fs::create_dir_all(to.parent().expect("a file's directory")).map_err(io)?;
        fs::write(&to, &bytes).map_err(io)?;
        assets.push(Entry { sha256: sha256_hex(&bytes), size: bytes.len() as u64, content_type: site::content_type(Path::new(&path)).to_string(), source: Source::Apex(path.clone()), path });
    }
    let mut chunks = vec![];
    expand(&Input { short: String::new(), src: dir.join("objects").to_string_lossy().into_owned() }, &mut chunks).map_err(io)?;
    let hashed = laps::parallel::map(&chunks, |_, file| -> Result<Entry, String> {
        let bytes = read(&file.src).map_err(io)?;
        let path = file.short.trim_start_matches('/').to_string();
        let sha256 = sha256_hex(&bytes);
        Ok(Entry { path: object_key(&path, &sha256), sha256, size: bytes.len() as u64, content_type: site::BINARY.to_string(), source: Source::File(format!("{short}/objects/{path}")) })
    });
    let objects = hashed.into_iter().collect::<Result<Vec<_>, String>>()?;
    let manifest: serde_json::Value = serde_json::from_slice(&read(&dir.join("site/manifest.json").to_string_lossy()).map_err(io)?).map_err(|e| format!("the Deck's manifest: {e}"))?;
    let named: std::collections::BTreeSet<&str> =
        manifest["parts"].as_array().into_iter().flatten().flat_map(|p| p["chunks"].as_array().into_iter().flatten()).filter_map(|c| c["key"].as_str()).collect();
    let keys: std::collections::BTreeSet<&str> = objects.iter().map(|o| o.path.as_str()).collect();
    if named != keys {
        return Err(format!("the Deck's manifest names {} chunks, its objects are {}: not the same", named.len(), keys.len()));
    }
    Ok((assets, objects))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file asked for by a label that is not its own is not served:
    /// the bucket has it under its own alone.
    #[test]
    fn what_the_page_asks_for_is_held_to_the_release() {
        let entry = |path: &str| Entry { path: path.into(), sha256: String::new(), size: 0, content_type: String::new(), source: Source::Apex(path.into()) };
        let release = Release {
            build: String::new(),
            data_origin: String::new(),
            assets: vec![entry("assets/index.json")],
            objects: vec![entry("0123456789abcdef/assets/tiles/00_00.geoid"), entry("fedcba9876543210/assets/index.json")],
            headers_file: String::new(),
            headers: vec![],
        };
        let asked = ["assets/index.json", "assets/tiles/00_00.geoid?v=0123456789abcdef", "assets/tiles/00_00.geoid?v=aaaaaaaaaaaaaaaa", "assets/tiles/00_00.geoid"];
        assert_eq!(unserved(&release, asked), ["assets/tiles/00_00.geoid?v=aaaaaaaaaaaaaaaa", "assets/tiles/00_00.geoid"]);
    }

    #[test]
    fn a_page_links() {
        assert_eq!(links(r#"<a href="/deck/">x</a><img src="/brand/logo.svg"><a href="https://x/issues">"#), ["/deck/", "https://x/issues", "/brand/logo.svg"]);
    }

    #[test]
    fn the_development_code_is_replaced_by_the_optimised() {
        assert_eq!(served("app/opt/app.js").as_deref(), Some("app/app/app.js"));
        assert_eq!(served("app/app/app.js"), None);
        assert_eq!(served("web/bench.html"), None);
        assert_eq!(served("assets/terrain/terrain.json").as_deref(), Some("assets/terrain/terrain.json"));
    }

    /// The key is what the page asks the data origin for: the label the
    /// indexes write, which is the start of the SHA-256
    /// (terrain/src/page.rs's test of "abc").
    #[test]
    fn an_object_is_named_by_its_digest() {
        let sha = sha256_hex(b"abc");
        assert_eq!(label(&sha), "ba7816bf8f01cfea");
        assert_eq!(object_key("assets/terrain/a.ter", &sha), "ba7816bf8f01cfea/assets/terrain/a.ter");
    }

    /// A page under a root is asked for under the root page's digest;
    /// the root page itself too (it is its own digest there).
    #[test]
    fn index_pages_are_labelled_as_the_page_asks_for_them() {
        let index = r#"{"format": 3, "sets": [{"name": "world", "dir": "tiles", "root_level": 0, "block_level": 3, "leaf_level": 7,
            "page_levels": [0, 3], "roots": [{"x": 0, "y": 0, "page": "b45facb4ca3c8ea7"}, {"x": 1, "y": 0, "page": "0123456789abcdef"}]}]}"#;
        let paths = ["tiles/world_top_0_0_0/0/0/0.page", "tiles/world_3_2_5/3/2/5.page", "tiles/world_3_9_1/3/9/1.page", "tiles/world_3_2_5/4/4/10.ter", "other/world_3_2_5/3/2/5.page"];
        assert_eq!(
            page_labels(index, &paths).unwrap(),
            [
                ("tiles/world_top_0_0_0/0/0/0.page".to_string(), "b45facb4ca3c8ea7".to_string()),
                ("tiles/world_3_2_5/3/2/5.page".to_string(), "b45facb4ca3c8ea7".to_string()),
                ("tiles/world_3_9_1/3/9/1.page".to_string(), "0123456789abcdef".to_string()),
            ]
        );
    }

    #[test]
    fn the_page_is_told_its_data_origin_and_its_script_is_hashed() {
        let page = "<meta name=\"ezfs-data\" content=\"\"><meta name=\"ezfs-commit\" content=\"\">\n<script type=\"module\">run();</script><script src=\"/x.js\"></script>";
        let public = public_page(page, "https://data.ezfs.fly", "0123abcde\n").unwrap();
        assert!(public.contains(r#"<meta name="ezfs-commit" content="0123abcde">"#));
        assert!(public_page(page, "https://data.ezfs.fly", "\n").is_err(), "no commit");
        assert!(public.contains(r#"content="https://data.ezfs.fly""#));
        // Python: base64.b64encode(hashlib.sha256(b'run();').digest())
        assert_eq!(inline_script_hashes(&public), ["'sha256-vUOElbTHLp1UxxGV/I6teJfpCV5vgaasYjEhPKN2fqQ='"]);
        assert!(public_page("<html>", "x", "0123abcde").is_err());
        let csp = content_security_policy(&public, "https://data.ezfs.fly");
        assert!(csp.contains("connect-src 'self' https://data.ezfs.fly"));
        assert!(csp.contains("'wasm-unsafe-eval'"));
        assert!(!csp.contains("'unsafe-eval'"));
    }
}
