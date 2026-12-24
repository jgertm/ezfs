//! Reads the items and the names out of one source file.

use crate::lex::{Token, lex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Rust,
    Wgsl,
}

impl Language {
    pub fn of(path: &str) -> Option<Language> {
        match path.rsplit_once('.')?.1 {
            "rs" => Some(Language::Rust),
            "wgsl" => Some(Language::Wgsl),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Function,
    Other,
}

#[derive(Debug)]
pub struct Item {
    pub name: String,
    /// What the source calls it: `fn`, `struct`, `const`.
    pub keyword: String,
    pub kind: Kind,
    pub line: usize,
    pub public: bool,
    /// Live whoever names it: a test, `main`, an export.
    pub root: bool,
}

/// Whose code a name is in, and so with what it lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner {
    Root,
    /// An item of the same file, by its index.
    Item(usize),
    /// The `impl` blocks of the type of this name.
    Type(String),
}

#[derive(Debug)]
pub struct Use {
    pub name: String,
    pub owner: Owner,
    /// The language of the item it names: Rust strings name WGSL items.
    pub language: Language,
    /// `.name(`, which only a function answers.
    pub method: bool,
}

/// A file that a source declares as its module.
#[derive(Debug, PartialEq, Eq)]
pub enum Module {
    Named(String),
    /// From `#[path = "…"]`: from the directory of the source.
    At(String),
}

pub struct Source {
    pub path: String,
    pub language: Language,
    pub items: Vec<Item>,
    pub uses: Vec<Use>,
    pub modules: Vec<Module>,
}

struct Scanner<'a> {
    tokens: Vec<(Token<'a>, usize)>,
    out: Source,
}

/// Attributes that keep an item: something other than Rust code calls it,
/// or its author says that it stays.
const KEEP: [&str; 9] = ["test", "no_mangle", "export_name", "wasm_bindgen", "used", "panic_handler", "global_allocator", "dead_code", "proc_macro"];

pub fn scan(path: &str, text: &str, language: Language) -> Source {
    let out = Source { path: path.to_string(), language, items: Vec::new(), uses: Vec::new(), modules: Vec::new() };
    let mut scanner = Scanner { tokens: lex(text), out };
    scanner.walk(0, scanner.tokens.len(), &Owner::Root, Place::Module);
    scanner.out
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Module,
    /// In a function, whose own names WGSL does not share.
    Body,
    Trait,
    /// In `impl Trait for Type`, whose functions the trait calls.
    TraitImpl,
}

/// The words of a string, or of its `{name}` places alone.
fn words(text: &str, places: bool) -> impl Iterator<Item = &str> {
    text.split_inclusive(|c: char| !(c.is_alphanumeric() || c == '_')).scan(false, move |open, piece| {
        let word = piece.trim_end_matches(|c: char| !(c.is_alphanumeric() || c == '_'));
        let kept = (!places || *open) && word.starts_with(|c: char| c.is_alphabetic() || c == '_');
        *open = piece.ends_with('{');
        Some(kept.then_some(word))
    }).flatten()
}

impl<'a> Scanner<'a> {
    fn token(&self, i: usize) -> Option<Token<'a>> {
        self.tokens.get(i).map(|t| t.0)
    }

