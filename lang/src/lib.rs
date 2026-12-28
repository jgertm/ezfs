//! The language of the player's texts. The game's code has its texts in
//! English. A catalogue gives each of them in one other language, and
//! `say` gives a text in the language that is set. README.md has the format.
//!
//! The text is translated where it is drawn or written to the page: the menu
//! font (`render::ui`) says each text that it measures or draws. What wraps
//! or cuts a text says it first. Nothing else depends on the language.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

/// The texts of a language, by the English ones.
#[derive(Debug, Default)]
pub struct Catalogue {
    whole: HashMap<String, String>,
    /// Those with places (`{name}`), the one with the most letters first.
    filled: Vec<Filled>,
    /// The decimal mark is a comma.
    comma: bool,
}

/// A text with places: what is between them, and what fills them.
#[derive(Debug)]
struct Filled {
    between: Vec<String>,
    /// Whether a number alone can fill the place (`{:.1}`).
    number: Vec<bool>,
    /// The text in the other language: its first words, then a place of the
    /// English text and the words after it, each.
    first: String,
    then: Vec<(usize, String)>,
}

/// A text cut at its places: what is between them, and their names.
pub fn places(text: &str) -> (Vec<String>, Vec<&str>) {
    let (mut between, mut names) = (Vec::new(), Vec::new());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((name, after)) = after.split_once('}') else { break };
        between.push(before.to_string());
        names.push(name);
        rest = after;
    }
    between.push(rest.to_string());
    (between, names)
}

impl Filled {
    fn new(english: &str, other: &str) -> Result<Filled, String> {
        let (between, names) = places(english);
        let (mut parts, wanted) = places(other);
        let mut left: Vec<Option<&str>> = names.iter().copied().map(Some).collect();
        let first = parts.remove(0);
        let then = wanted.iter().zip(parts).map(|(name, words)| {
            let at = left.iter().position(|n| n.as_ref() == Some(name)).ok_or_else(|| format!("{{{name}}} is not a place of the English text, or is there twice"))?;
            left[at] = None;
            Ok((at, words))
        });
        let then = then.collect::<Result<Vec<_>, String>>()?;
        if let Some(name) = left.into_iter().flatten().next() {
            return Err(format!("the place {{{name}}} is missing"));
        }
        let number = names.iter().map(|n| n.split_once(':').is_some_and(|(_, how)| how.contains('.'))).collect();
        Ok(Filled { between, number, first, then })
    }

    /// What fills the places of `text`, if it is this text.
    fn fits<'a>(&self, text: &'a str) -> Option<Vec<&'a str>> {
        let mut rest = text.strip_prefix(self.between[0].as_str())?;
        let last = self.between.len() - 1;
        let mut out = Vec::with_capacity(last);
        for (i, words) in self.between.iter().enumerate().skip(1) {
            let at = match () {
                _ if i == last => rest.ends_with(words.as_str()).then(|| rest.len() - words.len())?,
                _ if words.is_empty() => rest.chars().next()?.len_utf8(),
                _ => rest.find(words.as_str())?,
            };
            let place = &rest[..at];
            if place.is_empty() || self.number[i - 1] && !place.chars().all(|c| c.is_ascii_digit() || "+-.".contains(c)) {
                return None;
            }
            out.push(place);
            rest = &rest[at + words.len()..];
        }
        Some(out)
    }
}

/// The pairs of a catalogue's file: the line and the English text of each,
/// and the other. `\n` in the file is a line's end in the text.
pub fn pairs(file: &str) -> Result<Vec<(usize, String, String)>, String> {
    let mut out = Vec::new();
    let mut english: Option<(usize, String)> = None;
    for (n, line) in file.lines().enumerate().map(|(n, line)| (n + 1, line)) {
        let text = |line: &str| line.trim().replace("\\n", "\n");
        match (line.strip_prefix("= "), &english) {
            (Some(other), Some((at, was))) => {
                out.push((*at, was.clone(), text(other)));
                english = None;
            }
            (Some(_), None) => return Err(format!("line {n}: no English text before it")),
            (None, Some((at, was))) => return Err(format!("line {at}: no line \"= ...\" after {was:?}")),
            (None, None) if line.trim().is_empty() || line.starts_with("# ") => {}
            (None, None) => english = Some((n, text(line))),
        }
    }
    match english {
        Some((at, was)) => Err(format!("line {at}: no line \"= ...\" after {was:?}")),
        None => Ok(out),
    }
}

