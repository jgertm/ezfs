//! What the tool says while it works: a line for each result, with its
//! stage and a mark, and a logbook entry for a publish that landed.
//! The text is made by pure functions; `say` prints it.
//!
//! Colour is for a terminal, and for a log that asks for it with
//! CLICOLOR_FORCE (https://bixense.com/clicolors/). NO_COLOR has none
//! (https://no-color.org/).

use std::io::IsTerminal;

/// What a line says of its stage.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mark {
    /// The stage, or a part of it, is done.
    Done,
    /// It is under way.
    Going,
    /// It goes on, and somebody may want to look.
    Look,
    /// It failed.
    Failed,
}

const GREEN: &str = "32";
const YELLOW: &str = "33";
const RED: &str = "31";
const DIM: &str = "2";
const BOLD: &str = "1";

fn paint(colour: bool, code: &str, text: &str) -> String {
    if colour { format!("\x1b[{code}m{text}\x1b[0m") } else { text.to_string() }
}

/// The width of the stages' column: the longest is `preflight`.
const STAGE: usize = 9;

/// A line of the report. The later lines of a text line up with its first.
pub fn row(colour: bool, stage: &str, mark: Mark, text: &str) -> String {
    let (sign, code) = match mark {
        Mark::Done => ("✓", GREEN),
        Mark::Going => ("·", DIM),
        Mark::Look => ("!", YELLOW),
        Mark::Failed => ("✗", RED),
    };
    let text = text.replace('\n', &format!("\n{}", " ".repeat(STAGE + 7)));
    format!("  {}  {}  {text}", paint(colour, DIM, &format!("{stage:<STAGE$}")), paint(colour, code, sign))
}

fn set(variable: &str) -> bool {
    std::env::var_os(variable).is_some_and(|v| !v.is_empty() && v != "0")
}

fn colour(terminal: bool) -> bool {
    !set("NO_COLOR") && (terminal || set("CLICOLOR_FORCE"))
}

/// Prints a line: what went wrong on standard error, the rest on
/// standard output.
pub fn say(stage: &str, mark: Mark, text: &str) {
    match mark {
        Mark::Done | Mark::Going => println!("{}", row(colour(std::io::stdout().is_terminal()), stage, mark, text)),
        Mark::Look | Mark::Failed => eprintln!("{}", row(colour(std::io::stderr().is_terminal()), stage, mark, text)),
    }
}

/// The first line of a flight: what goes where.
pub fn depart(what: &str, to: &str) {
    println!("\n  {}\n", paint(colour(std::io::stdout().is_terminal()), BOLD, &format!("{what} ✈ {to}")));
}

/// A number with its thousands apart: 370,348.
pub fn count(n: usize) -> String {
    let digits = n.to_string();
    let first = digits.len() % 3;
    let mut groups: Vec<&str> = if first > 0 { vec![&digits[..first]] } else { vec![] };
    groups.extend((first..digits.len()).step_by(3).map(|at| &digits[at..at + 3]));
    groups.join(",")
}

/// `1 object`, `7 objects`.
pub fn counted(n: usize, thing: &str) -> String {
    format!("{} {thing}{}", count(n), if n == 1 { "" } else { "s" })
}

pub fn size(bytes: u64) -> String {
    match bytes as f64 {
        b if b >= 1e9 => format!("{:.1} GB", b / 1e9),
        b if b >= 1e6 => format!("{:.1} MB", b / 1e6),
        b if b >= 1e3 => format!("{:.0} kB", b / 1e3),
        b => format!("{b:.0} bytes"),
    }
}

pub fn time(seconds: f64) -> String {
    let whole = seconds.round() as u64;
    match whole {
        0..10 => format!("{seconds:.1} s"),
        10..90 => format!("{whole} s"),
        _ if whole % 60 == 0 => format!("{} min", whole / 60),
        _ => format!("{} min {} s", whole / 60, whole % 60),
    }
}

/// The cells of the track the aircraft flies along.
const TRACK: u64 = 20;

/// A line of progress: `done` of `things` after `seconds`.
pub fn progress(done: u64, things: u64, done_bytes: u64, bytes: u64, seconds: f64) -> String {
    let flown = (done.min(things) * TRACK / things.max(1)) as usize;
    let track = format!("{}✈{}", "━".repeat(flown), "┄".repeat(TRACK as usize - flown));
    let rate = done as f64 / seconds.max(1e-3);
    let when = if done >= things { format!("in {}", time(seconds)) } else { format!("about {} left", time((things - done) as f64 / rate.max(1e-9))) };
    let sizes = match bytes {
        0 => String::new(),
        _ if done >= things => format!(", {}", size(bytes)),
        _ => format!(", {} of {}", size(done_bytes), size(bytes)),
    };
    format!("{track}  {} of {}{sizes}, {when}", count(done as usize), count(things as usize))
}

