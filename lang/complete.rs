//! Writes the catalogue of a language for the site, if it has each text that a player can see (README.md).
//! Without a text, or with a wrong one, it fails and says what to add and where.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;

#[derive(Parser)]
struct Args {
    /// The name of the language in a message, as `German`.
    #[arg(long)]
    name: String,
    /// The catalogue for the site.
    #[arg(long)]
    out: PathBuf,
    /// The texts of the pages (`.html`) alone, as JSON.
    #[arg(long)]
    pages_out: PathBuf,
    /// The sources' texts that no player sees.
    #[arg(long)]
    not_for_players: PathBuf,
    /// The words of the formal address, which no text can have (README.md).
    #[arg(long)]
    formal: Option<PathBuf>,
    /// The catalogue's files.
    #[arg(long, num_args = 1.., required = true)]
    catalogue: Vec<PathBuf>,
    /// The sources with the English texts.
    #[arg(required = true)]
    sources: Vec<PathBuf>,
}

/// The file of the catalogue with the texts that the game puts together: no
/// source has them whole.
const COMPOSED: &str = "composed.txt";

/// What a line of code has that says its text to a developer.
const DEVELOPER: [&str; 12] = ["panic!", "expect(", "unreachable!", "assert", "println!", "#[", "env!", "debug", "cfg!", ".query_selector", "laps::", ".lap("];

/// The texts of a Rust source that a player can see, by their looks: more
/// than one word, or a capital at the start. A setting of the address
/// (`{key}={value}: ...`) and a tag of the page are none.
fn seen(source: &str) -> Vec<(usize, String)> {
    let source = source.split("#[cfg(test)]\nmod ").next().unwrap_or("");
    let lines: Vec<&str> = source.lines().collect();
    let words = |text: &str| {
        if text.contains("={") || text.contains("=:") || text.starts_with('#') || text.strip_prefix('<').is_some_and(|tag| tag.starts_with(|c: char| c.is_alphabetic())) {
            return false;
        }
        let plain = lang::places(text).0.concat();
        let letters = plain.as_bytes().windows(2).any(|w| w.iter().all(u8::is_ascii_alphabetic));
        letters && (plain.trim().contains(' ') || plain.trim().starts_with(|c: char| c.is_uppercase()))
    };
    let mut texts = sources::literals(source);
    texts.retain(|(n, text)| words(text) && !DEVELOPER.iter().any(|d| lines[n - 1].contains(d)));
    texts
}

/// The names in brackets of a sentence, which the game draws as keycaps.
fn caps(text: &str) -> BTreeSet<&str> {
    text.split('[').skip(1).filter_map(|rest| rest.split_once(']')).map(|(name, _)| name).collect()
}

/// A path as it is in the repository.
fn plain(path: &Path) -> String {
    let path = path.display().to_string();
    path.split_once("/bin/").map_or(path.clone(), |(_, rest)| rest.to_string())
}

/// Each line of `file` is a text of any source, or `path: *` for all of a source.
fn exceptions(file: &str) -> BTreeSet<String> {
    file.lines().filter(|l| !l.is_empty() && !l.starts_with("# ")).map(|l| l.replace("\\n", "\n")).collect()
}

/// The words of the formal address that a language does not use, and the
/// phrases (`= ...`) in which such a word has a different meaning.
#[derive(Default)]
struct Formal<'a> {
    words: BTreeSet<String>,
    allowed: Vec<&'a str>,
}

impl<'a> Formal<'a> {
    fn parse(file: &'a str) -> Self {
        let lines = || file.lines().filter(|l| !l.is_empty() && !l.starts_with("# "));
        Self {
            words: lines().filter(|l| !l.starts_with("= ")).map(str::to_uppercase).collect(),
            allowed: lines().filter_map(|l| l.strip_prefix("= ")).collect(),
        }
    }

    /// The first word of the formal address in `text`: it has a capital
    /// letter at the start, and is not in an allowed phrase.
    fn find(&self, text: &str) -> Option<String> {
        let rest = self.allowed.iter().fold(text.to_string(), |rest, phrase| rest.replace(phrase, " "));
        let mut words = rest.split(|c: char| !c.is_alphabetic()).filter(|w| w.starts_with(char::is_uppercase));
        words.find(|w| self.words.contains(&w.to_uppercase())).map(str::to_string)
    }
}

