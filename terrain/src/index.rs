//! Which terrain tiles exist, where their files are, and what version
//! each is.
//!
//! Tiles are published in sets. A set is the tiles under a list of root
//! tiles, down to a leaf level at most. Sets do not overlap, so a tile
//! belongs to at most one, and coverage of any shape and depth is a list
//! of sets: a coarse one for the whole world, regional ones below it,
//! finer patches below those. Within a set, a tile exists only if its
//! parent does, so the tiles under a root form one tree with no holes
//! above anything.
//!
//! # The index
//!
//! The index is a Merkle tree. Its root is a small JSON file that lists
//! the sets; below it each set has a tree of pages (see `page`) that say
//! which tiles exist and give a digest of each tile's file. The root
//! holds the digest of the top page under each root tile, a page holds
//! the digests of the pages below it, and so a file's digest changes
//! exactly when the file or something below it does. Pages and tiles are
//! asked for as `<path>?v=<digest>`, which a server may let a browser
//! keep for good; the root is the one file a browser has to ask about
//! again. After a rebuild that changed one tile, what is new to a browser
//! is the root, the pages on the way down to that tile, and the tile.
//!
//! ```json
//! {
//!   "format": 3,
//!   "sets": [
//!     {
//!       "name": "world",
//!       "dir": "assets/terrain",
//!       "root_level": 0,
//!       "block_level": 3,
//!       "leaf_level": 7,
//!       "page_levels": [0, 3],
//!       "roots": [
//!         {"x": 0, "y": 0, "page": "3f9a01c2d4e5b677"},
//!         {"x": 1, "y": 0, "page": "90b1c53e07aa41d2"}
//!       ]
//!     }
//!   ]
//! }
//! ```
//!
//! `page_levels` are the levels pages are rooted at, from the root level
//! down. A page lists the tiles from its own level to just above the
//! next page level, and the pages at that level; the pages of the last
//! level list the tiles down to the leaf level. Above, the world's two
//! top pages list levels 0 to 2 and the 64 pages at level 3 below each,
//! which list levels 3 to 7. A page holds at most 1365 digests (see
//! `page`), so a set of any size is a matter of more page levels: the
//! world to level 13 would have them at 0, 3 and 8.
//!
//! # Files
//!
//! A set's files are grouped into directories under `dir`, one for each
//! tile at the set's block level and everything below it:
//! `<name>_<block level>_<x>_<y>/<level>/<x>/<y>.ter`. Tiles above the
//! block level, if the roots are, go by root:
//! `<name>_top_<root level>_<x>_<y>/<level>/<x>/<y>.ter`. A page is beside
//! its root tile, as `<level>/<x>/<y>.page`. The block level is a page
//! level, so that a page never lists tiles of two directories.
//!
//! # Asking before knowing
//!
//! Whether a tile exists is known once the page that lists it is loaded,
//! and until then it is not: `presence` says which. So as not to take a
//! round trip to the server per page level, a page may be asked for
//! before the one above it has arrived.
//!
//! A page is therefore not asked for under its own digest, which only
//! the page above knows, but under the digest of the page at the top of
//! its set, which is in the root. That is as sound: a page's digest
//! settles everything below it. And it gives each page one address,
//! whichever of the pages arrives first, so a browser never fetches or
//! keeps the same page twice. The price is that every page of a set is
//! fetched again after any change under its top page. Pages are small
//! and only those on the way to what is being looked at are fetched.
//! Tiles are asked for under their own digests, so a tile is fetched
//! again only when it has itself changed.
//!
//! # Where this comes from
//!
//! - A root that names a few top pages, and pages that name the pages
//!   below: PMTiles v3's root and leaf directories, without the byte
//!   ranges, since here every page and tile is a file of its own.
//! - Fixed levels per page, and bits for which tiles and which pages
//!   below exist: the subtrees of OGC 3D Tiles 1.1 implicit tiling. See
//!   `page`.
//! - Knowing what exists below before asking for it, so that a missing
//!   tile costs no request: the `available` ranges of Cesium's
//!   quantized-mesh `layer.json`, and its metadata extension that hands
//!   out availability a few levels at a time.
//! - Addressing by digest all the way up is a Merkle tree, as in git.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::address::TileId;
use crate::page::{self, Digest, Page};

