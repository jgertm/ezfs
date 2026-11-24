//! Index pages: which tiles exist under one tile, and a digest of each.
//!
//! The index of a tile set is a tree of pages (see `index`). A page
//! belongs to one tile, its root, and lists the tiles of a fixed number
//! of quadtree levels from the root down: whether each exists, and the
//! digest of its file. A page that is not at the bottom of its set also
//! lists the pages one level below its last: whether each exists, and the
//! digest of its file. So a page's digest covers everything below it, and
//! a file fetched under a digest never changes.
//!
//! # File format
//!
//! A 16-byte header, the bitmaps, then the digests:
//!
//! | bytes  | content                                                    |
//! |--------|------------------------------------------------------------|
//! | 4      | magic, "FSTP"                                              |
//! | 1      | format version                                             |
//! | 1      | level of the root tile                                     |
//! | 1      | levels of tiles listed, `n`: 1 to 6                        |
//! | 1      | 1 if child pages are listed, else 0                        |
//! | 4      | x of the root tile, little endian                          |
//! | 4      | y of the root tile, little endian                          |
//! | ⌈T/8⌉  | which tiles exist, one bit each; `T = (4ⁿ - 1) / 3`        |
//! | ⌈C/8⌉  | which child pages exist; `C = 4ⁿ`, or 0 if none are listed |
//! | 8 each | digest of each tile that exists, in the bitmap's order     |
//! | 8 each | digest of each child page that exists, likewise            |
//!
//! Tiles are in order of level; within a level south to north, and west
//! to east within a row, as `TileId::descendants` gives them. Child pages
//! are the tiles of level `root level + n` in the same order. Bit `k` of
//! a bitmap is bit `k % 8`, counted from the least significant, of byte
//! `k / 8`; unused bits of the last byte are zero.
//!
//! A file must be exactly as long as its header and bitmaps say. What
//! exists is closed upwards: the root tile exists, a tile exists only if
//! its parent does, and a child page only if the tile above its root
//! does. An area with nothing in it therefore has no page, and its
//! parent page says so.
//!
//! A page lists child pages or is at most 6 levels deep, and 5 if it
//! does, so it holds at most 1365 digests and is at most 11.1 kB.
//!
//! # Digests
//!
//! A digest is the first 8 bytes of the SHA-256 of a file. It is a
//! version label, not a check: files are asked for as
//! `<path>?v=<digest>`, and what matters is that two versions of the file
//! at one path never share a digest, or a browser would keep the old one.
//! With 64 bits, `v` versions of each of `n` files collide somewhere with
//! probability about `n v² / 2⁶⁵`: for ten billion files rebuilt a hundred
//! times each, three in a million. 48 bits would make that one in three.
//!
//! # Where this comes from
//!
//! The shape is that of the subtree files of OGC 3D Tiles 1.1 implicit
//! tiling (OGC 22-025r4, "Implicit Tiling"): a fixed number of quadtree
//! levels to a file, a bitstream saying which tiles exist, and another
//! for the subtrees below. Two differences: tiles within a level are in
//! row order, not Morton order, because that is the order this crate
//! already walks them in; and beside each bit that is set there is a
//! digest, which is what makes the tree of pages a Merkle tree. 3D Tiles
//! keeps tile and content availability apart; here a tile is its
//! content. Its flag for a bitstream that is all ones or all zeros is
//! left out: it would save 171 bytes of 11 kB.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest as _, Sha256};

use crate::address::TileId;
use crate::codec::DecodeError;

const MAGIC: &[u8; 4] = b"FSTP";
const VERSION: u8 = 1;
const HEADER: usize = 16;

/// Bytes in a digest.
pub const DIGEST_BYTES: usize = 8;

/// The most digests a page may hold: six levels of tiles, or five and
/// the pages below them.
pub const MAX_DIGESTS: usize = 1365;

/// A version label for a file: the start of its SHA-256.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Digest(pub [u8; DIGEST_BYTES]);

impl Digest {
    pub fn of(file: &[u8]) -> Digest {
        let hash = Sha256::digest(file);
        Digest(std::array::from_fn(|n| hash[n]))
    }

