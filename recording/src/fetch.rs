//! What to ask for to have one aircraft's trace of a day, as plain data:
//! `next` says what to ask, `took` takes the answers, until there is a
//! trace or a reason why there is none. Whoever has a network does the
//! asking: `//adsb` for the server and the native program.
//!
//! The traces are adsb.lol's, under the Open Database License 1.0:
//! <https://github.com/adsblol/globe_history_2026>.
//!
//! | Day | Where |
//! |---|---|
//! | today | the API, which has about the last 24 hours: <https://api.adsb.lol/docs> |
//! | before | that day's release of <https://github.com/adsblol/globe_history_2026> and its like for other years |
//! | yesterday, until its release is there | the API |
//!
//! Every address is made here from a day and an aircraft's address that
//! were read as such. None is ever taken from a visitor.

use std::ops::Range;

use crate::DAY;
use crate::archive::{self, Map, Next};

/// The day of the archive's first release, 2023-02-16, days since 1970.
pub const FIRST_DAY: i64 = 19_404;

/// The ends of an archive's names: it is one file, or is cut into files of
/// 2 GB, two of them in 2026.
const ENDS: [&str; 5] = [".tar.aa", ".tar.ab", ".tar.ac", ".tar.ad", ".tar"];

/// The most a trace takes, bytes, compressed: the largest seen is below 1 MB.
const MOST: u64 = 8 << 20;

/// The most a search reads of an archive, bytes.
const MOST_READ: u64 = 128 << 20;

/// Where the traces are. A test has its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Hosts {
    pub api: String,
    pub archive: String,
    /// The reports of the weather (`weather`).
    pub weather: String,
}

impl Default for Hosts {
    fn default() -> Hosts {
        Hosts { api: "https://api.adsb.lol".into(), archive: "https://github.com/adsblol".into(), weather: "https://mesonet.agron.iastate.edu".into() }
    }
}

/// Something to ask for.
#[derive(Clone, Debug, PartialEq)]
pub struct Get {
    pub url: String,
    /// These bytes of it only; None for all.
    pub range: Option<Range<u64>>,
    /// The most to take, bytes. A longer answer is a fault.
    pub most: u64,
}

/// An answer, or status 0 for none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub status: u16,
    /// The length of the whole, from the header of a part.
    pub total: Option<u64>,
    /// Seconds to wait before asking again.
    pub retry_after: Option<f64>,
    pub body: Vec<u8>,
}

/// Why there is no trace. As text, it is what the player reads.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The day has not begun.
    Future,
    /// Before the archive's first day.
    TooOld,
    /// The archive has no such day.
    NoDay,
    /// The day has no such aircraft.
    NoAircraft,
    /// It cannot be had for so many seconds.
    Busy(f64),
    /// The archive did not answer, or not as it should.
    Fault,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Failure::Future => "That date is in the future.",
            Failure::TooOld => "There are no recordings before 16 February 2023.",
            Failure::NoDay => "There are no recordings for that date.",
            Failure::NoAircraft => "There is no recording of that aircraft for that date.",
            Failure::Busy(_) => "The recording is not available now. Try again later.",
            Failure::Fault => "The recording is not available now.",
        })
    }
}

/// A day's archive: its files in order, each with its size, and what is
/// known of what is in them.
#[derive(Clone, Debug, PartialEq)]
pub struct Archive {
    files: Vec<(String, u64)>,
    map: Map,
}

#[derive(Clone, Debug, PartialEq)]
enum At {
    /// Looks for a day's archive under the names from the one of this
    /// number on.
    Name(usize),
    /// Looks for the trace in the archive.
    Seek,
    Api,
    Done(Result<Vec<u8>, Failure>),
}

/// A search for a trace.
#[derive(Clone, Debug, PartialEq)]
pub struct Search {
    hosts: Hosts,
    icao: String,
    /// Days since 1970, UTC.
    day: i64,
    today: i64,
    at: At,
    /// The day's archive, once it is known.
    pub archive: Option<Archive>,
    /// The bytes of the archive read so far.
    pub read: u64,
}

/// What a search does next.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Ask for these, in any order.
    Ask(Vec<Get>),
    Done(Result<Vec<u8>, Failure>),
}

/// The names an archive of a day may have, the likely first. A flight in
/// the last days of a year may be with the next year's.
fn names(hosts: &Hosts, day: i64) -> Vec<String> {
    let (year, month, date) = civil::civil_from_days(day);
    let years = if month == 12 && date >= 29 { vec![year + 1, year] } else { vec![year] };
    let kinds: &[&str] = if day == FIRST_DAY { &["prod-0", "test-0"] } else { &["prod-0", "staging-0"] };
    let of = |of_year: i64, kind: &str| {
        let tag = format!("v{year:04}.{month:02}.{date:02}-planes-readsb-{kind}");
        format!("{}/globe_history_{of_year}/releases/download/{tag}/{tag}", hosts.archive)
    };
    kinds.iter().flat_map(|kind| years.iter().map(|&of_year| of(of_year, kind)).collect::<Vec<_>>()).collect()
}