const FORMAT: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileSet {
    pub name: String,
    /// Directory holding the set's files, as a path the files are served
    /// under.
    pub dir: String,
    pub root_level: u8,
    /// The level the set's files are grouped into directories at; between
    /// the root and leaf levels.
    pub block_level: u8,
    pub leaf_level: u8,
    /// The levels index pages are rooted at: the root level first, then
    /// downwards, the block level among them.
    pub page_levels: Vec<u8>,
    /// The extension of the set's files: "ter" for terrain tiles, which
    /// is what a set holds unless it says otherwise. The index is the
    /// same for anything cut along the quadtree: the roads' tiles
    /// (`road`) are a set with "road".
    #[serde(default = "terrain_extension", skip_serializing_if = "is_terrain_extension")]
    pub extension: String,
    /// (x, y) of each root tile, at `root_level`, and the digest of the
    /// page rooted there.
    #[serde(with = "roots")]
    pub roots: BTreeMap<(u32, u32), Digest>,
    /// Whether its tiles are the set above them made finer where a carve
    /// asks for it, and that set's leaves' own triangles elsewhere
    /// (`tiler fine`): drawn only where they differ from them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub finer: bool,
}

fn terrain_extension() -> String {
    "ter".into()
}

fn is_terrain_extension(extension: &String) -> bool {
    extension == "ter"
}

/// Root tiles as they are written: a list of `{"x", "y", "page"}`.
mod roots {
    use super::*;
    use serde::de::Error;
    use serde::{Deserializer, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Root {
        x: u32,
        y: u32,
        page: Digest,
    }

    // Serde's `with` calls it.
    #[allow(dead_code)]
    pub fn serialize<S: Serializer>(roots: &BTreeMap<(u32, u32), Digest>, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(roots.iter().map(|(&(x, y), &page)| Root { x, y, page }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<(u32, u32), Digest>, D::Error> {
        let listed = Vec::<Root>::deserialize(d)?;
        let roots: BTreeMap<_, _> = listed.iter().map(|root| ((root.x, root.y), root.page)).collect();
        match roots.len() == listed.len() {
            true => Ok(roots),
            false => Err(D::Error::custom("a root tile is listed twice")),
        }
    }
}

/// A file of the index or a tile, named by the tile it is, or is rooted
/// at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Item {
    Tile(TileId),
    Page(TileId),
}

/// A file to ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetch {
    pub item: Item,
    /// Where the file is served.
    pub path: String,
    /// The digest to ask for it under. A tile's is its own. A page's is
    /// that of the page at the top of its set, which is in the index's
    /// root and changes whenever anything below it does: a page can then
    /// be asked for before the page above it has arrived, and is always
    /// asked for at the same address, so a browser never holds the same
    /// page twice.
    pub version: Digest,
    /// Whether the file is known to exist. If not, it is a page asked
    /// for ahead of the page above it, and there may turn out to be no
    /// such page.
    pub certain: bool,
}

impl Fetch {
    /// The address of this version of the file. What is served there
    /// never changes.
    pub fn address(&self) -> String {
        format!("{}?v={}", self.path, self.version)
    }
}

/// Whether a tile exists, as far as the pages loaded so far say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// It exists, and this is its file's digest.
    Present(Digest),
    /// It does not exist.
    Absent,
    /// The page that lists it is not loaded, and no page loaded above
    /// rules it out. `Index::towards` gives the pages to load.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Index {
    pub sets: Vec<TileSet>,
    /// The pages loaded so far, by root tile.
    pages: HashMap<TileId, Page>,
}

#[derive(Debug)]
pub enum IndexError {
    Malformed(String),
    UnsupportedFormat(u32),
    /// Two sets both claim a tile.
    Overlap(String, String, TileId),
    /// A page that no set has, or not with those levels.
    Misplaced(TileId),
}

impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            IndexError::Malformed(e) => write!(f, "malformed terrain index: {e}"),
            IndexError::UnsupportedFormat(v) => write!(f, "unsupported terrain index format {v}"),
            IndexError::Overlap(a, b, id) => write!(
                f,
                "tile sets {a} and {b} both hold tile {}/{}/{}",
                id.level, id.x, id.y
            ),
            IndexError::Misplaced(id) => write!(
                f,
                "no tile set has such a page at {}/{}/{}",
                id.level, id.x, id.y
            ),
        }
    }
}

impl std::error::Error for IndexError {}

impl TileSet {
    /// The root of this set that `id` is under, if `id` is where the set
    /// could hold a tile. Whether it does is for the set's pages to say.
    fn root_of(&self, id: TileId) -> Option<TileId> {
        if id.level < self.root_level || id.level > self.leaf_level {
            return None;
        }
        let root = id.ancestor(self.root_level);
        self.roots.contains_key(&(root.x, root.y)).then_some(root)
    }