fn main() -> ExitCode {
    let args = Args::parse();
    let read = |path: &Path| std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut faults = Vec::new();
    let mut merged = String::new();
    let mut entries = Vec::new();
    for path in &args.catalogue {
        match lang::pairs(&read(path)) {
            Err(e) => faults.push(format!("{}: {e}", plain(path))),
            Ok(pairs) => {
                for (line, english, said) in pairs {
                    let flat = |t: &str| t.replace('\n', "\\n");
                    merged += &format!("{}\n= {}\n", flat(&english), flat(&said));
                    entries.push((format!("{}:{line}", plain(path)), path.ends_with(COMPOSED), english, said));
                }
            }
        }
    }
    let catalogue = lang::Catalogue::parse(&merged).unwrap_or_else(|e| {
        faults.push(e);
        lang::Catalogue::default()
    });
    let file = plain(&args.catalogue[0]);
    let folder = file.rsplit_once('/').map_or("", |(folder, _)| folder);
    let except_file = plain(&args.not_for_players);
    let except = exceptions(&read(&args.not_for_players));

    // Each text of a source is in the catalogue, or no player sees it.
    let (mut known, mut used, mut pages) = (BTreeSet::new(), BTreeSet::new(), BTreeMap::new());
    let mut missing = BTreeSet::new();
    // The names that are printed on a device stay.
    for path in args.sources.iter().filter(|p| p.extension().is_some_and(|e| e != "json")) {
        let (at, text) = (plain(path), read(path));
        let all = format!("{at}: *");
        if except.contains(&all) {
            used.insert(all);
            continue;
        }
        let rust = path.extension().is_some_and(|e| e == "rs");
        for (line, text) in if rust { seen(&text) } else { sources::texts(path, &text) } {
            let text = text.trim_matches(' ').to_string();
            known.insert(lang::places(&text).0);
            if except.contains(&text) {
                used.insert(text);
            } else if !catalogue.has(&text) {
                let text = text.replace('\n', "\\n");
                if missing.insert(text.clone()) {
                    faults.push(format!(
                        "{at}:{line}: this text has no {0} text: {text:?}\n  Add these two lines to {folder}/game.txt:\n\n{text}\n= <the {0} text, with the same {{places}} and [KEYCAPS]>\n\n  \
                         If no player can see the text, add this line to {except_file} instead:\n\n{text}\n",
                        args.name
                    ));
                }
            } else if path.extension().is_some_and(|e| e == "html") {
                pages.insert(text.clone(), catalogue.say(&text));
            }
        }
    }

    let formal_file = args.formal.as_deref().map(|path| (plain(path), read(path)));
    if let Some((file, text)) = &formal_file {
        let formal = Formal::parse(text);
        for (at, _, _, said) in &entries {
            if let Some(word) = formal.find(said) {
                faults.push(format!("{at}: {word:?} is a formal address: {said:?}\n  Write to the player as to a member of the family. If the word is a thing here, add its phrase to {file}, as `= <the phrase>`."));
            }
        }
        for phrase in formal.allowed.iter().filter(|phrase| !entries.iter().any(|(_, _, _, said)| said.contains(**phrase))) {
            faults.push(format!("{file}: no text has {phrase:?}. Remove the line."));
        }
    }
    for (at, composed, english, said) in &entries {
        if english == lang::DECIMAL_MARK {
            continue;
        }
        if caps(english) != caps(said) {
            faults.push(format!("{at}: the keycaps in brackets are not those of the English text: {said:?}"));
        }
        // The font has capitals only, and says what it draws once more.
        if !said.contains('{') && [said.clone(), said.to_uppercase()].iter().any(|t| catalogue.say(t) != *t) {
            faults.push(format!("{at}: {said:?} is an English text of the catalogue too, with a different meaning. Use a different word."));
        }
        let bare = english.split_once('|').map_or(english.as_str(), |(_, text)| text);
        if !composed && !known.contains(&lang::places(bare).0) {
            faults.push(format!("{at}: no source has the text {english:?}. Remove it, or change it to the new English text. If the game puts it together, move it to {folder}/{COMPOSED}."));
        }
    }
    for line in except.difference(&used) {
        faults.push(format!("{except_file}: no source has {line:?}, or the catalogue has it. Remove the line."));
    }

    if !faults.is_empty() {
        eprintln!("The {} texts of the game are not complete (lang/README.md):\n\n{}", args.name, faults.join("\n"));
        return ExitCode::FAILURE;
    }
    std::fs::write(&args.out, merged).expect("the catalogue");
    let quoted = |t: &str| format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"));
    let pages: Vec<String> = pages.iter().map(|(english, said)| format!("{}:{}", quoted(english), quoted(said))).collect();
    std::fs::write(&args.pages_out, format!("{{{}}}\n", pages.join(","))).expect("the pages' texts");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::Formal;

    #[test]
    fn a_formal_address_is_found_in_capitals_too() {
        let formal = Formal::parse("# The words\nSie\nIhr\n# A thing\n= ÜBER SIE STRÖMT\n");
        let found = |text| formal.find(text);
        assert_eq!(found("Laden Sie die Seite neu.").as_deref(), Some("Sie"));
        assert_eq!(found("WENN SIE ZIEHEN, HEBT SICH DIE NASE.").as_deref(), Some("SIE"));
        assert_eq!(found("IHR FLUGZEUG").as_deref(), Some("IHR"));
        assert_eq!(found("WENN LUFT ÜBER SIE STRÖMT, SINKEN SIE.").as_deref(), Some("SIE"));
        assert_eq!(found("WENN LUFT ÜBER SIE STRÖMT."), None);
        assert_eq!(found("Die Nase sinkt, wenn du sie nicht hältst. SIEH NACH VORN."), None);
    }
}