/// What the logbook says of a publish.
pub struct Flight<'a> {
    /// The build that was live, if one was recorded, and the one that is.
    pub from: Option<&'a str>,
    pub to: &'a str,
    pub commit: &'a str,
    /// Whether the tree had changes beside the commit.
    pub dirty: bool,
    pub version: &'a str,
    pub objects: usize,
    pub bytes: u64,
    pub seconds: f64,
}

/// A row of titles over a row of what they name, in columns.
fn fields(colour: bool, fields: &[(&str, String)]) -> [(usize, String); 2] {
    let widths: Vec<usize> = fields.iter().map(|(title, value)| title.chars().count().max(value.chars().count())).collect();
    let width = widths.iter().sum::<usize>() + 3 * (widths.len() - 1);
    let titles: Vec<String> = fields.iter().zip(&widths).map(|((title, _), &w)| paint(colour, DIM, &format!("{title:<w$}"))).collect();
    let values: Vec<String> = fields.iter().zip(&widths).map(|((_, value), &w)| format!("{value:<w$}")).collect();
    [(width, titles.join("   ")), (width, values.join("   "))]
}

/// The entry for a publish that landed: a box of what flew.
pub fn logbook(colour: bool, f: &Flight) -> String {
    let commit = f.commit.get(..8).unwrap_or(f.commit);
    let cargo = if f.objects == 0 { "no new objects".into() } else { format!("{}, {}", counted(f.objects, "object"), size(f.bytes)) };
    let route = fields(colour, &[("FROM", f.from.unwrap_or("first flight").into()), ("TO", f.to.into()), ("COMMIT", format!("{commit}{}", if f.dirty { " + changes" } else { "" }))]);
    let load = fields(colour, &[("CARGO", cargo), ("TIME", time(f.seconds)), ("WORKER VERSION", f.version.into())]);
    let lines: Vec<(usize, String)> = route.into_iter().chain([(0, String::new())]).chain(load).collect();
    let title = " EZFS LOGBOOK ";
    let width = lines.iter().map(|(w, _)| *w).max().unwrap_or(0).max(title.len()) + 4;
    let edge = |text: String| paint(colour, GREEN, &text);
    let top = edge(format!("╭─{title}{}╮", "─".repeat(width - title.len() - 1)));
    let bottom = edge(format!("╰{}╯", "─".repeat(width)));
    let middle = lines.iter().map(|(w, line)| format!("  {side}  {line}{}  {side}\n", " ".repeat(width - 4 - w), side = edge("│".into()))).collect::<String>();
    format!("  {top}\n{middle}  {bottom}")
}

/// Prints the entry.
pub fn landed(f: &Flight) {
    println!("\n{}\n", logbook(colour(std::io::stdout().is_terminal()), f));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_says_how_far_and_what_is_left() {
        assert_eq!(progress(1000, 5000, 10_000_000, 50_000_000, 10.0), "━━━━✈┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄  1,000 of 5,000, 10.0 MB of 50.0 MB, about 40 s left");
        assert_eq!(progress(1000, 100_000, 0, 0, 10.0), "✈┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄  1,000 of 100,000, about 16 min 30 s left");
        assert_eq!(progress(5000, 5000, 9_000_000, 9_000_000, 50.0), "━━━━━━━━━━━━━━━━━━━━✈  5,000 of 5,000, 9.0 MB, in 50 s");
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!([0, 7, 888, 1000, 370_348, 1_234_567].map(count), ["0", "7", "888", "1,000", "370,348", "1,234,567"]);
        assert_eq!([counted(1, "object"), counted(2, "object")], ["1 object", "2 objects"]);
        assert_eq!([12, 45_000, 12_700_000, 3_210_000_000].map(size), ["12 bytes", "45 kB", "12.7 MB", "3.2 GB"]);
        assert_eq!([0.31, 9.4, 42.0, 120.0, 125.0].map(time), ["0.3 s", "9.4 s", "42 s", "2 min", "2 min 5 s"]);
    }

    #[test]
    fn a_line_has_its_stage_and_mark_and_colour_only_when_asked() {
        assert_eq!(row(false, "load", Mark::Done, "one\ntwo"), "  load       ✓  one\n                two");
        assert_eq!(row(true, "load", Mark::Look, "one"), "  \x1b[2mload     \x1b[0m  \x1b[33m!\x1b[0m  one");
    }

    #[test]
    fn the_logbooks_box_is_closed() {
        let flight = Flight { from: Some("da0231df61f0acc6"), to: "6f3eaccde23196c5", commit: "de4696815cee918aa617", dirty: false, version: "1a14226c-1efb-44bb-b196-f7ac712493b3", objects: 7, bytes: 12_700_000, seconds: 14.2 };
        for flight in [Flight { from: None, dirty: true, objects: 0, ..flight }, flight] {
            let entry = logbook(false, &flight);
            let widths: Vec<usize> = entry.lines().map(|line| line.chars().count()).collect();
            assert!(widths.iter().all(|w| *w == widths[0]), "{entry}");
        }
    }
}