    fn root_tiles(&self) -> impl Iterator<Item = TileId> + '_ {
        self.roots.keys().map(|&(x, y)| TileId {
            level: self.root_level,
            x,
            y,
        })
    }

    /// A tile both sets could hold, if they overlap. Sets are the
    /// subtrees under their roots, so they overlap exactly when a root
    /// of one is inside the other.
    fn overlap(&self, other: &TileSet) -> Option<TileId> {
        self.root_tiles()
            .find(|&root| other.root_of(root).is_some())
            .or_else(|| other.root_tiles().find(|&root| self.root_of(root).is_some()))
    }

    /// Checks that the set's levels and roots make sense together.
    fn check(&self) -> Result<(), IndexError> {
        let bad = |why: String| Err(IndexError::Malformed(format!("tile set {}: {why}", self.name)));
        // Columns are counted in 32 bits, which level 31 fills.
        if self.root_level > self.block_level || self.block_level > self.leaf_level || self.leaf_level > 31 {
            return bad("its root, block and leaf levels are out of order".into());
        }
        if self.page_levels.first() != Some(&self.root_level)
            || !self.page_levels.windows(2).all(|pair| pair[0] < pair[1])
        {
            return bad("its page levels do not go down from its root level".into());
        }
        if !self.page_levels.contains(&self.block_level) {
            return bad("no page is rooted at its block level".into());
        }
        for &level in &self.page_levels {
            match page::extent(&self.page_levels, self.leaf_level, level) {
                Some((levels, children)) if levels <= if children { 5 } else { 6 } => {}
                Some((levels, _)) => return bad(format!("the pages at level {level} would hold {levels} levels")),
                None => return bad(format!("page level {level} is below its leaf level")),
            }
        }
        let (columns, rows) = (2u64 << self.root_level, 1u64 << self.root_level);
        match self.roots.keys().find(|&&(x, y)| x as u64 >= columns || y as u64 >= rows) {
            Some((x, y)) => bad(format!("there is no tile {}/{x}/{y}", self.root_level)),
            None => Ok(()),
        }
    }

    /// The name of the directory holding the files of a tile that the
    /// set could hold.
    pub fn directory(&self, id: TileId) -> String {
        let (group, top) = if id.level >= self.block_level {
            (id.ancestor(self.block_level), "")
        } else {
            (id.ancestor(self.root_level), "top_")
        };
        format!("{}_{top}{}_{}_{}", self.name, group.level, group.x, group.y)
    }

    /// The root tile of the page that lists a tile the set could hold.
    pub fn page_of(&self, id: TileId) -> TileId {
        let level = self.page_levels.iter().rev().find(|&&level| level <= id.level);
        id.ancestor(level.copied().unwrap_or(self.root_level))
    }

    fn tile_path(&self, id: TileId) -> String {
        format!("{}/{}/{}", self.dir, self.directory(id), id.file(&self.extension))
    }

    fn page_path(&self, page: TileId) -> String {
        format!("{}/{}/{}", self.dir, self.directory(page), page.page_path())
    }
}

/// The indexes of tiles in this format a site has, by their served
/// paths: the terrain's, the land's colour's and the roads'.
pub const INDEXES: [&str; 3] = ["assets/terrain/terrain.json", "assets/land/land.json", "assets/roads/roads.json"];

impl Index {
    /// The label a page of this index is asked for under (`?v=`), where
    /// `path` is the served path of one: every page under a root is
    /// asked for under the root page's digest, before the pages above it
    /// have come and said its own (`towards`).
    pub fn page_label(&self, path: &str) -> Option<String> {
        self.sets.iter().find_map(|set| {
            let rest = path.strip_prefix(&format!("{}/", set.dir))?.strip_suffix(".page")?;
            let parts: Vec<&str> = rest.split('/').collect();
            let [directory, level, x, y] = parts[..] else { return None };
            let id = TileId { level: level.parse().ok()?, x: x.parse().ok()?, y: y.parse().ok()? };
            if id.level < set.root_level || set.directory(id) != directory {
                return None;
            }
            let root = id.ancestor(set.root_level);
            set.roots.get(&(root.x, root.y)).map(|digest| digest.to_string())
        })
    }