    /// Reads a digest written as 16 hexadecimal digits.
    pub fn from_hex(text: &str) -> Option<Digest> {
        if text.len() != 2 * DIGEST_BYTES || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |n: usize| u8::from_str_radix(&text[2 * n..2 * n + 2], 16).ok();
        let mut bytes = [0; DIGEST_BYTES];
        for (n, slot) in bytes.iter_mut().enumerate() {
            *slot = byte(n)?;
        }
        Some(Digest(bytes))
    }
}

/// As 16 hexadecimal digits, which is how digests appear in addresses
/// and in the root of the index.
impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl Serialize for Digest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Digest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Digest, D::Error> {
        let text = String::deserialize(deserializer)?;
        Digest::from_hex(&text)
            .ok_or_else(|| serde::de::Error::custom(format!("{text:?} is not a digest")))
    }
}

/// What makes a page's contents impossible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageError {
    /// The page would hold no levels, or more digests than a page may.
    Size { levels: u8, children: bool },
    /// The page's tiles would lie below the deepest level there is.
    TooDeep,
    /// The lists are not as long as the page's levels make them.
    Length,
    /// The root tile does not exist.
    NoRoot,
    /// A tile or child page exists though the tile above it does not.
    Orphan(TileId),
}

impl fmt::Display for PageError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            PageError::Size { levels, children: false } => write!(f, "a page cannot hold {levels} levels"),
            PageError::Size { levels, children: true } => {
                write!(f, "a page cannot hold {levels} levels and the pages below them")
            }
            PageError::TooDeep => write!(f, "the page reaches below the deepest level there is"),
            PageError::Length => write!(f, "the page's lists do not match its levels"),
            PageError::NoRoot => write!(f, "the page's root tile does not exist"),
            PageError::Orphan(id) => {
                write!(f, "{}/{}/{} exists but the tile above it does not", id.level, id.x, id.y)
            }
        }
    }
}

impl std::error::Error for PageError {}

/// Tiles in the first `levels` levels of a quadtree: (4ⁿ - 1) / 3.
fn tiles_in(levels: u8) -> usize {
    ((1usize << (2 * levels)) - 1) / 3
}

/// For the page rooted at `level` in a set whose pages are rooted at
/// `page_levels` and whose finest tiles are at `leaf_level`: how many
/// levels of tiles it lists, and whether it lists child pages. `None`
/// if no page is rooted at `level`.
pub fn extent(page_levels: &[u8], leaf_level: u8, level: u8) -> Option<(u8, bool)> {
    let at = page_levels.iter().position(|&l| l == level)?;
    match page_levels.get(at + 1) {
        Some(&next) => Some((next.checked_sub(level)?, true)),
        None => Some((leaf_level.checked_sub(level)?.checked_add(1)?, false)),
    }
}

/// One page of the index: the tiles under `root`, for `levels` levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub root: TileId,
    /// How many levels of tiles the page lists, the root's included.
    pub levels: u8,
    /// The digest of each tile that exists, in the file's order.
    tiles: Vec<Option<Digest>>,
    /// The same for the pages below; empty if the page lists none.
    children: Vec<Option<Digest>>,
}

impl Page {
    /// The tiles a page lists, in the order it lists them.
    pub fn tile_ids(root: TileId, levels: u8) -> impl Iterator<Item = TileId> {
        (0..levels).flat_map(move |depth| root.descendants(root.level + depth))
    }

    /// The roots of the pages below a page, in the order it lists them.
    pub fn child_ids(root: TileId, levels: u8) -> impl Iterator<Item = TileId> {
        root.descendants(root.level + levels)
    }

    /// A page from the digest of each tile and of each child page, in
    /// the orders of `tile_ids` and `child_ids`, with `None` for what
    /// does not exist. `children` is empty for a page that lists none.
    pub fn new(
        root: TileId,
        levels: u8,
        tiles: Vec<Option<Digest>>,
        children: Vec<Option<Digest>>,
    ) -> Result<Page, PageError> {
        let listed = !children.is_empty();
        let most = if listed { 5 } else { 6 };
        if levels == 0 || levels > most {
            return Err(PageError::Size { levels, children: listed });
        }
        // Columns are counted in 32 bits, and level 30 already has 2³¹.
        if root.level as usize + levels as usize > 31 {
            return Err(PageError::TooDeep);
        }
        if tiles.len() != tiles_in(levels) || (listed && children.len() != 1 << (2 * levels)) {
            return Err(PageError::Length);
        }
        let page = Page { root, levels, tiles, children };
        if page.tiles[0].is_none() {
            return Err(PageError::NoRoot);
        }
        let orphan = Page::tile_ids(root, levels)
            .skip(1)
            .find(|&id| page.tile(id).is_some() && page.tile(id.ancestor(id.level - 1)).is_none())
            .or_else(|| {
                page.children()
                    .map(|(id, _)| id)
                    .find(|&id| page.tile(id.ancestor(id.level - 1)).is_none())
            });
        match orphan {
            Some(id) => Err(PageError::Orphan(id)),
            None => Ok(page),
        }
    }

