//! The terrain index as it was built, read from the files the way a
//! browser reads it over the network: the root, then every page the root
//! leads to. For the tests of the built tiles.

use std::fs;
use std::sync::OnceLock;

use terrain::{Digest, Index, Page};

/// The root of the index.
pub const ROOT: &str = "assets/terrain/terrain.json";

pub struct Built {
    /// The index with every page loaded, so that it knows every tile.
    pub index: Index,
    /// The path of every page.
    pub pages: Vec<String>,
}

fn read() -> Built {
    let root = fs::read_to_string(ROOT).unwrap_or_else(|e| panic!("{ROOT}: {e}"));
    let mut index = Index::from_json(&root).unwrap();
    let mut pages = Vec::new();
    loop {
        let unloaded = index.unloaded_pages();
        if unloaded.is_empty() {
            return Built { index, pages };
        }
        for fetch in unloaded {
            let path = fetch.path;
            let file = fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
            // A page is named by its digest in the page above, or in
            // the root.
            assert_eq!(Digest::of(&file), fetch.version, "{path} is not the page the index names");
            let page = Page::decode(&file).unwrap_or_else(|e| panic!("{path}: {e}"));
            index.insert_page(page).unwrap_or_else(|e| panic!("{path}: {e}"));
            pages.push(path);
        }
    }
}

/// The index, read once.
pub fn built() -> &'static Built {
    static BUILT: OnceLock<Built> = OnceLock::new();
    BUILT.get_or_init(read)
}

pub fn index() -> &'static Index {
    &built().index
}