    /// Builds an index with no pages loaded, checking that no two sets
    /// could hold the same tile.
    pub fn new(sets: Vec<TileSet>) -> Result<Index, IndexError> {
        for (n, a) in sets.iter().enumerate() {
            a.check()?;
            for b in &sets[n + 1..] {
                if let Some(id) = a.overlap(b) {
                    return Err(IndexError::Overlap(a.name.clone(), b.name.clone(), id));
                }
            }
        }
        Ok(Index {
            sets,
            pages: HashMap::new(),
        })
    }

    /// Reads the root of the index.
    pub fn from_json(json: &str) -> Result<Index, IndexError> {
        #[derive(Deserialize)]
        struct File {
            format: u32,
            #[serde(default)]
            sets: serde_json::Value,
        }
        let file: File =
            serde_json::from_str(json).map_err(|e| IndexError::Malformed(e.to_string()))?;
        if file.format != FORMAT {
            return Err(IndexError::UnsupportedFormat(file.format));
        }
        let sets = serde_json::from_value(file.sets).map_err(|e| IndexError::Malformed(e.to_string()))?;
        Index::new(sets)
    }

    /// Writes the root of the index, without whitespace: it is the one
    /// file a browser asks about on every visit.
    pub fn to_json(&self) -> String {
        #[derive(Serialize)]
        struct File<'a> {
            format: u32,
            sets: &'a [TileSet],
        }
        let file = File {
            format: FORMAT,
            sets: &self.sets,
        };
        serde_json::to_string(&file).expect("an index is plain data") + "\n"
    }

    /// The set that could hold a tile.
    /// Whether a tile is of a set of finer ground (`TileSet::finer`).
    pub fn is_finer(&self, id: TileId) -> bool {
        self.set_of(id).is_some_and(|set| set.finer)
    }

    fn set_of(&self, id: TileId) -> Option<&TileSet> {
        self.sets.iter().find(|set| set.root_of(id).is_some())
    }

    /// Takes in a page, after which what it lists is known.
    pub fn insert_page(&mut self, page: Page) -> Result<(), IndexError> {
        let expected = self
            .set_of(page.root)
            .and_then(|set| page::extent(&set.page_levels, set.leaf_level, page.root.level));
        if expected != Some((page.levels, page.has_children())) {
            return Err(IndexError::Misplaced(page.root));
        }
        self.pages.insert(page.root, page);
        Ok(())
    }

    pub fn page_loaded(&self, page: TileId) -> bool {
        self.pages.contains_key(&page)
    }

    /// The path of a tile's file, or `None` if no set could hold the
    /// tile. Whether there is such a file is what `presence` says.
    pub fn locate(&self, id: TileId) -> Option<String> {
        self.set_of(id).map(|set| set.tile_path(id))
    }

    /// Whether a tile exists.
    pub fn presence(&self, id: TileId) -> Presence {
        let Some(set) = self.set_of(id) else {
            return Presence::Absent;
        };
        // The page that lists the tile settles it.
        if let Some(page) = self.pages.get(&set.page_of(id)) {
            return page.tile(id).map_or(Presence::Absent, Presence::Present);
        }
        // Failing that, a page further up may know that there is nothing
        // on the way down to it.
        let levels = set.page_levels.iter().take_while(|&&level| level <= id.level);
        let ruled_out = levels.zip(&set.page_levels[1..]).any(|(&level, &next)| {
            next <= id.level
                && self
                    .pages
                    .get(&id.ancestor(level))
                    .is_some_and(|page| page.child(id.ancestor(next)).is_none())
        });
        if ruled_out { Presence::Absent } else { Presence::Unknown }
    }

    /// What to fetch next to come by a tile: its file if it is known to
    /// exist, nothing if it is known not to, and otherwise the pages
    /// that are missing on the way down to the one that lists it, top
    /// first. Those can all be asked for at once.
    pub fn towards(&self, id: TileId) -> Vec<Fetch> {
        let Some(set) = self.set_of(id) else {
            return Vec::new();
        };
        match self.presence(id) {
            Presence::Absent => return Vec::new(),
            Presence::Present(version) => {
                return vec![Fetch {
                    item: Item::Tile(id),
                    path: set.tile_path(id),
                    version,
                    certain: true,
                }];
            }
            Presence::Unknown => {}
        }
        let root = id.ancestor(set.root_level);
        // Every page under a root is asked for under the root page's
        // digest; `certain` is whether the next page is known to exist.
        let version = set.roots[&(root.x, root.y)];
        let mut certain = true;
        let mut fetches = Vec::new();
        let levels = set.page_levels.iter().take_while(|&&level| level <= id.level);
        for (n, &level) in levels.enumerate() {
            let page = id.ancestor(level);
            match self.pages.get(&page) {
                // A loaded page says whether there is one below it, and
                // nothing above it is needed any more.
                Some(loaded) => {
                    fetches.clear();
                    let below = set.page_levels.get(n + 1).and_then(|&next| loaded.child(id.ancestor(next)));
                    if below.is_none() {
                        return Vec::new();
                    }
                    certain = true;
                }
                None => {
                    fetches.push(Fetch {
                        item: Item::Page(page),
                        path: set.page_path(page),
                        version,
                        certain,
                    });
                    certain = false;
                }
            }
        }
        fetches
    }

    /// Every page that is known to exist and not loaded: the top pages,
    /// and those listed by the pages loaded so far. Loading these until
    /// there are none loads the whole index, which is for tools and
    /// tests that have the files at hand.
    pub fn unloaded_pages(&self) -> Vec<Fetch> {
        let tops = self.sets.iter().flat_map(|set| {
            set.root_tiles().zip(set.roots.values().copied()).map(move |(root, digest)| (set, root, digest))
        });
        let below = self.pages.values().flat_map(|page| {
            let set = self.set_of(page.root);
            page.children().filter_map(move |(root, digest)| Some((set?, root, digest)))
        });
        let mut fetches: Vec<Fetch> = tops
            .chain(below)
            .filter(|(_, root, _)| !self.page_loaded(*root))
            .map(|(set, root, version)| Fetch {
                item: Item::Page(root),
                path: set.page_path(root),
                version,
                certain: true,
            })
            .collect();
        fetches.sort_by_key(|fetch| fetch.item);
        fetches
    }

    /// Every tile known to exist, with its digest: the tiles listed by
    /// the pages loaded so far.
    pub fn tiles(&self) -> impl Iterator<Item = (TileId, Digest)> + '_ {
        self.pages.values().flat_map(Page::tiles)
    }

    /// The tiles to start from: the root tiles that have no parent a set
    /// could hold. With a set covering the whole world these are the two
    /// level 0 tiles; without one, the roots of each region. A root tile
    /// always exists.
    pub fn entry_tiles(&self) -> Vec<TileId> {
        self.sets
            .iter()
            .flat_map(TileSet::root_tiles)
            .filter(|root| root.level == 0 || self.set_of(root.ancestor(root.level - 1)).is_none())
            .collect()
    }

    /// The finest level any set reaches.
    pub fn deepest(&self) -> u8 {
        self.sets.iter().map(|set| set.leaf_level).max().unwrap_or(0)
    }

    /// Every tile containing a point given in degrees that is not known
    /// to be absent, from the coarsest to the finest, with what is known
    /// of it: `Present` or `Unknown`.
    pub fn column(&self, lat: f64, lon: f64) -> Vec<(TileId, Presence)> {
        (0..=self.deepest())
            .map(|level| TileId::containing(level, lat, lon))
            .map(|id| (id, self.presence(id)))
            .filter(|(_, presence)| *presence != Presence::Absent)
            .collect()
    }

    /// The finest tile containing a point given in degrees that is known
    /// to exist. With every page loaded, that is the finest there is.
    pub fn finest(&self, lat: f64, lon: f64) -> Option<TileId> {
        (0..=self.deepest())
            .rev()
            .map(|level| TileId::containing(level, lat, lon))
            .find(|&id| matches!(self.presence(id), Presence::Present(_)))
    }
}

