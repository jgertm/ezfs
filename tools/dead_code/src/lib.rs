//! Finds the items that no code uses, in all the sources of the
//! repository together. README.md says what it finds and what it cannot.
//!
//! It works on names, not on types: an item is live if live code has its
//! name where the item can be seen. Two items with one name are thus live
//! or dead together, and an item that is reported has no use at all.

mod lex;
mod scan;

use std::collections::{BTreeSet, HashMap};

pub use scan::Language;
use scan::{Kind, Module, Owner, Source, Use, scan};

/// A file, by its path from the root of the repository, and its text.
pub struct File {
    pub path: String,
    pub text: String,
}

/// What nothing uses: an item, or a whole source file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Dead {
    pub path: String,
    pub line: usize,
    pub what: String,
}

impl Dead {
    /// What it is and in which file, without its line.
    pub fn key(&self) -> String {
        format!("{}: {}", self.path, self.what)
    }
}

impl std::fmt::Display for Dead {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}:{}: {} is never used", self.path, self.line, self.what)
    }
}

/// The names of the items that the check sees in a source.
pub fn names(file: &File) -> BTreeSet<String> {
    Language::of(&file.path).into_iter().flat_map(|language| scan(&file.path, &file.text, language).items).map(|item| item.name).collect()
}

/// The dead items and files among `files`, which are all the Rust, WGSL
/// and Bazel files of the repository.
pub fn dead(files: &[File]) -> Vec<Dead> {
    let sources: Vec<Source> = files.iter().filter_map(|f| Some(scan(&f.path, &f.text, Language::of(&f.path)?))).collect();
    let modules = modules(&sources);
    let mut dead = dead_items(&sources, &modules);
    dead.extend(dead_files(files, &sources, &modules));
    dead.sort();
    dead
}