/// The parts of an archive's files that are `at` of the whole.
fn parts(files: &[(String, u64)], at: &Range<u64>) -> Vec<Get> {
    let mut from = 0;
    let mut gets = Vec::new();
    for (url, size) in files {
        let part = at.start.max(from)..at.end.min(from + size);
        if part.start < part.end {
            gets.push(Get { url: url.clone(), range: Some(part.start - from..part.end - from), most: part.end - part.start });
        }
        from += size;
    }
    gets
}

/// Starts to look for the trace of `icao` (`link::icao`) on a day, the
/// start of it in POSIX seconds, or the latest. `known` is the day's
/// archive if an earlier search had it.
pub fn search(hosts: &Hosts, icao: &str, day: Option<f64>, now: f64, known: Option<Archive>) -> Search {
    let today = (now / DAY).floor() as i64;
    let day = day.map_or(today, |d| (d / DAY).floor() as i64);
    let at = if day > today {
        At::Done(Err(Failure::Future))
    } else if day < FIRST_DAY {
        At::Done(Err(Failure::TooOld))
    } else if day == today {
        At::Api
    } else {
        if known.is_some() { At::Seek } else { At::Name(0) }
    };
    Search { hosts: hosts.clone(), icao: icao.into(), day, today, at, archive: known, read: 0 }
}

/// What to ask for next.
pub fn next(search: &Search) -> Step {
    Step::Ask(match &search.at {
        At::Done(done) => return Step::Done(done.clone()),
        At::Api => vec![Get { url: format!("{}/1/trace/full/{}", search.hosts.api, search.icao), range: None, most: MOST }],
        At::Name(n) => match names(&search.hosts, search.day).get(*n) {
            // Of each file its start, which says how long it is.
            Some(name) => ENDS.iter().map(|end| Get { url: format!("{name}{end}"), range: Some(0..512), most: 512 }).collect(),
            None => return Step::Done(Err(Failure::NoDay)),
        },
        At::Seek => {
            let Some(archive) = &search.archive else { return Step::Done(Err(Failure::NoDay)) };
            match archive::next(&archive.map, &search.icao) {
                Next::Read(reads) if search.read < MOST_READ => reads.iter().flat_map(|at| parts(&archive.files, at)).collect(),
                Next::Found(at) if at.end - at.start <= MOST => parts(&archive.files, &at),
                Next::Read(_) | Next::Found(_) => return Step::Done(Err(Failure::Fault)),
                Next::Absent => return Step::Done(Err(Failure::NoAircraft)),
            }
        }
    })
}

/// The answers to what `next` asked, in its order, taken in.
pub fn took(mut search: Search, answers: Vec<Answer>) -> Search {
    let Step::Ask(asked) = next(&search) else { return search };
    // A server that has had enough is not asked again for a while.
    if let Some(busy) = answers.iter().find(|a| matches!(a.status, 403 | 429 | 503)) {
        search.at = At::Done(Err(Failure::Busy(busy.retry_after.unwrap_or(600.0))));
        return search;
    }
    let whole = |(get, a): (&Get, &Answer)| match &get.range {
        Some(range) => a.status == 206 && a.body.len() as u64 == range.end - range.start,
        None => a.status == 200,
    };
    let good = answers.len() == asked.len() && asked.iter().zip(&answers).all(whole);
    let missing = |a: &Answer| a.status == 404;
    let fault = At::Done(Err(Failure::Fault));
    search.at = match search.at {
        At::Api => match answers.first() {
            Some(a) if good => At::Done(Ok(a.body.clone())),
            Some(a) if missing(a) => At::Done(Err(Failure::NoAircraft)),
            _ => fault,
        },
        At::Name(_) if !answers.iter().all(|a| a.status == 206 || missing(a)) => fault,
        At::Name(n) => {
            let sizes: Vec<(String, Option<u64>)> = asked.iter().zip(&answers).filter(|(_, a)| a.status == 206).map(|(get, a)| (get.url.clone(), a.total)).collect();
            let files: Option<Vec<(String, u64)>> = sizes.into_iter().map(|(url, total)| Some((url, total?))).collect();
            match files {
                None => fault,
                Some(files) if !files.is_empty() => {
                    let map = Map::new(files.iter().map(|(_, size)| size).sum());
                    search.archive = Some(Archive { files, map });
                    At::Seek
                }
                _ if n + 1 < names(&search.hosts, search.day).len() => At::Name(n + 1),
                // Yesterday's archive comes some hours after midnight.
                _ if search.day == search.today - 1 => At::Api,
                _ => At::Done(Err(Failure::NoDay)),
            }
        }
        At::Seek if good => {
            search.read += asked.iter().map(|get| get.most).sum::<u64>();
            let mut bodies = answers.into_iter().map(|a| a.body);
            let archive = search.archive.as_mut().expect("a seek has an archive");
            match archive::next(&archive.map, &search.icao) {
                Next::Found(_) => At::Done(Ok(bodies.flatten().collect())),
                Next::Read(reads) => {
                    for at in reads {
                        let bytes: Vec<u8> = bodies.by_ref().take(parts(&archive.files, &at).len()).flatten().collect();
                        archive.map.learn(at.start, &bytes);
                    }
                    At::Seek
                }
                Next::Absent => At::Seek,
            }
        }
        At::Seek => fault,
        done => done,
    };
    search
}