/// Indexes made up for tests, here and elsewhere: `terrain`'s.
pub mod testing {
    use super::*;

    /// A tile's made-up digest.
    pub fn digest(id: TileId) -> Digest {
        Digest::of(id.path().as_bytes())
    }

    /// A set with the given levels and roots; pages are rooted at its
    /// root level and, if that is lower, its block level.
    pub fn set(name: &str, root_level: u8, block_level: u8, leaf_level: u8, roots: &[(u32, u32)]) -> TileSet {
        let mut page_levels = vec![root_level, block_level];
        page_levels.dedup();
        TileSet {
            name: name.into(),
            dir: "tiles".into(),
            root_level,
            block_level,
            leaf_level,
            page_levels,
            extension: "ter".into(),
            roots: roots.iter().map(|&root| (root, Digest([0; 8]))).collect(),
            finer: false,
        }
    }

    /// Builds the pages of a set whose tiles are those under its roots
    /// for which `exists` holds, and puts the top pages' digests in the
    /// set. `exists` must hold for a tile's parent if it holds for the
    /// tile.
    pub fn paged(mut set: TileSet, exists: impl Fn(TileId) -> bool) -> (TileSet, Vec<Page>) {
        let mut pages: BTreeMap<TileId, Page> = BTreeMap::new();
        for &level in set.page_levels.iter().rev() {
            let (levels, children) = page::extent(&set.page_levels, set.leaf_level, level).unwrap();
            for root in set.root_tiles().flat_map(|root| root.descendants(level)).filter(|&id| exists(id)) {
                let tiles = Page::tile_ids(root, levels).map(|id| exists(id).then(|| digest(id)));
                let below = Page::child_ids(root, levels)
                    .filter(|_| children)
                    .map(|id| pages.get(&id).map(|page| Digest::of(&page.encode())));
                pages.insert(root, Page::new(root, levels, tiles.collect(), below.collect()).unwrap());
            }
        }
        for (&(x, y), digest) in set.roots.iter_mut() {
            let root = TileId { level: set.root_level, x, y };
            *digest = Digest::of(&pages[&root].encode());
        }
        (set, pages.into_values().collect())
    }