    fn name(&self, i: usize) -> Option<&'a str> {
        match self.token(i)? {
            Token::Name(name) => Some(name),
            _ => None,
        }
    }

    fn mark(&self, i: usize, mark: char) -> bool {
        self.token(i) == Some(Token::Mark(mark))
    }

    /// After the item that starts at `i`: after its `;`, or after its
    /// braces if `braces` end it, but not past `end`.
    fn item_end(&self, i: usize, end: usize, braces: bool) -> usize {
        self.find_end(i, end, |mark, closes| (mark == ';' && !closes) || (mark == '}' && closes && braces))
    }

    /// After the bracket that closes the one at `i`.
    fn closed(&self, i: usize, end: usize) -> usize {
        self.find_end(i, end, |_, closes| closes)
    }

    /// After the first mark outside all brackets that `ends` accepts,
    /// which also gets whether the mark closes a bracket.
    fn find_end(&self, i: usize, end: usize, ends: impl Fn(char, bool) -> bool) -> usize {
        let mut depth = 0;
        // Each branch of a shader's `#if` can open the same brace: the
        // depth before each `#if`, which its `#else` starts from too. An
        // item that starts in a branch is at no depth there.
        let mut branches = Vec::new();
        for j in i..end {
            let Token::Mark(mark) = self.tokens[j].0 else { continue };
            match mark {
                '#' if self.out.language == Language::Wgsl => match self.name(j + 1) {
                    Some("if") => branches.push(depth),
                    Some("else") => depth = branches.last().copied().unwrap_or(0),
                    Some("endif") => drop(branches.pop()),
                    _ => {}
                },
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    depth -= 1;
                    if depth == 0 && ends(mark, true) {
                        return j + 1;
                    }
                }
                _ if depth == 0 && ends(mark, false) => return j + 1,
                _ => {}
            }
        }
        end
    }

    fn uses(&mut self, name: &str, owner: &Owner, language: Language, method: bool) {
        self.out.uses.push(Use { name: name.to_string(), owner: owner.clone(), language, method });
    }

    /// The names in a string: a format's places and, for WGSL that Rust
    /// writes or names, every word.
    fn string(&mut self, text: &'a str, owner: &Owner, all: bool) {
        for word in words(text, !all) {
            self.uses(word, owner, Language::Rust, false);
        }
        for word in words(text, false) {
            self.uses(word, owner, Language::Wgsl, false);
        }
    }

    fn walk(&mut self, start: usize, end: usize, owner: &Owner, place: Place) {
        let mut i = start;
        let (mut public, mut keep) = (false, false);
        while i < end {
            let before = if i > start { self.token(i - 1) } else { None };
            // Whether an item can start here, and not a type or an operand.
            let starts = matches!(before, None | Some(Token::Mark(';' | '{' | '}' | ']' | ')') | Token::Name(_)));
            // `extern "C" fn`
            let starts = starts || (matches!(before, Some(Token::String(_))) && self.name(i) == Some("fn"));
            match self.tokens[i].0 {
                Token::Mark('#') if self.mark(i + 1, '[') || (self.mark(i + 1, '!') && self.mark(i + 2, '[')) => {
                    let inner = self.mark(i + 1, '!');
                    let close = self.closed(i + 1 + inner as usize, end);
                    for j in i..close {
                        match self.tokens[j].0 {
                            Token::Name(name) => {
                                keep |= !inner && KEEP.contains(&name) && !(name == "test" && self.name(i + 2) == Some("cfg"));
                                self.uses(name, owner, Language::Rust, false);
                            }
                            // `#[path = "x.rs"]`, `#[serde(default = "f")]`
                            Token::String(text) => {
                                self.string(text, owner, true);
                                let path = text.trim_matches('"');
                                if path.ends_with(".rs") {
                                    self.out.modules.push(Module::At(path.to_string()));
                                }
                            }
                            Token::Mark(_) => {}
                        }
                    }
                    i = close;
                    continue;
                }
                Token::Mark('@') if self.out.language == Language::Wgsl => {
                    keep |= matches!(self.name(i + 1), Some("vertex" | "fragment" | "compute"));
                    i += 2;
                    // `@workgroup_size(N)`: its operands are names used.
                    continue;
                }
                Token::Name("pub") => {
                    public = true;
                    i += 1;
                    if self.mark(i, '(') && matches!(self.name(i + 1), Some("crate" | "super" | "self" | "in")) {
                        public = self.name(i + 1) != Some("self");
                        i = self.closed(i, end);
                    }
                    continue;
                }
                Token::Name("use") if starts && !self.mark(i + 1, '<') && self.out.language == Language::Rust => {
                    // An import is no use, but one under another name
                    // hides the uses.
                    let close = self.item_end(i, end, false);
                    for j in i..close {
                        if let (Some(name), Some("as")) = (self.name(j), self.name(j + 1)) {
                            self.uses(name, owner, Language::Rust, false);
                        }
                    }
                    (public, keep) = (false, false);
                    i = close;
                    continue;
                }
                Token::Name("mod") if self.name(i + 1).is_some() => {
                    if self.mark(i + 2, ';') {
                        self.out.modules.push(Module::Named(self.name(i + 1).unwrap_or_default().to_string()));
                    }
                    // What a module holds is walked as if it were outside.
                    (public, keep) = (false, false);
                    i += 3;
                    continue;
                }
                Token::Name("macro_rules") if self.mark(i + 1, '!') => {
                    let close = self.item_end(i, end, true);
                    if let Some(name) = self.name(i + 2) {
                        let item = self.item(i + 2, name, "macro", Kind::Other, true, keep);
                        for j in i + 3..close {
                            match self.tokens[j].0 {
                                Token::Name(name) => self.uses(name, &item, Language::Rust, false),
                                Token::String(text) => self.string(text, &item, false),
                                Token::Mark(_) => {}
                            }
                        }
                    }
                    (public, keep) = (false, false);
                    i = close;
                    continue;
                }
                Token::Name("impl") if starts && place != Place::TraitImpl && !matches!(before, Some(Token::Mark(')'))) => {
                    i = self.implementation(i, end);
                    (public, keep) = (false, false);
                    continue;
                }
                Token::Name(keyword) if starts && self.defines(i, keyword, place) => {
                    let at = if self.name(i + 1) == Some("mut") { i + 2 } else { i + 1 };
                    let at = if self.out.language == Language::Wgsl && self.mark(at, '<') { (at..end).find(|j| self.mark(*j, '>')).map_or(at, |j| j + 1) } else { at };
                    let name = self.name(at).unwrap_or_default();
                    let close = self.item_end(at, end, matches!(keyword, "fn" | "struct" | "enum" | "union" | "trait"));
                    let kind = if keyword == "fn" { Kind::Function } else { Kind::Other };
                    let inside = match keyword {
                        "trait" => Place::Trait,
                        _ => Place::Body,
                    };
                    let item = if place == Place::TraitImpl || name == "_" || name.is_empty() {
                        owner.clone()
                    } else {
                        let root = keep || (name == "main" && self.out.language == Language::Rust);
                        self.item(at, name, keyword, kind, public || place == Place::Trait || self.out.language == Language::Wgsl, root)
                    };
                    self.walk(at + 1, close, &item, inside);
                    (public, keep) = (false, false);
                    i = close;
                    continue;
                }
                Token::Name(name) => {
                    let dotted = before == Some(Token::Mark('.')) && !(i >= 2 && i - 2 >= start && self.mark(i - 2, '.'));
                    let called = self.mark(i + 1, '(') || (self.mark(i + 1, ':') && self.mark(i + 2, ':'));
                    // `name: ` declares or fills a field or an argument.
                    let label = self.out.language == Language::Rust && self.mark(i + 1, ':') && !called && name.starts_with(char::is_lowercase);
                    if !label && (!dotted || called) {
                        self.uses(name, owner, self.out.language, dotted);
                    }
                }
                Token::String(text) => self.string(text, owner, false),
                Token::Mark(c) => {
                    if matches!(c, ';' | '}') {
                        (public, keep) = (false, false);
                    }
                }
            }
            i += 1;
        }
    }

    /// Whether the word at `i` starts the definition of an item.
    fn defines(&self, i: usize, word: &str, place: Place) -> bool {
        let next = self.name(i + 1);
        match (self.out.language, word) {
            (Language::Rust, "fn" | "struct" | "enum" | "trait" | "type") => next.is_some(),
            (Language::Rust, "union") => next.is_some() && (self.mark(i + 2, '{') || self.mark(i + 2, '<')),
            (Language::Rust, "const" | "static") => {
                // Not `const fn`, `*const T`, `&raw const x`.
                let raw = i > 0 && self.name(i - 1) == Some("raw");
                !raw && next.is_some_and(|n| !matches!(n, "fn" | "unsafe" | "async" | "extern" | "move"))
            }
            (Language::Wgsl, "fn" | "struct" | "const" | "override" | "alias") => place == Place::Module && next.is_some(),
            (Language::Wgsl, "var") => place == Place::Module && (next.is_some() || self.mark(i + 1, '<')),
            _ => false,
        }
    }

    fn item(&mut self, at: usize, name: &str, keyword: &str, kind: Kind, public: bool, root: bool) -> Owner {
        // `_name` says itself that nothing uses it.
        let root = root || name.starts_with('_');
        self.out.items.push(Item { name: name.to_string(), keyword: keyword.to_string(), kind, line: self.tokens[at].1, public, root });
        Owner::Item(self.out.items.len() - 1)
    }

    /// An `impl` block. All that is in it lives with its type.
    fn implementation(&mut self, i: usize, end: usize) -> usize {
        let Some(open) = (i..end).find(|j| self.mark(*j, '{')) else { return i + 1 };
        let close = self.closed(open, end);
        // The type is the first path at no depth of `<`, after `for`.
        let (mut depth, mut of_trait, mut subject) = (0, false, None);
        for j in i + 1..open {
            match self.tokens[j].0 {
                Token::Mark('<') => depth += 1,
                Token::Mark('>') if !self.mark(j - 1, '-') => depth -= 1,
                Token::Name("for") if depth == 0 && !self.mark(j + 1, '<') => (of_trait, subject) = (true, None),
                Token::Name("where") if depth == 0 => break,
                Token::Name("dyn" | "mut" | "const" | "unsafe") => {}
                Token::Name(name) if depth == 0 && (subject.is_none() || self.mark(j - 1, ':')) => subject = Some(name),
                _ => {}
            }
        }
        let owner = subject.map_or(Owner::Root, |name| Owner::Type(name.to_string()));
        for j in i + 1..open {
            if let Some(name) = self.name(j) {
                self.uses(name, &owner, Language::Rust, false);
            }
        }
        self.walk(open + 1, close - 1, &owner, if of_trait { Place::TraitImpl } else { Place::Module });
        close
    }
}