/// `path` from `directory`, without its `..`.
fn join(directory: &str, path: &str) -> String {
    let mut parts: Vec<&str> = directory.split('/').filter(|p| !p.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "." => {}
            ".." => drop(parts.pop()),
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

/// The files that each source declares as modules, by their indexes.
fn modules(sources: &[Source]) -> Vec<Vec<usize>> {
    let by_path: HashMap<&str, usize> = sources.iter().enumerate().map(|(i, s)| (s.path.as_str(), i)).collect();
    sources
        .iter()
        .map(|source| {
            let directory = source.path.rsplit_once('/').map_or("", |(directory, _)| directory);
            // The modules of a crate's root and of `mod.rs` are beside it,
            // and those of any other file in the directory of its name.
            let own = source.path.trim_end_matches(".rs");
            let named = |name: &String| [format!("{own}/{name}.rs"), format!("{own}/{name}/mod.rs"), join(directory, &format!("{name}.rs")), join(directory, &format!("{name}/mod.rs"))];
            source
                .modules
                .iter()
                .filter_map(|module| match module {
                    Module::Named(name) => named(name).iter().find_map(|path| by_path.get(path.as_str())),
                    Module::At(path) => by_path.get(join(directory, path).as_str()),
                })
                .copied()
                .collect()
        })
        .collect()
}

/// The files that see what is private in each source: itself and the
/// modules below it.
fn seers(modules: &[Vec<usize>]) -> Vec<BTreeSet<usize>> {
    (0..modules.len())
        .map(|file| {
            let (mut seen, mut work) = (BTreeSet::new(), vec![file]);
            while let Some(file) = work.pop() {
                if seen.insert(file) {
                    work.extend(&modules[file]);
                }
            }
            seen
        })
        .collect()
}

/// Marks what is live from the roots, as a garbage collector does.
fn dead_items(sources: &[Source], modules: &[Vec<usize>]) -> Vec<Dead> {
    let seers = seers(modules);
    // Items by (file, index in the file), and by language and name.
    let mut named: HashMap<(Language, &str), Vec<(usize, usize)>> = HashMap::new();
    for (f, source) in sources.iter().enumerate() {
        for (i, item) in source.items.iter().enumerate() {
            named.entry((source.language, item.name.as_str())).or_default().push((f, i));
        }
    }
    // What becomes live with an item, and with a type of a name: the
    // names in it. A type that the repository does not define is live.
    let mut by_item: HashMap<(usize, usize), Vec<&Use>> = HashMap::new();
    let mut by_type: HashMap<&str, Vec<(usize, &Use)>> = HashMap::new();
    let mut work: Vec<(usize, &Use)> = Vec::new();
    for (f, source) in sources.iter().enumerate() {
        for used in &source.uses {
            match &used.owner {
                Owner::Item(i) => by_item.entry((f, *i)).or_default().push(used),
                Owner::Type(name) if named.contains_key(&(Language::Rust, name.as_str())) => by_type.entry(name).or_default().push((f, used)),
                Owner::Type(_) | Owner::Root => work.push((f, used)),
            }
        }
    }
    let mut live: Vec<Vec<bool>> = sources.iter().map(|s| vec![false; s.items.len()]).collect();
    let mut woken: Vec<(usize, usize)> =
        sources.iter().enumerate().flat_map(|(f, s)| s.items.iter().enumerate().filter(|(_, item)| item.root).map(move |(i, _)| (f, i))).collect();
    loop {
        while let Some((f, i)) = woken.pop() {
            if std::mem::replace(&mut live[f][i], true) {
                continue;
            }
            work.extend(by_item.remove(&(f, i)).into_iter().flatten().map(|used| (f, used)));
            if sources[f].language == Language::Rust {
                work.extend(by_type.remove(sources[f].items[i].name.as_str()).into_iter().flatten());
            }
        }
        let Some((f, used)) = work.pop() else { break };
        for &(g, i) in named.get(&(used.language, used.name.as_str())).into_iter().flatten() {
            let item = &sources[g].items[i];
            if !live[g][i] && (!used.method || item.kind == Kind::Function) && (item.public || seers[g].contains(&f)) {
                woken.push((g, i));
            }
        }
    }
    let mut dead = Vec::new();
    for (source, live) in sources.iter().zip(&live) {
        for (item, _) in source.items.iter().zip(live).filter(|(_, live)| !**live) {
            dead.push(Dead { path: source.path.clone(), line: item.line, what: format!("{} {}", item.keyword, item.name) });
        }
    }
    dead
}

/// The Rust files that no `mod` declares and no Bazel file names: the
/// compiler never reads them.
fn dead_files(files: &[File], sources: &[Source], modules: &[Vec<usize>]) -> Vec<Dead> {
    let declared: BTreeSet<usize> = modules.iter().flatten().copied().collect();
    // The strings of each Bazel file, with the directory of the file.
    let build: Vec<(&str, BTreeSet<&str>)> = files
        .iter()
        .filter(|f| Language::of(&f.path).is_none())
        .map(|f| (f.path.rsplit_once('/').map_or("", |(directory, _)| directory), f.text.split('"').skip(1).step_by(2).collect()))
        .collect();
    let named = |path: &str| {
        // The crate roots that the Rust rules find by themselves.
        if path.ends_with("/lib.rs") || path.ends_with("/main.rs") {
            return true;
        }
        build.iter().any(|(directory, strings)| {
            let label = |text: &str| text.trim_start_matches("//").replace(':', "/");
            let below = if directory.is_empty() { Some(path) } else { path.strip_prefix(directory).and_then(|p| p.strip_prefix('/')) };
            strings.iter().any(|text| {
                let whole = text.starts_with("//") && label(text) == path;
                whole || below.is_some_and(|below| text.trim_start_matches(':') == below || made(text, below, strings))
            })
        })
    };
    sources
        .iter()
        .enumerate()
        .filter(|(i, s)| s.language == Language::Rust && !declared.contains(i) && !named(&s.path))
        .map(|(_, s)| Dead { path: s.path.clone(), line: 1, what: "the file".to_string() })
        .collect()
}

/// Whether `template` is `path` for a string of the same Bazel file, as in
/// `"tests/headless_%s.rs" % name`.
fn made(template: &str, path: &str, strings: &BTreeSet<&str>) -> bool {
    ["%s", "{}"].iter().filter_map(|place| template.split_once(place)).any(|(before, after)| {
        path.strip_prefix(before).and_then(|rest| rest.strip_suffix(after)).is_some_and(|name| strings.contains(name))
    })
}