    /// Whether the page lists the pages below it.
    pub fn has_children(&self) -> bool {
        !self.children.is_empty()
    }

    /// Whether `id` is `depth` levels below the root and inside it.
    fn holds(&self, id: TileId, depth: u8) -> bool {
        id.level == self.root.level + depth && id.ancestor(self.root.level) == self.root
    }

    /// Where a tile inside the root is among those of its level.
    fn place(&self, id: TileId) -> usize {
        let depth = id.level - self.root.level;
        let (dx, dy) = (id.x - (self.root.x << depth), id.y - (self.root.y << depth));
        ((dy as usize) << depth) + dx as usize
    }

    /// Whether the page is the one that says if `id` exists.
    pub fn lists(&self, id: TileId) -> bool {
        (0..self.levels).any(|depth| self.holds(id, depth))
    }

    /// The digest of a tile's file, or `None` if the tile does not exist
    /// or is not one the page lists.
    pub fn tile(&self, id: TileId) -> Option<Digest> {
        if !self.lists(id) {
            return None;
        }
        self.tiles[tiles_in(id.level - self.root.level) + self.place(id)]
    }

    /// The digest of the page rooted at `root`, or `None` if there is no
    /// such page or it is not one this page lists.
    pub fn child(&self, root: TileId) -> Option<Digest> {
        if !self.has_children() || !self.holds(root, self.levels) {
            return None;
        }
        self.children[self.place(root)]
    }