/// The English text of the pair whose other text is the decimal mark.
pub const DECIMAL_MARK: &str = "decimal mark";

impl Catalogue {
    pub fn parse(file: &str) -> Result<Catalogue, String> {
        let mut out = Catalogue::default();
        for (line, english, other) in pairs(file)? {
            let wrong = |why: String| format!("line {line}: {english:?}: {why}");
            if english == DECIMAL_MARK {
                out.comma = other == ",";
                continue;
            }
            if english.contains('{') {
                let filled = Filled::new(&english, &other).map_err(wrong)?;
                if out.filled.iter().any(|f| f.between == filled.between && f.number == filled.number) {
                    return Err(wrong("is there twice".into()));
                }
                out.filled.push(filled);
            } else if out.whole.insert(english.clone(), other).is_some() {
                return Err(wrong("is there twice".into()));
            }
        }
        out.filled.sort_by_key(|f| std::cmp::Reverse(f.between.iter().map(String::len).sum::<usize>()));
        Ok(out)
    }

    /// `text` in the language. The spaces around it stay. A text that is not
    /// in the catalogue, as a name, stays as it is, but for its numbers.
    pub fn say(&self, text: &str) -> String {
        let bare = text.trim_matches(' ');
        let at = text.len() - text.trim_start_matches(' ').len();
        let said = self.whole.get(bare).cloned().or_else(|| self.fill(bare)).unwrap_or_else(|| self.number(bare));
        format!("{}{said}{}", &text[..at], &text[(at + bare.len()).min(text.len())..])
    }

    fn fill(&self, text: &str) -> Option<String> {
        self.filled.iter().find_map(|f| {
            let filling = f.fits(text)?;
            Some(f.then.iter().fold(f.first.clone(), |out, (at, words)| out + &self.say(filling[*at]) + words))
        })
    }

    /// The decimal numbers of `text` with the language's mark. A name that
    /// ends in a number, a version and an address keep theirs.
    fn number(&self, text: &str) -> String {
        if !self.comma || !text.contains('.') || text.contains("://") {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let counts = |c: &char| c.is_ascii_digit() || *c == '.';
        let decimal = |i: usize| {
            let from = chars[..i].iter().rposition(|c| !counts(c)).map_or(0, |n| n + 1);
            let to = chars[i..].iter().position(|c| !counts(c)).map_or(chars.len(), |n| i + n);
            let before = chars[..from].iter().rev().find(|c| !"+-".contains(**c));
            from < i && i + 1 < to && chars[from..to].iter().filter(|c| **c == '.').count() == 1 && !before.is_some_and(|c| c.is_alphanumeric())
        };
        chars.iter().enumerate().map(|(i, &c)| if c == '.' && decimal(i) { ',' } else { c }).collect()
    }

    /// Whether the catalogue has `text` itself, its places as they are.
    pub fn has(&self, text: &str) -> bool {
        let text = text.trim_matches(' ');
        match text.contains('{') {
            true => self.filled.iter().any(|f| f.between == places(text).0),
            false => self.whole.contains_key(text),
        }
    }
}

/// The most texts kept as they were said. The numbers on the screen change
/// all the time: the texts kept are then dropped.
const KEPT: usize = 4096;

struct Spoken {
    code: String,
    catalogue: Catalogue,
    kept: RefCell<HashMap<String, String>>,
}

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static SPOKEN: RefCell<Option<Spoken>> = const { RefCell::new(None) };
    static NAMES: RefCell<HashSet<String>> = RefCell::default();
}

/// Keeps each of `names` as it is in every language, unless a catalogue has
/// it: the number in `CC0 1.0` is no decimal number.
pub fn names<'a>(names: impl IntoIterator<Item = &'a str>) {
    NAMES.with_borrow_mut(|kept| kept.extend(names.into_iter().map(str::to_string)));
}

/// Sets the language of this thread, by its code and its catalogue's file;
/// None for English.
pub fn set(language: Option<(&str, &str)>) -> Result<(), String> {
    let spoken = language.map(|(code, file)| Catalogue::parse(file).map(|catalogue| Spoken { code: code.to_string(), catalogue, kept: RefCell::default() })).transpose()?;
    ON.set(spoken.is_some());
    SPOKEN.set(spoken);
    Ok(())
}