    /// An index of sets in which every tile exists, all pages loaded.
    pub fn complete(sets: Vec<TileSet>) -> Index {
        let (sets, pages): (Vec<TileSet>, Vec<Vec<Page>>) = sets.into_iter().map(|set| paged(set, |_| true)).unzip();
        let mut index = Index::new(sets).unwrap();
        for page in pages.into_iter().flatten() {
            index.insert_page(page).unwrap();
        }
        index
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{complete, digest, paged, set};
    use super::*;

    fn id(level: u8, x: u32, y: u32) -> TileId {
        TileId { level, x, y }
    }

    /// The world to level 2, a region below one of its tiles to level 5,
    /// and a patch below one of the region's to level 7.
    fn layered() -> Index {
        complete(vec![
            set("world", 0, 1, 2, &[(0, 0), (1, 0)]),
            set("region", 3, 3, 5, &[(4, 2), (5, 2)]),
            set("patch", 6, 6, 7, &[(40, 23)]),
        ])
    }

    #[test]
    fn locates_tiles_in_their_set() {
        let index = layered();
        // The world set is built in blocks at level 1, with level 0 on top.
        assert_eq!(index.locate(id(1, 3, 1)).as_deref(), Some("tiles/world_1_3_1/1/3/1.ter"));
        assert_eq!(index.locate(id(2, 6, 3)).as_deref(), Some("tiles/world_1_3_1/2/6/3.ter"));
        assert_eq!(index.locate(id(0, 1, 0)).as_deref(), Some("tiles/world_top_0_1_0/0/1/0.ter"));
        assert_eq!(index.locate(id(4, 9, 5)).as_deref(), Some("tiles/region_3_4_2/4/9/5.ter"));
        assert_eq!(index.locate(id(7, 81, 47)).as_deref(), Some("tiles/patch_6_40_23/7/81/47.ter"));
        // Below the world but outside the region, and below the region
        // but outside the patch.
        assert_eq!(index.locate(id(3, 0, 0)), None);
        assert_eq!(index.locate(id(6, 41, 23)), None);
        assert_eq!(index.locate(id(8, 162, 94)), None);
        assert_eq!(index.presence(id(3, 0, 0)), Presence::Absent);
        assert_eq!(index.presence(id(4, 9, 5)), Presence::Present(digest(id(4, 9, 5))));
    }

    #[test]
    fn starts_from_the_top() {
        let top = |index: &Index| {
            let mut tiles = index.entry_tiles();
            tiles.sort();
            tiles
        };
        assert_eq!(top(&layered()), vec![id(0, 0, 0), id(0, 1, 0)]);
        // A region with nothing above it is entered at its own roots.
        let alone = Index::new(vec![set("region", 3, 3, 5, &[(4, 2), (5, 2)])]).unwrap();
        assert_eq!(top(&alone), vec![id(3, 4, 2), id(3, 5, 2)]);
    }

    #[test]
    fn finds_the_finest_tile_at_a_point() {
        let index = layered();
        // The patch's root tile spans 67.5 to 64.6875 west and 25.3125
        // to 22.5 south; the region spans 90 to 45 west, 45 to 22.5 south.
        let level = |lat, lon| index.finest(lat, lon).map(|id| id.level);
        assert_eq!(level(-24.0, -66.0), Some(7));
        assert_eq!(level(-30.0, -80.0), Some(5));
        assert_eq!(level(60.0, 100.0), Some(2));
        assert_eq!(index.column(-24.0, -66.0).len(), 8);
        assert_eq!(index.column(60.0, 100.0).len(), 3);
    }

    #[test]
    fn rejects_overlapping_sets() {
        let clash = Index::new(vec![
            set("world", 0, 0, 3, &[(0, 0), (1, 0)]),
            set("region", 3, 3, 5, &[(4, 2)]),
        ]);
        assert!(matches!(clash, Err(IndexError::Overlap(..))), "{clash:?}");
    }

    #[test]
    fn rejects_sets_that_cannot_be_paged() {
        let world = || set("world", 0, 3, 7, &[(0, 0), (1, 0)]);
        let rejected = |set: TileSet| matches!(Index::new(vec![set]), Err(IndexError::Malformed(_)));
        assert!(!rejected(world()));
        // Pages that would be too large, that leave out the block level,
        // that start below the roots, and a root that is off the earth.
        assert!(rejected(TileSet { page_levels: vec![0], ..world() }));
        assert!(rejected(TileSet { page_levels: vec![0, 2], ..world() }));
        assert!(rejected(TileSet { page_levels: vec![3], ..world() }));
        assert!(rejected(TileSet { page_levels: vec![0, 3, 8], ..world() }));
        assert!(rejected(set("world", 0, 0, 2, &[(2, 0)])));
        // The whole world to level 13 takes three levels of pages.
        assert!(!rejected(TileSet { page_levels: vec![0, 3, 8], block_level: 8, leaf_level: 13, ..world() }));
    }

    #[test]
    fn round_trips_json() {
        let index = Index::new(layered().sets).unwrap();
        assert_eq!(Index::from_json(&index.to_json()).unwrap(), index);

        let json = r#"{"format": 3, "sets": [{"name": "region", "dir": "tiles",
            "root_level": 3, "block_level": 3, "leaf_level": 5, "page_levels": [3],
            "roots": [{"x": 4, "y": 2, "page": "0123456789abcdef"}]}]}"#;
        let index = Index::from_json(json).unwrap();
        assert_eq!(
            index.sets[0].roots,
            BTreeMap::from([((4, 2), Digest::from_hex("0123456789abcdef").unwrap())])
        );
        let twice = json.replace("]}]}", r#", {"x": 4, "y": 2, "page": "0123456789abcdef"}]}]}"#);
        assert!(matches!(Index::from_json(&twice), Err(IndexError::Malformed(_))));
        // An older format is refused before its sets are read.
        assert!(matches!(
            Index::from_json(r#"{"format": 2, "sets": [{"name": "old", "digests": {}}]}"#),
            Err(IndexError::UnsupportedFormat(2))
        ));
    }

    /// The world to level 4 in three levels of pages, at 0, 2 and 4,
    /// loaded as far as the given levels.
    fn partly(loaded: &[u8], exists: impl Fn(TileId) -> bool) -> (Index, Vec<Page>) {
        let world = TileSet {
            page_levels: vec![0, 2, 4],
            ..set("world", 0, 2, 4, &[(0, 0), (1, 0)])
        };
        let (world, pages) = paged(world, exists);
        let mut index = Index::new(vec![world]).unwrap();
        for page in pages.iter().filter(|page| loaded.contains(&page.root.level)) {
            index.insert_page(page.clone()).unwrap();
        }
        (index, pages)
    }

    #[test]
    fn knows_only_what_its_pages_say() {
        let tile = id(4, 9, 5);
        let pages_towards = |index: &Index| -> Vec<(TileId, bool)> {
            index
                .towards(tile)
                .into_iter()
                .map(|fetch| match fetch.item {
                    Item::Page(page) => (page, fetch.certain),
                    Item::Tile(_) => panic!("{fetch:?}"),
                })
                .collect()
        };
        let digest_of = |pages: &[Page], root: TileId| {
            Digest::of(&pages.iter().find(|page| page.root == root).unwrap().encode())
        };

        // Nothing loaded: every page on the way down is wanted at once,
        // all under the top page's digest, which only the top page is
        // sure to be there for.
        let (index, pages) = partly(&[], |_| true);
        assert_eq!(index.presence(tile), Presence::Unknown);
        assert_eq!(index.presence(id(1, 1, 0)), Presence::Unknown);
        assert_eq!(index.finest(0.0, 0.0), None);
        assert_eq!(pages_towards(&index), vec![(id(0, 0, 0), true), (id(2, 2, 1), false), (tile, false)]);
        let top = digest_of(&pages, id(0, 0, 0));
        assert_eq!(index.sets[0].roots[&(0, 0)], top);
        for fetch in index.towards(tile) {
            assert_eq!(fetch.version, top);
        }
        assert_eq!(
            index.towards(tile)[1].address(),
            format!("tiles/world_2_2_1/2/2/1.page?v={top}")
        );
        assert_eq!(index.unloaded_pages().len(), 2);

        // The top pages loaded: their tiles are known, and the next page
        // down is known to exist. It is still asked for under the top
        // page's digest, so that its address is the same whichever of
        // them arrives first.
        let (index, _) = partly(&[0], |_| true);
        assert_eq!(index.presence(id(1, 1, 0)), Presence::Present(digest(id(1, 1, 0))));
        assert_eq!(index.presence(tile), Presence::Unknown);
        assert_eq!(pages_towards(&index), vec![(id(2, 2, 1), true), (tile, false)]);
        assert_eq!(index.towards(tile).iter().map(|f| f.version).collect::<Vec<_>>(), vec![top, top]);
        assert_eq!(index.unloaded_pages().len(), 32);

        // A page that arrived ahead of the one above it is used at once.
        let (index, _) = partly(&[2], |_| true);
        assert_eq!(pages_towards(&index), vec![(tile, true)]);
        assert_eq!(index.towards(tile)[0].version, top);
        assert_eq!(index.presence(id(3, 4, 2)), Presence::Present(digest(id(3, 4, 2))));

        // Everything loaded: the tile itself, under its own digest.
        let (index, _) = partly(&[0, 2, 4], |_| true);
        assert_eq!(index.presence(tile), Presence::Present(digest(tile)));
        assert_eq!(
            index.towards(tile),
            vec![Fetch {
                item: Item::Tile(tile),
                path: "tiles/world_2_2_1/4/9/5.ter".into(),
                version: digest(tile),
                certain: true,
            }]
        );
        assert_eq!(index.finest(tile.south() + 1.0, tile.west() + 1.0), Some(tile));
        assert!(index.unloaded_pages().is_empty());
    }

    #[test]
    fn knows_what_is_absent_from_the_pages_above() {
        // Nothing below level 1 in the south-west, and nothing below
        // level 3 under one tile elsewhere.
        let (empty, bare) = (id(1, 0, 0), id(3, 4, 2));
        let under = |id: TileId, top: TileId| id.level > top.level && id.ancestor(top.level) == top;
        let exists = |id: TileId| !under(id, empty) && !under(id, bare);
        let (gone, missing) = (id(4, 3, 3), id(4, 9, 5));
        assert!(under(gone, empty) && under(missing, bare));

        // With no pages it is anyone's guess; the top page settles the
        // first, and the page at level 2 the second.
        let (index, _) = partly(&[], exists);
        assert_eq!(index.presence(gone), Presence::Unknown);
        let (index, _) = partly(&[0], exists);
        assert_eq!(index.presence(gone), Presence::Absent);
        assert_eq!(index.presence(id(2, 1, 1)), Presence::Absent);
        assert!(index.towards(gone).is_empty());
        assert_eq!(index.presence(missing), Presence::Unknown);
        assert_eq!(index.towards(missing).len(), 2);
        let (index, _) = partly(&[0, 2], exists);
        assert_eq!(index.presence(missing), Presence::Absent);
        assert_eq!(index.presence(bare), Presence::Present(digest(bare)));
        assert!(index.towards(missing).is_empty());
        // What exists at the point is known in full, so the finest tile
        // there is the one at level 3.
        let (lat, lon) = (bare.south() + 1.0, bare.west() + 1.0);
        assert_eq!(index.finest(lat, lon), Some(bare));
        assert!(index.column(lat, lon).iter().all(|(_, presence)| matches!(presence, Presence::Present(_))));
    }

    #[test]
    fn takes_only_pages_that_fit() {
        let (mut index, pages) = partly(&[], |_| true);
        let top = pages.iter().find(|page| page.root.level == 0).unwrap();
        // The right root with the wrong levels, and a page where the
        // set has none.
        let shallow = Page::new(top.root, 1, vec![Some(digest(top.root))], Vec::new()).unwrap();
        assert!(matches!(index.insert_page(shallow), Err(IndexError::Misplaced(_))));
        let stray = id(1, 0, 0);
        let stray = Page::new(stray, 1, vec![Some(digest(stray))], vec![None; 4]).unwrap();
        assert!(matches!(index.insert_page(stray), Err(IndexError::Misplaced(_))));
        assert!(index.insert_page(top.clone()).is_ok());
    }
}