    /// Every tile that exists, with its digest.
    pub fn tiles(&self) -> impl Iterator<Item = (TileId, Digest)> + '_ {
        Page::tile_ids(self.root, self.levels)
            .zip(&self.tiles)
            .filter_map(|(id, digest)| Some((id, (*digest)?)))
    }

    /// The root of every page below that exists, with its digest.
    pub fn children(&self) -> impl Iterator<Item = (TileId, Digest)> + '_ {
        Page::child_ids(self.root, self.levels)
            .zip(&self.children)
            .filter_map(|(id, digest)| Some((id, (*digest)?)))
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut file = Vec::new();
        file.extend_from_slice(MAGIC);
        file.extend_from_slice(&[VERSION, self.root.level, self.levels, self.has_children() as u8]);
        file.extend_from_slice(&self.root.x.to_le_bytes());
        file.extend_from_slice(&self.root.y.to_le_bytes());
        for list in [&self.tiles, &self.children] {
            let mut bitmap = vec![0u8; list.len().div_ceil(8)];
            for (n, _) in list.iter().enumerate().filter(|(_, digest)| digest.is_some()) {
                bitmap[n / 8] |= 1 << (n % 8);
            }
            file.extend_from_slice(&bitmap);
        }
        for digest in self.tiles.iter().chain(&self.children).flatten() {
            file.extend_from_slice(&digest.0);
        }
        file
    }

    pub fn decode(file: &[u8]) -> Result<Page, DecodeError> {
        if file.len() < HEADER || &file[..4] != MAGIC {
            return Err(DecodeError::NotAPage);
        }
        if file[4] != VERSION {
            return Err(DecodeError::UnsupportedVersion(file[4]));
        }
        let word = |at: usize| u32::from_le_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]);
        let root = TileId {
            level: file[5],
            x: word(8),
            y: word(12),
        };
        let (levels, listed) = (file[6], file[7]);
        if levels == 0 || levels > 6 || listed > 1 {
            return Err(DecodeError::Corrupt);
        }
        let counts = [tiles_in(levels), if listed == 1 { 1 << (2 * levels) } else { 0 }];
        let bitmaps = counts.map(|count: usize| count.div_ceil(8));
        let digests_at = HEADER + bitmaps[0] + bitmaps[1];
        if file.len() < digests_at {
            return Err(DecodeError::Corrupt);
        }
        let mut digests = file[digests_at..].chunks(DIGEST_BYTES);
        let mut lists = [Vec::new(), Vec::new()];
        let mut bitmap_at = HEADER;
        for (list, (count, bytes)) in lists.iter_mut().zip(counts.into_iter().zip(bitmaps)) {
            let bitmap = &file[bitmap_at..bitmap_at + bytes];
            bitmap_at += bytes;
            for n in 0..bytes * 8 {
                let set = bitmap[n / 8] >> (n % 8) & 1 == 1;
                match (n < count, set) {
                    (true, true) => {
                        let digest = digests.next().and_then(|chunk| chunk.try_into().ok());
                        list.push(Some(Digest(digest.ok_or(DecodeError::Corrupt)?)));
                    }
                    (true, false) => list.push(None),
                    (false, true) => return Err(DecodeError::Corrupt),
                    (false, false) => {}
                }
            }
        }
        if digests.next().is_some() {
            return Err(DecodeError::Corrupt);
        }
        let [tiles, children] = lists;
        Page::new(root, levels, tiles, children).map_err(|_| DecodeError::Corrupt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(id: TileId) -> Digest {
        Digest::of(format!("{}/{}/{}", id.level, id.x, id.y).as_bytes())
    }

    /// A page with every tile and child page there could be, except
    /// those for which `gone` holds.
    fn page(root: TileId, levels: u8, children: bool, gone: impl Fn(TileId) -> bool) -> Page {
        let present = |id: TileId| (!gone(id)).then(|| digest(id));
        let tiles = Page::tile_ids(root, levels).map(present).collect();
        let children = match children {
            true => Page::child_ids(root, levels).map(present).collect(),
            false => Vec::new(),
        };
        Page::new(root, levels, tiles, children).unwrap()
    }

    const ROOT: TileId = TileId { level: 8, x: 81, y: 180 };

    #[test]
    fn digests_are_the_start_of_the_sha_256() {
        // FIPS 180-4's example: SHA-256("abc") begins ba7816bf 8f01cfea.
        let digest = Digest::of(b"abc");
        assert_eq!(digest.to_string(), "ba7816bf8f01cfea");
        assert_eq!(Digest::from_hex("ba7816bf8f01cfea"), Some(digest));
        assert_eq!(Digest::from_hex("ba7816bf8f01cfe"), None);
        assert_eq!(Digest::from_hex("ba7816bf8f01cfeg"), None);
        assert_eq!(Digest::from_hex("+a7816bf8f01cfea"), None);
    }

    #[test]
    fn finds_tiles_and_child_pages() {
        let page = page(ROOT, 3, true, |_| false);
        assert!(page.has_children());
        for id in Page::tile_ids(ROOT, 3) {
            assert!(page.lists(id));
            assert_eq!(page.tile(id), Some(digest(id)), "{id:?}");
            assert_eq!(page.child(id), None, "{id:?}");
        }
        for id in Page::child_ids(ROOT, 3) {
            assert!(!page.lists(id));
            assert_eq!(page.child(id), Some(digest(id)), "{id:?}");
            assert_eq!(page.tile(id), None, "{id:?}");
        }
        assert_eq!(page.tiles().count(), 21);
        assert_eq!(page.children().count(), 64);
        // Beside the root, above it and too far below it.
        for id in [TileId { x: 82, ..ROOT }, ROOT.ancestor(7), ROOT.descendants(12).next().unwrap()] {
            assert!(!page.lists(id));
            assert_eq!((page.tile(id), page.child(id)), (None, None), "{id:?}");
        }
    }

    #[test]
    fn round_trips() {
        let full = page(ROOT, 6, false, |_| false);
        assert_eq!(Page::decode(&full.encode()), Ok(full.clone()));
        assert_eq!(full.encode().len(), 16 + 171 + 8 * 1365);

        // Sparse: nothing in the root's north-east quarter, nor below
        // one tile of the last level.
        let quarter = ROOT.children()[3];
        let last = ROOT.descendants(10).nth(5).unwrap();
        let gone = |id: TileId| {
            (id.level >= quarter.level && id.ancestor(quarter.level) == quarter)
                || (id.level > last.level && id.ancestor(last.level) == last)
        };
        let sparse = page(ROOT, 3, true, gone);
        assert_eq!(sparse.tile(quarter), None);
        assert_eq!(sparse.tile(last), Some(digest(last)));
        assert_eq!(sparse.child(last.children()[0]), None);
        assert_eq!(sparse.tiles().count(), 21 - 5);
        assert_eq!(sparse.children().count(), 64 - 16 - 4);
        let file = sparse.encode();
        assert_eq!(file.len(), 16 + 3 + 8 + 8 * (16 + 44));
        assert_eq!(Page::decode(&file), Ok(sparse));
    }

    #[test]
    fn holds_only_what_has_a_tile_above_it() {
        let levels = 2;
        let all = |id: TileId| Some(digest(id));
        let tiles = |gone: TileId| Page::tile_ids(ROOT, levels).map(|id| all(id).filter(|_| id != gone)).collect();
        let children = || Page::child_ids(ROOT, levels).map(all).collect::<Vec<_>>();
        let child = ROOT.children()[2];
        assert_eq!(Page::new(ROOT, levels, tiles(ROOT), Vec::new()), Err(PageError::NoRoot));
        // The root's other children still have it above them, but the
        // pages below the missing child have nothing.
        assert_eq!(
            Page::new(ROOT, levels, tiles(child), children()),
            Err(PageError::Orphan(child.children()[0]))
        );
        let mut orphaned: Vec<_> = Page::tile_ids(ROOT, 3).map(all).collect();
        orphaned[1 + 2] = None;
        assert_eq!(
            Page::new(ROOT, 3, orphaned, Vec::new()),
            Err(PageError::Orphan(child.children()[0]))
        );
    }

    #[test]
    fn is_limited_in_size() {
        let lists = |levels| {
            let some = |id| Some(digest(id));
            (
                Page::tile_ids(ROOT, levels).map(some).collect::<Vec<_>>(),
                Page::child_ids(ROOT, levels).map(some).collect::<Vec<_>>(),
            )
        };
        let (tiles, children) = lists(5);
        assert_eq!(tiles.len() + children.len(), MAX_DIGESTS);
        assert!(Page::new(ROOT, 5, tiles, children).is_ok());
        let (tiles, children) = lists(6);
        assert_eq!(tiles.len(), MAX_DIGESTS);
        assert_eq!(
            Page::new(ROOT, 6, tiles.clone(), children),
            Err(PageError::Size { levels: 6, children: true })
        );
        assert!(Page::new(ROOT, 6, tiles, Vec::new()).is_ok());
        assert_eq!(
            Page::new(ROOT, 0, Vec::new(), Vec::new()),
            Err(PageError::Size { levels: 0, children: false })
        );
        assert_eq!(Page::new(ROOT, 2, vec![Some(digest(ROOT))], Vec::new()), Err(PageError::Length));
    }

    #[test]
    fn rejects_other_files() {
        assert_eq!(Page::decode(b"not a page of the index"), Err(DecodeError::NotAPage));
        let good = page(ROOT, 3, true, |_| false).encode();
        let with = |at: usize, byte: u8| {
            let mut file = good.clone();
            file[at] = byte;
            Page::decode(&file)
        };
        assert_eq!(with(4, 9), Err(DecodeError::UnsupportedVersion(9)));
        // Levels that do not match the length, a tile gone from under
        // the ones below it, and a bit set past the end of a bitmap.
        assert_eq!(with(6, 4), Err(DecodeError::Corrupt));
        assert_eq!(with(16, 0xfe), Err(DecodeError::Corrupt));
        assert_eq!(with(18, 0xff), Err(DecodeError::Corrupt));
        assert_eq!(Page::decode(&good[..good.len() - 3]), Err(DecodeError::Corrupt));
        let mut long = good.clone();
        long.extend_from_slice(&[0; 8]);
        assert_eq!(Page::decode(&long), Err(DecodeError::Corrupt));
    }

    #[test]
    fn pages_follow_a_sets_levels() {
        // The world to level 13: three levels, five, then six.
        let levels = [0, 3, 8];
        assert_eq!(extent(&levels, 13, 0), Some((3, true)));
        assert_eq!(extent(&levels, 13, 3), Some((5, true)));
        assert_eq!(extent(&levels, 13, 8), Some((6, false)));
        assert_eq!(extent(&levels, 13, 5), None);
        assert_eq!(extent(&[8], 7, 8), None);
    }
}