/// The code of the language that is set; None for English.
pub fn code() -> Option<String> {
    SPOKEN.with_borrow(|s| s.as_ref().map(|s| s.code.clone()))
}

/// `text` in the language that is set. In English it is `text` itself.
pub fn say(text: &str) -> Cow<'_, str> {
    if !ON.get() || !text.bytes().any(|b| b.is_ascii_alphabetic() || b == b'.') {
        return Cow::Borrowed(text);
    }
    SPOKEN.with_borrow(|spoken| {
        let Some(spoken) = spoken else { return Cow::Borrowed(text) };
        let mut kept = spoken.kept.borrow_mut();
        if let Some(said) = kept.get(text) {
            return if said == text { Cow::Borrowed(text) } else { Cow::Owned(said.clone()) };
        }
        let name = NAMES.with_borrow(|names| names.contains(text)) && !spoken.catalogue.whole.contains_key(text);
        let said = if name { text.to_string() } else { spoken.catalogue.say(text) };
        if kept.len() >= KEPT {
            kept.clear();
        }
        kept.insert(text.to_string(), said.clone());
        Cow::Owned(said)
    })
}

/// As `say`, for an English text that has more than one meaning: the
/// catalogue has it as `what|text`, or as `text` alone.
pub fn say_as<'a>(what: &str, text: &'a str) -> Cow<'a, str> {
    let known = ON.get().then(|| SPOKEN.with_borrow(|s| s.as_ref().and_then(|s| s.catalogue.whole.get(&format!("{what}|{text}")).cloned()))).flatten();
    known.map_or_else(|| say(text), Cow::Owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "decimal mark\n= ,\n\n# A note.\nBALLOON\n= Ballon\n\nTRIM\\nUP\n= TRIMM\\nHÖHER\n\n{name} DOWN\n= {name} getroffen\n\n\
        {name} DOWN  X{times}\n= {times} Mal {name}\n\n{:.0} FT\n= {:.0} FT\n\nGOOD. {rest}\n= Gut. {rest}\n\nTOO FAR.\n= Zu weit.\n";

    #[test]
    fn a_text_is_said_in_the_language_that_is_set() {
        assert_eq!(say("BALLOON"), "BALLOON");
        set(Some(("de", FILE))).unwrap();
        names(["SIL OFL 1.1", "BALLOON"]);
        for (english, german) in [
            ("BALLOON", "Ballon"),
            ("  BALLOON ", "  Ballon "),
            ("TRIM\nUP", "TRIMM\nHÖHER"),
            ("BALLOON DOWN", "Ballon getroffen"),
            ("BALLOON DOWN  X3", "3 Mal Ballon"),
            ("GOOD. TOO FAR.", "Gut. Zu weit."),
            ("1200 FT", "1200 FT"),
            // A name, and what looks like a number.
            ("San Carlos", "San Carlos"),
            ("12.5", "12,5"),
            ("-0.75 M", "-0,75 M"),
            ("SIL OFL 1.1", "SIL OFL 1.1"),
            ("Apache-2.0", "Apache-2.0"),
            ("0.34.3", "0.34.3"),
            ("https://a.b/4.0/", "https://a.b/4.0/"),
            ("END.", "END."),
        ] {
            assert_eq!(say(english), german);
            assert_eq!(say(&say(english)), german, "said twice");
        }
        assert_eq!(code().as_deref(), Some("de"));
        set(None).unwrap();
        assert_eq!(say("BALLOON"), "BALLOON");
    }

    #[test]
    fn a_wrong_catalogue_is_an_error() {
        let wrong = |file: &str| Catalogue::parse(file).unwrap_err();
        assert!(wrong("A\n\nB\n= C\n").contains("line 1"));
        assert!(wrong("= C\n").contains("no English text"));
        assert!(wrong("{n} A\n= B\n").contains("the place {n} is missing"));
        assert!(wrong("{n} A\n= {m} B\n").contains("{m} is not a place"));
        assert!(wrong("A\n= B\nA\n= C\n").contains("twice"));
    }
}
